//! Presentation DTOs only. Commands, authentication, discovery and playback
//! decisions live in music-core. The render ABI is isolated in render.rs.
mod render;

use music_audio::Output;
use music_core::{
    self as core, Client, Command, Connection, Credentials, DeviceEvent, LidarrConnection,
    Snapshot, Transport,
};
use std::sync::{Arc, Mutex};

uniffi::setup_scaffolding!();

#[derive(uniffi::Record)]
pub struct ReleaseView {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub cover: Option<String>,
}

#[derive(uniffi::Record)]
pub struct TrackView {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u32,
    pub number: Option<u32>,
    pub cover: Option<String>,
}

#[derive(uniffi::Record)]
pub struct DiscoveryView {
    pub group: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub album_id: Option<String>,
    pub status: Option<String>,
    pub detail: Option<String>,
    pub retry: bool,
}

#[derive(uniffi::Record)]
pub struct AppSnapshot {
    pub revision: u64,
    pub connected: bool,
    pub connecting: bool,
    pub lidarr_connected: bool,
    pub lidarr_connecting: bool,
    pub error: Option<String>,
    pub busy: bool,
    pub more: bool,
    pub query: String,
    pub albums: Vec<ReleaseView>,
    pub results: Vec<TrackView>,
    pub artist_seeds: Vec<ReleaseView>,
    pub detail: Option<ReleaseView>,
    pub tracks: Vec<TrackView>,
    pub discovering: bool,
    pub discovery_error: Option<String>,
    pub discovery_query: String,
    pub suggestions: Vec<DiscoveryView>,
    pub requests: Vec<DiscoveryView>,
    pub queue: Vec<TrackView>,
    pub current: Option<u32>,
    pub playing: bool,
    pub shuffled: bool,
    pub repeat_mode: RepeatMode,
    pub speed: u16,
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
    Seek { ms: u32 },
    Speed { rate: u16 },
    Library { query: String },
    More,
    Album { id: String },
    CloseAlbum,
    Discover { query: String, by_artist: bool },
    Request { group: String },
    RefreshRequests,
    PlayTrack { id: String },
    Enqueue { id: String },
    PlayQueue { index: u32 },
    DismissError,
    SignOut,
    DisconnectLidarr,
    Foreground { active: bool },
    OutputReady,
    OutputError,
    Interrupted,
    InterruptionEnded,
    HeadphonesDisconnected,
    RouteChanged,
}

impl From<Action> for Command {
    fn from(action: Action) -> Self {
        match action {
            Action::Play => Self::Transport(Transport::Play),
            Action::Pause => Self::Transport(Transport::Pause),
            Action::Toggle => Self::Transport(Transport::Toggle),
            Action::Next => Self::Transport(Transport::Next),
            Action::Previous => Self::Transport(Transport::Previous),
            Action::Shuffle => Self::Transport(Transport::Shuffle),
            Action::Repeat => Self::Transport(Transport::Repeat),
            Action::Seek { ms } => Self::Seek(ms),
            Action::Speed { rate } => Self::Speed(rate),
            Action::Library { query } => Self::Library(query),
            Action::More => Self::More,
            Action::Album { id } => Self::Album(id),
            Action::CloseAlbum => Self::CloseAlbum,
            Action::Discover { query, by_artist } => Self::Discover { query, by_artist },
            Action::Request { group } => Self::Request(group),
            Action::RefreshRequests => Self::RefreshRequests,
            Action::PlayTrack { id } => Self::PlayTrack(id),
            Action::Enqueue { id } => Self::Enqueue(id),
            Action::PlayQueue { index } => Self::PlayQueue(index as usize),
            Action::DismissError => Self::DismissError,
            Action::SignOut => Self::SignOut,
            Action::DisconnectLidarr => Self::DisconnectLidarr,
            Action::Foreground { active } => Self::Foreground(active),
            Action::OutputReady => Self::Device(DeviceEvent::OutputReady),
            Action::OutputError => Self::Device(DeviceEvent::OutputError),
            Action::Interrupted => Self::Device(DeviceEvent::Interrupted),
            Action::InterruptionEnded => Self::Device(DeviceEvent::InterruptionEnded),
            Action::HeadphonesDisconnected => Self::Device(DeviceEvent::HeadphonesDisconnected),
            Action::RouteChanged => Self::Device(DeviceEvent::RouteChanged),
        }
    }
}

