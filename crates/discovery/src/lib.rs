//! Discovery is explicit. Only a submitted search or an artist chosen by the
//! listener is sent to the external catalog. Never upload listening history.
use music_http::{self as http, Error};
use music_lidarr::{Candidate, Lidarr};
use music_navidrome::Album;
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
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

/// Distinguish a failed catalog request from a lookup suppressed locally
/// during an existing cooldown. Keep server headers out of the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MusicBrainzError {
    pub cause: Error,
    pub deferred: bool,
    retry_at: Option<Instant>,
}

impl From<Error> for MusicBrainzError {
    fn from(cause: Error) -> Self {
        Self {
            cause,
            deferred: false,
            retry_at: None,
        }
    }
}

impl MusicBrainzError {
    pub fn retry_seconds(self) -> u64 {
        let Some(deadline) = self.retry_at else {
            return 0;
        };
        let delay = deadline.saturating_duration_since(Instant::now());
        delay.as_secs() + u64::from(delay.subsec_nanos() != 0)
    }
}

struct Cache {
    earliest: Instant,
    backoff: Option<(Instant, Error)>,
    entries: VecDeque<(String, Instant, Vec<Candidate>)>,
}

impl Cache {
    fn lookup(&self, statement: &str) -> Option<Result<Vec<Candidate>, MusicBrainzError>> {
        if let Some((_, _, results)) = self
            .entries
            .iter()
            .find(|(key, time, _)| key == statement && time.elapsed() < Duration::from_secs(900))
        {
            return Some(Ok(results.clone()));
        }
        let (until, cause) = self.backoff?;
        (until > Instant::now()).then_some(Err(MusicBrainzError {
            cause,
            deferred: true,
            retry_at: Some(until),
        }))
    }
}

#[derive(Clone)]
pub struct Catalog {
    client: reqwest::Client,
    endpoint: Url,
    cache: Arc<Mutex<Cache>>,
    outgoing: Arc<Mutex<()>>,
}

#[derive(Default)]
pub struct SearchReport {
    items: Vec<Candidate>,
    pub musicbrainz_error: Option<MusicBrainzError>,
    pub lidarr_error: Option<music_lidarr::Error>,
}

impl SearchReport {
    pub fn into_result(self) -> Result<Vec<Candidate>, Error> {
        // A failed catalog and an empty (or unrelated) Lidarr response do
        // not establish that the album is missing from the catalog.
        if self.items.is_empty()
            && let Some(error) = self.musicbrainz_error
        {
            return Err(error.cause);
        }
        Ok(self.items)
    }
}

impl Catalog {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            client: http::client()?,
            endpoint: Url::parse("https://musicbrainz.org/ws/2/release-group/").expect("fixed URL"),
            outgoing: Arc::new(Mutex::new(())),
            cache: Arc::new(Mutex::new(Cache {
                earliest: Instant::now(),
                backoff: None,
                entries: VecDeque::new(),
            })),
        })
    }

    async fn brainz(
        &self,
        query: &str,
        artist_only: bool,
    ) -> Result<Vec<Candidate>, MusicBrainzError> {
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
            // In unquoted Lucene expressions an uppercase AND, OR or NOT
            // would change the query, including in real artist names.
            let q = words.join(" ").to_lowercase();
            format!("releasegroup:({q}) OR artist:({q})")
        };
        if let Some(hit) = self.cache.lock().await.lookup(&statement) {
            return hit;
        }
        // Serialize only uncached work. Recheck after waiting in case the
        // preceding request supplied this result or established a cooldown.
        let _permit = self.outgoing.lock().await;
        let earliest = {
            let mut cache = self.cache.lock().await;
            if let Some(hit) = cache.lookup(&statement) {
                return hit;
            }
            cache.backoff = None;
            cache.earliest
        };
        tokio::time::sleep_until(earliest).await;
        self.cache.lock().await.earliest = Instant::now() + Duration::from_millis(1100);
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
        let payload: Results = match http::json_with_retry_after(req).await {
            Err((err @ Error::Status(429 | 503), hint)) => {
                let fallback = if err == Error::Status(429) { 30 } else { 5 };
                let delay = hint
                    .filter(|d| !d.is_zero())
                    .unwrap_or(Duration::from_secs(fallback));
                let until = Instant::now() + delay;
                self.cache.lock().await.backoff = Some((until, err));
                return Err(MusicBrainzError {
                    cause: err,
                    deferred: false,
                    retry_at: Some(until),
                });
            }
            Err((err, _)) => return Err(err.into()),
            Ok(payload) => payload,
        };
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
            return Err(Error::Response.into());
        }
        let mut cache = self.cache.lock().await;
        cache.entries.retain(|(key, _, _)| *key != statement);
        cache
            .entries
            .push_front((statement, Instant::now(), results.clone()));
        cache.entries.truncate(20);
        Ok(results)
    }

    /// Keep Lidarr's edition identifiers when both sources find the same group.
    /// Let a slower source finish in the background of an already usable search.
    pub async fn search<F: Future<Output = ()>>(
        &self,
        lidarr: Option<&Lidarr>,
        query: &str,
        artist_only: bool,
        show: impl FnOnce(Vec<Candidate>) -> F,
    ) -> SearchReport {
        if query.trim().is_empty() {
            return SearchReport::default();
        }
        let external = async {
            tokio::time::timeout(Duration::from_secs(8), self.brainz(query, artist_only))
                .await
                .unwrap_or_else(|_| Err(Error::Timeout.into()))
        };
        let server = async {
            let Some(lid) = lidarr else {
                return Ok(Vec::new());
            };
            tokio::time::timeout(Duration::from_secs(10), lid.lookup(query))
                .await
                .unwrap_or(Err(music_lidarr::Error::Http(Error::Timeout)))
        };

        let term = normalize(query);
        let order = |items| ranked(items, &term, artist_only);
        tokio::pin!(server, external);
        let (server, external) = tokio::select! {
            result = &mut server => {
                let remaining = finish(external, result.as_deref().ok(), order, show).await;
                (result, remaining)
            }
            result = &mut external => {
                let remaining = finish(server, result.as_deref().ok(), order, show).await;
                (remaining, result)
            }
        };
        let musicbrainz_error = external.as_ref().err().copied();
        let lidarr_error = server.as_ref().err().copied();
        let mut items = server.unwrap_or_default();
        items.extend(external.unwrap_or_default());
        SearchReport {
            items: order(items),
            musicbrainz_error,
            lidarr_error,
        }
    }
}

