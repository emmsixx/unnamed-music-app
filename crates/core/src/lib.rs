//! Application boundary. Hosts send commands and render immutable snapshots.
//! Only the small playback clock changes at audio/UI frame rate.
mod artwork;
mod catalog;
mod diagnostics;
mod favorites;
mod library;
mod playback;
mod playlists;
mod queue;
mod requests;
mod session;
mod settings;
mod worker;

use artwork::Cover;
use diagnostics::Journal;
use music_audio::{Engine, Output};
use queue::Queue;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};
use worker::{Event, Worker};

pub use artwork::{Artwork, ArtworkRequest};
pub use catalog::{CatalogLinks, CatalogRow, DiscoveryRows, RequestTarget};
pub use diagnostics::{DeviceEvent, DiagnosticEvent, DiagnosticLog};
pub use favorites::{Favorite, Favorites};
pub use music_audio::{DOUBLE, HALF, MAX, MIN, NORMAL};
pub use music_lidarr::{Candidate, Stage};
pub use music_navidrome::{
    Album, AlbumInfo, COVER_SIZE, Credentials, MAX_COVER_BYTES, MAX_COVER_EDGE, Playlist, Track,
    TrackInfo,
};
pub use playback::{SLEEP_MINUTES, Sleep};
pub use playlists::{PlaylistAction, Playlists};
pub use queue::Repeat;
pub use session::Volume;
pub use settings::{Account, COVER_LIMITS, Leveling, Preferences, Quality};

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub item: Candidate,
    pub stage: Stage,
    pub album: Option<Album>,
    pub detail: Option<String>,
    /// A confirmation may authorize exactly one retry of this submission.
    /// Reconnecting invalidates the entire list, so this stays in memory.
    #[serde(skip)]
    pub submission_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub item: Candidate,
    pub album: Option<Album>,
}

/// Stream timing belongs to one queue occurrence. A verified sample count
/// supersedes any provisional estimate, including one reported after a seek.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DurationHint {
    EstimatedSeconds(u32),
    MeasuredMs(u32),
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub revision: u64,
    /// Changes only when row handles used to request artwork are replaced.
    /// Publishing a cover or adjusting speed must not restart visible tasks.
    pub artwork_revision: u64,
    pub connected: bool,
    pub connecting: bool,
    /// The last attempt to restore the saved sign-in failed. Only the worker
    /// can retrieve credentials. These flags never carry connection details.
    pub can_retry_login: bool,
    pub lidarr_connected: bool,
    pub lidarr_connecting: bool,
    pub can_retry_lidarr: bool,
    /// Identifies the connection that can receive confirmed requests.
    pub lidarr_session: u64,
    pub error: Option<String>,
    pub library_error: Option<String>,
    pub more_error: Option<String>,
    pub more_songs_error: Option<String>,
    pub album_error: Option<String>,
    /// Loading state of the album when open, otherwise the library.
    pub busy: bool,
    /// A different navigation stack can show the library behind an album.
    pub library_busy: bool,
    pub more: bool,
    pub more_songs: bool,
    pub query: String,
    pub albums: Arc<[Album]>,
    pub results: Arc<[Track]>,
    pub artist_seeds: Arc<[Album]>,
    /// Identifies the open request even if Navidrome repairs the album ID.
    pub album_revision: u64,
    pub detail: Option<Album>,
    pub tracks: Arc<[Track]>,
    pub album_duration: Option<u64>,
    pub multiple_discs: bool,
    pub playlists: Playlists,
    pub favorites: Favorites,
    pub discovering: bool,
    pub discovery_error: Option<String>,
    pub discovery_query: String,
    pub suggestions: Arc<[Suggestion]>,
    pub requests: Arc<[Request]>,
    pub catalog_links: CatalogLinks,
    pub refreshing_requests: bool,
    /// An unreadable local history must never be replaced with a new list.
    pub requests_unavailable: bool,
    pub art: Artwork,
    pub queue: Arc<[Track]>,
    pub current: Option<usize>,
    /// The current song's parent, only when the library can open it by ID.
    pub playing_album: Option<Album>,
    /// Available direct skips. Previous on the transport can still restart
    /// the current track even when a backward swipe cannot go anywhere.
    pub can_skip_next: bool,
    pub can_skip_back: bool,
    pub duration_hint: Option<DurationHint>,
    pub playing: bool,
    /// Identifies the current playback selection, including repeated songs.
    /// Stable while seeking, refreshing artwork, pausing or reshuffling.
    pub track_revision: u64,
    /// Changes when a client extrapolating elapsed time must read the clock
    /// again, including seeks within the same song. Never advances per frame.
    pub timeline_revision: u64,
    pub buffering: bool,
    /// Visual feedback for sustained waits. Device and system clocks must
    /// always follow the immediate buffering flag above.
    pub show_buffering: bool,
    /// Count of stop notifications applied by the owner. A device adapter
    /// can reject queued snapshots predating a headphone disconnect.
    pub output_stops: u64,
    pub shuffled: bool,
    pub repeat: Repeat,
    pub speed: u16,
    pub volume: Volume,
    /// Only the deadline. A view counts down to it by itself.
    pub sleep: Option<Sleep>,
    /// Playing a list would lose songs added to the queue by hand. Answer
    /// with this number. It goes away once the question no longer applies.
    pub replacing: Option<u64>,
    pub preferences: Preferences,
    pub account: Option<Arc<Account>>,
    /// Covers on this device, once they have been counted.
    pub cover_bytes: Option<u64>,
    pub clearing_covers: bool,
}

