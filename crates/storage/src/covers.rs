//! Image I/O runs independently of the connection that owns the account.
use super::{Error, Store, digest};
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

/// The sweep owns this set only while it runs. Dropping the store cancels
/// the sweep, even if a previous login still has outstanding file reads.
type Pins = Mutex<Option<HashSet<PathBuf>>>;

#[derive(Clone)]
pub struct CoverCache {
    dir: Arc<Path>,
    sweep: Weak<Pins>,
}

impl Store {
    pub fn covers(&self) -> &CoverCache {
        &self.art
    }

    /// Prepare once at sign-in, before handing out the first file handles.
    /// The returned operation can run on a blocking pool without SQLite.
    pub fn cover_cleanup(&mut self, max_bytes: u64) -> impl FnOnce() -> Result<(), Error> + use<> {
        let pins = Arc::new(Mutex::new(Some(HashSet::new())));
        self.art.sweep = Arc::downgrade(&pins);
        let dir = self.art.dir.clone();
        move || trim(&dir, &pins, max_bytes)
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(pins) = self.art.sweep.upgrade() {
            *pins.lock().unwrap() = None;
        }
    }
}

impl CoverCache {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            dir: path.into(),
            sweep: Weak::new(),
        }
    }

    pub fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{}.img", digest(id)))
    }

    fn claim(&self, id: &str) -> PathBuf {
        let path = self.path(id);
        if let Some(pins) = self.sweep.upgrade()
            && let Some(used) = pins.lock().unwrap().as_mut()
        {
            used.insert(path.clone());
        }
        path
    }

    pub fn lookup(&self, id: &str) -> Option<PathBuf> {
        let path = self.claim(id);
        let file = std::fs::File::open(&path).ok()?;
        let info = file.metadata().ok()?;
        (info.is_file() && music_navidrome::valid_cover(std::io::BufReader::new(file), info.len()))
            .then_some(path)
    }

    pub fn save(&self, id: &str, data: &[u8]) -> Result<PathBuf, Error> {
        let path = self.claim(id);
        // A previous sign-in may still be finishing a write for the same ID.
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(data)?;
        tmp.persist(&path).map_err(|e| e.error)?;
        Ok(path)
    }
}

fn trim(dir: &Path, pins: &Pins, max_bytes: u64) -> Result<(), Error> {
    if pins.lock().unwrap().is_none() {
        return Ok(());
    }
    let mut files = Vec::new();
    let mut total = 0_u64;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "img") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_file() {
            total = total.saturating_add(meta.len());
            files.push((meta.modified().ok(), meta.len(), path));
        }
    }
    if total <= max_bytes {
        return Ok(());
    }
    files.sort_unstable();
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        // Serialize a single unlink with lookups. The scan and sort never
        // block a read. A path already returned to a view stays valid.
        let guard = pins.lock().unwrap();
        let Some(used) = guard.as_ref() else { break };
        if !used.contains(&path) && std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_cleanup_preserves_reads_and_writes_until_it_finishes() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path(), "fixture", "me").unwrap();
        let old = store.covers().save("old", b"unused").unwrap();
        let seen = store.covers().save("visible", b"existing").unwrap();
        let cleanup = store.cover_cleanup(0);
        let handle = store.covers().clone();
        assert_eq!(handle.claim("visible"), seen);
        let new = handle.save("new", b"fresh").unwrap();
        let unrelated = handle.dir.join("incomplete.tmp");
        std::fs::write(&unrelated, b"temporary").unwrap();
        cleanup().unwrap();
        assert!(!old.exists());
        assert!(seen.exists() && new.exists() && unrelated.exists());
        assert!(handle.sweep.upgrade().is_none());
    }

    #[test]
    fn signed_out_sweep_cannot_delete_a_new_sessions_art() {
        let root = tempfile::tempdir().unwrap();
        let open = || Store::open(root.path(), "fixture", "me").unwrap();
        let mut store = open();
        let cleanup = store.cover_cleanup(0);
        let outstanding = store.covers().clone();
        drop(store);
        let new = open().covers().save("cover", b"new").unwrap();
        cleanup().unwrap();
        assert_eq!(outstanding.path("cover"), new);
        assert!(new.exists());
    }
}