impl From<&Snapshot> for AppSnapshot {
    fn from(s: &Snapshot) -> Self {
        let release = |album: &core::Album| ReleaseView {
            id: album.id.clone(),
            title: album.name.clone(),
            artist: album.artist.clone(),
            year: album.year,
            cover: s.artwork(album.cover_art.as_deref()).map(String::from),
        };
        let track = |track: &core::Track| TrackView {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: track.duration,
            number: track.track,
            cover: s.artwork(track.cover_art.as_deref()).map(String::from),
        };
        let discovery = |item: &core::Candidate,
                         album: Option<&core::Album>,
                         request: Option<&core::Request>| DiscoveryView {
            group: item.group.clone(),
            title: item.title.clone(),
            artist: item.artist.clone(),
            year: item.year,
            album_id: album
                .or_else(|| request.and_then(|r| r.album.as_ref()))
                .map(|a| a.id.clone()),
            status: request.map(|r| r.stage.label().into()),
            detail: request.and_then(|r| r.detail.clone()),
            retry: request.is_some_and(|r| r.stage == core::Stage::Attention),
        };
        Self {
            revision: s.revision,
            connected: s.connected,
            connecting: s.connecting,
            lidarr_connected: s.lidarr_connected,
            lidarr_connecting: s.lidarr_connecting,
            error: s.error.clone(),
            busy: s.busy,
            more: s.more,
            query: s.query.clone(),
            albums: s.albums.iter().map(release).collect(),
            results: s.results.iter().map(track).collect(),
            artist_seeds: s.artist_seeds.iter().map(release).collect(),
            detail: s.detail.as_ref().map(release),
            tracks: s.tracks.iter().map(track).collect(),
            discovering: s.discovering,
            discovery_error: s.discovery_error.clone(),
            discovery_query: s.discovery_query.clone(),
            suggestions: s
                .suggestions
                .iter()
                .map(|row| {
                    discovery(
                        &row.item,
                        row.album.as_ref(),
                        s.request_for(&row.item.group),
                    )
                })
                .collect(),
            requests: s
                .requests
                .iter()
                .map(|r| discovery(&r.item, None, Some(r)))
                .collect(),
            queue: s.queue.iter().map(track).collect(),
            current: s.current.map(|i| i as u32),
            playing: s.playing,
            shuffled: s.shuffled,
            repeat_mode: match s.repeat {
                core::Repeat::Off => RepeatMode::Off,
                core::Repeat::All => RepeatMode::All,
                core::Repeat::One => RepeatMode::One,
            },
            speed: s.speed,
        }
    }
}

#[derive(uniffi::Object)]
pub struct MusicSession {
    client: Client,
    output: Mutex<Option<Output>>,
}

#[uniffi::export]
impl MusicSession {
    #[uniffi::constructor]
    pub fn new(data_dir: String, output_rate: u32) -> Arc<Self> {
        let (client, output) = Client::open(data_dir.into(), output_rate.clamp(8000, 384000));
        Arc::new(Self {
            client,
            output: Mutex::new(Some(output)),
        })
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
    pub fn snapshot(&self, after: Option<u64>) -> Option<AppSnapshot> {
        let current = self.client.snapshot();
        (Some(current.revision) != after).then(|| current.as_ref().into())
    }
    pub async fn next_snapshot(&self, after: u64) -> AppSnapshot {
        self.client.next_snapshot(after).await.as_ref().into()
    }
    pub fn position_ms(&self) -> u32 {
        self.client.position_ms()
    }
    pub fn buffering(&self) -> bool {
        self.client.buffering()
    }
    pub fn diagnostics(&self) -> String {
        self.client.diagnostics()
    }

    /// Move the unique consumer to the host exactly once. The host releases
    /// this handle after stopping its render thread, using music_audio_release.
    pub fn take_output(&self) -> Option<u64> {
        self.output
            .lock()
            .ok()?
            .take()
            .map(|out| Box::into_raw(Box::new(out)) as u64)
    }
}
