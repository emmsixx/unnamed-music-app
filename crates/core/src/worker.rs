use crate::{
    Command, Credentials, DeviceEvent, Journal, Queue, SharedView, Snapshot, Track,
    playback::{PendingSeek, PlaybackEvent},
    session::{Login, SavedSession, Vault},
};
use music_audio::{Engine, NORMAL};
use music_discovery::Catalog;
use music_lidarr::Lidarr;
use music_navidrome::Navidrome;
use music_storage::Store;
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::Semaphore, task::JoinHandle};

const OUTPUT_ERROR: &str =
    "Audio output unavailable. Check the playback device and press Play to retry.";

pub(super) enum Event {
    Command(Command),
    TrackArtwork(Arc<[Track]>, usize),
    Apply(u64, Box<dyn FnOnce(&mut Worker) + Send>),
    Playback(u64, PlaybackEvent),
    Checkpoint(tokio::sync::oneshot::Sender<()>),
    Shutdown,
}

pub(super) struct Worker {
    root: PathBuf,
    vault: Vault,
    remember: bool,
    pub login: Option<Login>,
    pub nav: Option<Navidrome>,
    pub lid: Option<Lidarr>,
    pub store: Option<Store>,
    pub catalog: Option<Catalog>,
    pub queue: Queue,
    pub engine: Engine,
    pub journal: Journal,
    pub snapshot: Snapshot,
    pub art_gate: Arc<Semaphore>,
    pub fetching: HashMap<String, JoinHandle<()>>,
    pub browse_task: Option<JoinHandle<()>>,
    pub detail_task: Option<JoinHandle<()>>,
    pub discover_task: Option<JoinHandle<()>>,
    pub play_task: Option<JoinHandle<()>>,
    pub pending_seek: Option<PendingSeek>,
    pub playlist_read: Option<JoinHandle<()>>,
    pub playlist_write: Option<JoinHandle<()>>,
    pub playlist_epoch: u64,
    pub lid_generation: u64,
    pub polling: HashSet<String>,
    pub foreground: bool,
    pub ready: bool,
    pub error_from_playback: bool,
    pub library_epoch: u64,
    pub album_epoch: u64,
    pub discovery_epoch: u64,
    pub playback_epoch: u64,
    controls_changed: Option<Instant>,
    speed_changed: bool,
    epoch: u64,
    rt: Runtime,
    tx: mpsc::Sender<Event>,
    view: SharedView,
}

