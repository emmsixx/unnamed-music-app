//! Lidarr API v1. Keep album mutations here and narrow their scope even when
//! the server's default artist monitoring policy is "all".
mod artist;
mod status;
mod submission;

use artist::ArtistRequests;
use music_http::{self as http, Error as HttpError};
use reqwest::{Method, RequestBuilder, header::HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use status::StatusCheck;
use std::sync::Arc;
use url::Url;

/// Keep status reads bounded even when the user has a long request history.
pub const STATUS_BATCH: usize = 4;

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
    #[error("Lidarr is still setting up the artist. Check again after its scan finishes.")]
    ArtistScan,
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
    Monitoring,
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
            Self::Monitoring => "Waiting for release",
            Self::Downloading => "Downloading",
            Self::Importing => "Importing",
            Self::Indexing => "Waiting for Navidrome",
            Self::Ready => "Ready",
            Self::Attention => "Needs attention",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    path: String,
    default_quality_profile_id: u64,
    default_metadata_profile_id: u64,
}

#[derive(Clone)]
pub struct Lidarr {
    session: Arc<Session>,
}

// Acquisition, lookups and status polling must agree on the same root and
// share the same per-artist write lock for the lifetime of this connection.
struct Session {
    base: Url,
    key: HeaderValue,
    client: reqwest::Client,
    root: Root,
    artist_requests: ArtistRequests,
}

fn candidate(album: &Value) -> Option<Candidate> {
    let artist = &album["artist"];
    let group = album["foreignAlbumId"].as_str()?.to_owned();
    let artist_id = artist["foreignArtistId"].as_str()?.to_owned();
    let title = album["title"].as_str()?;
    let name = artist["artistName"].as_str()?;
    if [group.as_str(), artist_id.as_str(), title, name]
        .iter()
        .any(|s| s.trim().is_empty())
    {
        return None;
    }
    Some(Candidate {
        group,
        artist_id,
        title: title.to_owned(),
        artist: name.to_owned(),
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

/// Only an empty response to an ID filter proves absence. Older servers
/// can include other rows, but they must still identify one exact match.
fn filtered_row(rows: Vec<Value>, key: &str, id: &str) -> Result<Option<Value>, Error> {
    if rows.is_empty() {
        return Ok(None);
    }
    let mut matches = rows.into_iter().filter(|row| row[key] == id);
    let row = matches.next().ok_or(Error::Unconfirmed)?;
    if matches.next().is_some() {
        return Err(Error::Unconfirmed);
    }
    Ok(Some(row))
}

#[derive(Clone, Copy)]
struct PendingAlbum {
    id: u64,
    partial: bool,
    monitored: bool,
}

impl PendingAlbum {
    /// A complete album can advance to the Navidrome check without a queue
    /// read. An unmonitored album can have a trackCount equal to just the
    /// files on disk, so prefer the full release's totalTrackCount.
    fn from_album(album: &Value, item: &Candidate) -> Result<Option<Self>, Error> {
        if album["artist"]["foreignArtistId"]
            .as_str()
            .is_some_and(|artist| !artist.is_empty() && artist != item.artist_id)
        {
            return Err(Error::Lookup);
        }
        let id = album["id"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or(Error::Lookup)?;
        let stats = &album["statistics"];
        if !stats.is_null() && !stats.is_object() {
            return Err(HttpError::Response.into());
        }
        let count = |key: &str| match &stats[key] {
            Value::Null => Ok(0),
            n => n.as_u64().ok_or(HttpError::Response),
        };
        let files = count("trackFileCount")?;
        let expected = match count("totalTrackCount")? {
            0 => count("trackCount")?,
            total => total,
        };
        if files > 0 && files >= expected {
            return Ok(None);
        }
        Ok(Some(Self {
            id,
            partial: files > 0,
            monitored: album["monitored"] == true && album["artist"]["monitored"] != false,
        }))
    }

    fn queue_stage(self, queue: &[Value]) -> Option<Stage> {
        let row = queue.iter().find(|row| {
            row["albumId"]
                .as_u64()
                .or_else(|| row["album"]["id"].as_u64())
                == Some(self.id)
        });
        let Some(row) = row else {
            // A partial import with no active work needs inspection. Don't
            // submit another search or present the first track as a full album.
            return self.partial.then_some(Stage::Attention);
        };
        let state = row["trackedDownloadState"].as_str().unwrap_or_default();
        Some(
            if row["trackedDownloadStatus"] == "error"
                || row["status"] == "failed"
                || matches!(
                    state,
                    "failed"
                        | "downloadFailed"
                        | "downloadFailedPending"
                        | "importBlocked"
                        | "importFailed"
                        | "ignored"
                )
            {
                Stage::Attention
            } else if state == "imported" {
                if self.partial {
                    Stage::Attention
                } else {
                    Stage::Indexing
                }
            } else if matches!(state, "importing" | "importPending") || row["status"] == "completed"
            {
                Stage::Importing
            } else {
                Stage::Downloading
            },
        )
    }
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
            session: Arc::new(Session {
                base,
                key,
                client,
                root,
                artist_requests: ArtistRequests::default(),
            }),
        })
    }

    fn endpoint(&self, method: Method, name: &str) -> RequestBuilder {
        let url = self.session.base.join(name).expect("constant API endpoint");
        self.session
            .client
            .request(method, url)
            .header("X-Api-Key", self.session.key.clone())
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
        filtered_row(albums, "foreignAlbumId", group)
    }

    async fn queue(&self, ids: &[u64]) -> Result<Vec<Value>, Error> {
        // With no IDs Lidarr returns the entire queue.
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut request = self
            .endpoint(Method::GET, "queue/details")
            .query(&[("includeAlbum", false)]);
        for id in ids {
            request = request.query(&[("albumIds", id)]);
        }
        Ok(http::json(request).await?)
    }

    async fn pending_album(&self, item: &mut Candidate) -> Result<Option<PendingAlbum>, Error> {
        let Some(album) = self.existing(&item.group).await? else {
            return Err(Error::Unconfirmed);
        };
        let pending = PendingAlbum::from_album(&album, item)?;
        let ids = editions(&album);
        if !ids.is_empty() {
            item.editions = ids;
        }
        Ok(pending)
    }

    async fn history(&self, id: u64) -> Result<Option<Stage>, Error> {
        let history: Value = http::json(
            self.endpoint(Method::GET, "history")
                .query(&[("albumId", id), ("pageSize", 1), ("page", 1)])
                .query(&[("sortKey", "date"), ("sortDirection", "descending")]),
        )
        .await?;
        let records = history["records"].as_array().ok_or(HttpError::Response)?;
        let Some(record) = records.first() else {
            return Ok(None);
        };
        if record["albumId"].as_u64().is_some_and(|value| value != id) {
            return Err(HttpError::Response.into());
        }
        Ok(Some(match record["eventType"].as_str() {
            Some(
                "downloadFailed" | "downloadIgnored" | "albumImportIncomplete" | "trackFileDeleted",
            ) => Stage::Attention,
            Some("trackFileImported") => Stage::Importing,
            Some("downloadImported" | "downloadFolderImported") => Stage::Indexing,
            Some("grabbed") => Stage::Downloading,
            _ => return Ok(None),
        }))
    }

    pub async fn statuses(&self, items: &mut [Candidate]) -> Vec<Result<Stage, Error>> {
        self.status_check().statuses(items).await
    }

    pub async fn status(&self, item: &mut Candidate) -> Result<Stage, Error> {
        self.statuses(std::slice::from_mut(item)).await[0]
    }
}
