//! Presentation DTOs only. Commands, authentication, discovery and playback
//! decisions live in music-core. The render ABI is isolated in render.rs.
mod render;

use music_audio::Output;
use music_core::{
    self as core, Client, Command, Connection, Credentials, DeviceEvent, LidarrConnection,
    PlaylistAction, Snapshot, Transport,
};
use std::sync::{Arc, Mutex};

uniffi::setup_scaffolding!();

/// Offers a stable set of rows and the original support export from
/// the same moment, even if playback continues during a share.
#[derive(uniffi::Object)]
pub struct LogSnapshot(Arc<core::DiagnosticLog>);

#[derive(uniffi::Record)]
pub struct LogEvent {
    pub utc: String,
    pub service: String,
    pub title: String,
    pub value: String,
}

#[uniffi::export]
impl LogSnapshot {
    pub fn matching(&self, filter: String) -> Vec<u32> {
        self.0.matching(&filter)
    }

    pub fn at(&self, index: u32) -> Option<LogEvent> {
        self.0.at(index).map(|row| LogEvent {
            utc: row.utc.clone(),
            service: row.service.to_owned(),
            title: row.title.to_owned(),
            value: row.value.clone(),
        })
    }

    pub fn text(&self) -> String {
        self.0.raw().to_owned()
    }
}

#[derive(uniffi::Record)]
pub struct ReleaseView {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub cover: Option<String>,
}

impl ReleaseView {
    fn new(album: &core::Album, art: &core::Artwork) -> Self {
        Self {
            id: album.id.clone(),
            title: album.name.clone(),
            artist: album.artist.clone(),
            year: album.year,
            cover: album
                .cover_art
                .as_deref()
                .and_then(|id| art.get(id))
                .cloned(),
        }
    }
}

#[derive(uniffi::Record)]
pub struct TrackView {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u32,
    pub number: Option<u32>,
    pub disc: Option<u32>,
    pub cover: Option<String>,
}

impl TrackView {
    fn new(track: &core::Track, art: &core::Artwork) -> Self {
        Self {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: track.duration,
            number: track.track,
            disc: track.disc_number,
            cover: track
                .cover_art
                .as_deref()
                .and_then(|id| art.get(id))
                .cloned(),
        }
    }
}

#[derive(uniffi::Record)]
pub struct PlaylistView {
    pub id: String,
    pub name: String,
    pub owner: Option<String>,
    pub song_count: u32,
    pub duration: u32,
    pub read_only: bool,
    pub cover: Option<String>,
}

impl PlaylistView {
    fn new(item: &core::Playlist, art: &core::Artwork) -> Self {
        Self {
            id: item.id.clone(),
            name: item.name.clone(),
            owner: item.owner.clone(),
            song_count: item.song_count,
            duration: item.duration,
            read_only: item.readonly,
            cover: item.cover_art.as_ref().and_then(|id| art.get(id)).cloned(),
        }
    }
}

// Keep paging, queue and playlist data in the shared snapshot. Moving a
// slider or receiving a cover should only bridge the rows SwiftUI displays.
macro_rules! indexed_list {
    ($list:ident, $row:ty, $view:ident) => {
        #[derive(uniffi::Object)]
        pub struct $list {
            rows: Arc<[$row]>,
            art: core::Artwork,
        }

        impl $list {
            fn new(rows: &Arc<[$row]>, art: &core::Artwork) -> Arc<Self> {
                Arc::new(Self {
                    rows: rows.clone(),
                    art: art.clone(),
                })
            }
        }

        #[uniffi::export]
        impl $list {
            pub fn count(&self) -> u32 {
                self.rows.len() as u32
            }

            pub fn at(&self, index: u32) -> Option<$view> {
                self.rows
                    .get(index as usize)
                    .map(|row| $view::new(row, &self.art))
            }
        }
    };
}

indexed_list!(TrackList, core::Track, TrackView);
indexed_list!(AlbumList, core::Album, ReleaseView);
indexed_list!(PlaylistList, core::Playlist, PlaylistView);

impl TrackList {
    fn row(&self, index: u32) -> core::TrackRow {
        core::TrackRow::new(&self.rows, index as usize)
    }
}

