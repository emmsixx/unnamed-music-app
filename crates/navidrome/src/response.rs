//! Decode collections in one pass. A large playlist can contain far more
//! per-track metadata than we display, especially on OpenSubsonic servers.
use super::{Album, Search, Track};
use music_http::{self as http, Error};
use reqwest::RequestBuilder;
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeOwned, IgnoredAny, MapAccess, Visitor, value::MapAccessDeserializer},
};
use std::{fmt, marker::PhantomData};

#[derive(Deserialize)]
#[serde(transparent, bound(deserialize = "T: Deserialize<'de>"))]
struct Item<T>(#[serde(deserialize_with = "map")] T);

#[derive(Deserialize)]
#[serde(bound(deserialize = "S: Deserialize<'de>"))]
struct Envelope<S> {
    #[serde(rename = "subsonic-response", deserialize_with = "map")]
    response: Response<S>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound(deserialize = "S: Deserialize<'de>"))]
pub(super) struct Response<S = Search> {
    status: String,
    error: Option<Failure>,
    #[serde(default, deserialize_with = "release")]
    pub server_version: Option<String>,
    pub open_subsonic_extensions: Option<Vec<Extension>>,
    #[serde(default, deserialize_with = "object")]
    pub album_list2: Option<Albums>,
    #[serde(default, deserialize_with = "object")]
    pub album: Option<Songs>,
    #[serde(default, deserialize_with = "object")]
    pub song: Option<Song>,
    #[serde(default, deserialize_with = "object")]
    pub search_result3: Option<S>,
    #[serde(default, deserialize_with = "object")]
    pub playlists: Option<Lists>,
    #[serde(default, deserialize_with = "object")]
    pub playlist: Option<List<Rows<Track>>>,
}

pub(super) async fn read<S: DeserializeOwned + Send + 'static>(
    request: RequestBuilder,
) -> Result<Response<S>, Error> {
    read_with_budget(request, &mut http::JsonBudget::default()).await
}

pub(super) async fn read_with_budget<S: DeserializeOwned + Send + 'static>(
    request: RequestBuilder,
    budget: &mut http::JsonBudget,
) -> Result<Response<S>, Error> {
    let Item(envelope) = budget.read::<Item<Envelope<S>>>(request).await?;
    let data = envelope.response;
    match data.status.as_str() {
        "ok" if data.error.is_none() => Ok(data),
        // Only Subsonic's explicit missing-item response is evidence that a
        // saved ID vanished. A proxy 404 or malformed reply is inconclusive.
        "failed" => match data.error.map(|e| e.code) {
            Some(40..=44 | 50) => Err(Error::Unauthorized),
            Some(70) => Err(Error::NotFound),
            _ => Err(Error::Response),
        },
        _ => Err(Error::Response),
    }
}

#[derive(Deserialize)]
struct Failure {
    code: u64,
}

#[derive(Deserialize)]
pub(super) struct Extension {
    pub name: String,
}

#[derive(Deserialize)]
pub(super) struct Albums {
    pub album: Option<Rows<Album>>,
}

#[derive(Deserialize)]
pub(super) struct Songs {
    #[serde(default, deserialize_with = "present")]
    pub id: Option<String>,
    #[serde(rename = "coverArt")]
    pub cover_art: Option<std::sync::Arc<str>>,
    pub song: Option<Rows<Track>>,
}

// getSong is evidence for a possible write. Unlike cached track metadata,
// it must identify a file and distinguish an omitted star from a bad value.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Song {
    pub id: String,
    pub is_dir: bool,
    pub title: String,
    #[serde(default, deserialize_with = "present")]
    pub starred: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Lists {
    pub playlist: Option<Rows<List<IgnoredAny>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct List<E> {
    pub id: String,
    pub name: String,
    pub owner: Option<String>,
    pub cover_art: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub song_count: Option<u32>,
    #[serde(default)]
    pub duration: u32,
    #[serde(default, alias = "readOnly", deserialize_with = "present")]
    pub readonly: Option<bool>,
    pub entry: Option<E>,
}

// Shown in Settings and nothing else. An odd value is dropped instead of
// failing the reply that carries it.
fn release<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Text(String),
        Other(IgnoredAny),
    }
    let Value::Text(text) = Value::deserialize(d)? else {
        return Ok(None);
    };
    // Navidrome adds the commit in brackets.
    Ok(text
        .split_whitespace()
        .next()
        .filter(|name| name.len() <= 32 && name.chars().all(|c| c.is_ascii_graphic()))
        .map(str::to_owned))
}

// A server may omit these fields. An explicit null or wrong type must
// not turn a malformed permission or count into an editable playlist.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// Serde also accepts positional arrays for structs. In particular, []
// must not masquerade as an empty search or playlist and allow a write.
fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    map(d).map(Some)
}

fn map<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    struct Object<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a Subsonic result object")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    d.deserialize_map(Object(PhantomData))
}

#[derive(Deserialize)]
#[serde(transparent, bound(deserialize = "T: Deserialize<'de>"))]
pub(super) struct Rows<T>(#[serde(deserialize_with = "rows")] pub Vec<T>);

impl<T> Rows<T> {
    pub fn or_empty(items: Option<Self>) -> Vec<T> {
        items.map_or_else(Vec::new, |rows| rows.0)
    }
}

pub(super) fn rows<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    let items = Vec::<Item<T>>::deserialize(d)?;
    Ok(items.into_iter().map(|item| item.0).collect())
}
