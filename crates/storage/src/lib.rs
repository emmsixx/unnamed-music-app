//! The core’s storage thread owns the writer. Explicit searches can use a separate,
//! cancellable read-only connection. The two UIs never open SQLite.
use music_navidrome::{Album, RECENT_PAGE_SIZE};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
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
    file: PathBuf,
    art: CoverCache,
}

/// Opening a connection and ranking common terms can both take longer than
/// the audio callback period. Only run this query on a blocking worker.
#[derive(Clone)]
pub struct AlbumReader(PathBuf);

impl AlbumReader {
    pub fn search(
        self,
        query: &str,
        cancelled: impl Fn() -> bool + Send + 'static,
    ) -> Result<Vec<Album>, Error> {
        if cancelled() {
            return Ok(Vec::new());
        }
        let mut db = Connection::open_with_flags(
            self.0,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.busy_timeout(std::time::Duration::from_millis(50))?;
        db.progress_handler(4096, Some(cancelled))?;
        read_albums(&db, query)
    }
}

mod covers;
mod history;
pub use covers::{CoverCache, Sweep};
pub use history::History;

fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

impl Store {
    pub fn open(parent: &Path, server: &str, identity: &str) -> Result<Self, Error> {
        let path = parent.join(digest(&format!("{server}\0{identity}")));
        let art = path.join("art");
        std::fs::create_dir_all(&art)?;
        let file = path.join("library.sqlite");
        let db = Connection::open(&file)?;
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
        Ok(Self {
            db,
            file,
            art: CoverCache::new(art),
        })
    }