impl Snapshot {
    pub fn now_playing(&self) -> Option<&Track> {
        self.queue.get(self.current?)
    }
    pub fn seek(&self, ms: u32) -> Command {
        Command::Seek {
            ms,
            track_revision: self.track_revision,
        }
    }
    /// Duration of the active track in source time. The library's whole
    /// seconds remain untouched when the stream gives us a finer endpoint.
    pub fn duration_ms(&self) -> u32 {
        self.now_playing()
            .map_or(0, |track| match self.duration_hint {
                Some(DurationHint::MeasuredMs(ms)) => ms,
                Some(DurationHint::EstimatedSeconds(s)) => s.saturating_mul(1_000),
                None => track.duration.saturating_mul(1_000),
            })
    }
    /// Whole seconds for labels. Keep sub-second tracks distinct from unknown.
    pub fn duration(&self) -> u32 {
        match self.duration_ms() {
            1..1_000 => 1,
            ms => ms / 1_000,
        }
    }
    pub fn artwork(&self, id: Option<&str>) -> Option<&str> {
        self.art.get(id?).map(String::as_str)
    }
    pub fn request_for(&self, group: &str) -> Option<&Request> {
        self.requests.iter().find(|r| r.item.group == group)
    }
}

/// A tap targets one occurrence in the exact list the listener saw. A
/// concurrent refresh, edit or shuffle must never redirect it to another row.
#[derive(Clone)]
pub struct TrackRow {
    visible: Arc<[Track]>,
    index: usize,
}

impl TrackRow {
    pub fn new(visible: &Arc<[Track]>, index: usize) -> Self {
        Self {
            visible: visible.clone(),
            index,
        }
    }

    fn get<'a>(&self, tracks: &'a Arc<[Track]>) -> Option<&'a Track> {
        if !Arc::ptr_eq(&self.visible, tracks) {
            return None;
        }
        tracks.get(self.index)
    }
}

#[derive(Clone, Copy)]
pub enum Transport {
    Play,
    Pause,
    /// A system Stop keeps the selection paused at the start.
    Stop,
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
    RetryLogin,
    SignOut,
    ConnectLidarr(LidarrConnection),
    RetryLidarr,
    DisconnectLidarr,
    Library(String),
    More,
    MoreSongs,
    Album(String),
    OpenAndPlayAlbum(Arc<[Album]>, usize),
    CloseAlbum,
    RefreshPlaylists,
    OpenPlaylist(String),
    OpenAndPlayPlaylist(Arc<[Playlist]>, usize),
    ClosePlaylist,
    PlayPlaylist(TrackRow),
    EditPlaylist(PlaylistAction),
    RefreshFavorite { track_revision: u64 },
    SetFavorite { track_revision: u64, favorite: bool },
    CheckFavorite(TrackRow),
    SetRowFavorite { row: TrackRow, favorite: bool },
    Discover { query: String, by_artist: bool },
    RetryDiscovery,
    Request(RequestTarget),
    RefreshRequests,
    Foreground(bool),
    WindowUnavailable,
    PlayTrack(TrackRow),
    Enqueue(TrackRow),
    PlayQueue(TrackRow),
    Transport(Transport),
    Seek { ms: u32, track_revision: u64 },
    RemoteSeek(u32),
    Volume(u8),
    VolumeBy(i8),
    ToggleMute,
    Speed(u16),
    Quality(Quality),
    Leveling(Leveling),
    ReportPlays(bool),
    CoverLimit(u32),
    AskReplace(bool),
    ReplaceQueue { question: u64, replace: bool },
    Sleep(Option<Sleep>),
    MeasureCovers,
    ClearCovers,
    Device(DeviceEvent),
    DismissError,
}

