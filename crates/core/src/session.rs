use crate::{
    Connection, DurationHint, LidarrConnection, Queue, Repeat,
    playback::Listen,
    queue::edits::{Base, Edits},
};
use keyring::Entry;
use music_storage::{Error, Store};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    level: u8,
    muted: bool,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            level: 100,
            muted: false,
        }
    }
}

impl Volume {
    pub fn percent(self) -> u8 {
        if self.muted {
            0
        } else {
            self.level.clamp(1, 100)
        }
    }

    pub(crate) fn set(&mut self, percent: u8) {
        self.muted = percent == 0;
        if !self.muted {
            self.level = percent.min(100);
        }
    }

    /// A step up brings back the level from before muting. A step down
    /// leaves it muted.
    pub(crate) fn step(&mut self, by: i8) {
        if !self.muted {
            self.set(self.level.saturating_add_signed(by));
        } else if by > 0 {
            self.muted = false;
        }
    }

    pub(crate) fn toggle_mute(&mut self) {
        self.muted = !self.muted;
    }
}

/// The seek bar can be ahead of the last frame the device played. Keep
/// both points across a restart, including after a paused remote seek.
/// The original position field stays at the top level for older sessions.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
pub(crate) struct Timeline {
    pub position: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seek_from: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_hint: Option<DurationHint>,
    #[serde(default)]
    pub listen: Listen,
}

/// The full record remains compatible with pre-0.3.1 sessions. It is a
/// self-contained recovery point, independent of any later edits.
#[derive(Serialize, Deserialize)]
pub(crate) struct SavedSession<Q = Queue> {
    pub queue: Q,
    #[serde(flatten)]
    pub timeline: Timeline,
    pub speed: u16,
    #[serde(default)]
    pub volume: Volume,
    #[serde(default)]
    queue_id: Option<u64>,
}

#[derive(Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
struct Progress {
    queue_id: u64,
    cursor: usize,
    repeat: Repeat,
    #[serde(flatten)]
    timeline: Timeline,
    speed: u16,
    volume: Volume,
}

/// Each edit replaces the complete difference from the last full queue.
/// Write its initial position in the same SQLite row, with a new identity
/// so an earlier cursor can never point into a different order.
#[derive(Serialize, Deserialize)]
struct SavedEdits {
    base_id: u64,
    edits: Edits,
    progress: Progress,
}

impl SavedSession {
    fn apply(&mut self, update: Progress) {
        self.queue_id = Some(update.queue_id);
        self.queue.cursor = update.cursor;
        self.queue.repeat = update.repeat;
        self.timeline = update.timeline;
        self.speed = update.speed;
        self.volume = update.volume;
    }
}

#[derive(Default)]
pub(crate) struct PlaybackCache {
    base: Option<Base>,
    last: Option<Progress>,
}

impl PlaybackCache {
    pub fn restore(&mut self, db: &Store) -> Result<Option<SavedSession>, Error> {
        *self = Self::default();
        let Some(mut saved) = db.get::<SavedSession>("session")? else {
            return Ok(None);
        };
        if !saved.queue.valid() {
            return Ok(None);
        }
        if let Some(id) = saved.queue_id {
            let base = Base::new(id, &saved.queue);
            if let Ok(Some(change)) = db.get::<SavedEdits>("session.edits")
                && change.base_id == id
                && let Some(queue) =
                    base.apply(change.edits, change.progress.cursor, change.progress.repeat)
            {
                saved.queue = queue;
                saved.apply(change.progress);
            }
            if let Ok(Some(update)) = db.get::<Progress>("session.progress")
                && Some(update.queue_id) == saved.queue_id
                && update.cursor < saved.queue.len().max(1)
            {
                saved.apply(update);
            }
            self.base = Some(base);
            self.last = Some(Progress {
                queue_id: saved.queue_id.unwrap_or(id),
                cursor: saved.queue.cursor,
                repeat: saved.queue.repeat,
                timeline: saved.timeline,
                speed: saved.speed,
                volume: saved.volume,
            });
        }
        Ok(Some(saved))
    }

    pub fn queue_changed(&mut self) {
        self.last = None;
    }