#[derive(uniffi::Record)]
pub struct PlaylistsView {
    pub items: Arc<PlaylistList>,
    pub selected: Option<PlaylistView>,
    pub tracks: Arc<TrackList>,
    pub current: Option<u32>,
    pub loading: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub saved: u64,
}

// Expose the service-neutral stage separately from its display label so
// native clients can select icons without matching English strings.
pub type RequestStage = core::Stage;

#[uniffi::remote(Enum)]
pub enum RequestStage {
    Requesting,
    Searching,
    Monitoring,
    Downloading,
    Importing,
    Indexing,
    Ready,
    Attention,
}

#[derive(uniffi::Record)]
pub struct DiscoveryView {
    pub group: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub album_id: Option<String>,
    pub cover: Option<String>,
    pub stage: Option<RequestStage>,
    pub status: Option<String>,
    pub detail: Option<String>,
    pub retry: bool,
}

/// Keep access to both immutable lists for suggestions that become playable
/// while a request is on screen. The request history can grow without limit.
#[derive(uniffi::Object)]
pub struct DiscoveryList {
    rows: core::DiscoveryRows,
    art: core::Artwork,
}

#[uniffi::export]
impl DiscoveryList {
    pub fn count(&self) -> u32 {
        self.rows.count() as u32
    }

    pub fn at(&self, index: u32) -> Option<DiscoveryView> {
        let core::CatalogRow {
            item,
            album,
            request,
        } = self.rows.at(index as usize)?;
        Some(DiscoveryView {
            group: item.group.clone(),
            title: item.title.clone(),
            artist: item.artist.clone(),
            year: item.year,
            album_id: album.map(|a| a.id.clone()),
            cover: album
                .and_then(|a| a.cover_art.as_deref())
                .and_then(|id| self.art.get(id))
                .cloned(),
            stage: request.map(|r| r.stage),
            status: request.map(|r| r.stage.label().into()),
            detail: request.and_then(|r| r.detail.clone()),
            retry: request.is_some_and(|r| r.stage == core::Stage::Attention),
        })
    }
}

#[derive(uniffi::Record)]
pub struct AppSnapshot {
    pub revision: u64,
    pub artwork_revision: u64,
    pub connected: bool,
    pub connecting: bool,
    pub can_retry_login: bool,
    pub lidarr_connected: bool,
    pub lidarr_connecting: bool,
    pub can_retry_lidarr: bool,
    pub error: Option<String>,
    pub library_error: Option<String>,
    pub more_error: Option<String>,
    pub more_songs_error: Option<String>,
    pub album_error: Option<String>,
    pub library_busy: bool,
    pub album_busy: bool,
    pub more: bool,
    pub more_songs: bool,
    pub query: String,
    pub albums: Arc<AlbumList>,
    pub results: Arc<TrackList>,
    pub artist_seeds: Arc<AlbumList>,
    pub detail: Option<ReleaseView>,
    pub tracks: Arc<TrackList>,
    pub album_duration: Option<u64>,
    pub multiple_discs: bool,
    pub discovering: bool,
    pub discovery_error: Option<String>,
    pub discovery_query: String,
    pub suggestions: Arc<DiscoveryList>,
    pub requests: Arc<DiscoveryList>,
    pub refreshing_requests: bool,
    pub requests_unavailable: bool,
    pub playlists: PlaylistsView,
    pub queue: Arc<TrackList>,
    pub now_playing: Option<TrackView>,
    pub favorite: Option<Favorite>,
    pub duration_ms: u32,
    pub current_album_id: Option<String>,
    pub current: Option<u32>,
    pub can_skip_next: bool,
    pub can_skip_back: bool,
    pub playing: bool,
    pub track_revision: u64,
    pub timeline_revision: u64,
    pub buffering: bool,
    pub show_buffering: bool,
    pub output_stops: u64,
    pub shuffled: bool,
    pub repeat_mode: RepeatMode,
    pub speed: u16,
    /// None before sign-in.
    pub account: Option<AccountView>,
    pub quality: StreamQuality,
    pub leveling: VolumeLeveling,
    pub report_plays: bool,
    /// In MiB, one of `cover_limits`.
    pub cover_limit: u32,
    pub ask_replace: bool,
    /// The open question about replacing the queue. Answer with
    /// `ReplaceQueue`.
    pub replacing: Option<u64>,
    pub sleep: Option<SleepTimer>,
    /// None until the covers on disk have been measured.
    pub cover_bytes: Option<u64>,
    pub clearing_covers: bool,
}