type SharedView = tokio::sync::watch::Sender<Arc<Snapshot>>;

pub struct Client {
    tx: mpsc::Sender<Event>,
    view: SharedView,
    engine: Engine,
    journal: diagnostics::LogView,
}

impl Client {
    pub fn open(root: PathBuf, sample_rate: u32) -> (Self, Output) {
        Self::start(root, sample_rate, true)
    }

    /// For the host Swift integration test only. Never open, restore or save
    /// credentials in the developer's OS credential store.
    #[cfg(all(feature = "host-tests", not(target_os = "ios")))]
    #[doc(hidden)]
    pub fn open_fixture(root: PathBuf, sample_rate: u32) -> (Self, Output) {
        Self::start(root, sample_rate, false)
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
            journal: journal.view.clone(),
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
        let _ = self.tx.send(Event::Command(None, command));
    }

    /// An OS media panel can still be showing an earlier queue occurrence.
    /// Check its revision where the command takes effect, after any queued skip.
    pub fn send_for_track(&self, track_revision: u64, command: Command) {
        let _ = self.tx.send(Event::Command(Some(track_revision), command));
    }

    /// Only the device worker may wait here, after recovering the unique
    /// output from its previous driver. Never call this from a callback.
    pub fn configure_output(&self, output: Output, sample_rate: u32) -> Option<Output> {
        if output.sample_rate() == sample_rate {
            return Some(output);
        }
        let (reply, next) = mpsc::channel();
        self.tx
            .send(Event::ConfigureOutput(Box::new(output), sample_rate, reply))
            .ok()?;
        next.recv().ok()
    }

    fn request_artwork(&self, row: Cover) -> ArtworkRequest {
        let request = ArtworkRequest(Arc::new(row));
        let _ = self.tx.send(Event::Artwork(Arc::downgrade(&request.0)));
        request
    }

    /// Keep the returned request while the row is visible. The worker
    /// checks the list identity before using a server-provided artwork ID.
    pub fn request_track_artwork(&self, tracks: &Arc<[Track]>, index: usize) -> ArtworkRequest {
        self.request_artwork(Cover::Song(Arc::downgrade(tracks), index))
    }

    pub fn request_album_artwork(&self, albums: &Arc<[Album]>, index: usize) -> ArtworkRequest {
        self.request_artwork(Cover::Album(Arc::downgrade(albums), index))
    }

    pub fn request_playlist_artwork(
        &self,
        lists: &Arc<[Playlist]>,
        index: usize,
    ) -> ArtworkRequest {
        self.request_artwork(Cover::Playlist(Arc::downgrade(lists), index))
    }

    pub fn request_suggestion_artwork(
        &self,
        rows: &Arc<[Suggestion]>,
        index: usize,
    ) -> ArtworkRequest {
        self.request_artwork(Cover::Suggestion(Arc::downgrade(rows), index))
    }

    pub fn request_import_artwork(&self, rows: &Arc<[Request]>, index: usize) -> ArtworkRequest {
        self.request_artwork(Cover::Request(Arc::downgrade(rows), index))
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
    /// A control is about to be used. Keep this out of the snapshot stream.
    pub fn prepare_adjustment(&self) {
        self.engine.prepare_adjustment();
    }
    pub fn position_ms(&self) -> u32 {
        self.engine.position_ms()
    }
    pub fn buffering(&self) -> bool {
        self.engine.buffering()
    }
    pub fn diagnostics(&self) -> String {
        self.diagnostics_snapshot().raw().to_owned()
    }

    /// Stable until the next event. Hosts can reuse parsed and filtered rows.
    pub fn diagnostics_snapshot(&self) -> Arc<DiagnosticLog> {
        self.journal.snapshot()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.tx.send(Event::Shutdown);
    }
}

#[cfg(test)]
mod tests;
