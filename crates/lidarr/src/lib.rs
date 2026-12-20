//! Lidarr API v1. Keep album mutations here and narrow their scope even when
//! the server's default artist monitoring policy is "all".
use music_http::{self as http, Error as HttpError};
use reqwest::{Method, RequestBuilder, header::HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

#[derive(Debug, Clone, Copy, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error("Set a default quality and metadata profile on the Lidarr root folder.")]
    Profiles,
    #[error(
        "Enter a matching Lidarr root folder. Only a single configured root can be selected automatically."
    )]
    Root,
    #[error(
        "Lidarr could not resolve this MusicBrainz release group. Check the metadata service and profile."
    )]
    Lookup,
    #[error("The request could not be confirmed. Check Lidarr before retrying.")]
    Unconfirmed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub group: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub year: Option<u32>,
    pub editions: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Stage {
    Requesting,
    Searching,
    Downloading,
    Importing,
    Indexing,
    Ready,
    Attention,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Requesting => "Requesting",
            Self::Searching => "Searching",
            Self::Downloading => "Downloading",
            Self::Importing => "Importing",
            Self::Indexing => "Waiting for Navidrome",
            Self::Ready => "Ready",
            Self::Attention => "Needs attention",
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    path: String,
    default_quality_profile_id: u64,
    default_metadata_profile_id: u64,
}

#[derive(Clone)]
pub struct Lidarr {
    base: Url,
    key: HeaderValue,
    client: reqwest::Client,
    root: Root,
}

fn candidate(album: &Value) -> Option<Candidate> {
    let artist = &album["artist"];
    let group = album["foreignAlbumId"].as_str()?.to_owned();
    let artist_id = artist["foreignArtistId"].as_str()?.to_owned();
    if group.is_empty() || artist_id.is_empty() {
        return None;
    }
    Some(Candidate {
        group,
        artist_id,
        title: album["title"].as_str()?.to_owned(),
        artist: artist["artistName"].as_str()?.to_owned(),
        year: album["releaseDate"]
            .as_str()
            .and_then(|s| s.get(..4))
            .and_then(|s| s.parse().ok()),
        editions: editions(album),
    })
}