pub type Favorite = core::Favorite;

#[uniffi::remote(Enum)]
pub enum Favorite {
    Loading,
    Ready(bool),
    /// The last confirmed value while the change is in flight.
    Saving(bool),
    Unavailable,
}

#[derive(uniffi::Enum)]
pub enum SleepTimer {
    /// In milliseconds since 1970.
    At {
        ms: u64,
    },
    EndOfSong,
    EndOfAlbum,
}

impl From<core::Sleep> for SleepTimer {
    fn from(sleep: core::Sleep) -> Self {
        match sleep {
            core::Sleep::At(until) => Self::At {
                ms: until
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
            },
            core::Sleep::EndOfSong => Self::EndOfSong,
            core::Sleep::EndOfAlbum => Self::EndOfAlbum,
        }
    }
}

/// Who is signed in. Never a password, a key or a token.
#[derive(uniffi::Record)]
pub struct AccountView {
    pub server: String,
    /// None when signed in with an API key.
    pub username: Option<String>,
    pub version: Option<String>,
}

pub type VolumeLeveling = core::Leveling;

#[uniffi::remote(Enum)]
pub enum VolumeLeveling {
    Off,
    Song,
    Album,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum StreamQuality {
    Original,
    High,
    Medium,
    Low,
}

impl From<core::Quality> for StreamQuality {
    fn from(quality: core::Quality) -> Self {
        match quality {
            core::Quality::Original => Self::Original,
            core::Quality::High => Self::High,
            core::Quality::Medium => Self::Medium,
            core::Quality::Low => Self::Low,
        }
    }
}

impl From<StreamQuality> for core::Quality {
    fn from(quality: StreamQuality) -> Self {
        match quality {
            StreamQuality::Original => Self::Original,
            StreamQuality::High => Self::High,
            StreamQuality::Medium => Self::Medium,
            StreamQuality::Low => Self::Low,
        }
    }
}

#[derive(uniffi::Record)]
pub struct QualityOption {
    pub quality: StreamQuality,
    /// None plays the original.
    pub kbps: Option<u16>,
}

#[derive(uniffi::Enum)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(uniffi::Record)]
pub struct RateLimits {
    pub minimum: u16,
    pub half: u16,
    pub normal: u16,
    pub double: u16,
    pub maximum: u16,
}

#[derive(uniffi::Enum)]
pub enum Action {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Shuffle,
    Repeat,
    Seek {
        ms: u32,
        track_revision: u64,
    },
    RemoteSeek {
        ms: u32,
    },
    Speed {
        rate: u16,
    },
    Library {
        query: String,
    },
    More,
    Album {
        id: String,
    },
    CloseAlbum,
    RefreshPlaylists,
    OpenPlaylist {
        id: String,
    },
    ClosePlaylist,
    PlayPlaylist {
        visible: Arc<TrackList>,
        index: u32,
    },
    CreatePlaylist {
        name: String,
        track: Option<String>,
    },
    AddToPlaylist {
        id: String,
        track: String,
    },
    RemoveFromPlaylist {
        id: String,
        index: u32,
        track: String,
        visible: Arc<TrackList>,
    },
    Discover {
        query: String,
        by_artist: bool,
    },
    Request {
        visible: Arc<DiscoveryList>,
        index: u32,
    },
    RefreshRequests,
    PlayTrack {
        visible: Arc<TrackList>,
        index: u32,
    },
    Enqueue {
        visible: Arc<TrackList>,
        index: u32,
    },
    PlayQueue {
        visible: Arc<TrackList>,
        index: u32,
    },
    DismissError,
    SignOut,
    DisconnectLidarr,
    Foreground {
        active: bool,
    },
    OutputReady,
    OutputError,
    Interrupted,
    InterruptionEnded,
    HeadphonesDisconnected,
    RouteChanged,
    // Append actions so the existing UniFFI discriminants stay stable.
    PreviousTrack,
    RetryDiscovery,
    OutputLatency {
        ms: u32,
    },
    RetryLogin,
    RetryLidarr,
    OutputOpening,
    MoreSongs,
    Quality {
        quality: StreamQuality,
    },
    ReportPlays {
        on: bool,
    },
    CoverLimit {
        mib: u32,
    },
    MeasureCovers,
    ClearCovers,
    AskReplace {
        on: bool,
    },
    ReplaceQueue {
        question: u64,
        replace: bool,
    },
    SleepAfter {
        minutes: u16,
    },
    SleepAfterSong,
    SleepAfterAlbum,
    SleepOff,
    Leveling {
        mode: VolumeLeveling,
    },
    SetFavorite {
        track_revision: u64,
        favorite: bool,
    },
    RefreshFavorite {
        track_revision: u64,
    },
}

impl From<Action> for Command {
    fn from(action: Action) -> Self {
        match action {
            Action::Play => Self::Transport(Transport::Play),
            Action::Pause => Self::Transport(Transport::Pause),
            Action::Toggle => Self::Transport(Transport::Toggle),
            Action::Next => Self::Transport(Transport::Next),
            Action::Previous => Self::Transport(Transport::Previous),
            Action::PreviousTrack => Self::Transport(Transport::PreviousTrack),
            Action::Shuffle => Self::Transport(Transport::Shuffle),
            Action::Repeat => Self::Transport(Transport::Repeat),
            Action::Seek { ms, track_revision } => Self::Seek { ms, track_revision },
            Action::SetFavorite {
                track_revision,
                favorite,
            } => Self::SetFavorite {
                track_revision,
                favorite,
            },
            Action::RefreshFavorite { track_revision } => Self::RefreshFavorite { track_revision },
            Action::RemoteSeek { ms } => Self::RemoteSeek(ms),
            Action::Speed { rate } => Self::Speed(rate),
            Action::Library { query } => Self::Library(query),
            Action::More => Self::More,
            Action::MoreSongs => Self::MoreSongs,
            Action::Quality { quality } => Self::Quality(quality.into()),
            Action::Leveling { mode } => Self::Leveling(mode),
            Action::ReportPlays { on } => Self::ReportPlays(on),
            Action::CoverLimit { mib } => Self::CoverLimit(mib),
            Action::MeasureCovers => Self::MeasureCovers,
            Action::ClearCovers => Self::ClearCovers,
            Action::AskReplace { on } => Self::AskReplace(on),
            Action::ReplaceQueue { question, replace } => Self::ReplaceQueue { question, replace },
            Action::SleepAfter { minutes } => Self::Sleep(Some(core::Sleep::after(minutes))),
            Action::SleepAfterSong => Self::Sleep(Some(core::Sleep::EndOfSong)),
            Action::SleepAfterAlbum => Self::Sleep(Some(core::Sleep::EndOfAlbum)),
            Action::SleepOff => Self::Sleep(None),
            Action::Album { id } => Self::Album(id),
            Action::CloseAlbum => Self::CloseAlbum,
            Action::RefreshPlaylists => Self::RefreshPlaylists,
            Action::OpenPlaylist { id } => Self::OpenPlaylist(id),
            Action::ClosePlaylist => Self::ClosePlaylist,
            Action::PlayPlaylist { visible, index } => Self::PlayPlaylist(visible.row(index)),
            Action::CreatePlaylist { name, track } => {
                Self::EditPlaylist(PlaylistAction::Create { name, track })
            }
            Action::AddToPlaylist { id, track } => {
                Self::EditPlaylist(PlaylistAction::Add { id, track })
            }
            Action::RemoveFromPlaylist {
                id,
                index,
                track,
                visible,
            } => Self::EditPlaylist(PlaylistAction::Remove {
                id,
                index: index as usize,
                track,
                visible: visible.rows.clone(),
            }),
            Action::Discover { query, by_artist } => Self::Discover { query, by_artist },
            Action::RetryDiscovery => Self::RetryDiscovery,
            Action::Request { visible, index } => {
                Self::Request(visible.rows.target(index as usize))
            }
            Action::RefreshRequests => Self::RefreshRequests,
            Action::PlayTrack { visible, index } => Self::PlayTrack(visible.row(index)),
            Action::Enqueue { visible, index } => Self::Enqueue(visible.row(index)),
            Action::PlayQueue { visible, index } => Self::PlayQueue(visible.row(index)),
            Action::DismissError => Self::DismissError,
            Action::SignOut => Self::SignOut,
            Action::RetryLogin => Self::RetryLogin,
            Action::RetryLidarr => Self::RetryLidarr,
            Action::DisconnectLidarr => Self::DisconnectLidarr,
            Action::Foreground { active } => Self::Foreground(active),
            Action::OutputOpening => Self::Device(DeviceEvent::OutputOpening),
            Action::OutputReady => Self::Device(DeviceEvent::OutputReady),
            Action::OutputError => Self::Device(DeviceEvent::OutputError),
            Action::OutputLatency { ms } => Self::Device(DeviceEvent::OutputLatency(ms)),
            Action::Interrupted => Self::Device(DeviceEvent::Interrupted),
            Action::InterruptionEnded => Self::Device(DeviceEvent::InterruptionEnded),
            Action::HeadphonesDisconnected => Self::Device(DeviceEvent::HeadphonesDisconnected),
            Action::RouteChanged => Self::Device(DeviceEvent::RouteChanged),
        }
    }
}

impl From<&Snapshot> for AppSnapshot {
    fn from(s: &Snapshot) -> Self {
        let track = |track: &core::Track| TrackView::new(track, &s.art);
        let discovery = |rows| {
            Arc::new(DiscoveryList {
                rows,
                art: s.art.clone(),
            })
        };
        Self {
            revision: s.revision,
            artwork_revision: s.artwork_revision,
            connected: s.connected,
            connecting: s.connecting,
            can_retry_login: s.can_retry_login,
            lidarr_connected: s.lidarr_connected,
            lidarr_connecting: s.lidarr_connecting,
            can_retry_lidarr: s.can_retry_lidarr,
            error: s.error.clone(),
            library_error: s.library_error.clone(),
            more_error: s.more_error.clone(),
            more_songs_error: s.more_songs_error.clone(),
            album_error: s.album_error.clone(),
            library_busy: s.library_busy,
            album_busy: s.detail.is_some() && s.busy,
            more: s.more,
            more_songs: s.more_songs,
            query: s.query.clone(),
            albums: AlbumList::new(&s.albums, &s.art),
            results: TrackList::new(&s.results, &s.art),
            artist_seeds: AlbumList::new(&s.artist_seeds, &s.art),
            detail: s.detail.as_ref().map(|a| ReleaseView::new(a, &s.art)),
            tracks: TrackList::new(&s.tracks, &s.art),
            album_duration: s.album_duration,
            multiple_discs: s.multiple_discs,
            discovering: s.discovering,
            discovery_error: s.discovery_error.clone(),
            discovery_query: s.discovery_query.clone(),
            suggestions: discovery(s.suggestion_rows()),
            requests: discovery(s.request_rows()),
            refreshing_requests: s.refreshing_requests,
            requests_unavailable: s.requests_unavailable,
            playlists: PlaylistsView {
                items: PlaylistList::new(&s.playlists.items, &s.art),
                selected: s
                    .playlists
                    .selected
                    .as_ref()
                    .map(|p| PlaylistView::new(p, &s.art)),
                tracks: TrackList::new(&s.playlists.tracks, &s.art),
                current: s.playlists.current.map(|index| index as u32),
                loading: s.playlists.loading,
                saving: s.playlists.saving,
                error: s.playlists.error.clone(),
                saved: s.playlists.saved,
            },
            queue: TrackList::new(&s.queue, &s.art),
            now_playing: s.now_playing().map(|t| TrackView {
                duration: s.duration(),
                ..track(t)
            }),
            favorite: s.current_favorite(),
            duration_ms: s.duration_ms(),
            current_album_id: s.now_playing().and_then(|t| t.album_id.clone()),
            current: s.current.map(|i| i as u32),
            can_skip_next: s.can_skip_next,
            can_skip_back: s.can_skip_back,
            playing: s.playing,
            track_revision: s.track_revision,
            timeline_revision: s.timeline_revision,
            buffering: s.buffering,
            show_buffering: s.show_buffering,
            output_stops: s.output_stops,
            shuffled: s.shuffled,
            repeat_mode: match s.repeat {
                core::Repeat::Off => RepeatMode::Off,
                core::Repeat::All => RepeatMode::All,
                core::Repeat::One => RepeatMode::One,
            },
            speed: s.speed,
            account: s.account.as_ref().map(|account| AccountView {
                server: account.server.clone(),
                username: account.username.clone(),
                version: account.version.as_deref().map(str::to_owned),
            }),
            quality: s.preferences.quality.into(),
            leveling: s.preferences.leveling,
            report_plays: s.preferences.report_plays,
            cover_limit: s.preferences.cover_limit,
            ask_replace: s.preferences.ask_replace,
            replacing: s.replacing,
            sleep: s.sleep.map(Into::into),
            cover_bytes: s.cover_bytes,
            clearing_covers: s.clearing_covers,
        }
    }
}

/// Retain in the native row until it disappears. The core drops an
/// unneeded queued request once all its rows release their handles.
#[derive(uniffi::Object)]
pub struct ArtworkRequest {
    _request: core::ArtworkRequest,
}

#[derive(uniffi::Object)]
pub struct MusicSession {
    client: Client,
    output: Mutex<Option<Output>>,
}

impl MusicSession {
    fn from_parts((client, output): (Client, Output)) -> Arc<Self> {
        Arc::new(Self {
            client,
            output: Mutex::new(Some(output)),
        })
    }
}

#[cfg(all(feature = "host-tests", not(target_os = "ios")))]
#[uniffi::export]
pub fn isolated_test_session(data_dir: String) -> Arc<MusicSession> {
    MusicSession::from_parts(Client::open_fixture(data_dir.into(), 48_000))
}

#[uniffi::export]
impl MusicSession {
    #[uniffi::constructor]
    pub fn new(data_dir: String, output_rate: u32) -> Arc<Self> {
        Self::from_parts(Client::open(
            data_dir.into(),
            output_rate.clamp(8000, 384000),
        ))
    }

