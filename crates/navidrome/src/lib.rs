//! A Navidrome connection is scoped to one server and one set of credentials.
mod playlists;
mod stream;
pub use playlists::{Playlist, PlaylistContents, PlaylistEdit, PlaylistError};
pub use stream::{Stream, StreamEvent, StreamGuard};

use md5::{Digest, Md5};
use music_http::{self as http, Error};
use rand::Rng;
use reqwest::RequestBuilder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

#[derive(Clone, Serialize, Deserialize)]
pub enum Credentials {
    Password { username: String, password: String },
    ApiKey(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub music_brainz_id: Option<String>,
    pub cover_art: Option<String>,
    pub year: Option<u32>,
    pub song_count: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub cover_art: Option<String>,
    pub duration: u32,
    pub track: Option<u32>,
    pub disc_number: Option<u32>,
    pub suffix: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Search {
    #[serde(rename = "album")]
    pub albums: Vec<Album>,
    #[serde(rename = "song")]
    pub tracks: Vec<Track>,
}

#[derive(Default, Clone, Copy)]
pub struct Capabilities {
    pub api_key: bool,
    pub transcode_offset: bool,
    pub form_post: bool,
}

#[derive(Clone)]
pub struct Navidrome {
    base: Url,
    client: reqwest::Client,
    credentials: Credentials,
    pub capabilities: Capabilities,
}

impl Navidrome {
    pub async fn connect(server: &str, credentials: Credentials) -> Result<Self, Error> {
        let mut instance = Self {
            base: http::base_url(server)?
                .join("rest/")
                .map_err(|_| Error::Address)?,
            client: http::client()?,
            credentials,
            capabilities: Capabilities::default(),
        };
        // Probe is optional. Older Subsonic servers may not expose the endpoint.
        let probe = instance
            .client
            .get(instance.endpoint("getOpenSubsonicExtensions")?)
            .query(&[("f", "json"), ("c", "UnnamedMusic"), ("v", "1.16.1")]);
        if let Ok(response) = Self::envelope(probe).await
            && let Some(extensions) = response["openSubsonicExtensions"].as_array()
        {
            let has = |name: &str| extensions.iter().any(|ext| ext["name"] == name);
            instance.capabilities = Capabilities {
                api_key: has("apiKeyAuthentication"),
                transcode_offset: has("transcodeOffset"),
                form_post: has("formPost"),
            };
        }
        instance.call("ping", &[]).await?;
        Ok(instance)
    }

    fn endpoint(&self, method: &str) -> Result<Url, Error> {
        self.base.join(method).map_err(|_| Error::Address)
    }

    fn request(
        &self,
        method: &str,
        args: &[(&str, &str)],
        stream: bool,
    ) -> Result<RequestBuilder, Error> {
        let mut params = vec![("v", "1.16.1"), ("c", "UnnamedMusic"), ("f", "json")];
        let (salt, token);
        match &self.credentials {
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
            self.client.post(url).form(&params)
        } else {
            self.client.get(url).query(&params)
        })
    }

    async fn envelope(request: RequestBuilder) -> Result<Value, Error> {
        let mut response: Value = http::json(request).await?;
        let data = response
            .get_mut("subsonic-response")
            .ok_or(Error::Response)?
            .take();
        match data["status"].as_str() {
            Some("ok") => Ok(data),
            Some("failed") if matches!(data["error"]["code"].as_u64(), Some(40..=44 | 50)) => {
                Err(Error::Unauthorized)
            }
            _ => Err(Error::Response),
        }
    }

    async fn call(&self, method: &str, args: &[(&str, &str)]) -> Result<Value, Error> {
        Self::envelope(self.request(method, args, false)?).await
    }

    pub async fn recent(&self, offset: usize) -> Result<Vec<Album>, Error> {
        let mut data = self
            .call(
                "getAlbumList2",
                &[
                    ("type", "newest"),
                    ("size", "60"),
                    ("offset", &offset.to_string()),
                ],
            )
            .await?;
        if data["albumList2"]["album"].is_null() {
            return Ok(Vec::new());
        }
        serde_json::from_value(data["albumList2"]["album"].take()).map_err(|_| Error::Response)
    }

    pub async fn tracks(&self, id: &str) -> Result<Vec<Track>, Error> {
        let mut data = self.call("getAlbum", &[("id", id)]).await?;
        if data["album"]["song"].is_null() {
            return Ok(Vec::new());
        }
        serde_json::from_value(data["album"]["song"].take()).map_err(|_| Error::Response)
    }

    pub async fn search(&self, query: &str) -> Result<Search, Error> {
        let mut data = self
            .call(
                "search3",
                &[
                    ("query", query),
                    ("albumCount", "60"),
                    ("songCount", "60"),
                    ("artistCount", "0"),
                ],
            )
            .await?;
        if data["searchResult3"].is_null() {
            return Ok(Search::default());
        }
        serde_json::from_value(data["searchResult3"].take()).map_err(|_| Error::Response)
    }

    pub async fn cover(&self, id: &str) -> Result<Vec<u8>, Error> {
        let request = self.request("getCoverArt", &[("id", id), ("size", "420")], false)?;
        let data = http::bytes(request, 4 * 1024 * 1024).await?;
        if data.starts_with(&[0xff, 0xd8])
            || data.starts_with(b"\x89PNG")
            || data.get(8..12) == Some(b"WEBP")
        {
            Ok(data)
        } else {
            Err(Error::Response)
        }
    }
}