fn editions(album: &Value) -> Vec<String> {
    album["releases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["foreignReleaseId"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn has_files(album: &Value) -> bool {
    album["statistics"]["trackFileCount"]
        .as_u64()
        .unwrap_or_default()
        > 0
}

impl Lidarr {
    pub async fn connect(server: &str, api_key: &str, root_path: &str) -> Result<Self, Error> {
        let base = http::base_url(server)?
            .join("api/v1/")
            .map_err(|_| HttpError::Address)?;
        let mut key = HeaderValue::from_str(api_key.trim()).map_err(|_| HttpError::Unauthorized)?;
        key.set_sensitive(true);
        if key.is_empty() {
            return Err(HttpError::Unauthorized.into());
        }
        let client = http::client()?;
        let roots: Vec<Root> = http::json(
            client
                .get(base.join("rootfolder").map_err(|_| HttpError::Address)?)
                .header("X-Api-Key", key.clone()),
        )
        .await?;
        let mut candidates = roots
            .into_iter()
            .filter(|r| root_path.trim().is_empty() || r.path == root_path.trim());
        let root = candidates.next().ok_or(Error::Root)?;
        if candidates.next().is_some() {
            return Err(Error::Root);
        }
        if root.default_quality_profile_id == 0 || root.default_metadata_profile_id == 0 {
            return Err(Error::Profiles);
        }
        Ok(Self {
            base,
            key,
            client,
            root,
        })
    }

    fn endpoint(&self, method: Method, name: &str) -> RequestBuilder {
        let url = self.base.join(name).expect("constant API endpoint");
        self.client
            .request(method, url)
            .header("X-Api-Key", self.key.clone())
    }

    async fn lookup_raw(&self, term: &str) -> Result<Vec<Value>, Error> {
        Ok(http::json(
            self.endpoint(Method::GET, "album/lookup")
                .query(&[("term", term)]),
        )
        .await?)
    }

    pub async fn lookup(&self, term: &str) -> Result<Vec<Candidate>, Error> {
        Ok(self
            .lookup_raw(term)
            .await?
            .iter()
            .filter_map(candidate)
            .take(40)
            .collect())
    }

    async fn existing(&self, group: &str) -> Result<Option<Value>, Error> {
        let albums: Vec<Value> = http::json(
            self.endpoint(Method::GET, "album")
                .query(&[("foreignAlbumId", group)]),
        )
        .await?;
        Ok(albums.into_iter().find(|a| a["foreignAlbumId"] == group))
    }

    async fn queue(&self, id: u64) -> Result<Option<Stage>, Error> {
        let queue: Vec<Value> = http::json(
            self.endpoint(Method::GET, "queue/details")
                .query(&[("albumIds", id)]),
        )
        .await?;
        Ok(queue
            .iter()
            .find(|row| row["albumId"] == id || row["album"]["id"] == id)
            .map(|item| {
                let state = item["trackedDownloadState"].as_str().unwrap_or_default();
                if item["trackedDownloadStatus"] == "error"
                    || matches!(state, "failed" | "importBlocked" | "importFailed")
                {
                    Stage::Attention
                } else if matches!(state, "importing" | "importPending" | "imported")
                    || item["status"] == "completed"
                {
                    Stage::Importing
                } else {
                    Stage::Downloading
                }
            }))
    }

    /// Reconcile before every user-initiated write, including a retry after a timeout.
    /// A network failure after POST never causes an automatic second POST.
    pub async fn request(&self, item: &Candidate) -> Result<Stage, Error> {
        if let Some(album) = self.existing(&item.group).await? {
            let id = album["id"]
                .as_u64()
                .filter(|i| *i > 0)
                .ok_or(Error::Lookup)?;
            if has_files(&album) {
                return Ok(Stage::Indexing);
            }
            if let Some(stage) = self.queue(id).await? {
                return Ok(stage);
            }
            if album["monitored"] != true {
                http::bytes(
                    self.endpoint(Method::PUT, "album/monitor")
                        .json(&json!({"albumIds":[id],"monitored":true})),
                    4 * 1024 * 1024,
                )
                .await?;
            }
            http::bytes(
                self.endpoint(Method::POST, "command")
                    .json(&json!({"name":"AlbumSearch","albumIds":[id]})),
                1024 * 1024,
            )
            .await
            .map_err(|_| Error::Unconfirmed)?;
            return Ok(Stage::Searching);
        }

        // Preserve metadata from the exact lookup. Never trust a fuzzy first hit.
        let mut album = self
            .lookup_raw(&format!("lidarr:{}", item.group))
            .await?
            .into_iter()
            .find(|a| {
                a["foreignAlbumId"] == item.group
                    && a["artist"]["foreignArtistId"] == item.artist_id
            })
            .ok_or(Error::Lookup)?;
        let artists: Vec<Value> = http::json(
            self.endpoint(Method::GET, "artist")
                .query(&[("mbId", &item.artist_id)]),
        )
        .await?;
        if let Some(existing) = artists
            .into_iter()
            .find(|a| a["foreignArtistId"] == item.artist_id)
        {
            album["artist"] = existing;
        } else {
            let artist = &mut album["artist"];
            artist["id"] = json!(0);
            artist["path"] = Value::Null;
            artist["qualityProfileId"] = json!(self.root.default_quality_profile_id);
            artist["metadataProfileId"] = json!(self.root.default_metadata_profile_id);
            artist["rootFolderPath"] = json!(self.root.path);
            artist["monitored"] = json!(true);
            artist["monitorNewItems"] = json!("none");
            artist["addOptions"] = json!({
                "monitor":"unknown", "albumsToMonitor":[item.group],
                "monitored":true, "searchForMissingAlbums":false
            });
        }
        album["monitored"] = json!(true);
        album["anyReleaseOk"] = json!(true);
        album["addOptions"] = json!({"addType":"manual", "searchForNewAlbum":true});
        let result = http::bytes(
            self.endpoint(Method::POST, "album").json(&album),
            4 * 1024 * 1024,
        )
        .await;
        if result.is_err() && !matches!(self.existing(&item.group).await, Ok(Some(_))) {
            return Err(Error::Unconfirmed);
        }
        Ok(Stage::Searching)
    }

    pub async fn status(&self, item: &mut Candidate) -> Result<Stage, Error> {
        let Some(album) = self.existing(&item.group).await? else {
            return Err(Error::Unconfirmed);
        };
        let ids = editions(&album);
        if !ids.is_empty() {
            item.editions = ids;
        }
        let id = album["id"].as_u64().ok_or(Error::Lookup)?;
        if has_files(&album) {
            return Ok(Stage::Indexing);
        }
        if let Some(state) = self.queue(id).await? {
            return Ok(state);
        }
        let history: Value = http::json(
            self.endpoint(Method::GET, "history")
                .query(&[("albumId", id), ("pageSize", 1), ("page", 1)])
                .query(&[("sortKey", "date"), ("sortDirection", "descending")]),
        )
        .await?;
        Ok(match history["records"][0]["eventType"].as_str() {
            Some("downloadFailed") => Stage::Attention,
            Some("downloadFolderImported") => Stage::Indexing,
            Some("grabbed") => Stage::Downloading,
            _ => Stage::Searching,
        })
    }
}
