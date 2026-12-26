//! One ordered SQLite writer per client. The control worker only ever
//! enqueues work. In particular a busy database cannot block a device
//! change or the start of the next song.
use super::{Recent, Worker};
use crate::{
    Preferences, Queue, Repeat, Volume,
    session::{PlaybackCache, SavedSession, Timeline},
};
use futures_util::{FutureExt, future::Shared};
use music_storage::{AlbumReader, CoverCache, Error, Store};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
};
use tokio::sync::oneshot;

#[derive(Default)]
pub(crate) struct Storage {
    jobs: Option<mpsc::Sender<Job>>,
    access: Option<Access>,
    queue_changed: bool,
    pending: Option<PlaybackSlot>,
    closing: Option<Shared<oneshot::Receiver<()>>>,
}

struct Access {
    albums: AlbumReader,
    covers: CoverCache,
}

pub(super) struct Restored {
    access: Access,
    pub saved: Result<Option<SavedSession>, Error>,
    pub recent: Result<Recent, Error>,
    pub preferences: Result<Preferences, Error>,
}

struct Writer {
    db: Store,
    playback: PlaybackCache,
    queue: Queue,
    /// The last playback save reached the disk.
    saved: bool,
}

struct Open {
    root: PathBuf,
    server: String,
    account: String,
    deliver: oneshot::Sender<Result<Restored, Error>>,
}

struct Playback {
    queue: Option<Queue>,
    cursor: usize,
    repeat: Repeat,
    timeline: Timeline,
    speed: u16,
    volume: Volume,
}

type PlaybackSlot = Arc<Mutex<Option<Playback>>>;
type Failed = Box<dyn FnOnce(Error) + Send>;

enum Job {
    Open(Open),
    Close(Option<oneshot::Sender<()>>),
    Run(Box<dyn FnOnce(&mut Store) + Send>),
    Save(PlaybackSlot, Failed),
    Saved(oneshot::Sender<bool>),
    Checkpoint(oneshot::Sender<()>),
}

impl Writer {
    fn open(root: PathBuf, server: String, account: String) -> Result<(Self, Restored), Error> {
        let db = Store::open(&root, server.trim_end_matches('/'), &account)?;
        let mut playback = PlaybackCache::default();
        let saved = playback.restore(&db);
        let queue = match &saved {
            Ok(Some(saved)) => saved.queue.clone(),
            _ => Queue::default(),
        };
        let recent = Recent::restore(&db);
        let preferences = Preferences::restore(&db);
        let access = Access {
            albums: db.album_reader(),
            covers: db.covers().clone(),
        };
        Ok((
            Self {
                db,
                playback,
                queue,
                saved: true,
            },
            Restored {
                access,
                saved,
                recent,
                preferences,
            },
        ))
    }

    fn save(&mut self, update: Playback) -> Result<(), Error> {
        if let Some(queue) = update.queue {
            self.playback.queue_changed();
            self.queue = queue;
        }
        self.queue.cursor = update.cursor;
        self.queue.repeat = update.repeat;
        self.playback.save(
            &self.db,
            &self.queue,
            update.timeline,
            update.speed,
            update.volume,
        )
    }

    fn run(rx: mpsc::Receiver<Job>) {
        let mut writer = None;
        while let Ok(job) = rx.recv() {
            match job {
                Job::Open(Open {
                    root,
                    server,
                    account,
                    deliver,
                }) => {
                    if !deliver.is_closed() {
                        let result = Self::open(root, server, account).map(|(ready, restored)| {
                            writer = Some(ready);
                            restored
                        });
                        let _ = deliver.send(result);
                    }
                }
                Job::Close(done) => {
                    writer = None;
                    if let Some(done) = done {
                        let _ = done.send(());
                    }
                }
                Job::Checkpoint(ack) => {
                    let _ = ack.send(());
                }
                Job::Run(work) => {
                    if let Some(w) = &mut writer {
                        work(&mut w.db);
                    }
                }
                Job::Save(pending, failed) => {
                    // Return the slot before serialization or disk access.
                    let next = pending.lock().unwrap().take();
                    if let (Some(w), Some(update)) = (&mut writer, next) {
                        let result = w.save(update);
                        w.saved = result.is_ok();
                        if let Err(err) = result {
                            failed(err);
                        }
                    }
                }
                Job::Saved(reply) => {
                    let _ = reply.send(writer.as_ref().is_none_or(|w| w.saved));
                }
            }
        }
    }
}

impl Storage {
    pub(super) fn open(
        &mut self,
        root: PathBuf,
        server: String,
        account: String,
    ) -> oneshot::Receiver<Result<Restored, Error>> {
        let (deliver, done) = oneshot::channel();
        if self.jobs.is_none() {
            let (tx, rx) = mpsc::channel();
            if let Err(e) = std::thread::Builder::new()
                .name("music-storage".into())
                .spawn(move || Writer::run(rx))
            {
                let _ = deliver.send(Err(e.into()));
                return done;
            }
            self.jobs = Some(tx);
        }
        self.send(Job::Open(Open {
            root,
            server,
            account,
            deliver,
        }));
        done
    }

