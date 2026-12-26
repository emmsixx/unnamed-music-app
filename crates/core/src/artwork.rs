//! Only visible rows and the current selection need covers. Keep disk work
//! and HTTP off the command thread, even for a cache hit.
use crate::{Album, Playlist, Request, Snapshot, Suggestion, Track, worker::Worker};
use music_navidrome::Navidrome;
use music_storage::CoverCache;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;

mod downloads;

/// Successive immutable snapshots share the unchanged branches of this map.
pub type Artwork = imbl::HashMap<String, String>;

impl Snapshot {
    fn selected_cover(&self, id: &str) -> bool {
        let id = Some(id);
        self.now_playing().and_then(|t| t.cover_art.as_deref()) == id
            || self.detail.as_ref().and_then(|a| a.cover_art.as_deref()) == id
            || self
                .playlists
                .selected
                .as_ref()
                .and_then(|p| p.cover_art.as_deref())
                == id
    }

    pub(super) fn same_artwork_sources(&self, old: &Self) -> bool {
        Arc::ptr_eq(&self.albums, &old.albums)
            && Arc::ptr_eq(&self.artist_seeds, &old.artist_seeds)
            && Arc::ptr_eq(&self.results, &old.results)
            && Arc::ptr_eq(&self.tracks, &old.tracks)
            && Arc::ptr_eq(&self.queue, &old.queue)
            && Arc::ptr_eq(&self.playlists.items, &old.playlists.items)
            && Arc::ptr_eq(&self.playlists.tracks, &old.playlists.tracks)
            && Arc::ptr_eq(&self.suggestions, &old.suggestions)
            && Arc::ptr_eq(&self.requests, &old.requests)
    }
}

const CONCURRENT: usize = 4;
// Large enough for a full unscaled 4K shelf. A fast scrub through thousands
// of rows shouldn't leave minutes of offscreen requests behind.
const MAX_PENDING: usize = 256;
const PUBLISH_AFTER: Duration = Duration::from_millis(12);
// Let fast scrolling settle before interrupting a network request. A
// selection can immediately displace an obsolete download.
const SETTLE: Duration = Duration::from_millis(120);
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// The UI supplies a list and row, never a path or a server ID. Weak handles
/// keep a scrolling backlog from retaining obsolete libraries and playlists.
pub(super) enum Cover {
    Album(Weak<[Album]>, usize),
    Playlist(Weak<[Playlist]>, usize),
    Suggestion(Weak<[Suggestion]>, usize),
    Request(Weak<[Request]>, usize),
    Song(Weak<[Track]>, usize),
}

fn row<'a, T, const N: usize>(
    list: &Weak<[T]>,
    index: usize,
    active: [&'a Arc<[T]>; N],
) -> Option<&'a T> {
    active
        .into_iter()
        .find(|rows| list.ptr_eq(&Arc::downgrade(rows)))?
        .get(index)
}

impl Cover {
    fn id<'a>(&'a self, s: &'a Snapshot) -> Option<&'a str> {
        let id = match self {
            Self::Album(list, i) => row(list, *i, [&s.albums, &s.artist_seeds])?
                .cover_art
                .as_deref()?,
            Self::Playlist(list, i) => row(list, *i, [&s.playlists.items])?.cover_art.as_deref()?,
            Self::Suggestion(list, i) => {
                row(list, *i, [&s.suggestions])?;
                s.catalog_links
                    .row(&s.suggestions, &s.requests, *i)?
                    .album?
                    .cover_art
                    .as_deref()?
            }
            Self::Request(list, i) => row(list, *i, [&s.requests])?
                .album
                .as_ref()?
                .cover_art
                .as_deref()?,
            Self::Song(list, i) => row(
                list,
                *i,
                [&s.playlists.tracks, &s.results, &s.queue, &s.tracks],
            )?
            .cover_art
            .as_deref()?,
        };
        (!id.is_empty() && !s.art.contains_key(id)).then_some(id)
    }
}

/// Keep this handle while a row needs its cover. Releasing the last
/// interested row retires a queued download without another worker event.
#[must_use = "hold the request while its row is visible"]
pub struct ArtworkRequest(pub(super) Arc<Cover>);

// A cover can be needed by both the player and several visible rows.
// Keep the row handles when promoting a pending item to the front.
#[derive(Default)]
struct Demand {
    priority: bool,
    rows: Vec<Weak<Cover>>,
    // Set only after the disk lookup has finished without a usable file.
    missing_since: Option<Instant>,
}

impl Demand {
    fn add(&mut self, row: Option<&Arc<Cover>>) {
        if let Some(row) = row {
            self.rows.retain(|item| item.strong_count() != 0);
            self.rows.push(Arc::downgrade(row));
        } else {
            self.priority = true;
        }
    }

    fn needed(&self, id: &str, snapshot: &Snapshot) -> bool {
        snapshot.selected_cover(id)
            || self
                .rows
                .iter()
                .filter_map(Weak::upgrade)
                .any(|row| row.id(snapshot) == Some(id))
    }
}

struct Active {
    task: JoinHandle<()>,
    demand: Demand,
    network: bool,
}

