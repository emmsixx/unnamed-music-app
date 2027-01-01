mod artwork;
mod pages;
mod reindex;

use pages::Browse;
pub(crate) use pages::SearchPages;

use crate::{Album, Candidate, Suggestion, worker::Worker};
use futures_util::FutureExt;
use music_discovery::{Catalog, artist_seeds, match_albums};
use music_navidrome::{Navidrome, RECENT_PAGE_SIZE, Search};
use music_storage::AlbumReader;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Retain pages across searches and imports only when the server confirms
/// the previous head. Offset counts server rows, including overlapping pages.
#[derive(Default)]
pub(super) struct Recent {
    albums: Arc<[Album]>,
    by_id: HashMap<String, Album>,
    offset: usize,
    more: bool,
}

impl Recent {
    pub(super) fn restore(db: &music_storage::Store) -> Result<Self, music_storage::Error> {
        let mut recent = Self::default();
        recent.update(db.albums("")?, false, false);
        Ok(recent)
    }

    /// Number of old rows replaced by a fresh first page. A reordered
    /// release is not a new arrival, so invalidate the old tail in that case.
    fn overlap(&self, page: &[Album]) -> Option<usize> {
        if page.len() != RECENT_PAGE_SIZE {
            return None;
        }
        pages::overlap(
            &self.albums,
            page,
            |album| &album.id,
            |id| self.by_id.contains_key(id),
        )
    }

    fn update(&mut self, mut page: Vec<Album>, append: bool, preserve: bool) {
        // The same index de-duplicates pages and supplies album artwork
        // for playlist and search rows that only carry a parent ID.
        fn remember(albums: &mut HashMap<String, Album>, album: &Album) -> bool {
            if !album.id.is_empty()
                && let std::collections::hash_map::Entry::Vacant(slot) =
                    albums.entry(album.id.clone())
            {
                slot.insert(album.clone());
                return true;
            }
            false
        }
        let received = page.len();
        if append {
            page.retain(|album| remember(&mut self.by_id, album));
            self.offset += received;
            self.more = received == RECENT_PAGE_SIZE && !page.is_empty();
            if !page.is_empty() {
                self.albums = self.albums.iter().cloned().chain(page).collect();
            }
            return;
        }
        let mut seen = HashMap::with_capacity(received);
        page.retain(|album| remember(&mut seen, album));
        if preserve && let Some(overlap) = self.overlap(&page) {
            if !self.albums.starts_with(&page) {
                self.by_id.extend(seen);
                page.extend_from_slice(&self.albums[overlap..]);
                // Some new rows may already be reflected in the raw offset
                // via a duplicate at an earlier page boundary.
                self.offset = self.offset.max(page.len());
                self.albums = page.into();
            }
        } else {
            self.by_id = seen;
            self.offset = received;
            self.more = received == RECENT_PAGE_SIZE;
            if self.albums.as_ref() != page {
                self.albums = page.into();
            }
        }
    }
}

/// Cached hits can fill the grid while a server is slow or unreachable.
/// A fast server never waits for SQLite to finish ranking a broad query.
async fn search(
    nav: &Navidrome,
    query: &str,
    reader: AlbumReader,
    slot: Arc<tokio::sync::Semaphore>,
    show: impl FnOnce(Vec<Album>),
) -> Result<Search, music_http::Error> {
    let cached = async {
        let Ok(permit) = slot.acquire_owned().await else {
            return;
        };
        // Dropping a blocking task's handle does not interrupt SQLite. Tie
        // its progress callback to this future, including on account changes.
        let live = Arc::new(());
        let active = Arc::downgrade(&live);
        let text = query.to_owned();
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            reader.search(&text, move || active.strong_count() == 0)
        })
        .await;
        if let Ok(Ok(albums)) = result
            && !albums.is_empty()
        {
            show(albums);
        }
    };
    let remote = nav.search(query);
    tokio::pin!(cached, remote);
    tokio::select! {
        biased;
        result = &mut remote => {
            if result.is_err() { cached.await; }
            result
        }
        () = &mut cached => remote.await,
    }
}

async fn library_matches(nav: &Navidrome, query: &str) -> Result<Vec<Album>, music_http::Error> {
    tokio::time::timeout(std::time::Duration::from_secs(8), nav.search_albums(query))
        .await
        .unwrap_or(Err(music_http::Error::Timeout))
}