    pub fn limits(&self) -> RateLimits {
        RateLimits {
            minimum: core::MIN,
            half: core::HALF,
            normal: core::NORMAL,
            double: core::DOUBLE,
            maximum: core::MAX,
        }
    }

    pub fn login(&self, server: String, username: Option<String>, secret: String) {
        let credentials = match username {
            Some(username) => Credentials::Password {
                username,
                password: secret,
            },
            None => Credentials::ApiKey(secret),
        };
        self.client.send(Command::Connect(Connection {
            server,
            credentials,
        }));
    }
    pub fn connect_lidarr(&self, server: String, key: String, root: String) {
        self.client.send(Command::ConnectLidarr(LidarrConnection {
            server,
            api_key: key,
            root,
        }));
    }
    pub fn send(&self, action: Action) {
        self.client.send(action.into());
    }
    pub fn request_track_artwork(&self, songs: Arc<TrackList>, index: u32) -> Arc<ArtworkRequest> {
        Arc::new(ArtworkRequest {
            _request: self
                .client
                .request_track_artwork(&songs.rows, index as usize),
        })
    }
    pub fn request_album_artwork(&self, albums: Arc<AlbumList>, index: u32) -> Arc<ArtworkRequest> {
        Arc::new(ArtworkRequest {
            _request: self
                .client
                .request_album_artwork(&albums.rows, index as usize),
        })
    }
    pub fn request_discovery_artwork(
        &self,
        items: Arc<DiscoveryList>,
        index: u32,
    ) -> Arc<ArtworkRequest> {
        Arc::new(ArtworkRequest {
            _request: self
                .client
                .request_discovery_artwork(&items.rows, index as usize),
        })
    }