    pub fn save(
        &mut self,
        db: &Store,
        queue: &Queue,
        timeline: Timeline,
        speed: u16,
        volume: Volume,
    ) -> Result<(), Error> {
        let progress = Progress {
            queue_id: self.last.map(|s| s.queue_id).unwrap_or_else(rand::random),
            cursor: queue.cursor,
            repeat: queue.repeat,
            timeline,
            speed,
            volume,
        };
        if self.last == Some(progress) {
            return Ok(());
        }
        if self.last.is_some() {
            db.put("session.progress", &progress)?;
        } else if let Some(base) = &self.base
            && let Some(edits) = base.edits(queue)
        {
            db.put(
                "session.edits",
                &SavedEdits {
                    base_id: base.id,
                    edits,
                    progress,
                },
            )?;
        } else {
            db.put(
                "session",
                &SavedSession {
                    queue,
                    timeline,
                    speed,
                    volume,
                    queue_id: Some(progress.queue_id),
                },
            )?;
            self.base = Some(Base::new(progress.queue_id, queue));
        }
        // A failed write must leave the next checkpoint free to retry it.
        self.last = Some(progress);
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Login {
    pub navidrome: Connection,
    pub lidarr: Option<LidarrConnection>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LoginSource {
    User,
    Restore,
}

// A single private item, without a team prefix, custom access group or
// synchronizable flag. A different signing identity can simply sign in again.
pub(crate) struct Vault {
    entry: Option<Entry>,
    no_restore: PathBuf,
}

impl Vault {
    #[cfg(test)]
    pub(super) fn mock(root: &Path) -> Self {
        Self {
            entry: Some(Entry::new_with_credential(Box::new(
                keyring::mock::MockCredential::default(),
            ))),
            no_restore: root.join("automatic-login-disabled"),
        }
    }

    #[cfg(test)]
    pub(super) fn mock_entry(&self) -> &keyring::mock::MockCredential {
        self.entry
            .as_ref()
            .unwrap()
            .get_credential()
            .downcast_ref()
            .unwrap()
    }

    pub fn new(root: &Path) -> Self {
        Self {
            entry: Entry::new("UnnamedMusic", "server-credentials").ok(),
            no_restore: root.join("automatic-login-disabled"),
        }
    }

    pub fn load(&self) -> Option<Login> {
        if self.no_restore.try_exists().unwrap_or(true) {
            return None;
        }
        serde_json::from_slice(&self.entry.as_ref()?.get_secret().ok()?).ok()
    }

    // A locked keychain can still contain an older account or a disconnected
    // Lidarr key. Never silently reconnect those when the store unlocks.
    // Only the presence of an empty file matters. No credentials go on disk.
    pub fn disable_restore(&self) {
        if let Some(root) = self.no_restore.parent() {
            let _ = fs::create_dir_all(root);
        }
        let _ = fs::File::create_new(&self.no_restore);
    }

    /// Only the latest successful save may release the sign-out marker.
    pub fn enable_restore(&self) -> bool {
        match fs::remove_file(&self.no_restore) {
            Ok(()) => true,
            Err(error) => error.kind() == ErrorKind::NotFound,
        }
    }

    /// Blocking OS calls. The owner serializes these separately from
    /// playback, including a removal after a slow save.
    pub fn write(&self, login: Option<&Login>) -> bool {
        let Some(entry) = &self.entry else {
            return false;
        };
        match login {
            Some(config) => {
                serde_json::to_vec(config).is_ok_and(|data| entry.set_secret(&data).is_ok())
            }
            None => matches!(
                entry.delete_credential(),
                Ok(()) | Err(keyring::Error::NoEntry)
            ),
        }
    }

    #[cfg(test)]
    pub fn save(&self, config: &Login) -> bool {
        self.disable_restore();
        self.write(Some(config)) && self.enable_restore()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;
    use serde_json::{Value, json};

    #[test]
    fn a_locked_credential_store_cannot_restore_a_removed_login_or_lidarr_key() {
        use crate::Credentials;
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::mock(dir.path());
        let mut login = Login {
            navidrome: Connection {
                server: "https://library.test".into(),
                credentials: Credentials::ApiKey("library-key".into()),
            },
            lidarr: Some(LidarrConnection {
                server: "https://requests.test".into(),
                api_key: "lidarr-key".into(),
                root: String::new(),
            }),
        };
        let fail_next = |vault: &Vault| {
            vault
                .mock_entry()
                .set_error(keyring::Error::Invalid("test".into(), "locked".into()));
        };
        assert!(vault.save(&login));
        assert!(vault.load().unwrap().lidarr.is_some());
        fail_next(&vault);
        vault.disable_restore();
        assert!(!vault.write(None));
        // Simulate opening a fresh app after the store unlocks. The mock
        // deliberately still holds the previous login.
        let vault = Vault {
            entry: vault.entry.take(),
            no_restore: vault.no_restore,
        };
        assert!(vault.entry.as_ref().unwrap().get_secret().is_ok());
        assert!(vault.load().is_none());
        assert!(fs::read(&vault.no_restore).unwrap().is_empty());
        assert!(vault.save(&login));
        login.lidarr = None;
        fail_next(&vault);
        assert!(!vault.save(&login));
        assert!(vault.load().is_none());
        assert!(vault.save(&login));
        assert!(vault.load().unwrap().lidarr.is_none());
        assert!(!vault.no_restore.exists());
        vault.disable_restore();
        assert!(vault.write(None));
        assert!(vault.write(None));
        assert!(vault.load().is_none());
    }

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let db = Store::open(dir.path(), "fixture", "listener").unwrap();
        (dir, db)
    }

    fn heard(position: u32) -> Timeline {
        Timeline {
            position,
            ..Default::default()
        }
    }

    fn queue(count: usize) -> Queue {
        let mut queue = Queue::default();
        let songs: Vec<_> = (0..count)
            .map(|index| {
                Track::new(crate::TrackInfo {
                    id: (index % 10).to_string(),
                    title: format!("Song {}", index % 10),
                    ..Default::default()
                })
            })
            .collect();
        queue.replace(&songs, count - 1, None);
        queue
    }

    #[test]
    fn progress_is_bounded_and_keeps_the_shuffled_occurrence() {
        let (_dir, db) = store();
        let mut cache = PlaybackCache::default();
        let mut queue = queue(10_000);
        queue.toggle_shuffle();
        let mut volume = Volume::default();
        cache.save(&db, &queue, heard(0), 100, volume).unwrap();
        // Saving unchanged state needs no second record.
        cache.save(&db, &queue, heard(0), 100, volume).unwrap();
        assert!(db.get::<Value>("session.progress").unwrap().is_none());
        queue.select(8_723);
        queue.cycle_repeat();
        volume.set(37);
        volume.toggle_mute();
        cache.save(&db, &queue, heard(53_210), 115, volume).unwrap();
        let progress = db.get::<Progress>("session.progress").unwrap().unwrap();
        assert!(serde_json::to_vec(&progress).unwrap().len() < 200);
        let base = db.get::<SavedSession>("session").unwrap().unwrap();
        assert_eq!(base.timeline.position, 0);
        assert_eq!(base.queue.cursor, 0);
        let saved = PlaybackCache::default().restore(&db).unwrap().unwrap();
        assert_eq!(saved.queue.original_index(), queue.original_index());
        assert_eq!(saved.queue.repeat, Repeat::All);
        assert_eq!((saved.timeline.position, saved.speed), (53_210, 115));
        assert_eq!(saved.volume, volume);
    }

    #[test]
    fn bounded_edits_restore_duplicates_shuffle_and_detached_playlist_rows() {
        let (dir, db) = store();
        let volume = Volume::default();
        let first = Track::default();
        let other = Track::new(crate::TrackInfo {
            id: "other".into(),
            ..Default::default()
        });
        let mut queue = Queue::default();
        let list = [first.clone(), first.clone(), other];
        queue.replace(&list, 1, Some("mix"));
        let mut cache = PlaybackCache::default();
        cache.save(&db, &queue, heard(10), 100, volume).unwrap();
        let base = db.get::<Value>("session").unwrap();
        queue.append(first.clone());
        cache.queue_changed();
        cache.save(&db, &queue, heard(20), 150, volume).unwrap();
        queue.toggle_shuffle();
        cache.queue_changed();
        cache.save(&db, &queue, heard(30), 150, volume).unwrap();
        queue.cycle_repeat();
        cache.save(&db, &queue, heard(40), 75, volume).unwrap();
        drop(db);

        let db = Store::open(dir.path(), "fixture", "listener").unwrap();
        let mut cache = PlaybackCache::default();
        let saved = cache.restore(&db).unwrap().unwrap();
        assert!(saved.queue.shuffled);
        assert_eq!(saved.queue.ordered(), queue.ordered());
        assert_eq!(saved.queue.original_index(), Some(1));
        assert_eq!(saved.queue.playlist_position(), Some(1));
        assert_eq!(saved.queue.repeat, Repeat::All);
        assert_eq!((saved.timeline.position, saved.speed), (40, 75));

        let mut queue = saved.queue;
        assert!(queue.reconcile_playlist("mix", &list[1..], Some(0)));
        queue.toggle_shuffle();
        queue.append(first);
        let pending = Timeline {
            position: 90_000,
            seek_from: Some(50),
            duration_hint: Some(DurationHint::MeasuredMs(123_400)),
            listen: Listen::default(),
        };
        cache.queue_changed();
        cache.save(&db, &queue, pending, 109, volume).unwrap();
        assert_eq!(db.get::<Value>("session").unwrap(), base);
        let mut saved = PlaybackCache::default().restore(&db).unwrap().unwrap();
        assert_eq!(saved.timeline, pending);
        assert_eq!(saved.queue.len(), 5);
        assert_eq!(saved.queue.playlist_position(), Some(0));
        saved.queue.select(0);
        assert_eq!(saved.queue.playlist_position(), None);
        saved.queue.select(4);
        assert_eq!(saved.queue.playlist_position(), None);
    }

    #[test]
    fn stale_or_corrupt_edits_cannot_apply_their_progress_to_another_order() {
        let (_dir, db) = store();
        let volume = Volume::default();
        let mut cache = PlaybackCache::default();
        let mut songs = queue(12);
        cache.save(&db, &songs, heard(10), 100, volume).unwrap();
        songs.toggle_shuffle();
        cache.queue_changed();
        cache.save(&db, &songs, heard(20), 150, volume).unwrap();
        songs.select(3);
        cache.save(&db, &songs, heard(30), 175, volume).unwrap();
        let change = db.get::<Value>("session.edits").unwrap().unwrap();
        let mut bad = change.clone();
        bad["edits"]["shuffled"] = json!([1, 1, 1]);
        for record in [bad, json!(false)] {
            db.put("session.edits", &record).unwrap();
            let saved = PlaybackCache::default().restore(&db).unwrap().unwrap();
            assert_eq!(saved.queue.cursor, 11);
            assert_eq!(saved.timeline.position, 10);
            assert!(!saved.queue.shuffled);
        }
        db.put("session.edits", &change).unwrap();
        let mut replacement = queue(12);
        replacement.select(7);
        cache.queue_changed();
        cache
            .save(&db, &replacement, heard(40), 90, volume)
            .unwrap();
        let saved = PlaybackCache::default().restore(&db).unwrap().unwrap();
        assert_eq!(saved.queue.cursor, 7);
        assert_eq!(saved.timeline.position, 40);
        assert!(!saved.queue.shuffled);
    }

    #[test]
    fn long_appends_eventually_make_a_fresh_full_checkpoint() {
        let (_dir, db) = store();
        let volume = Volume::default();
        let mut cache = PlaybackCache::default();
        let mut songs = queue(10_000);
        cache.save(&db, &songs, heard(0), 100, volume).unwrap();
        let old = cache.base.as_ref().unwrap().id;
        for n in 1..=129 {
            songs.append(songs.current().unwrap().clone());
            cache.queue_changed();
            cache.save(&db, &songs, heard(n), 100, volume).unwrap();
            if n == 1 {
                let edits = db.get::<SavedEdits>("session.edits").unwrap().unwrap();
                assert!(serde_json::to_vec(&edits).unwrap().len() < 1024);
            }
        }
        assert_ne!(cache.base.as_ref().unwrap().id, old);
        let saved = PlaybackCache::default().restore(&db).unwrap().unwrap();
        assert_eq!(saved.queue.len(), 10_129);
        assert_eq!(saved.timeline.position, 129);
    }

    #[test]
    fn replacing_the_queue_ignores_old_progress_even_with_the_same_tracks() {
        let (_dir, db) = store();
        let mut cache = PlaybackCache::default();
        let mut queue = queue(4);
        let volume = Volume::default();
        cache.save(&db, &queue, heard(0), 100, volume).unwrap();
        cache.save(&db, &queue, heard(88_000), 150, volume).unwrap();
        queue.select(1);
        cache.queue_changed();
        cache.save(&db, &queue, heard(0), 75, volume).unwrap();
        let restored = PlaybackCache::default().restore(&db).unwrap().unwrap();
        assert_eq!(restored.queue.cursor, 1);
        assert_eq!((restored.timeline.position, restored.speed), (0, 75));
    }

    #[test]
    fn old_sessions_upgrade_and_a_damaged_progress_row_keeps_the_base() {
        let (_dir, db) = store();
        let mut cache = PlaybackCache::default();
        db.put(
            "session",
            &json!({"queue": queue(3), "position": 70, "speed": 120}),
        )
        .unwrap();
        let saved = cache.restore(&db).unwrap().unwrap();
        assert_eq!(saved.volume.percent(), 100);
        assert_eq!(saved.timeline.position, 70);
        cache
            .save(&db, &saved.queue, heard(80), 125, saved.volume)
            .unwrap();
        let mut invalid = cache.last.unwrap();
        invalid.cursor = 3;
        invalid.timeline.position = 99;
        for data in [
            serde_json::to_value(invalid).unwrap(),
            json!({"wrong": "shape"}),
        ] {
            db.put("session.progress", &data).unwrap();
            let saved = cache.restore(&db).unwrap().unwrap();
            assert_eq!(saved.queue.cursor, 2);
            assert_eq!((saved.timeline.position, saved.speed), (80, 125));
        }
    }
}