// A fast pair of replies should cost only one library match and one redraw.
// If the slower response arrives while the preview is waiting for Navidrome,
// drop the preview and use the complete set.
async fn finish<T, F: Future<Output = ()>>(
    remaining: impl Future<Output = T>,
    first: Option<&[Candidate]>,
    order: impl FnOnce(Vec<Candidate>) -> Vec<Candidate>,
    show: impl FnOnce(Vec<Candidate>) -> F,
) -> T {
    let Some(first) = first.filter(|hits| !hits.is_empty()) else {
        return remaining.await;
    };
    tokio::pin!(remaining);
    tokio::select! {
        biased;
        result = &mut remaining => result,
        () = async {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let rows = order(first.to_vec());
            if !rows.is_empty() {
                show(rows).await;
            }
        } => remaining.await,
    }
}

fn ranked(mut items: Vec<Candidate>, term: &str, artist_only: bool) -> Vec<Candidate> {
    let mut groups = HashSet::new();
    items.retain(|item| {
        (!artist_only || normalize(&item.artist) == term) && groups.insert(item.group.clone())
    });
    if artist_only {
        items.sort_by_key(|item| std::cmp::Reverse(item.year));
    } else {
        items.sort_by_cached_key(|item| {
            if normalize(&item.title) == term {
                0
            } else if normalize(&item.artist) == term {
                1
            } else {
                2
            }
        });
    }
    items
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
    let mut out = String::with_capacity(input.len());
    for word in input.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_ascii() {
        out.make_ascii_lowercase();
        out
    } else {
        out.to_lowercase()
    }
}

/// A release group and a tagged edition usually have different MBIDs. Only
/// fall back to metadata if the result is unique and no known ID contradicts it.
pub fn match_album<'a>(item: &Candidate, albums: &'a [Album]) -> Option<&'a Album> {
    match_albums(std::slice::from_ref(item), albums)[0]
}

/// Locate a previously opened album after Navidrome retired its ID. Never
/// trade a known edition for a similar name, or choose between two copies.
pub fn reindexed_album<'a>(old: &Album, hits: &'a [Album]) -> Option<&'a Album> {
    let found = if let Some(id) = old.music_brainz_id.as_deref().filter(|id| !id.is_empty()) {
        let mut exact = hits
            .iter()
            .filter(|a| a.music_brainz_id.as_deref() == Some(id));
        let first = exact.next()?;
        if exact.next().is_some() {
            return None;
        }
        first
    } else {
        if normalize(&old.name).is_empty() || normalize(&old.artist).is_empty() {
            return None;
        }
        let item = Candidate {
            artist: old.artist.clone(),
            title: old.name.clone(),
            year: old.year,
            ..Default::default()
        };
        match_album(&item, hits)?
    };
    (found.id != old.id).then_some(found)
}

