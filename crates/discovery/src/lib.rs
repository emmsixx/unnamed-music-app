//! Discovery is explicit. Only a submitted search or an artist chosen by the
//! listener is sent to the external catalog. Never upload listening history.
use music_http::{self as http, Error};
use music_lidarr::{Candidate, Lidarr};
use music_navidrome::Album;
use serde::Deserialize;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::Mutex, time::Instant};
use url::Url;

#[derive(Deserialize)]
struct Results {
    #[serde(rename = "release-groups")]
    groups: Vec<Group>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Group {
    id: String,
    title: String,
    artist_credit: Option<Vec<Credit>>,
    first_release_date: Option<String>,
}
#[derive(Deserialize)]
struct Credit {
    artist: Option<Artist>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Artist {
    id: String,
    name: String,
}

struct Cache {
    earliest: Instant,
    entries: VecDeque<(String, Instant, Vec<Candidate>)>,
}

#[derive(Clone)]
pub struct Catalog {
    client: reqwest::Client,
    endpoint: Url,
    cache: Arc<Mutex<Cache>>,
}

#[derive(Default)]
pub struct SearchReport {
    items: Vec<Candidate>,
    pub musicbrainz_error: Option<Error>,
    pub lidarr_error: Option<music_lidarr::Error>,
}

impl SearchReport {
    pub fn into_result(self) -> Result<Vec<Candidate>, Error> {
        // A failed catalog and an empty (or unrelated) Lidarr response do
        // not establish that the album is missing from the catalog.
        if self.items.is_empty()
            && let Some(error) = self.musicbrainz_error
        {
            return Err(error);
        }
        Ok(self.items)
    }
}

impl Catalog {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            client: http::client()?,
            endpoint: Url::parse("https://musicbrainz.org/ws/2/release-group/").expect("fixed URL"),
            cache: Arc::new(Mutex::new(Cache {
                earliest: Instant::now(),
                entries: VecDeque::new(),
            })),
        })
    }

    async fn brainz(&self, query: &str, artist_only: bool) -> Result<Vec<Candidate>, Error> {
        let clean = query.replace(['"', '\\'], " ");
        let statement = if artist_only {
            format!(
                r#"artist:"{clean}" AND status:official AND (primarytype:album OR primarytype:ep)"#
            )
        } else {
            // Strip Lucene syntax from arbitrary input. Searching for an artist
            // should yield their albums even if the title does not match.
            let words = clean
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            if words.is_empty() {
                return Ok(vec![]);
            }
            let q = words.join(" ");
            format!("releasegroup:({q}) OR artist:({q})")
        };
        let mut cache = self.cache.lock().await;
        if let Some((_, _, results)) = cache
            .entries
            .iter()
            .find(|(key, time, _)| *key == statement && time.elapsed() < Duration::from_secs(900))
        {
            return Ok(results.clone());
        }
        tokio::time::sleep_until(cache.earliest).await;
        cache.earliest = Instant::now() + Duration::from_millis(1100);
        let req = self
            .client
            .get(self.endpoint.clone())
            .header(
                reqwest::header::USER_AGENT,
                concat!(
                    "UnnamedMusic/",
                    env!("CARGO_PKG_VERSION"),
                    " (https://github.com/emmsixx/unnamed-music-app)"
                ),
            )
            .query(&[("fmt", "json"), ("query", &statement), ("limit", "40")]);
        let payload: Results = http::json(req).await?;
        let had_groups = !payload.groups.is_empty();
        let results: Vec<_> = payload
            .groups
            .into_iter()
            .filter_map(|group| {
                let credit = group.artist_credit?.into_iter().next()?.artist?;
                if [&group.id, &group.title, &credit.id, &credit.name]
                    .iter()
                    .any(|v| v.trim().is_empty())
                {
                    return None;
                }
                Some(Candidate {
                    group: group.id,
                    title: group.title,
                    artist: credit.name,
                    artist_id: credit.id,
                    year: group
                        .first_release_date
                        .and_then(|d| d.get(..4)?.parse().ok()),
                    editions: vec![],
                })
            })
            .collect();
        if had_groups && results.is_empty() {
            return Err(Error::Response);
        }
        cache
            .entries
            .push_front((statement, Instant::now(), results.clone()));
        cache.entries.truncate(20);
        Ok(results)
    }

    /// Lidarr already knows the release identifiers for many editions.
    /// Keep those records when both providers have the same release group.
    pub async fn search(
        &self,
        lidarr: Option<&Lidarr>,
        query: &str,
        artist_only: bool,
    ) -> SearchReport {
        if query.trim().is_empty() {
            return SearchReport::default();
        }
        let (external, server) = tokio::join!(
            tokio::time::timeout(Duration::from_secs(8), self.brainz(query, artist_only)),
            async {
                match lidarr {
                    Some(lid) => tokio::time::timeout(Duration::from_secs(10), lid.lookup(query))
                        .await
                        .unwrap_or(Err(music_lidarr::Error::Http(Error::Timeout))),
                    None => Ok(vec![]),
                }
            }
        );
        let external = external
            .map_err(|_| Error::Timeout)
            .and_then(|result| result);
        let musicbrainz_error = external.as_ref().err().copied();
        let lidarr_error = server.as_ref().err().copied();
        let mut groups = HashSet::new();
        let mut items: Vec<_> = server
            .unwrap_or_default()
            .into_iter()
            .chain(external.unwrap_or_default())
            .filter(|item| !artist_only || normalize(&item.artist) == normalize(query))
            .filter(|item| groups.insert(item.group.clone()))
            .collect();
        if artist_only {
            items.sort_by_key(|item| std::cmp::Reverse(item.year));
        }
        items.truncate(60);
        SearchReport {
            items,
            musicbrainz_error,
            lidarr_error,
        }
    }
}

