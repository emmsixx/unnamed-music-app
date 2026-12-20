//! This connection lives on the core worker. The two UIs never open SQLite.
use music_navidrome::Album;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Could not access the music cache directory.")]
    Io(#[from] std::io::Error),
    #[error("Could not read or write the local music database.")]
    Sql(#[from] rusqlite::Error),
    #[error("Could not read or write the saved music session.")]
    Json(#[from] serde_json::Error),
    #[error("The library was opened by a newer version of the app.")]
    Newer,
}

pub struct Store {
    db: Connection,
    art: PathBuf,
}

fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

impl Store {
    pub fn open(parent: &Path, server: &str, identity: &str) -> Result<Self, Error> {
        let path = parent.join(digest(&format!("{server}\0{identity}")));
        let art = path.join("art");
        std::fs::create_dir_all(&art)?;
        let db = Connection::open(path.join("library.sqlite"))?;
        let version: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 1 {
            return Err(Error::Newer);
        }
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        if version == 0 {
            db.execute_batch("
                BEGIN IMMEDIATE;
                CREATE TABLE state(key TEXT PRIMARY KEY, data BLOB NOT NULL);
                CREATE TABLE albums(id TEXT UNIQUE NOT NULL, recent INTEGER, data BLOB NOT NULL);
                CREATE INDEX newest ON albums(recent);
                CREATE VIRTUAL TABLE titles USING fts5(artist, title, tokenize='unicode61 remove_diacritics 2');
                PRAGMA user_version=1;
                COMMIT;
            ")?;
        }
        Ok(Self { db, art })
    }

    pub fn put(&self, key: &str, value: &impl Serialize) -> Result<(), Error> {
        self.db.execute(
            "INSERT OR REPLACE INTO state VALUES (?1,?2)",
            params![key, serde_json::to_vec(value)?],
        )?;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, Error> {
        let data: Option<Vec<u8>> = self
            .db
            .query_row("SELECT data FROM state WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(data.map(|d| serde_json::from_slice(&d)).transpose()?)
    }

    /// An absent offset indexes search hits without changing the recency order.
    pub fn index(&mut self, albums: &[Album], offset: Option<usize>) -> Result<(), Error> {
        let transaction = self.db.transaction()?;
        if offset == Some(0) {
            transaction.execute("UPDATE albums SET recent=NULL WHERE recent IS NOT NULL", [])?;
        }
        {
            let mut upsert = transaction.prepare_cached("
                INSERT INTO albums(id,recent,data) VALUES (?1,?2,?3)
                ON CONFLICT(id) DO UPDATE SET recent=coalesce(excluded.recent,albums.recent), data=excluded.data
                RETURNING rowid")?;
            let mut index = transaction.prepare_cached(
                "INSERT OR REPLACE INTO titles(rowid,artist,title) VALUES (?1,?2,?3)",
            )?;
            for (i, album) in albums.iter().enumerate() {
                let row: i64 = upsert.query_row(
                    params![
                        &album.id,
                        offset.map(|n| (n + i) as i64),
                        serde_json::to_vec(album)?
                    ],
                    |r| r.get(0),
                )?;
                index.execute(params![row, &album.artist, &album.name])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn albums(&self, query: &str) -> Result<Vec<Album>, Error> {
        let tokens = query
            .split_whitespace()
            .take(16)
            .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ");
        let (query, params) = if tokens.is_empty() {
            (
                "SELECT data FROM albums WHERE recent IS NOT NULL ORDER BY recent LIMIT 60",
                params![],
            )
        } else {
            (
                "SELECT data FROM titles JOIN albums ON albums.rowid=titles.rowid WHERE titles MATCH ?1 ORDER BY rank LIMIT 60",
                params![tokens],
            )
        };
        let mut stmt = self.db.prepare_cached(query)?;
        let mut rows = stmt.query(params)?;
        let mut albums = Vec::new();
        while let Some(row) = rows.next()? {
            albums.push(serde_json::from_slice(&row.get::<_, Vec<u8>>(0)?)?);
        }
        Ok(albums)
    }

    pub fn art_path(&self, id: &str) -> PathBuf {
        self.art.join(format!("{}.img", digest(id)))
    }

    pub fn save_art(&self, id: &str, data: &[u8]) -> Result<PathBuf, Error> {
        let path = self.art_path(id);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, data)?;
        std::fs::rename(tmp, &path)?;
        Ok(path)
    }

    pub fn trim_art(&self, max_bytes: u64) -> Result<(), Error> {
        let mut files = Vec::new();
        let mut total = 0;
        for file in std::fs::read_dir(&self.art)? {
            let file = file?;
            if file.path().extension().is_none_or(|ext| ext != "img") {
                continue;
            }
            let meta = file.metadata()?;
            total += meta.len();
            files.push((meta.modified().ok(), meta.len(), file.path()));
        }
        files.sort_unstable();
        for (_, len, path) in files {
            if total <= max_bytes {
                break;
            }
            std::fs::remove_file(path)?;
            total -= len;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sessions_and_art_are_isolated_and_persistent() {
        let root = tempfile::tempdir().unwrap();
        let open = |name| Store::open(root.path(), "https://example.test", name).unwrap();
        let a = open("A");
        a.put("queue", &[1, 3, 7]).unwrap();
        let path = a.save_art("../../escape", b"cover").unwrap();
        assert!(path.starts_with(root.path()));
        drop(a);
        assert_eq!(
            open("A").get::<Vec<u8>>("queue").unwrap().unwrap(),
            vec![1, 3, 7]
        );
        assert!(open("B").get::<Vec<u8>>("queue").unwrap().is_none());
        assert!(!open("B").art_path("../../escape").exists());
        open("A").trim_art(1).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn search_accents_quotes_refresh_and_recent_order() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path(), "test", "me").unwrap();
        let mut first = Album {
            id: "8".into(),
            artist: "Björk".into(),
            name: "Debut".into(),
            ..Album::default()
        };
        let next = Album {
            id: "2".into(),
            artist: "Second".into(),
            name: "Vespertine".into(),
            ..Album::default()
        };
        store
            .index(&[first.clone(), next.clone()], Some(0))
            .unwrap();
        assert_eq!(store.albums("bjork Deb").unwrap(), vec![first.clone()]);
        first.name = "Post".into();
        store.index(&[first.clone()], None).unwrap();
        assert_eq!(store.albums("").unwrap(), vec![first, next]);
        assert!(store.albums("Deb").unwrap().is_empty());
        assert!(store.albums("\" OR 1*=1").unwrap().is_empty());
    }
}