    pub fn request_playlist_artwork(
        &self,
        playlists: Arc<PlaylistList>,
        index: u32,
    ) -> Arc<ArtworkRequest> {
        Arc::new(ArtworkRequest {
            _request: self
                .client
                .request_playlist_artwork(&playlists.rows, index as usize),
        })
    }
    pub fn snapshot(&self, after: Option<u64>) -> Option<AppSnapshot> {
        let current = self.client.snapshot();
        (Some(current.revision) != after).then(|| current.as_ref().into())
    }
    pub async fn next_snapshot(&self, after: u64) -> AppSnapshot {
        self.client.next_snapshot(after).await.as_ref().into()
    }
    /// A control is about to be used. Keep this out of the snapshot stream.
    pub fn prepare_adjustment(&self) {
        self.client.prepare_adjustment();
    }
    pub fn position_ms(&self) -> u32 {
        self.client.position_ms()
    }
    pub fn buffering(&self) -> bool {
        self.client.buffering()
    }
    pub fn version(&self) -> String {
        core::version()
    }

    pub fn qualities(&self) -> Vec<QualityOption> {
        core::Quality::ALL
            .map(|quality| QualityOption {
                quality: quality.into(),
                kbps: quality.kbps(),
            })
            .into()
    }

    /// Sizes offered for the saved covers, in MiB.
    pub fn cover_limits(&self) -> Vec<u32> {
        core::COVER_LIMITS.into()
    }

