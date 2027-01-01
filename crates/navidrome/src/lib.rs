//! A Navidrome connection is scoped to one server and one set of credentials.
mod artwork;
mod playlists;
mod replay_gain;
mod response;
mod search;
mod stream;
pub use artwork::{COVER_SIZE, MAX_COVER_BYTES, MAX_COVER_EDGE, valid_cover};
pub use playlists::{Playlist, PlaylistContents, PlaylistEdit, PlaylistError};
pub use replay_gain::ReplayGain;
pub use search::SearchCursor;
pub use stream::{
    BufferedAudio, Format, SeekSource, Stream, StreamBuffer, StreamEvent, StreamGuard,
    StreamOpening,
};

use md5::{Digest, Md5};
use music_http::{self as http, Error};
use rand::Rng;
use reqwest::RequestBuilder;
use response::{Response, Rows};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use url::Url;

pub const RECENT_PAGE_SIZE: usize = 60;

#[derive(Clone, Serialize, Deserialize)]
pub enum Credentials {
    Password { username: String, password: String },
    ApiKey(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct AlbumInfo {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub music_brainz_id: Option<String>,
    pub cover_art: Option<Arc<str>>,
    pub year: Option<u32>,
    pub song_count: u32,
}

/// Adding another page or sharing a match with discovery only copies a
/// reference. The album JSON in caches and saved requests stays unchanged.
pub type Album = Arc<AlbumInfo>;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct TrackInfo {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub cover_art: Option<Arc<str>>,
    pub duration: u32,
    pub track: Option<u32>,
    pub disc_number: Option<u32>,
    pub suffix: String,
    /// In kbps. Queues saved by earlier releases don't have it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<u32>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "replay_gain::read"
    )]
    pub replay_gain: Option<ReplayGain>,
}

/// One immutable record can be visible in multiple lists and queue orders.
/// Occurrences are identified by their position, never by this pointer.
pub type Track = Arc<TrackInfo>;

pub struct AlbumContents {
    pub cover_art: Option<Arc<str>>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Search {
    #[serde(rename = "album", deserialize_with = "response::rows")]
    pub albums: Vec<Album>,
    #[serde(rename = "song", deserialize_with = "response::rows")]
    pub tracks: Vec<Track>,
    #[serde(skip)]
    pub next_albums: Option<SearchCursor>,
    #[serde(skip)]
    pub next_songs: Option<SearchCursor>,
}

#[derive(Default, Clone, Copy)]
pub struct Capabilities {
    pub api_key: bool,
    pub transcode_offset: bool,
    pub form_post: bool,
}

// Artwork, playback and browsing share one authenticated session. A
// background task needs only a handle, never another copy of the password.
#[derive(Clone)]
pub struct Navidrome {
    session: Arc<Session>,
    pub capabilities: Capabilities,
    /// The server's own release, when it says so.
    pub version: Option<Arc<str>>,
}

struct Session {
    base: Url,
    client: reqwest::Client,
    credentials: Credentials,
}

impl Navidrome {
    fn new(server: &str, credentials: Credentials) -> Result<Self, Error> {
        Ok(Self {
            session: Arc::new(Session {
                base: http::base_url(server)?
                    .join("rest/")
                    .map_err(|_| Error::Address)?,
                client: http::client()?,
                credentials,
            }),
            capabilities: Capabilities::default(),
            version: None,
        })
    }

    pub async fn connect(server: &str, credentials: Credentials) -> Result<Self, Error> {
        let mut instance = Self::new(server, credentials)?;
        // Probe is optional. Older Subsonic servers may not expose the endpoint.
        let probe = instance
            .session
            .client
            .get(instance.endpoint("getOpenSubsonicExtensions")?)
            .query(&[("f", "json"), ("c", "UnnamedMusic"), ("v", "1.16.1")]);
        if let Ok(response) = response::read::<Search>(probe).await
            && let Some(extensions) = response.open_subsonic_extensions
        {
            let has = |name: &str| extensions.iter().any(|ext| ext.name == name);
            instance.capabilities = Capabilities {
                api_key: has("apiKeyAuthentication"),
                transcode_offset: has("transcodeOffset"),
                form_post: has("formPost"),
            };
        }
        let hello = instance.call("ping", &[]).await?;
        instance.version = hello.server_version.map(Arc::from);
        Ok(instance)
    }

    /// The validated address without credentials or the API path.
    pub fn address(&self) -> String {
        let base = &self.session.base;
        let path = base.path().trim_end_matches('/');
        let path = path.strip_suffix("/rest").unwrap_or(path);
        let host = base.host_str().unwrap_or_default();
        let port = base
            .port()
            .map_or_else(String::new, |port| format!(":{port}"));
        format!("{}://{host}{port}{path}", base.scheme())
    }