/// Index the small set of catalog results and scan the library once. Preserve
/// library order for exact matches and reject ambiguous metadata even when a
/// matching title appears on different pages.
pub fn match_albums<'a>(
    items: &[Candidate],
    albums: impl IntoIterator<Item = &'a Album>,
) -> Vec<Option<&'a Album>> {
    if items.is_empty() {
        return Vec::new();
    }
    #[derive(Default, Clone, Copy)]
    struct Matches<'a> {
        exact: Option<&'a Album>,
        metadata: Option<&'a Album>,
        ambiguous: bool,
    }
    let mut matches = vec![Matches::default(); items.len()];
    let mut ids: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut titles: HashMap<String, HashMap<String, Vec<usize>>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        for id in std::iter::once(&item.group).chain(&item.editions) {
            if !id.is_empty() {
                ids.entry(id).or_default().push(i);
            }
        }
        titles
            .entry(normalize(&item.artist))
            .or_default()
            .entry(normalize(&item.title))
            .or_default()
            .push(i);
    }
    for album in albums {
        let id = album.music_brainz_id.as_deref().filter(|id| !id.is_empty());
        if let Some(indices) = id.and_then(|id| ids.get(id)) {
            for &i in indices {
                matches[i].exact.get_or_insert(album);
            }
        }
        let Some(indices) = titles
            .get(&normalize(&album.artist))
            .and_then(|artist| artist.get(&normalize(&album.name)))
        else {
            continue;
        };
        for &i in indices {
            let item = &items[i];
            if (id.is_some() && !item.editions.is_empty())
                || matches!((item.year, album.year), (Some(x),Some(y)) if x!=y && x>0 && y>0)
            {
                continue;
            }
            let found = &mut matches[i];
            if found.metadata.replace(album).is_some() {
                found.ambiguous = true;
            }
        }
    }
    matches
        .into_iter()
        .map(|found| {
            if found.ambiguous {
                found.exact
            } else {
                found.exact.or(found.metadata)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};

    #[test]
    fn recent_seeds_are_distinct_and_follow_library_order() {
        let recent = [" First ", "Second", "", "FIRST"].map(|artist| {
            Album::new(music_navidrome::AlbumInfo {
                artist: artist.into(),
                ..Default::default()
            })
        });
        assert_eq!(artist_seeds(&recent), recent[..2]);
    }

    #[test]
    fn reindexing_requires_a_unique_match_and_preserves_known_editions() {
        let make = |id: &str, tag: Option<&str>| {
            Album::new(music_navidrome::AlbumInfo {
                id: id.into(),
                name: "Record".into(),
                artist: "Artist".into(),
                year: Some(2019),
                music_brainz_id: tag.map(str::to_owned),
                ..Default::default()
            })
        };
        let old = make("old", Some("edition"));
        assert!(reindexed_album(&old, &[make("new", Some("other"))]).is_none());
        assert!(reindexed_album(&old, &[make("new", None)]).is_none());
        assert!(
            reindexed_album(
                &old,
                &[make("new", Some("edition")), make("copy", Some("edition"))]
            )
            .is_none()
        );
        assert!(reindexed_album(&old, std::slice::from_ref(&old)).is_none());
        let hits = [
            make("other", Some("later")),
            make("rescanned", Some("edition")),
        ];
        assert_eq!(reindexed_album(&old, &hits).unwrap().id, "rescanned");
        let untagged = make("old", None);
        assert!(reindexed_album(&untagged, &hits).is_none());
        assert_eq!(
            reindexed_album(&untagged, &hits[1..]).unwrap().id,
            "rescanned"
        );
        let mut wrong_year = make("different", None);
        Arc::make_mut(&mut wrong_year).year = Some(2021);
        assert!(reindexed_album(&untagged, &[wrong_year]).is_none());
    }

    #[test]
    fn edition_ids_beat_text_and_ambiguous_titles_remain_unmatched() {
        let mut candidate = Candidate {
            group: "group".into(),
            artist: "Artist".into(),
            title: "Title".into(),
            ..Default::default()
        };
        let mut album = Album::new(music_navidrome::AlbumInfo {
            id: "1".into(),
            artist: " artist ".into(),
            name: "title".into(),
            ..Default::default()
        });
        assert!(match_album(&candidate, &[album.clone(), album.clone()]).is_none());
        assert!(match_album(&candidate, std::slice::from_ref(&album)).is_some());
        Arc::make_mut(&mut album).music_brainz_id = Some("release".into());
        candidate.editions.push("other".into());
        assert!(match_album(&candidate, std::slice::from_ref(&album)).is_none());
        candidate.editions.push("release".into());
        Arc::make_mut(&mut album).name = "Title (Expanded)".into();
        assert!(match_album(&candidate, &[album]).is_some());
    }

    #[test]
    fn bulk_matching_preserves_the_exact_edition_and_unique_metadata_rules() {
        let albums = (0..150)
            .map(|i| {
                Album::new(music_navidrome::AlbumInfo {
                    id: format!("album-{i}"),
                    name: format!("  Volume   {} ", i % 7),
                    artist: format!("BJÖRK   {}", i % 4),
                    music_brainz_id: (i % 3 != 1).then(|| format!("tag-{i}")),
                    year: Some(if i % 6 == 0 { 0 } else { 2020 + i % 5 }),
                    ..Default::default()
                })
            })
            .collect::<Vec<_>>();
        let items = (0..60)
            .map(|i| Candidate {
                group: if i % 4 == 1 {
                    format!("tag-{i}")
                } else {
                    format!("group-{i}")
                },
                title: format!("volume {}", i % 7),
                artist: format!("björk {}", i % 4),
                editions: match i % 3 {
                    0 => vec![format!("tag-{}", i + 30), format!("tag-{i}")],
                    1 => vec!["foreign".into()],
                    _ => vec![],
                },
                year: (i % 2 == 0).then_some(2020 + i % 5),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let results = match_albums(&items, &albums);
        assert_eq!(results.len(), items.len());
        assert_eq!(results[0].unwrap().id, "album-0");
        for (item, matched) in items.iter().zip(results) {
            let exact = albums.iter().find(|album| {
                album
                    .music_brainz_id
                    .as_ref()
                    .is_some_and(|id| *id == item.group || item.editions.contains(id))
            });
            let metadata: Vec<_> = albums.iter().filter(|album| {
                (item.editions.is_empty() || album.music_brainz_id.is_none())
                    && normalize(&album.artist) == normalize(&item.artist)
                    && normalize(&album.name) == normalize(&item.title)
                    && !matches!((album.year, item.year), (Some(a), Some(b)) if a > 0 && b > 0 && a != b)
            }).collect();
            let unique = (metadata.len() == 1).then(|| metadata[0]);
            assert_eq!(matched, exact.or(unique), "{}", item.group);
        }
    }

    #[tokio::test]
    async fn a_cached_query_does_not_queue_behind_an_unrelated_network_read() {
        let server = MockServer::start().await;
        let started = Arc::new(tokio::sync::Notify::new());
        let called = started.clone();
        Mock::given(method("GET"))
            .respond_with(move |request: &wiremock::Request| {
                let mut response = ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"release-groups":[]}));
                if request
                    .url
                    .query_pairs()
                    .any(|(k, v)| k == "query" && v.contains("slow"))
                {
                    called.notify_one();
                    response = response.set_delay(Duration::from_secs(5));
                }
                response
            })
            .expect(2)
            .mount(&server)
            .await;
        let mut catalog = Catalog::new().unwrap();
        catalog.endpoint = Url::parse(&server.uri()).unwrap();
        catalog.brainz("Known", false).await.unwrap();
        catalog.cache.lock().await.earliest = Instant::now();
        let other = catalog.clone();
        let slow = tokio::spawn(async move { other.brainz("Slow", false).await });
        tokio::time::timeout(Duration::from_secs(2), started.notified())
            .await
            .unwrap();
        let cached =
            tokio::time::timeout(Duration::from_millis(300), catalog.brainz("Known", false)).await;
        slow.abort();
        let _ = slow.await;
        assert!(cached.unwrap().unwrap().is_empty());
    }

    #[tokio::test]
    async fn server_retry_after_controls_the_shared_search_cooldown() {
        for (status, wait) in [(503, 120), (429, 60)] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(
                    ResponseTemplate::new(status).insert_header("Retry-After", wait.to_string()),
                )
                .expect(1)
                .mount(&server)
                .await;
            let mut catalog = Catalog::new().unwrap();
            catalog.endpoint = Url::parse(&server.uri()).unwrap();
            let before = Instant::now();
            for (term, deferred) in [("A", false), ("B", true)] {
                let report = catalog.search(None, term, false, |_| async {}).await;
                let failure = report.musicbrainz_error.unwrap();
                assert_eq!(failure.deferred, deferred);
                assert!((1..=wait).contains(&failure.retry_seconds()));
                assert_eq!(report.into_result(), Err(Error::Status(status)));
            }
            let (deadline, _) = catalog.cache.lock().await.backoff.unwrap();
            let delay = Duration::from_secs(wait);
            assert!(deadline >= before + delay && deadline <= Instant::now() + delay);
        }
    }

    #[tokio::test]
    async fn rate_limited_search_reuses_known_results_and_resumes_after_backoff() {
        let server = MockServer::start().await;
        Mock::given(query_param(
            "query",
            "releasegroup:(a and b) OR artist:(a and b)",
        ))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"release-groups":[]})),
        )
        .expect(1)
        .mount(&server)
        .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(429))
            .expect(2)
            .mount(&server)
            .await;
        let mut catalog = Catalog::new().unwrap();
        catalog.endpoint = Url::parse(&server.uri()).unwrap();
        assert!(catalog.brainz("A AND B", false).await.unwrap().is_empty());
        catalog.cache.lock().await.earliest = Instant::now();
        for term in ["Next", "More"] {
            assert_eq!(
                catalog.brainz(term, false).await.unwrap_err().cause,
                Error::Status(429)
            );
        }
        assert!(catalog.brainz("a and b", false).await.unwrap().is_empty());
        {
            let mut cache = catalog.cache.lock().await;
            cache.backoff.as_mut().unwrap().0 = Instant::now();
            cache.earliest = Instant::now();
        }
        assert_eq!(
            catalog.brainz("More", false).await.unwrap_err().cause,
            Error::Status(429)
        );
    }

    #[tokio::test]
    async fn catalog_outage_preserves_lidarr_results_but_never_claims_an_empty_search() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/catalog"))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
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
        let report = catalog
            .search(Some(&lidarr), "First", false, |_| async {})
            .await;
        assert_eq!(report.musicbrainz_error.unwrap().cause, Error::Status(503));
        assert!(report.lidarr_error.is_none());
        let items = report.into_result().unwrap();
        assert_eq!(items[0].group, "group");
        assert_eq!(
            catalog
                .search(Some(&lidarr), "Second", false, |_| async {})
                .await
                .into_result(),
            Err(Error::Status(503))
        );
    }

    #[tokio::test]
    async fn usable_hits_arrive_before_a_slow_provider_and_keep_lidarr_editions() {
        use serde_json::json;
        for slow_lidarr in [false, true] {
            let server = MockServer::start().await;
            let delay = Duration::from_millis(850);
            Mock::given(path("/api/v1/rootfolder"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                    {"path":"/music","defaultQualityProfileId":1,"defaultMetadataProfileId":1}
                ])))
                .mount(&server)
                .await;
            Mock::given(path("/api/v1/album/lookup"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_delay(if slow_lidarr { delay } else { Duration::ZERO })
                        .set_body_json(json!([
                            {"foreignAlbumId":"other","title":"Another",
                             "artist":{"foreignArtistId":"artist","artistName":"Example"}},
                            {"foreignAlbumId":"same","title":"Lighthouse",
                             "artist":{"foreignArtistId":"artist","artistName":"Example"},
                             "releases":[{"foreignReleaseId":"edition"}]}
                        ])),
                )
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(path("/catalog"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_delay(if slow_lidarr { Duration::ZERO } else { delay })
                        .set_body_json(json!({"release-groups":[
                            {"id":"same","title":"Lighthouse",
                             "artist-credit":[{"artist":{"id":"artist","name":"Example"}}]}
                        ]})),
                )
                .expect(1)
                .mount(&server)
                .await;
            let lidarr = Lidarr::connect(&server.uri(), "fixture", "").await.unwrap();
            let mut catalog = Catalog::new().unwrap();
            catalog.endpoint = Url::parse(&format!("{}/catalog", server.uri())).unwrap();
            let start = Instant::now();
            let (tx, rx) = tokio::sync::oneshot::channel();
            let report = catalog
                .search(Some(&lidarr), "LIGHTHOUSE", false, |rows| async move {
                    tx.send((start.elapsed(), rows)).unwrap();
                })
                .await;
            let elapsed = start.elapsed();
            let (first, hits) = rx.await.unwrap_or((elapsed, vec![]));
            eprintln!("slow Lidarr {slow_lidarr}, first {first:?}, complete {elapsed:?}");
            assert!(first + Duration::from_millis(100) < elapsed);
            assert_eq!(hits[0].group, "same");
            let all = report.into_result().unwrap();
            assert_eq!(all.len(), 2);
            assert_eq!(all[0].editions, ["edition"]);
            server.verify().await;
        }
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
                .search(None, "Artist", true, |_| async {})
                .await
                .into_result()
                .unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].year, Some(2020));
        }
    }
}