    /// Minutes offered for the sleep timer.
    pub fn sleep_minutes(&self) -> Vec<u16> {
        core::SLEEP_MINUTES.into()
    }

    pub fn log_snapshot(&self) -> Arc<LogSnapshot> {
        Arc::new(LogSnapshot(self.client.diagnostics_snapshot()))
    }

    pub fn diagnostics(&self) -> String {
        self.client.diagnostics()
    }

    /// Move the unique consumer to the host exactly once. The host releases
    /// this handle after stopping its render thread, using music_audio_release.
    pub fn take_output(&self) -> Option<u64> {
        self.output.lock().ok()?.take().map(render::into_handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connected_server_with_unreadable_history_is_distinct_from_an_empty_list() {
        let mut state = Snapshot {
            lidarr_connected: true,
            requests_unavailable: true,
            ..Default::default()
        };
        let failed = AppSnapshot::from(&state);
        state.requests_unavailable = false;
        let healthy = AppSnapshot::from(&state);
        assert!(failed.lidarr_connected && failed.requests_unavailable);
        assert!(healthy.lidarr_connected && !healthy.requests_unavailable);
        assert_eq!(failed.requests.count(), 0);
        assert_eq!(healthy.requests.count(), 0);
    }

    #[test]
    fn discovery_rows_share_history_and_resolve_new_imports_lazily() {
        let item = core::Candidate {
            group: "group".into(),
            ..Default::default()
        };
        let mut state = Snapshot {
            suggestions: vec![core::Suggestion {
                item: item.clone(),
                album: None,
            }]
            .into(),
            requests: vec![core::Request {
                item,
                stage: core::Stage::Indexing,
                album: None,
                detail: None,
                submission_revision: 0,
            }]
            .into(),
            ..Default::default()
        };
        let pending = AppSnapshot::from(&state);
        let row = &mut Arc::make_mut(&mut state.requests)[0];
        row.stage = core::Stage::Ready;
        row.album = Some(core::Album::new(core::AlbumInfo {
            id: "navidrome".into(),
            cover_art: Some("cover".into()),
            ..Default::default()
        }));
        state.art.insert("cover".into(), "preview".into());
        let ready = AppSnapshot::from(&state);
        assert!(std::ptr::eq(
            ready.requests.rows.at(0).unwrap().request.unwrap(),
            ready.suggestions.rows.at(0).unwrap().request.unwrap(),
        ));
        let original = pending.suggestions.at(0).unwrap();
        assert!(original.album_id.is_none());
        assert_eq!(original.stage, Some(core::Stage::Indexing));
        for list in [ready.suggestions, ready.requests] {
            assert_eq!(list.count(), 1);
            assert!(list.at(1).is_none());
            let row = list.at(0).unwrap();
            assert_eq!(row.stage, Some(core::Stage::Ready));
            assert_eq!(row.cover.as_deref(), Some("preview"));
            assert_eq!(row.album_id.as_deref(), Some("navidrome"));
            assert!(!row.retry);
        }
    }

    #[test]
    fn albums_and_playlists_bridge_only_requested_rows() {
        let album = core::Album::new(core::AlbumInfo {
            id: "release".into(),
            cover_art: Some("sleeve".into()),
            ..Default::default()
        });
        let list = core::Playlist {
            id: "mix".into(),
            name: "Mix".into(),
            owner: None,
            readonly: true,
            duration: 80,
            song_count: 1,
            cover_art: Some("sleeve".into()),
        };
        let mut state = Snapshot {
            albums: vec![album.clone(); 1024].into(),
            artist_seeds: vec![album].into(),
            tracks: vec![core::Track::default(); 500].into(),
            ..Default::default()
        };
        state.playlists.items = vec![list; 300].into();
        let before = AppSnapshot::from(&state);
        state.art.insert("sleeve".into(), "art.img".into());
        let after = AppSnapshot::from(&state);
        assert!(Arc::ptr_eq(&before.albums.rows, &after.albums.rows));
        assert!(Arc::ptr_eq(&before.artist_seeds.rows, &state.artist_seeds));
        assert!(Arc::ptr_eq(&before.tracks.rows, &state.tracks));
        assert!(Arc::ptr_eq(
            &before.playlists.items.rows,
            &state.playlists.items
        ));
        assert!(before.albums.at(1_023).unwrap().cover.is_none());
        assert!(after.albums.at(1_024).is_none());
        let item = after.playlists.items.at(299).unwrap();
        assert!(item.read_only);
        assert_eq!(item.cover.as_deref(), Some("art.img"));
        assert_eq!(item.cover, after.artist_seeds.at(0).unwrap().cover);
        assert!(after.playlists.items.at(u32::MAX).is_none());
    }

    #[test]
    fn large_queue_and_playlist_rows_share_their_snapshot_across_updates() {
        let song = core::Track::new(core::TrackInfo {
            id: "repeat".into(),
            album_id: Some("album/1".into()),
            cover_art: Some("sleeve".into()),
            ..Default::default()
        });
        let mut state = Snapshot {
            queue: vec![song; 1_230].into(),
            current: Some(1_229),
            ..Default::default()
        };
        state.playlists.tracks = state.queue.clone();
        state.results = vec![state.queue[0].clone()].into();
        state.playlists.current = state.current;
        let before = AppSnapshot::from(&state);
        assert!(Arc::ptr_eq(&before.queue.rows, &state.queue));
        assert!(Arc::ptr_eq(&before.results.rows, &state.results));
        assert!(Arc::ptr_eq(
            &before.playlists.tracks.rows,
            &state.playlists.tracks
        ));
        assert_eq!(before.playlists.current, Some(1_229));
        assert_eq!(before.playlists.tracks.count(), 1_230);
        assert!(before.playlists.tracks.at(1_230).is_none());
        assert!(before.queue.at(u32::MAX).is_none());

        state.art.insert("sleeve".into(), "cached.jpg".into());
        state.playlists.tracks = Arc::default();
        state.playlists.current = None;
        let after = AppSnapshot::from(&state);
        assert!(Arc::ptr_eq(&before.queue.rows, &after.queue.rows));
        assert_eq!(after.playlists.tracks.count(), 0);
        assert!(before.playlists.tracks.at(1_229).unwrap().cover.is_none());
        assert!(before.results.at(0).unwrap().cover.is_none());
        assert_eq!(
            after.results.at(0).unwrap().cover.as_deref(),
            Some("cached.jpg")
        );
        let current = after.now_playing.unwrap();
        assert_eq!(after.current_album_id.as_deref(), Some("album/1"));
        assert_eq!(current.id, after.queue.at(1_229).unwrap().id);
        assert_eq!(current.cover.as_deref(), Some("cached.jpg"));
    }
}
