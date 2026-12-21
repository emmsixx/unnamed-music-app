//! Application boundary. Hosts send commands and render immutable snapshots.
//! Only the small playback clock changes at audio/UI frame rate.
mod diagnostics;
mod library;
mod playback;
mod playlists;
mod queue;
mod requests;
mod session;
mod worker;

use diagnostics::Journal;
use music_audio::{Engine, Output};
use queue::Queue;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, mpsc},
};
use worker::{Event, Worker};

pub use diagnostics::DeviceEvent;
pub use music_audio::{DOUBLE, HALF, MAX, MIN, NORMAL};
pub use music_lidarr::{Candidate, Stage};
pub use music_navidrome::{Album, Credentials, Playlist, Track};
pub use playlists::{PlaylistAction, Playlists};
pub use queue::Repeat;
pub use session::Volume;

/// The release comes from the workspace. Distribution jobs also supply the
/// build that is stamped into the native package.
pub fn version() -> String {
    let release = env!("CARGO_PKG_VERSION");
    match option_env!("MUSIC_BUILD_NUMBER").filter(|v| {
        v.split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }) {
        Some(build) => format!("{release} (build {build})"),
        None => format!("{release} (development)"),
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Connection {
    pub server: String,
    pub credentials: Credentials,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LidarrConnection {
    pub server: String,
    pub api_key: String,
    pub root: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub item: Candidate,
    pub stage: Stage,
    pub album: Option<Album>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub item: Candidate,
    pub album: Option<Album>,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub revision: u64,
    pub connected: bool,
    pub connecting: bool,
    pub lidarr_connected: bool,
    pub lidarr_connecting: bool,
    pub error: Option<String>,
    pub busy: bool,
    pub more: bool,
    pub query: String,
    pub albums: Arc<[Album]>,
    pub results: Arc<[Track]>,
    pub artist_seeds: Arc<[Album]>,
    pub detail: Option<Album>,
    pub tracks: Arc<[Track]>,
    pub playlists: Playlists,
    pub discovering: bool,
    pub discovery_error: Option<String>,
    pub discovery_query: String,
    pub suggestions: Arc<[Suggestion]>,
    pub requests: Vec<Request>,
    pub art: Arc<HashMap<String, String>>,
    pub queue: Arc<[Track]>,
    pub current: Option<usize>,
    pub playing: bool,
    pub shuffled: bool,
    pub repeat: Repeat,
    pub speed: u16,
    pub volume: Volume,
}

impl Snapshot {
    pub fn now_playing(&self) -> Option<&Track> {
        self.queue.get(self.current?)
    }
    pub fn artwork(&self, id: Option<&str>) -> Option<&str> {
        self.art.get(id?).map(String::as_str)
    }
    pub fn request_for(&self, group: &str) -> Option<&Request> {
        self.requests.iter().find(|r| r.item.group == group)
    }
}

#[derive(Clone, Copy)]
pub enum Transport {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    /// Move to the preceding queue entry even when the current song is well underway.
    PreviousTrack,
    Shuffle,
    Repeat,
}

pub enum Command {
    Connect(Connection),
    SignOut,
    ConnectLidarr(LidarrConnection),
    DisconnectLidarr,
    Library(String),
    More,
    Album(String),
    CloseAlbum,
    RefreshPlaylists,
    OpenPlaylist(String),
    ClosePlaylist,
    PlayPlaylist { id: String, index: usize },
    EditPlaylist(PlaylistAction),
    Discover { query: String, by_artist: bool },
    Request(String),
    RefreshRequests,
    Foreground(bool),
    PlayTrack(String),
    Enqueue(String),
    PlayQueue(usize),
    Transport(Transport),
    Seek(u32),
    RemoteSeek(u32),
    Volume(u8),
    ToggleMute,
    Speed(u16),
    Device(DeviceEvent),
    DismissError,
}

type SharedView = tokio::sync::watch::Sender<Arc<Snapshot>>;

pub struct Client {
    tx: mpsc::Sender<Event>,
    view: SharedView,
    engine: Engine,
    journal: Journal,
}

impl Client {
    pub fn open(root: PathBuf, sample_rate: u32) -> (Self, Output) {
        Self::start(root, sample_rate, true)
    }

    fn start(root: PathBuf, sample_rate: u32, remember: bool) -> (Self, Output) {
        let (engine, output) = Engine::new(sample_rate);
        let (tx, rx) = mpsc::channel();
        let (view, _) = tokio::sync::watch::channel(Arc::new(Snapshot {
            speed: NORMAL,
            connecting: remember,
            ..Default::default()
        }));
        let journal = Journal::new(&root);
        let client = Self {
            tx: tx.clone(),
            view: view.clone(),
            engine: engine.clone(),
            journal: journal.clone(),
        };
        std::thread::Builder::new()
            .name("music-core".into())
            .spawn(move || {
                Worker::new(root, engine, journal, tx, view, remember).run(rx);
            })
            .expect("start application worker");
        (client, output)
    }
    pub fn send(&self, command: Command) {
        let _ = self.tx.send(Event::Command(command));
    }
    /// Request a visible row from an immutable song list. The worker
    /// checks the list identity before using a server-provided artwork ID.
    pub fn request_track_artwork(&self, tracks: &Arc<[Track]>, index: usize) {
        let _ = self.tx.send(Event::TrackArtwork(tracks.clone(), index));
    }
    /// Native Rust views can sleep until something changes, even without a
    /// Tokio runtime on the UI thread. A receiver never retains the client.
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<Arc<Snapshot>> {
        self.view.subscribe()
    }
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.view.borrow().clone()
    }

    /// Subscribe before reading so a change between two calls cannot be lost.
    /// The consumer receives the latest immutable view, never a backlog of views.
    pub async fn next_snapshot(&self, after: u64) -> Arc<Snapshot> {
        let mut updates = self.view.subscribe();
        let current = updates
            .wait_for(|view| view.revision != after)
            .await
            .expect("the client owns a sender");
        current.clone()
    }
    /// Wait for the owner thread to save all commands enqueued before quit.
    pub async fn checkpoint(&self) {
        let (ack, done) = tokio::sync::oneshot::channel();
        if self.tx.send(Event::Checkpoint(ack)).is_ok() {
            let _ = done.await;
        }
    }
    pub fn position_ms(&self) -> u32 {
        self.engine.position_ms()
    }
    pub fn buffering(&self) -> bool {
        self.engine.buffering()
    }
    pub fn diagnostics(&self) -> String {
        self.journal.export()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.tx.send(Event::Shutdown);
    }
}

#[cfg(test)]
mod tests;
