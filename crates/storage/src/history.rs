//! A history row represents an independent request. Never apply this
//! recovery to an ordered queue, playlist or other interdependent state.
use crate::{Error, Store};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use std::sync::Arc;

pub struct History<T> {
    pub rows: Arc<[T]>,
    pub recovered: bool,
}

impl Store {
    pub fn history<T: DeserializeOwned + Serialize>(
        &mut self,
        key: &str,
    ) -> Result<History<T>, Error> {
        let problem = match self.get::<Arc<[T]>>(key) {
            Ok(rows) => {
                return Ok(History {
                    rows: rows.unwrap_or_default(),
                    recovered: false,
                });
            }
            Err(e @ Error::Json(_)) => e,
            Err(e) => return Err(e),
        };
        // Only malformed data takes the second path. Re-read under a
        // transaction so the backup always contains the bytes we inspected.
        let tx = self.db.transaction()?;
        let raw: Vec<u8> =
            tx.query_row("SELECT data FROM state WHERE key = ?1", [key], |r| r.get(0))?;
        let entries: Vec<&RawValue> = serde_json::from_slice(&raw)?;
        let rows: Arc<[T]> = entries
            .iter()
            .filter_map(|entry| serde_json::from_str(entry.get()).ok())
            .collect();
        if rows.len() == entries.len() {
            return Ok(History {
                rows,
                recovered: false,
            });
        }
        if rows.is_empty() {
            return Err(problem);
        }
        // Keep the exact original under an account-local key. A failed
        // backup or repair leaves the original in place for a later retry.
        if tx.execute(
            "UPDATE state SET key = 'recovery:' || key || ':' || hex(randomblob(16)) WHERE key = ?1",
            [key],
        )? != 1 || tx.execute(
            "INSERT INTO state (key, data) VALUES (?1, ?2)",
            rusqlite::params![key, serde_json::to_vec(&rows)?],
        )? != 1 {
            return Err(problem);
        }
        tx.commit()?;
        Ok(History {
            rows,
            recovered: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_history_repair_is_atomic_and_keeps_valid_rows_in_order() {
        let root = tempfile::tempdir().unwrap();
        let mut db = Store::open(root.path(), "server", "user").unwrap();
        let value = serde_json::json!([7, {"new":true}, 4, 7]);
        db.put("requests", &value).unwrap();
        db.db
            .execute_batch(
                "CREATE TRIGGER abort_repair BEFORE INSERT ON state
            BEGIN SELECT RAISE(ABORT, 'no space'); END;",
            )
            .unwrap();
        assert!(db.history::<u64>("requests").is_err());
        assert_eq!(
            db.get::<serde_json::Value>("requests").unwrap().unwrap(),
            value
        );
        let count = |db: &Store| {
            db.db
                .query_row("SELECT COUNT(*) FROM state", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(count(&db), 1);
        db.db.execute_batch("DROP TRIGGER abort_repair;").unwrap();
        let recovered = db.history::<u64>("requests").unwrap();
        assert!(recovered.recovered);
        assert_eq!(&*recovered.rows, &[7, 4, 7]);
        let reopened = db.history::<u64>("requests").unwrap();
        assert_eq!(reopened.rows, recovered.rows);
        assert!(!reopened.recovered);
        assert_eq!(count(&db), 2);
    }

    #[test]
    fn missing_empty_and_unreadable_histories_remain_distinct() {
        let root = tempfile::tempdir().unwrap();
        let mut db = Store::open(root.path(), "server", "user").unwrap();
        assert!(db.history::<u64>("requests").unwrap().rows.is_empty());
        assert!(db.get::<Vec<u64>>("requests").unwrap().is_none());
        db.put("requests", &Vec::<u64>::new()).unwrap();
        assert!(!db.history::<u64>("requests").unwrap().recovered);
        for blob in [br#"["unknown"]"#.as_slice(), b"[4,7", b"null"] {
            db.db.execute("UPDATE state SET data = ?1", [blob]).unwrap();
            assert!(db.history::<u64>("requests").is_err());
            let kept: Vec<u8> = db
                .db
                .query_row("SELECT data FROM state WHERE key='requests'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(kept, blob);
        }
    }
}