#[derive(Default)]
pub(super) struct Covers {
    pub(super) downloads: downloads::Downloads,
    active: HashMap<String, Active>,
    pending: VecDeque<(String, Demand)>,
    failed: HashMap<String, Instant>,
    dirty: Option<Instant>,
    settle_at: Option<Instant>,
}

impl Covers {
    fn enqueue(&mut self, id: &str, row: Option<&Arc<Cover>>, snapshot: &Snapshot) {
        if id.is_empty()
            || snapshot.art.contains_key(id)
            || (row.is_none() && !snapshot.selected_cover(id))
            || self
                .failed
                .get(id)
                .is_some_and(|at| at.elapsed() < RETRY_AFTER)
        {
            return;
        }
        if let Some(active) = self.active.get_mut(id) {
            active.demand.add(row);
            return;
        }
        if row.is_none() {
            // A burst of skips must not leave old player covers pinned
            // ahead of the current rows. Make room for the new selection
            // only when a download has no remaining listener.
            self.pending
                .retain(|(key, demand)| !demand.priority || demand.needed(key, snapshot));
            self.make_room(1, snapshot);
        }
        let (id, mut demand) = self
            .pending
            .iter()
            .position(|(key, _)| key == id)
            .and_then(|i| self.pending.remove(i))
            .unwrap_or_else(|| (id.to_owned(), Demand::default()));
        demand.add(row);
        self.schedule(id, demand);
    }

    fn schedule(&mut self, id: String, demand: Demand) {
        let at = if demand.priority {
            0
        } else {
            self.pending.partition_point(|(_, queued)| queued.priority)
        };
        self.pending.insert(at, (id, demand));
        self.pending.truncate(MAX_PENDING);
        if self.active.len() == CONCURRENT {
            self.settle_at = Some(Instant::now() + SETTLE);
        }
    }

    fn make_room(&mut self, count: usize, snapshot: &Snapshot) {
        let mut needed = count.saturating_sub(CONCURRENT - self.active.len());
        self.active.retain(|id, active| {
            if needed == 0 || active.demand.needed(id, snapshot) {
                return true;
            }
            active.task.abort();
            needed -= 1;
            false
        });
    }

    pub(super) fn network_requests(&self) -> usize {
        self.active.values().filter(|active| active.network).count()
    }

    pub fn settle_in(&self) -> Duration {
        self.settle_at.map_or(Duration::MAX, |at| {
            at.saturating_duration_since(Instant::now())
        })
    }

    pub fn published(&mut self) {
        self.dirty = None;
    }

    pub fn publish_in(&self) -> Duration {
        self.dirty.map_or(Duration::MAX, |at| {
            PUBLISH_AFTER.saturating_sub(at.elapsed())
        })
    }

    pub fn reset(&mut self) {
        for (_, active) in self.active.drain() {
            active.task.abort();
        }
        *self = Self::default();
    }
}

pub(super) struct SavedCover {
    path: String,
    /// Zero for one that was already on disk.
    written: u64,
}

// An unrestricted lookup can fetch a missing image in the same task. When
// audio needs the bandwidth, return the miss to the worker for scheduling.
async fn load(
    cache: CoverCache,
    id: String,
    lookup: bool,
    network: Option<Navidrome>,
) -> Option<SavedCover> {
    use tokio::task::spawn_blocking;
    let (cache, id) = if lookup {
        let (cache, id, hit) = spawn_blocking(move || {
            let hit = cache.lookup(&id);
            (cache, id, hit)
        })
        .await
        .ok()?;
        if let Some(path) = hit {
            return Some(SavedCover {
                path: path.to_string_lossy().into_owned(),
                written: 0,
            });
        }
        (cache, id)
    } else {
        (cache, id)
    };
    let bytes = network?.cover(&id).await.ok()?;
    let written = bytes.len() as u64;
    let path = spawn_blocking(move || cache.save(&id, &bytes))
        .await
        .ok()?
        .ok()?;
    Some(SavedCover {
        path: path.to_string_lossy().into_owned(),
        written,
    })
}

impl Worker {
    /// Covers on screen for certain, or on their way to it.
    pub fn covers_in_use(&self) -> Vec<String> {
        let shown = self.snapshot.art.keys();
        shown
            .filter(|id| self.snapshot.selected_cover(id))
            .chain(self.covers.active.keys())
            .chain(self.covers.pending.iter().map(|(id, _)| id))
            .cloned()
            .collect()
    }