/// Pick distinct artists from recent additions without submitting the library
/// to a catalog. Only an explicit tap performs a lookup for more releases.
pub fn artist_seeds(recent: &[Album]) -> Vec<Album> {
    let mut seen = HashSet::new();
    recent
        .iter()
        .filter(|album| !album.artist.trim().is_empty() && seen.insert(normalize(&album.artist)))
        .take(8)
        .cloned()
        .collect()
}

fn normalize(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A release group and a tagged edition usually have different MBIDs. Only
/// fall back to metadata if the result is unique and no known ID contradicts it.
pub fn match_album<'a>(item: &Candidate, albums: &'a [Album]) -> Option<&'a Album> {
    if let Some(found) = albums.iter().find(|a| {
        a.music_brainz_id
            .as_ref()
            .is_some_and(|id| !id.is_empty() && (*id == item.group || item.editions.contains(id)))
    }) {
        return Some(found);
    }
    let mut matches = albums.iter().filter(|a| {
        (item.editions.is_empty() || a.music_brainz_id.as_ref().is_none_or(String::is_empty))
            && normalize(&a.artist) == normalize(&item.artist)
            && normalize(&a.name) == normalize(&item.title)
            && !matches!((item.year,a.year), (Some(x),Some(y)) if x!=y && x>0 && y>0)
    });
    let album = matches.next()?;
    matches.next().is_none().then_some(album)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};

    #[test]
    fn recent_seeds_are_distinct_and_follow_library_order() {
        let recent = [" First ", "Second", "", "FIRST"].map(|artist| Album {
            artist: artist.into(),
            ..Default::default()
        });
        assert_eq!(artist_seeds(&recent), recent[..2]);
    }

    #[test]
    fn edition_ids_beat_text_and_ambiguous_titles_remain_unmatched() {
        let mut candidate = Candidate {
            group: "group".into(),
            artist: "Artist".into(),
            title: "Title".into(),
            ..Default::default()
        };
        let mut album = Album {
            id: "1".into(),
            artist: " artist ".into(),
            name: "title".into(),
            ..Default::default()
        };
        assert!(match_album(&candidate, &[album.clone(), album.clone()]).is_none());
        assert!(match_album(&candidate, std::slice::from_ref(&album)).is_some());
        album.music_brainz_id = Some("release".into());
        candidate.editions.push("other".into());
        assert!(match_album(&candidate, std::slice::from_ref(&album)).is_none());
        candidate.editions.push("release".into());
        album.name = "Title (Expanded)".into();
        assert!(match_album(&candidate, &[album]).is_some());
    }

    #[tokio::test]
    async fn catalog_outage_preserves_lidarr_results_but_never_claims_an_empty_search() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/catalog"))
            .respond_with(ResponseTemplate::new(503))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/rootfolder"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"path":"/music","defaultQualityProfileId":1,"defaultMetadataProfileId":1}
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/album/lookup"))
            .and(query_param("term", "First"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                    "foreignAlbumId":"group", "title":"First",
                    "artist":{"foreignArtistId":"artist","artistName":"Example"}
                }])),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/album/lookup"))
            .and(query_param("term", "Second"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .expect(1)
            .mount(&server)
            .await;
        let mut catalog = Catalog::new().unwrap();
        catalog.endpoint = Url::parse(&format!("{}/catalog", server.uri())).unwrap();
        let lidarr = Lidarr::connect(&server.uri(), "fixture", "").await.unwrap();
        let report = catalog.search(Some(&lidarr), "First", false).await;
        assert_eq!(report.musicbrainz_error, Some(Error::Status(503)));
        assert!(report.lidarr_error.is_none());
        let items = report.into_result().unwrap();
        assert_eq!(items[0].group, "group");
        assert_eq!(
            catalog
                .search(Some(&lidarr), "Second", false)
                .await
                .into_result(),
            Err(Error::Status(503))
        );
    }

    #[tokio::test]
    async fn browse_works_without_lidarr_and_reuses_catalog_cache() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(query_param("query", r#"artist:"Artist" AND status:official AND (primarytype:album OR primarytype:ep)"#)).respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"release-groups":[
                {"id":"missing-credit","title":"Incomplete"},
                {"id":"group","title":"A","first-release-date":"2020-10-02","artist-credit":[{"artist":{"id":"artist","name":"Artist"}}]}
            ]}))).expect(1).mount(&server).await;
        let mut catalog = Catalog::new().unwrap();
        catalog.endpoint = Url::parse(&server.uri()).unwrap();
        for _ in 0..2 {
            let items = catalog
                .search(None, "Artist", true)
                .await
                .into_result()
                .unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].year, Some(2020));
        }
    }
}