    pub(super) fn close(&mut self) {
        // A checkpoint after Sign Out belongs to the last active
        // account. A later, cancelled Open has no writes to wait for.
        let done = self.access.take().map(|_| {
            let (tx, rx) = oneshot::channel();
            self.closing = Some(rx.shared());
            tx
        });
        self.queue_changed = false;
        self.send(Job::Close(done));
    }

    fn send(&mut self, job: Job) {
        // A write arriving after another operation cannot be merged into
        // an earlier slot. In particular never cross a checkpoint.
        self.pending = None;
        if let Some(tx) = &self.jobs
            && tx.send(job).is_err()
        {
            self.access = None;
            self.jobs = None;
        }
    }

    pub(super) fn checkpoint(&mut self, rt: &tokio::runtime::Runtime, ack: oneshot::Sender<()>) {
        if self.access.is_some() {
            self.send(Job::Checkpoint(ack));
        } else if let Some(closing) = self.closing.clone() {
            rt.spawn(async move {
                let _ = closing.await;
                let _ = ack.send(());
            });
        } else {
            let _ = ack.send(());
        }
    }

    pub fn album_reader(&self) -> Option<AlbumReader> {
        self.access.as_ref().map(|a| a.albums.clone())
    }

    pub fn covers(&self) -> Option<CoverCache> {
        self.access.as_ref().map(|a| a.covers.clone())
    }

    pub fn call<T, F>(
        &mut self,
        work: F,
    ) -> impl Future<Output = Result<T, Error>> + Send + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, Error> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        self.run(move |db| {
            let _ = tx.send(work(db));
        });
        async move {
            rx.await
                .map_err(|_| std::io::Error::other("music storage unavailable"))?
        }
    }

    /// Whether the playback saved just before this is on disk. True if the
    /// store never opened, as a later start then finds nothing of this
    /// listen. A lost writer may have left an older one behind.
    pub fn saved(&mut self) -> impl Future<Output = bool> + Send + use<> {
        let (tx, rx) = oneshot::channel();
        let never_opened = self.access.is_none() && self.jobs.is_some();
        if self.access.is_some() {
            self.send(Job::Saved(tx));
        }
        async move { never_opened || rx.await.unwrap_or(false) }
    }

    fn run(&mut self, work: impl FnOnce(&mut Store) + Send + 'static) {
        if self.access.is_some() {
            self.send(Job::Run(Box::new(work)));
        }
    }

    pub fn queue_changed(&mut self) {
        self.queue_changed = true;
    }
}

impl Worker {
    pub(super) fn install_storage(&mut self, restored: Restored) {
        self.store.closing = None;
        self.store.access = Some(restored.access);
        match restored.preferences {
            Ok(saved) => self.snapshot.preferences = saved,
            Err(_) => self.journal.record("storage", "preferences_unreadable", 0),
        }
        match restored.recent {
            Ok(recent) => self.recent = recent,
            Err(_) => self.journal.record("storage", "recent_unreadable", 0),
        }
        match restored.saved {
            Ok(Some(saved)) => {
                self.queue = saved.queue;
                self.engine.set_speed(saved.speed);
                self.snapshot.speed = self.engine.speed();
                self.snapshot.volume = saved.volume;
                self.engine.set_volume(saved.volume.percent());
                self.restore_timeline(saved.timeline);
                self.show_queue();
            }
            Ok(None) => {}
            Err(_) => self.journal.record("storage", "session_unreadable", 0),
        }
        // Knows the restored song's cover by now.
        self.sweep_covers();
    }

    pub fn update_cache(
        &mut self,
        op: impl FnOnce(&mut Store) -> Result<(), Error> + Send + 'static,
    ) {
        let failed = self.reply(|this, error: Error| {
            this.journal.record("storage", "write_failed", 0);
            this.error(error);
        });
        self.store.run(move |db| {
            if let Err(e) = op(db) {
                failed(e);
            }
        });
    }

    pub fn persist(&mut self, timeline: Timeline) {
        if self.store.access.is_none() {
            return;
        }
        let mut next = Playback {
            queue: std::mem::take(&mut self.store.queue_changed).then(|| self.queue.clone()),
            cursor: self.queue.cursor,
            repeat: self.queue.repeat,
            timeline,
            speed: self.engine.speed(),
            volume: self.snapshot.volume,
        };
        if let Some(slot) = &self.store.pending
            && let Some(pending) = slot.lock().unwrap().as_mut()
        {
            // While the writer is busy, retain only the latest controls,
            // position and queue. A cursor-only change still needs any
            // unsaved queue replacement preceding it.
            if next.queue.is_none() {
                next.queue = pending.queue.take();
            }
            *pending = next;
            return;
        }
        let failed = self.reply(|this, error: Error| {
            this.journal.record("storage", "playback_save_failed", 0);
            this.error(error);
        });
        let slot = Arc::new(Mutex::new(Some(next)));
        self.store.send(Job::Save(slot.clone(), Box::new(failed)));
        self.store.pending = Some(slot);
    }
}