fn catalog_failure(error: music_http::Error, delay: u64) -> String {
    if delay == 0 {
        // MusicBrainz has a fixed endpoint. The listener's server address
        // and saved Navidrome credentials are unrelated to this lookup.
        return match error {
            music_http::Error::Connection => {
                "Couldn’t reach MusicBrainz. Check your connection and try again.".into()
            }
            music_http::Error::Timeout => "MusicBrainz timed out. Try again shortly.".into(),
            music_http::Error::Status(code) => {
                format!("MusicBrainz returned HTTP {code}. Try again shortly.")
            }
            _ => "MusicBrainz search failed. Try again shortly.".into(),
        };
    }
    let (count, unit) = match delay {
        1..=59 => (delay, "second"),
        60..=3599 => (delay.div_ceil(60), "minute"),
        _ => (delay.div_ceil(3600), "hour"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("MusicBrainz is busy. Try again in {count} {unit}{plural}.")
}

fn suggestions(
    items: Vec<Candidate>,
    server: &[Album],
    visible: &[Album],
    recent: &[Album],
    by_artist: bool,
) -> Vec<Suggestion> {
    if items.is_empty() {
        return Vec::new();
    }
    // Prefer the fresh server result over the local copy of the same album.
    let mut known = HashSet::new();
    let unique = server
        .iter()
        .chain(visible)
        .chain(recent)
        .filter(|album| !album.id.is_empty() && known.insert(album.id.as_str()));
    let matches = match_albums(&items, unique);
    let mut rows: Vec<_> = items
        .into_iter()
        .zip(matches)
        .map(|(item, album)| Suggestion {
            item,
            album: album.cloned(),
        })
        .collect();
    if by_artist {
        // Keep catalog order within each set, leading with missing releases.
        rows.sort_by_key(|row| row.album.is_some());
    }
    rows
}

fn update_results(current: &mut Arc<[Suggestion]>, mut rows: Vec<Suggestion>) {
    // Later matches may contribute release IDs or artwork to a visible
    // result. Keep its position stable under the pointer and keyboard.
    if !current.is_empty() {
        let visible: HashMap<_, _> = current
            .iter()
            .enumerate()
            .map(|(i, row)| (row.item.group.as_str(), i))
            .collect();
        rows.sort_by_key(|row| {
            visible
                .get(row.item.group.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
    }
    rows.truncate(60);
    if current.as_ref() != rows.as_slice() {
        *current = rows.into();
    }
}

impl Worker {
    fn show_recent(&mut self) {
        self.snapshot.more = self.recent.more;
        self.snapshot.albums = self.recent.albums.clone();
        let seeds = artist_seeds(&self.recent.albums);
        if self.snapshot.artist_seeds.as_ref() != seeds {
            self.snapshot.artist_seeds = seeds.into();
        }
    }

    pub fn library(&mut self, query: String) {
        self.browse(query, Browse::Open);
    }

    pub fn refresh_after_import(&mut self) {
        self.import_refresh_pending = true;
        self.flush_import_refresh();
    }

    pub fn flush_import_refresh(&mut self) {
        // A search already in flight may predate the server's scan. Let it
        // finish and follow it with a single fresh read of the current query.
        if self.import_refresh_pending && self.foreground && self.browse_task.is_none() {
            self.browse(self.snapshot.query.clone(), Browse::Import);
        }
    }

    fn browse(&mut self, query: String, mode: Browse) {
        let Some(nav) = self.nav.clone() else {
            return;
        };
        let query = query.trim().to_owned();
        let append = mode.append();
        let imported = mode == Browse::Import;
        let next = match mode {
            Browse::MoreAlbums if !query.is_empty() => self.search_pages.albums.clone(),
            Browse::MoreSongs => self.search_pages.songs.clone(),
            _ => None,
        };
        if append && !query.is_empty() && next.is_none() {
            return;
        }
        if !append {
            self.import_refresh_pending = false;
        }
        self.library_epoch += 1;
        let epoch = self.library_epoch;
        if let Some(task) = self.browse_task.take() {
            task.abort();
        }
        let offset = if append { self.recent.offset } else { 0 };
        let recent = query.is_empty();
        let returning = recent && !self.snapshot.query.is_empty();
        let refreshing_search = !recent && query == self.snapshot.query;
        self.snapshot.library_error = None;
        if mode != Browse::MoreSongs {
            self.snapshot.more_error = None;
        }
        if mode != Browse::MoreAlbums {
            self.snapshot.more_songs_error = None;
        }
        self.snapshot.query = query.clone();
        let mut cached = None;
        if !append && !refreshing_search {
            self.search_pages = SearchPages::default();
            self.snapshot.more = false;
            self.snapshot.more_songs = false;
            self.snapshot.results = Arc::default();
            if recent {
                self.show_recent();
            } else {
                self.snapshot.albums = Arc::default();
                if let Some(reader) = self.store.album_reader() {
                    let show = self.reply(move |this, albums: Vec<Album>| {
                        if epoch == this.library_epoch && this.browse_task.is_some() {
                            this.snapshot.albums = albums.into();
                        }
                    });
                    cached = Some((reader, self.search_slot.clone(), show));
                }
            }
        }
        self.browse_task = Some(self.start(
            async move {
                if recent {
                    nav.recent(offset).await.map(|albums| Search {
                        albums,
                        ..Search::default()
                    })
                } else if let Some(next) = next {
                    nav.continue_search(&next).await
                } else {
                    match cached {
                        Some((reader, slot, show)) => {
                            search(&nav, &query, reader, slot, show).await
                        }
                        None => nav.search(&query).await,
                    }
                }
            },
            move |this, result| {
                if epoch != this.library_epoch {
                    return;
                }
                this.browse_task = None;
                match result {
                    Ok(page) => {
                        if mode != Browse::MoreSongs {
                            let rows = page.albums.clone();
                            this.update_cache(move |db| db.index(&rows, recent.then_some(offset)));
                        }
                        if recent {
                            this.recent
                                .update(page.albums, append, returning || imported);
                            this.show_recent();
                        } else {
                            this.install_search(page, mode);
                        }
                        this.journal
                            .record("library", "albums", this.snapshot.albums.len() as u64);
                    }
                    Err(err) => {
                        if mode == Browse::MoreSongs {
                            this.snapshot.more_songs_error =
                                Some(format!("Couldn’t load more songs. {err}"));
                        } else if append {
                            this.snapshot.more_error =
                                Some(format!("Couldn’t load more albums. {err}"));
                        } else {
                            this.snapshot.more = false;
                            this.snapshot.more_songs = false;
                            let action = if recent {
                                "refresh the library"
                            } else {
                                "search the library"
                            };
                            this.snapshot.library_error = Some(format!("Couldn’t {action}. {err}"));
                        }
                        this.journal.network("navidrome.library", err);
                    }
                }
                this.flush_import_refresh();
            },
        ));
    }

    pub fn close_album(&mut self) {
        self.snapshot.album_revision += 1;
        if let Some(task) = self.detail_task.take() {
            task.abort();
        }
        self.snapshot.detail = None;
        self.snapshot.album_error = None;
        self.snapshot.album_duration = None;
        self.snapshot.multiple_discs = false;
        self.snapshot.tracks = Arc::default();
    }

    pub(super) fn find_album(&self, id: &str) -> Option<Album> {
        if self.snapshot.query.is_empty()
            && let Some(album) = self.recent.by_id.get(id)
        {
            return Some(album.clone());
        }
        self.snapshot
            .albums
            .iter()
            .chain(self.snapshot.detail.iter())
            .chain(
                self.snapshot
                    .requests
                    .iter()
                    .filter_map(|r| r.album.as_ref()),
            )
            .chain(
                self.snapshot
                    .suggestions
                    .iter()
                    .filter_map(|s| s.album.as_ref()),
            )
            // A tap on Recently added can follow Submit before cached or
            // live search rows arrive. The original account list is valid.
            .find(|item| item.id == id)
            .or_else(|| self.recent.by_id.get(id))
            .cloned()
    }

    pub fn open_album(&mut self, id: &str, play: Option<u64>) {
        let (Some(album), Some(nav)) = (self.find_album(id), self.nav.clone()) else {
            return;
        };
        self.close_album();
        // A cached album can be opened before its parent search or refresh
        // returns. Let that request finish behind the independent detail view.
        let epoch = self.snapshot.album_revision;
        self.snapshot.detail = Some(album.clone());
        if let Some(art) = album.cover_art.clone() {
            self.artwork(art);
        }
        let load = reindex::load(
            nav,
            album,
            self.snapshot.requests.clone(),
            self.snapshot.suggestions.clone(),
        );
        self.detail_task = Some(self.start(load, move |this, result| {
            if epoch != this.snapshot.album_revision {
                return;
            }
            this.detail_task = None;
            match result {
                Ok((replacement, contents)) => {
                    if let Some(album) = replacement {
                        this.repair_album(Some(album));
                    }
                    if let Some(cover) = contents.cover_art {
                        this.learn_album_cover(cover);
                    }
                    let mut tracks = contents.tracks;
                    this.fill_song_artwork(&mut tracks, this.snapshot.detail.as_ref());
                    // Compute collection metadata once. A volume change,
                    // cover update or redraw should not rescan every track.
                    let mut seconds = 0u64;
                    let mut complete = !tracks.is_empty();
                    for track in &tracks {
                        seconds += u64::from(track.duration);
                        complete &= track.duration > 0;
                        this.snapshot.multiple_discs |= track.disc_number.is_some_and(|d| d > 1);
                    }
                    this.snapshot.album_duration = complete.then_some(seconds);
                    this.snapshot.tracks = tracks.into();
                    if play == Some(this.play_request) {
                        this.play_track(&crate::TrackRow::new(&this.snapshot.tracks, 0), false);
                    }
                }
                Err(err) => {
                    if err == music_http::Error::NotFound {
                        this.repair_album(None);
                    }
                    this.snapshot.album_error = Some(format!("Couldn’t load songs. {err}"));
                    this.journal.network("navidrome.album", err);
                }
            }
        }));
    }

    fn unverified_library(&mut self, error: music_http::Error) {
        self.journal.network("navidrome.search", error);
        if !self.snapshot.suggestions.is_empty() {
            self.snapshot.discovery_error =
                Some(format!("Couldn’t check every album in Navidrome. {error}"));
        }
    }

    pub fn retry_discovery(&mut self) {
        if self.snapshot.discovery_error.is_none() || self.snapshot.discovering {
            return;
        }
        let query = self.snapshot.discovery_query.clone();
        if self.snapshot.suggestions.is_empty() {
            return self.discover(query, self.discovery_by_artist);
        }
        // Both catalogs have already returned. Recheck just the failed
        // library read, keeping the same row handles visible while waiting.
        let Some(nav) = self.nav.clone() else { return };
        self.discovery_epoch += 1;
        let epoch = self.discovery_epoch;
        self.snapshot.discovering = true;
        self.discover_task = Some(self.start(
            async move { library_matches(&nav, &query).await },
            move |this, result| {
                if epoch != this.discovery_epoch {
                    return;
                }
                this.snapshot.discovering = false;
                match result {
                    Ok(albums) => {
                        this.snapshot.discovery_error = None;
                        let items = this
                            .snapshot
                            .suggestions
                            .iter()
                            .map(|s| s.item.clone())
                            .collect();
                        let rows = suggestions(
                            items,
                            &albums,
                            &this.snapshot.albums,
                            &this.recent.albums,
                            this.discovery_by_artist,
                        );
                        update_results(&mut this.snapshot.suggestions, rows);
                    }
                    Err(err) => this.unverified_library(err),
                }
            },
        ));
    }

    pub fn discover(&mut self, query: String, by_artist: bool) {
        let Some(nav) = self.nav.clone() else {
            return;
        };
        self.discovery_epoch += 1;
        let epoch = self.discovery_epoch;
        if let Some(task) = self.discover_task.take() {
            task.abort();
        }
        let query = query.trim().to_owned();
        self.snapshot.discovery_query = query.clone();
        self.discovery_by_artist = by_artist;
        self.snapshot.discovery_error = None;
        self.snapshot.suggestions = Arc::default();
        self.snapshot.discovering = !query.is_empty();
        if query.is_empty() {
            return;
        }
        if self.catalog.is_none() {
            self.catalog = Catalog::new().ok();
        }
        let Some(catalog) = self.catalog.clone() else {
            self.snapshot.discovering = false;
            self.snapshot.discovery_error = Some("Could not start catalog search.".into());
            return;
        };
        let lid = self.lid.clone();
        let recent = self.recent.albums.clone();
        let visible = self.snapshot.albums.clone();
        let preview = self.reply(move |this, rows| {
            if epoch == this.discovery_epoch {
                // Early matches are actionable while the second provider
                // finishes. Only the final merge completes this search.
                update_results(&mut this.snapshot.suggestions, rows);
            }
        });
        self.discover_task = Some(self.start(
            async move {
                let visible = if Arc::ptr_eq(&visible, &recent) {
                    &[]
                } else {
                    &visible[..]
                };
                let classify = |items, albums: &[Album]| {
                    suggestions(items, albums, visible, &recent, by_artist)
                };
                // Both batches must use the same Navidrome response. Never
                // invite a request simply because a catalog replied first.
                let lookup = library_matches(&nav, &query).shared();
                let first = lookup.clone();
                let search = catalog.search(lid.as_ref(), &query, by_artist, |items| async move {
                    if let Ok(albums) = first.await {
                        let mut rows = classify(items, &albums);
                        if by_artist {
                            rows.retain(|row| row.album.is_none());
                        }
                        if !rows.is_empty() {
                            preview(rows);
                        }
                    }
                });
                let (candidates, library) = tokio::join!(search, lookup);
                let errors = (
                    library.as_ref().err().copied(),
                    candidates.musicbrainz_error,
                    candidates.lidarr_error,
                );
                let result = candidates
                    .into_result()
                    .map(|items| classify(items, &library.unwrap_or_default()));
                (result, errors)
            },
            move |this, (result, (nav_error, catalog_error, lidarr_error))| {
                if epoch != this.discovery_epoch {
                    return;
                }
                this.snapshot.discovering = false;
                let mut delay = 0;
                if let Some(err) = catalog_error {
                    delay = err.retry_seconds();
                    if err.deferred {
                        this.journal
                            .record("musicbrainz", "deferred_seconds", delay);
                    } else {
                        this.journal.network("musicbrainz", err.cause);
                        if delay > 0 {
                            this.journal
                                .record("musicbrainz", "retry_after_seconds", delay);
                        }
                    }
                }
                if let Some(err) = lidarr_error {
                    this.journal.lidarr(err);
                }
                match result {
                    Ok(rows) => update_results(&mut this.snapshot.suggestions, rows),
                    Err(err) => {
                        this.snapshot.discovery_error = Some(catalog_failure(err, delay));
                    }
                }
                if let Some(err) = nav_error {
                    this.unverified_library(err);
                }
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_explains_when_a_busy_catalog_can_be_retried() {
        let busy = music_http::Error::Status(503);
        for (delay, message) in [
            (1, "1 second."),
            (15, "15 seconds."),
            (60, "1 minute."),
            (111, "2 minutes."),
            (3600, "1 hour."),
            (86400, "24 hours."),
        ] {
            assert!(catalog_failure(busy, delay).ends_with(message));
        }
        assert!(catalog_failure(busy, 0).contains("503"));
        for error in [
            music_http::Error::Connection,
            music_http::Error::Timeout,
            music_http::Error::Response,
            music_http::Error::Unauthorized,
        ] {
            let message = catalog_failure(error, 0);
            assert!(message.contains("MusicBrainz"));
            assert!(!message.contains("address") && !message.contains("credentials"));
        }
    }

    fn albums(range: std::ops::Range<i32>) -> Vec<Album> {
        range
            .map(|n| {
                Album::new(crate::AlbumInfo {
                    id: n.to_string(),
                    name: format!("Album {n}"),
                    artist: "Artist".into(),
                    ..Default::default()
                })
            })
            .collect()
    }

    #[test]
    fn import_refresh_prepends_new_rows_without_losing_or_skipping_loaded_pages() {
        let mut recent = Recent::default();
        recent.update(albums(0..60), false, false);
        let first = recent.albums.clone();
        recent.update(albums(59..119), true, false);
        assert!(Arc::ptr_eq(&first[35], &recent.albums[35]));
        assert_eq!(recent.offset, 120);
        recent.update(albums(-1..59), false, true);
        assert_eq!(recent.offset, 120);
        assert_eq!(&*recent.albums, &albums(-1..119));
        recent.update(albums(-3..57), false, true);
        assert_eq!(recent.offset, 122);
        assert!(recent.more);
        recent.update(albums(119..123), true, false);
        assert_eq!(&*recent.albums, &albums(-3..123));
        assert!(!recent.more);
        recent.update(albums(3..63), false, true);
        assert_eq!(&*recent.albums, &albums(3..63));
        assert!(recent.more);
        // A fresh page clears the old deduplication set with its old rows.
        recent.update(albums(63..72), true, false);
        assert_eq!(&*recent.albums, &albums(3..72));
    }

    #[tokio::test]
    async fn live_search_does_not_wait_for_a_busy_local_index() {
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};
        let server = MockServer::start().await;
        for (method, body) in [
            ("ping", serde_json::json!({"status":"ok"})),
            (
                "search3",
                serde_json::json!({"status":"ok","searchResult3":{"song":[{"id":"live"}]}}),
            ),
        ] {
            Mock::given(path(format!("/rest/{method}")))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({"subsonic-response":body})),
                )
                .mount(&server)
                .await;
        }
        let nav = Navidrome::connect(&server.uri(), crate::Credentials::ApiKey("fixture".into()))
            .await
            .unwrap();
        let root = tempfile::tempdir().unwrap();
        let db = music_storage::Store::open(root.path(), "fixture", "test").unwrap();
        // Simulate an earlier search still using the only reader.
        let slot = Arc::new(tokio::sync::Semaphore::new(0));
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            search(&nav, "Demo", db.album_reader(), slot, |_| {
                panic!("unexpected cached hits")
            }),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result.tracks[0].id, "live");
    }

    #[test]
    fn a_reordered_album_must_not_be_prepended_twice() {
        let mut recent = Recent::default();
        recent.update(albums(0..60), false, false);
        recent.update(albums(60..120), true, false);
        let mut changed = albums(0..59);
        changed.insert(0, albums(100..101).pop().unwrap());
        recent.update(changed.clone(), false, true);
        assert_eq!(&*recent.albums, &changed);
        assert_eq!(recent.offset, 60);
    }

    #[test]
    fn discovery_prefers_fresh_albums_and_orders_missing_releases_first() {
        let mut fresh = albums(0..2);
        Arc::make_mut(&mut fresh[0]).cover_art = Some("new-cover".into());
        let visible = albums(0..3);
        let old = albums(0..4);
        let items = (0..6)
            .map(|i| Candidate {
                group: i.to_string(),
                title: format!("Album {i}"),
                artist: "Artist".into(),
                ..Default::default()
            })
            .collect();
        let rows = suggestions(items, &fresh, &visible, &old, true);
        let ids: Vec<_> = rows.iter().map(|r| r.item.group.as_str()).collect();
        assert_eq!(ids, ["4", "5", "0", "1", "2", "3"]);
        assert_eq!(rows[2].album.as_ref(), Some(&fresh[0]));
        assert_eq!(rows[4].album.as_ref(), Some(&visible[2]));
        assert_eq!(rows[5].album.as_ref(), Some(&old[3]));
    }

    #[test]
    fn late_catalog_results_enrich_visible_rows_without_moving_or_truncating_them() {
        let rows = |range: std::ops::Range<u32>| {
            range
                .map(|i| Suggestion {
                    item: Candidate {
                        group: i.to_string(),
                        ..Default::default()
                    },
                    album: None,
                })
                .collect::<Vec<_>>()
        };
        let mut visible: Arc<[_]> = rows(40..80).into();
        let previous = visible.clone();
        update_results(&mut visible, rows(40..80));
        assert!(Arc::ptr_eq(&visible, &previous));

        let mut complete = rows(0..80);
        complete[65].item.editions.push("edition".into());
        complete[65].album = albums(0..1).pop();
        update_results(&mut visible, complete);
        assert_eq!(visible.len(), 60);
        for (i, old) in previous.iter().enumerate() {
            assert_eq!(visible[i].item.group, old.item.group);
        }
        assert_eq!(visible[25].item.editions, ["edition"]);
        assert!(visible[25].album.is_some());
        assert_eq!(&visible[40..], &rows(0..20));
    }
}