    /// Rows ask for these again when they next come into view.
    pub fn forget_covers(&mut self, removed: &std::collections::HashSet<std::path::PathBuf>) {
        if removed.is_empty() {
            return;
        }
        let gone: Vec<_> = self
            .snapshot
            .art
            .iter()
            .filter(|(_, path)| removed.contains(std::path::Path::new(path)))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            self.snapshot.art.remove(id);
        }
        // A song may have started since the sweep chose what to keep.
        for id in &gone {
            self.artwork(id);
        }
        if !gone.is_empty() {
            self.snapshot.artwork_revision = self.snapshot.revision + 1;
        }
    }

    pub fn artwork(&mut self, id: impl AsRef<str>) {
        // A song can start with a known cover while a sweep is running.
        if let Some(cache) = self.store.covers() {
            cache.keep(id.as_ref());
        }
        self.covers.enqueue(id.as_ref(), None, &self.snapshot);
    }

    pub fn queue_cover(&mut self, cover: Weak<Cover>) {
        if let Some(row) = cover.upgrade()
            && let Some(id) = row.id(&self.snapshot)
        {
            self.covers.enqueue(id, Some(&row), &self.snapshot);
        }
    }

    pub fn settle_covers(&mut self) {
        self.covers.settle_at = None;
        self.covers
            .pending
            .retain(|(id, demand)| demand.needed(id, &self.snapshot));
        self.covers
            .make_room(self.covers.pending.len(), &self.snapshot);
    }

    // Run after commands, network replies and the existing playback tick.
    // Blocked misses stay queued so visible cache hits can pass them.
    pub fn load_covers(&mut self) {
        if self.covers.pending.is_empty() || self.covers.active.len() == CONCURRENT {
            return;
        }
        let (Some(cache), Some(nav)) = (self.store.covers(), &self.nav) else {
            self.covers.pending.clear();
            return;
        };
        let budget = self.covers.downloads.budget(&self.snapshot);
        let mut downloading = self.covers.network_requests();
        let now = Instant::now();
        while self.covers.active.len() < CONCURRENT {
            let eligible = self.covers.pending.iter().position(|(_, demand)| {
                demand
                    .missing_since
                    .is_none_or(|since| budget.allows(downloading, now.duration_since(since)))
            });
            let Some((id, demand)) = eligible.and_then(|i| self.covers.pending.remove(i)) else {
                break;
            };
            // Both a cache read and waiting for the stream can outlive a row.
            if !demand.needed(&id, &self.snapshot) {
                continue;
            }
            let lookup = demand.missing_since.is_none();
            let network = !lookup || budget.allows(downloading, Duration::ZERO);
            downloading += usize::from(network);
            let task = self.start_cover(
                id.clone(),
                load(
                    cache.clone(),
                    id.clone(),
                    lookup,
                    network.then(|| nav.clone()),
                ),
            );
            self.covers.active.insert(
                id,
                Active {
                    task,
                    demand,
                    network,
                },
            );
        }
        if self.covers.pending.is_empty() {
            self.covers.settle_at = None;
        }
    }

    pub fn cover_finished(&mut self, task: tokio::task::Id, id: String, saved: Option<SavedCover>) {
        // Cancellation can race with a reply already queued for the same
        // cover. It must never remove a replacement or poison its retry.
        if self
            .covers
            .active
            .get(&id)
            .is_none_or(|active| active.task.id() != task)
        {
            return;
        }
        let Active {
            mut demand,
            network,
            ..
        } = self.covers.active.remove(&id).unwrap();
        if let Some(cover) = saved {
            self.covers.failed.remove(&id);
            self.snapshot.art.insert(id, cover.path);
            self.cover_saved(cover.written);
            self.covers.dirty.get_or_insert_with(Instant::now);
        } else if !network {
            if demand.needed(&id, &self.snapshot) {
                demand.missing_since = Some(Instant::now());
                self.covers.schedule(id, demand);
            }
        } else {
            self.covers
                .failed
                .retain(|_, at| at.elapsed() < RETRY_AFTER);
            self.covers.failed.insert(id, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_scroll_prioritizes_selection_and_latest_rows_without_duplicates() {
        let mut snapshot = Snapshot {
            results: (0..1000)
                .map(|index| {
                    Track::new(crate::TrackInfo {
                        cover_art: Some(index.to_string().into()),
                        ..Default::default()
                    })
                })
                .collect(),
            ..Default::default()
        };
        snapshot.queue = snapshot.results.clone();
        snapshot.current = Some(0);
        let mut covers = Covers::default();
        let rows: Vec<_> = (0..1000)
            .map(|i| Arc::new(Cover::Song(Arc::downgrade(&snapshot.results), i)))
            .collect();
        covers.enqueue("0", None, &snapshot);
        for row in &rows {
            covers.enqueue(row.id(&snapshot).unwrap(), Some(row), &snapshot);
        }
        for _ in 0..3 {
            covers.enqueue("818", Some(&rows[818]), &snapshot);
        }
        assert_eq!(covers.pending.len(), MAX_PENDING);
        assert_eq!(covers.pending[0].0, "0");
        assert!(covers.pending[0].1.priority);
        assert_eq!(covers.pending[1].0, "818");
        assert_eq!(covers.pending[2].0, "999");
        assert_eq!(
            covers.pending.iter().filter(|(id, _)| id == "818").count(),
            1
        );
        assert!(!covers.pending.iter().any(|(id, _)| id == "1"));
        snapshot.current = Some(999);
        covers.enqueue("999", None, &snapshot);
        assert_eq!(covers.pending[0].0, "999");
        assert_eq!(covers.pending[1].0, "0");
    }
}
