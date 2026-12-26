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

/// Every handle to one store sees the sweep that is running, including
/// handles given out before it began.
#[derive(Clone)]
pub struct CoverCache {
    dir: Arc<Path>,
    sweep: Arc<Mutex<Weak<Pins>>>,
}

#[derive(Debug, Default)]
pub struct Sweep {
    /// Views may still hold these paths.
    pub removed: HashSet<PathBuf>,
    /// What is left, if the sweep was not cancelled on the way.
    pub bytes: u64,
    pub complete: bool,
}

impl Store {
    pub fn covers(&self) -> &CoverCache {
        &self.art
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.art.follow(Weak::new());
    }
}

impl CoverCache {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            dir: path.into(),
            sweep: Arc::default(),
        }
    }

    // Only one sweep at a time knows about new reads. Stop the other one.
    fn follow(&self, next: Weak<Pins>) {
        let before = std::mem::replace(&mut *self.sweep.lock().unwrap(), next);
        if let Some(pins) = before.upgrade() {
            *pins.lock().unwrap() = None;
        }
    }

    /// Delete the covers unseen for longest above a limit, except those in use. Reads
    /// and writes from now on are safe. The returned operation belongs on a
    /// blocking pool and never touches SQLite.
    pub fn sweep(
        &self,
        max_bytes: u64,
        keep: HashSet<PathBuf>,
    ) -> impl FnOnce() -> Result<Sweep, Error> + Send + use<> {
        let pins = Arc::new(Mutex::new(Some(keep)));
        self.follow(Arc::downgrade(&pins));
        let dir = self.dir.clone();
        move || trim(&dir, &pins, max_bytes)
    }

    pub fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{}.img", digest(id)))
    }

    fn claim(&self, id: &str) -> PathBuf {
        let path = self.path(id);
        let pins = self.sweep.lock().unwrap().upgrade();
        if let Some(pins) = pins
            && let Some(used) = pins.lock().unwrap().as_mut()
        {
            used.insert(path.clone());
        }
        path
    }

    /// Protect a cover from the running sweep, if there is one.
    pub fn keep(&self, id: &str) {
        self.claim(id);
    }

    pub fn lookup(&self, id: &str) -> Option<PathBuf> {
        let path = self.claim(id);
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .open(&path)
            .or_else(|_| std::fs::File::open(&path))
            .ok()?;
        // A sweep starts with the covers nobody has looked at for longest.
        let _ = file.set_modified(std::time::SystemTime::now());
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

fn trim(dir: &Path, pins: &Pins, max_bytes: u64) -> Result<Sweep, Error> {
    let mut sweep = Sweep::default();
    if pins.lock().unwrap().is_none() {
        return Ok(sweep);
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
    files.sort_unstable();
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        // Serialize a single unlink with lookups. The scan and sort never
        // block a read. A path already returned to a view stays valid.
        let guard = pins.lock().unwrap();
        let Some(used) = guard.as_ref() else {
            return Ok(sweep);
        };
        if !used.contains(&path) && std::fs::remove_file(&path).is_ok() {
            total -= len;
            sweep.removed.insert(path);
        }
    }
    sweep.bytes = total;
    sweep.complete = true;
    Ok(sweep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_cleanup_preserves_reads_and_writes_until_it_finishes() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path(), "fixture", "me").unwrap();
        let old = store.covers().save("old", b"unused").unwrap();
        let playing = store.covers().save("playing", b"kept").unwrap();
        let seen = store.covers().save("visible", b"existing").unwrap();
        // A handle from before the sweep must protect its files as well.
        let handle = store.covers().clone();
        let cleanup = store.covers().sweep(0, [playing.clone()].into());
        assert_eq!(handle.claim("visible"), seen);
        let new = handle.save("new", b"fresh").unwrap();
        let unrelated = handle.dir.join("incomplete.tmp");
        std::fs::write(&unrelated, b"temporary").unwrap();
        let swept = cleanup().unwrap();
        assert!(!old.exists());
        assert!(seen.exists() && new.exists() && unrelated.exists() && playing.exists());
        assert!(swept.complete);
        assert_eq!(swept.removed, [old].into());
        let left = [&b"existing"[..], b"kept", b"fresh"].concat();
        assert_eq!(swept.bytes, left.len() as u64);
        assert!(handle.sweep.lock().unwrap().upgrade().is_none());
    }

    #[test]
    fn a_new_limit_replaces_a_sweep_that_has_not_finished() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path(), "fixture", "me").unwrap();
        let covers = store.covers();
        for id in ["a", "b", "c"] {
            covers.save(id, &[0; 100]).unwrap();
        }
        let clear = covers.sweep(0, HashSet::new());
        let trim = covers.sweep(200, HashSet::new());
        let cancelled = clear().unwrap();
        assert!(!cancelled.complete && cancelled.removed.is_empty());
        let swept = trim().unwrap();
        assert!(swept.complete);
        assert_eq!((swept.removed.len(), swept.bytes), (1, 200));
        // Under the limit, a sweep only measures.
        let measured = covers.sweep(200, HashSet::new())().unwrap();
        assert!(measured.removed.is_empty());
        assert_eq!(measured.bytes, 200);
    }

    #[test]
    fn signed_out_sweep_cannot_delete_a_new_sessions_art() {
        let root = tempfile::tempdir().unwrap();
        let open = || Store::open(root.path(), "fixture", "me").unwrap();
        let store = open();
        let cleanup = store.covers().sweep(0, HashSet::new());
        let outstanding = store.covers().clone();
        drop(store);
        let new = open().covers().save("cover", b"new").unwrap();
        cleanup().unwrap();
        assert_eq!(outstanding.path("cover"), new);
        assert!(new.exists());
    }
}