    pub fn put(&self, key: &str, value: &impl Serialize) -> Result<(), Error> {
        self.db.prepare_cached(
            "INSERT INTO state(key,data) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET data=excluded.data",
        )?.execute(params![key, serde_json::to_vec(value)?])?;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, Error> {
        // Borrow the blob until decoding completes. A saved queue can be several MiB.
        let value = self
            .db
            .prepare_cached("SELECT data FROM state WHERE key=?1")?
            .query_row([key], |row| {
                Ok(serde_json::from_slice(row.get_ref(0)?.as_blob()?))
            })
            .optional()?;
        Ok(value.transpose()?)
    }

    /// Persist the startup page in server order. Later pages and search hits
    /// only extend the searchable catalog. In particular, an overlapping page
    /// must not evict an album from the first page.
    pub fn index(&mut self, albums: &[Album], offset: Option<usize>) -> Result<(), Error> {
        // A refresh commonly confirms the same first page already on screen.
        // Leave both the recency index and the full-text index untouched.
        if offset == Some(0) && self.albums("").is_ok_and(|cached| cached == albums) {
            return Ok(());
        }
        let transaction = self.db.transaction()?;
        if offset == Some(0) {
            // Older libraries may contain a rank for every album ever paged
            // through. Keep work proportional to what we restore on launch.
            transaction.execute(
                "UPDATE albums SET recent=NULL WHERE recent>=0 AND recent<?1",
                [RECENT_PAGE_SIZE as i64],
            )?;
        }
        {
            let mut upsert = transaction.prepare_cached("
                INSERT INTO albums(id,recent,data) VALUES (?1,?2,?3)
                ON CONFLICT(id) DO UPDATE SET recent=coalesce(excluded.recent,albums.recent), data=excluded.data
                WHERE albums.data <> excluded.data OR (excluded.recent IS NOT NULL AND excluded.recent IS NOT albums.recent)
                RETURNING rowid")?;
            let mut index = transaction.prepare_cached(
                "INSERT OR REPLACE INTO titles(rowid,artist,title) VALUES (?1,?2,?3)",
            )?;
            for (i, album) in albums.iter().enumerate() {
                let row: Option<i64> = upsert
                    .query_row(
                        params![
                            &album.id,
                            offset
                                .and_then(|n| n.checked_add(i))
                                .filter(|&n| n < RECENT_PAGE_SIZE)
                                .map(|n| n as i64),
                            serde_json::to_vec(album)?
                        ],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(row) = row {
                    index.execute(params![row, &album.artist, &album.name])?;
                }
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn album_reader(&self) -> AlbumReader {
        AlbumReader(self.file.clone())
    }

    /// Drop a confirmed stale server ID from both the startup and search indexes.
    pub fn forget_album(&mut self, id: &str) -> Result<(), Error> {
        let transaction = self.db.transaction()?;
        transaction.execute(
            "DELETE FROM titles WHERE rowid=(SELECT rowid FROM albums WHERE id=?1)",
            [id],
        )?;
        transaction.execute("DELETE FROM albums WHERE id=?1", [id])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn albums(&self, query: &str) -> Result<Vec<Album>, Error> {
        read_albums(&self.db, query)
    }
}

fn read_albums(db: &Connection, query: &str) -> Result<Vec<Album>, Error> {
    let tokens = query
        .split_whitespace()
        .take(16)
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ");
    let (query, params) = if tokens.is_empty() {
        (
            "SELECT data FROM albums WHERE recent>=0 AND recent<?1 ORDER BY recent LIMIT ?1",
            params![RECENT_PAGE_SIZE as i64],
        )
    } else {
        (
            "SELECT data FROM titles JOIN albums ON albums.rowid=titles.rowid WHERE titles MATCH ?1 ORDER BY rank LIMIT 60",
            params![tokens],
        )
    };
    let mut stmt = db.prepare_cached(query)?;
    let mut rows = stmt.query(params)?;
    let mut albums = Vec::new();
    while let Some(row) = rows.next()? {
        albums.push(serde_json::from_slice(
            row.get_ref(0)?.as_blob().map_err(rusqlite::Error::from)?,
        )?);
    }
    Ok(albums)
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
        let path = a.covers().save("../../escape", b"cover").unwrap();
        assert!(path.starts_with(root.path()));
        drop(a);
        assert_eq!(
            open("A").get::<Vec<u8>>("queue").unwrap().unwrap(),
            vec![1, 3, 7]
        );
        assert!(open("B").get::<Vec<u8>>("queue").unwrap().is_none());
        assert!(!open("B").covers().path("../../escape").exists());
        let reopened = open("A");
        reopened.covers().sweep(1, Default::default())().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_retired_album_leaves_both_indexes_without_removing_its_neighbors() {
        let root = tempfile::tempdir().unwrap();
        let mut db = Store::open(root.path(), "server", "account").unwrap();
        let page = ["First", "Retired", "Last"].map(|name| {
            Album::new(music_navidrome::AlbumInfo {
                id: format!("test/{name}"),
                name: name.to_owned(),
                artist: "Artist".to_owned(),
                ..Default::default()
            })
        });
        db.index(&page, Some(0)).unwrap();
        assert_eq!(db.albums("Retired").unwrap(), page[1..2]);
        db.forget_album("test/Retired").unwrap();
        db.forget_album("test/Retired").unwrap();
        let remaining = [page[0].clone(), page[2].clone()];
        assert_eq!(db.albums("").unwrap(), remaining);
        assert_eq!(db.albums("Artist").unwrap(), remaining);
        assert!(db.albums("Retired").unwrap().is_empty());
        let count: i64 = db
            .db
            .query_row("SELECT count(*) FROM titles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn search_accents_quotes_refresh_and_recent_order() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path(), "test", "me").unwrap();
        let mut first = Album::new(music_navidrome::AlbumInfo {
            id: "8".into(),
            artist: "Björk".into(),
            name: "Debut".into(),
            ..Default::default()
        });
        let next = Album::new(music_navidrome::AlbumInfo {
            id: "2".into(),
            artist: "Second".into(),
            name: "Vespertine".into(),
            ..Default::default()
        });
        store
            .index(&[first.clone(), next.clone()], Some(0))
            .unwrap();
        assert_eq!(store.albums("bjork Deb").unwrap(), vec![first.clone()]);
        std::sync::Arc::make_mut(&mut first).name = "Post".into();
        store.index(&[first.clone()], None).unwrap();
        assert_eq!(store.albums("").unwrap(), vec![first, next]);
        assert!(store.albums("Deb").unwrap().is_empty());
        assert!(store.albums("\" OR 1*=1").unwrap().is_empty());
    }

    #[test]
    fn superseded_broad_search_stops_without_touching_the_writer() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path(), "fixture", "test").unwrap();
        let albums: Vec<_> = (0..2048)
            .map(|i| {
                Album::new(music_navidrome::AlbumInfo {
                    id: i.to_string(),
                    name: format!("Music {i}"),
                    ..Default::default()
                })
            })
            .collect();
        store.index(&albums, None).unwrap();
        let steps = AtomicUsize::new(0);
        let cancelled = store
            .album_reader()
            .search("Music", move || steps.fetch_add(1, Ordering::Relaxed) > 0);
        assert!(matches!(cancelled, Err(Error::Sql(ref e))
            if e.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted)));
        store.put("test", &11).unwrap();
        assert_eq!(store.get::<u32>("test").unwrap(), Some(11));
        let found = store.album_reader().search("Music 2047", || false).unwrap();
        assert_eq!(found, albums[2047..]);
    }

    #[test]
    fn overlapping_pages_and_old_ranks_never_displace_the_startup_page() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path(), "fixture", "me").unwrap();
        let page: Vec<_> = (0..=RECENT_PAGE_SIZE)
            .map(|i| {
                Album::new(music_navidrome::AlbumInfo {
                    id: i.to_string(),
                    name: format!("record {i}"),
                    ..Default::default()
                })
            })
            .collect();
        let head = &page[..RECENT_PAGE_SIZE];
        store.index(head, Some(0)).unwrap();
        store
            .index(&page[RECENT_PAGE_SIZE - 1..], Some(RECENT_PAGE_SIZE))
            .unwrap();
        assert_eq!(store.albums("").unwrap(), head);
        let tail = page.last().unwrap();
        assert_eq!(
            store.albums(&tail.name).unwrap(),
            std::slice::from_ref(tail)
        );
        store
            .db
            .execute(
                "UPDATE albums SET recent=?1 WHERE id=?2",
                params![RECENT_PAGE_SIZE as i64, &tail.id],
            )
            .unwrap();
        store.index(&head[..2], Some(0)).unwrap();
        assert_eq!(store.albums("").unwrap(), &head[..2]);
        assert_eq!(
            store.albums(&tail.name).unwrap(),
            std::slice::from_ref(tail)
        );
        store.index(&[], Some(0)).unwrap();
        assert!(store.albums("").unwrap().is_empty());
    }

    #[test]
    fn repeated_pages_and_search_hits_do_not_rewrite_the_full_text_index() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path(), "test", "me").unwrap();
        let mut page = (0..60)
            .map(|i| {
                Album::new(music_navidrome::AlbumInfo {
                    id: i.to_string(),
                    name: format!("Music {i}"),
                    ..Default::default()
                })
            })
            .collect::<Vec<_>>();
        store.index(&page, Some(0)).unwrap();
        let before = store.db.total_changes();
        store.index(&page, Some(0)).unwrap();
        store.index(&page, None).unwrap();
        assert_eq!(store.db.total_changes(), before);
        page.swap(0, 5);
        store.index(&page, Some(0)).unwrap();
        assert_eq!(store.albums("").unwrap(), page);
    }
}