    /// Count one play, dated by when it began. The server adds to its total
    /// on every call, so an uncertain reply must never be sent again.
    pub async fn report_play(&self, id: &str, began_ms: u64) -> Result<(), Error> {
        self.call(
            "scrobble",
            &[
                ("id", id),
                ("time", &began_ms.to_string()),
                ("submission", "true"),
            ],
        )
        .await?;
        Ok(())
    }

    fn endpoint(&self, method: &str) -> Result<Url, Error> {
        self.session.base.join(method).map_err(|_| Error::Address)
    }

    fn request(
        &self,
        method: &str,
        args: &[(&str, &str)],
        stream: bool,
    ) -> Result<RequestBuilder, Error> {
        let mut params = vec![("v", "1.16.1"), ("c", "UnnamedMusic"), ("f", "json")];
        let (salt, token);
        match &self.session.credentials {
            Credentials::ApiKey(key) => params.push(("apiKey", key.as_str())),
            Credentials::Password { username, password } => {
                // Legacy Subsonic wire format requires a fresh salt for each request.
                salt = format!("{:032x}", rand::rng().random::<u128>());
                let mut hash = Md5::new();
                hash.update(password);
                hash.update(&salt);
                token = format!("{:x}", hash.finalize());
                params.extend([("u", username.as_str()), ("t", &token), ("s", &salt)]);
            }
        }
        params.extend_from_slice(args);
        let url = self.endpoint(method)?;
        Ok(if self.capabilities.form_post && !stream {
            self.session.client.post(url).form(&params)
        } else {
            self.session.client.get(url).query(&params)
        })
    }

    async fn call(&self, method: &str, args: &[(&str, &str)]) -> Result<Response, Error> {
        response::read(self.request(method, args, false)?).await
    }

    pub async fn recent(&self, offset: usize) -> Result<Vec<Album>, Error> {
        let data = self
            .call(
                "getAlbumList2",
                &[
                    ("type", "newest"),
                    ("size", &RECENT_PAGE_SIZE.to_string()),
                    ("offset", &offset.to_string()),
                ],
            )
            .await?;
        let albums = Rows::or_empty(data.album_list2.ok_or(Error::Response)?.album);
        if albums.iter().any(|album| album.id.is_empty()) {
            return Err(Error::Response);
        }
        Ok(albums)
    }

    pub async fn tracks(&self, id: &str) -> Result<Vec<Track>, Error> {
        Ok(self.album_contents(id).await?.tracks)
    }

    pub async fn favorite(&self, id: &str) -> Result<bool, Error> {
        if id.is_empty() {
            return Err(Error::Response);
        }
        let data = self.call("getSong", &[("id", id)]).await?;
        let song = data.song.ok_or(Error::Response)?;
        if song.id != id || song.is_dir || song.title.is_empty() {
            return Err(Error::Response);
        }
        let Some(date) = song.starred else {
            return Ok(false);
        };
        // The RFC 3339 parser accepts any byte between date and time.
        if !matches!(date.as_bytes().get(10), Some(b'T' | b't')) {
            return Err(Error::Response);
        }
        time::OffsetDateTime::parse(&date, &time::format_description::well_known::Rfc3339)
            .map_err(|_| Error::Response)?;
        Ok(true)
    }

    /// Return the actual state, even if Navidrome declined the change.
    /// A lost response may still mean the write succeeded. Never resend it.
    pub async fn set_favorite(&self, id: &str, favorite: bool) -> Result<bool, Error> {
        if id.is_empty() {
            return Err(Error::Response);
        }
        let method = if favorite { "star" } else { "unstar" };
        let _ = self.call(method, &[("id", id)]).await;
        self.favorite(id).await
    }

    pub async fn album_contents(&self, id: &str) -> Result<AlbumContents, Error> {
        let data = self.call("getAlbum", &[("id", id)]).await?;
        let album = data.album.ok_or(Error::Response)?;
        if album.id.is_some_and(|value| value != id) {
            return Err(Error::Response);
        }
        let mut tracks = Rows::or_empty(album.song);
        if tracks.iter().any(|track| {
            track.id.is_empty()
                || track
                    .album_id
                    .as_deref()
                    .is_some_and(|parent| !parent.is_empty() && parent != id)
        }) {
            return Err(Error::Response);
        }
        // The parent is known, even where a song leaves it out.
        for track in tracks
            .iter_mut()
            .filter(|t| t.album_id.as_deref() != Some(id))
        {
            std::sync::Arc::make_mut(track).album_id = Some(id.to_owned());
        }
        Ok(AlbumContents {
            cover_art: album.cover_art.filter(|id| !id.is_empty()),
            tracks,
        })
    }
}