impl Worker {
    pub fn new(
        root: PathBuf,
        engine: Engine,
        journal: Journal,
        tx: mpsc::Sender<Event>,
        view: SharedView,
        remember: bool,
    ) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .thread_name("music-io")
            .build()
            .expect("start network runtime");
        Self {
            root,
            engine,
            journal,
            rt,
            tx,
            view,
            remember,
            vault: Vault::new(remember),
            login: None,
            nav: None,
            lid: None,
            store: None,
            catalog: None,
            queue: Queue::default(),
            snapshot: Snapshot {
                speed: NORMAL,
                ..Default::default()
            },
            art_gate: Arc::new(Semaphore::new(4)),
            fetching: HashMap::new(),
            browse_task: None,
            detail_task: None,
            discover_task: None,
            play_task: None,
            pending_seek: None,
            playlist_read: None,
            playlist_write: None,
            playlist_epoch: 0,
            lid_generation: 0,
            polling: HashSet::new(),
            foreground: true,
            ready: false,
            error_from_playback: false,
            library_epoch: 0,
            album_epoch: 0,
            discovery_epoch: 0,
            playback_epoch: 0,
            controls_changed: None,
            speed_changed: false,
            epoch: 0,
        }
    }

    /// Complete all mutations on one owner thread. Tag each asynchronous
    /// response so a sign-out can never attach it to another account.
    pub fn start<F, T>(
        &self,
        future: F,
        apply: impl FnOnce(&mut Self, T) + Send + 'static,
    ) -> JoinHandle<()>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        self.rt.spawn(async move {
            let value = future.await;
            let _ = tx.send(Event::Apply(
                epoch,
                Box::new(move |worker| apply(worker, value)),
            ));
        })
    }

    pub fn publish(&mut self) {
        self.snapshot.playlists.current = self.playlist_position();
        self.snapshot.revision += 1;
        self.view.send_replace(Arc::new(self.snapshot.clone()));
    }

    pub fn playback_reporter(&self) -> impl Fn(PlaybackEvent) + Clone + Send + Sync + 'static {
        let tx = self.tx.clone();
        let generation = self.playback_epoch;
        move |event| {
            let _ = tx.send(Event::Playback(generation, event));
        }
    }
    pub fn error(&mut self, message: impl ToString) {
        self.error_from_playback = false;
        self.snapshot.error = Some(message.to_string());
    }
    pub fn save_login(&mut self) {
        if self.remember
            && let Some(login) = &self.login
            && !self.vault.save(login)
        {
            self.journal.record("session", "keychain_unavailable", 0);
            self.error("Connected for this session. Unlock your system credential store to remember this login.");
        }
    }

    pub fn run(mut self, rx: mpsc::Receiver<Event>) {
        self.journal.load();
        self.journal.app_started();
        if let Some(login) = self.vault.load() {
            self.connect(login);
        } else {
            self.publish();
        }
        let mut last_check = Instant::now();
        let mut last_save = Instant::now();
        let mut underruns = 0;
        loop {
            let timeout = if self.snapshot.playing {
                Duration::from_millis(40)
            } else {
                Duration::from_secs(2)
            };
            let timeout = self.controls_changed.map_or(timeout, |at| {
                timeout.min(Duration::from_millis(300).saturating_sub(at.elapsed()))
            });
            match rx.recv_timeout(timeout) {
                Ok(Event::Command(command)) => {
                    self.handle(command);
                    self.publish();
                }
                Ok(Event::TrackArtwork(tracks, index)) => {
                    if (Arc::ptr_eq(&tracks, &self.snapshot.playlists.tracks)
                        || Arc::ptr_eq(&tracks, &self.snapshot.results)
                        || Arc::ptr_eq(&tracks, &self.snapshot.queue))
                        && let Some(id) = tracks.get(index).and_then(|t| t.cover_art.as_ref())
                        && !id.is_empty()
                        && self.artwork(id.clone())
                    {
                        self.publish();
                    }
                }
                Ok(Event::Apply(epoch, apply)) if epoch == self.epoch => {
                    apply(&mut self);
                    self.publish();
                }
                Ok(Event::Playback(generation, event)) if generation == self.playback_epoch => {
                    self.playback_event(event);
                }
                Ok(Event::Checkpoint(ack)) => {
                    self.observe_seek();
                    self.save_playback();
                    let _ = ack.send(());
                }
                Ok(Event::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            self.observe_seek();
            if self.snapshot.playing && self.engine.finished() {
                self.advance(true);
                self.publish();
            }
            if self
                .controls_changed
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(300))
            {
                self.controls_changed = None;
                if std::mem::take(&mut self.speed_changed) {
                    self.journal
                        .record("audio", "speed_percent", u64::from(self.snapshot.speed));
                }
                self.save_playback();
            }
            let current = self.engine.underruns();
            if underruns != current {
                underruns = current;
                self.journal
                    .record("audio", "underruns", u64::from(current));
            }
            if last_save.elapsed() >= Duration::from_secs(5) {
                if self.snapshot.playing {
                    self.save_playback();
                }
                last_save = Instant::now();
            }
            if self.foreground && last_check.elapsed() >= Duration::from_secs(20) {
                self.refresh_requests();
                last_check = Instant::now();
            }
        }
        self.save_playback();
        self.engine.stop();
        self.rt.shutdown_timeout(Duration::from_millis(250));
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Connect(nav) if !self.snapshot.connected && !self.snapshot.connecting => self
                .connect(Login {
                    navidrome: nav,
                    lidarr: None,
                }),
            Command::SignOut => self.sign_out(),
            Command::DismissError => self.snapshot.error = None,
            Command::Foreground(active) => {
                self.foreground = active;
                if active {
                    self.refresh_requests();
                } else {
                    self.save_playback();
                }
            }
            Command::Device(event) => {
                self.journal.record("audio", event.name(), 0);
                match event {
                    DeviceEvent::OutputError => {
                        self.pause();
                        self.error(OUTPUT_ERROR);
                    }
                    DeviceEvent::OutputReady
                        if self.snapshot.error.as_deref() == Some(OUTPUT_ERROR) =>
                    {
                        self.snapshot.error = None;
                    }
                    DeviceEvent::Interrupted | DeviceEvent::HeadphonesDisconnected => self.pause(),
                    _ => {}
                }
            }
            _ if !self.snapshot.connected => {}
            Command::ConnectLidarr(config) => self.connect_lidarr(config),
            Command::DisconnectLidarr => self.disconnect_lidarr(),
            Command::Library(query) => self.library(query, false),
            Command::More if self.snapshot.more && !self.snapshot.busy => {
                self.library(String::new(), true)
            }
            Command::Album(id) => self.open_album(&id),
            Command::CloseAlbum => self.close_album(),
            Command::RefreshPlaylists => self.refresh_playlists(),
            Command::OpenPlaylist(id) => self.open_playlist(&id),
            Command::ClosePlaylist => self.close_playlist(),
            Command::PlayPlaylist { id, index } => self.play_playlist(&id, index),
            Command::EditPlaylist(change) => self.edit_playlist(change),
            Command::Discover { query, by_artist } => self.discover(query, by_artist),
            Command::Request(group) => self.request(group),
            Command::RefreshRequests => self.refresh_requests(),
            Command::PlayTrack(id) => self.play_track(&id, false),
            Command::Enqueue(id) => self.play_track(&id, true),
            Command::PlayQueue(index) => {
                if self.queue.select(index) {
                    self.play_from(0);
                }
            }
            Command::Transport(action) => self.transport(action),
            Command::Seek(position) => self.seek(position, false),
            Command::RemoteSeek(position) => self.seek(position, true),
            Command::Volume(_) | Command::ToggleMute => {
                if let Command::Volume(level) = command {
                    self.snapshot.volume.set(level);
                } else {
                    self.snapshot.volume.toggle_mute();
                }
                self.engine.set_volume(self.snapshot.volume.percent());
                self.controls_changed = Some(Instant::now());
            }
            Command::Speed(rate) => {
                self.engine.set_speed(rate);
                self.snapshot.speed = self.engine.speed();
                self.speed_changed = true;
                self.controls_changed = Some(Instant::now());
            }
            _ => {}
        }
    }

    fn connect(&mut self, mut login: Login) {
        let connection = &mut login.navidrome;
        connection.server = connection.server.trim().to_owned();
        let invalid = match &mut connection.credentials {
            Credentials::ApiKey(key) => {
                *key = key.trim().to_owned();
                key.is_empty()
            }
            Credentials::Password { username, password } => {
                *username = username.trim().to_owned();
                username.is_empty() || password.is_empty()
            }
        };
        if invalid || connection.server.is_empty() {
            self.error("Enter a server address and your credentials.");
            self.publish();
            return;
        }
        self.snapshot.connecting = true;
        self.snapshot.error = None;
        self.publish();
        self.epoch += 1;
        self.start(
            async move {
                let result = Navidrome::connect(
                    &login.navidrome.server,
                    login.navidrome.credentials.clone(),
                )
                .await;
                (result, login)
            },
            |this, (result, login)| {
                this.snapshot.connecting = false;
                match result {
                    Err(e) => {
                        this.journal.network("navidrome", e);
                        this.error(e);
                    }
                    Ok(nav) => {
                        let account = match &login.navidrome.credentials {
                            Credentials::ApiKey(k) => format!("key:{k}"),
                            Credentials::Password { username, .. } => format!("user:{username}"),
                        };
                        this.store = match Store::open(
                            &this.root,
                            login.navidrome.server.trim().trim_end_matches('/'),
                            &account,
                        ) {
                            Ok(store) => Some(store),
                            Err(e) => {
                                this.error(e);
                                None
                            }
                        };
                        this.nav = Some(nav);
                        this.snapshot.connected = true;
                        this.journal.record("navidrome", "connected", 0);
                        let lid = login.lidarr.clone();
                        this.login = Some(login);
                        this.save_login();
                        if let Some(db) = &this.store {
                            let _ = db.trim_art(128 * 1024 * 1024);
                            if let Ok(Some(saved)) = db.get::<SavedSession>("session")
                                && saved.queue.valid()
                            {
                                this.queue = saved.queue;
                                this.engine.set_speed(saved.speed);
                                this.snapshot.speed = this.engine.speed();
                                this.snapshot.volume = saved.volume;
                                this.engine.set_volume(saved.volume.percent());
                                this.engine.begin(saved.position, false);
                                this.sync_queue();
                            }
                        }
                        this.library(String::new(), false);
                        if let Some(config) = lid {
                            this.connect_lidarr(config);
                        }
                    }
                }
            },
        );
    }

    fn sign_out(&mut self) {
        self.supersede_seek();
        self.save_playback();
        self.epoch += 1;
        self.playback_epoch += 1;
        self.engine.stop();
        self.engine.set_speed(NORMAL);
        self.engine.set_volume(100);
        self.controls_changed = None;
        self.speed_changed = false;
        for task in [
            &mut self.browse_task,
            &mut self.detail_task,
            &mut self.discover_task,
            &mut self.play_task,
            &mut self.playlist_read,
            &mut self.playlist_write,
        ] {
            if let Some(task) = task.take() {
                task.abort();
            }
        }
        self.ready = false;
        self.error_from_playback = false;
        self.nav = None;
        self.lid = None;
        self.store = None;
        self.login = None;
        self.catalog = None;
        for (_, task) in self.fetching.drain() {
            task.abort();
        }
        self.polling.clear();
        self.queue = Queue::default();
        self.snapshot = Snapshot {
            revision: self.snapshot.revision,
            speed: NORMAL,
            ..Default::default()
        };
        if !self.vault.clear() {
            self.error("Could not remove the saved login. Check the system credential store.");
        }
        self.journal.record("session", "signed_out", 0);
    }
}
