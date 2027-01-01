//! Favorites belong to songs, not queue occurrences. A live lookup never
//! changes the immutable lists that playback and row actions depend on.
use crate::{
    Snapshot, Track, TrackRow,
    worker::{Notice, Worker},
};
use std::collections::HashMap;
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Favorite {
    Loading,
    Ready(bool),
    /// The last confirmed value until the server reports the result.
    Saving(bool),
    /// The next action can only read the song again.
    Unavailable,
}

#[derive(Clone, Default)]
pub struct Favorites(imbl::HashMap<String, Favorite>);

impl Snapshot {
    pub fn current_favorite(&self) -> Option<Favorite> {
        self.favorites.0.get(&self.now_playing()?.id).copied()
    }

    /// CheckFavorite loads a row on demand. All occurrences of the same
    /// server song share its status, even across lists.
    pub fn favorite(&self, row: &TrackRow) -> Option<Favorite> {
        self.favorites.0.get(&self.favorite_track(row)?.id).copied()
    }

    fn favorite_track(&self, row: &TrackRow) -> Option<&Track> {
        row.get(&self.queue)
            .or_else(|| row.get(&self.tracks))
            .or_else(|| row.get(&self.results))
            .or_else(|| row.get(&self.playlists.tracks))
    }
}

#[derive(Default)]
pub(super) struct FavoriteTasks {
    current: Option<Track>,
    inspected: Option<Track>,
    pending: HashMap<String, JoinHandle<()>>,
}

impl Drop for FavoriteTasks {
    fn drop(&mut self) {
        for task in self.pending.values() {
            task.abort();
        }
    }
}

impl Worker {
    // Also covers a paused restore and the first song added to an empty queue.
    pub fn follow_favorite(&mut self) {
        let track = self.snapshot.now_playing();
        let previous = self.favorite_tasks.current.as_ref();
        if previous.map(|t| &t.id) == track.map(|t| &t.id) {
            return;
        }
        self.favorite_tasks.current = track.cloned();
        self.prune_favorites();
        if let Some(track) = self.favorite_tasks.current.clone() {
            self.update_favorite(track, None);
        }
    }

    pub fn current_favorite(&mut self, revision: u64, desired: Option<bool>) {
        if self.snapshot.track_revision == revision
            && let Some(track) = self.snapshot.now_playing()
        {
            self.update_favorite(track.clone(), desired);
        }
    }

    pub fn row_favorite(&mut self, row: &TrackRow, desired: Option<bool>) {
        let Some(track) = self.snapshot.favorite_track(row).cloned() else {
            return;
        };
        if desired.is_none() {
            self.favorite_tasks.inspected = Some(track.clone());
            self.prune_favorites();
        }
        self.update_favorite(track, desired);
    }

    // Keep just the player, the most recently inspected row and any saves
    // still being confirmed. Rapid skips cancel obsolete reads, never saves.
    fn prune_favorites(&mut self) {
        let FavoriteTasks {
            current,
            inspected,
            pending,
        } = &mut self.favorite_tasks;
        self.snapshot.favorites.0.retain(|id, state| {
            if current.as_ref().is_some_and(|t| &t.id == id)
                || inspected.as_ref().is_some_and(|t| &t.id == id)
                || matches!(state, Favorite::Saving(_))
            {
                return true;
            }
            if let Some(task) = pending.remove(id) {
                task.abort();
            }
            false
        });
    }

    fn update_favorite(&mut self, track: Track, desired: Option<bool>) {
        let Some(nav) = self.nav.clone() else { return };
        let id = track.id.clone();
        let state = match (self.snapshot.favorites.0.get(&id), desired) {
            (Some(Favorite::Ready(previous)), Some(next)) if *previous != next => {
                Favorite::Saving(*previous)
            }
            (None | Some(Favorite::Unavailable | Favorite::Ready(_)), None) => Favorite::Loading,
            _ => return,
        };
        self.snapshot.favorites.0.insert(id.clone(), state);
        let task = self.start(
            async move {
                let result = match desired {
                    Some(value) => nav.set_favorite(&track.id, value).await,
                    None => nav.favorite(&track.id).await,
                };
                (tokio::task::id(), track, result)
            },
            move |this, (task, track, result)| {
                // A cancelled read could already be in the worker's inbox
                // when the listener returns to this same song.
                let pending = &mut this.favorite_tasks.pending;
                if pending.get(&track.id).is_none_or(|job| job.id() != task) {
                    return;
                }
                pending.remove(&track.id);
                if let Err(error) = result {
                    this.journal.network("navidrome.favorites", error);
                }
                let notice = Notice::Favorite(track.id.clone());
                if let Some(value) = desired && result != Ok(value) {
                    this.journal.record("navidrome.favorites", "write_unconfirmed", 0);
                    let message = if this.snapshot.now_playing().is_none_or(|t| t.id != track.id) {
                        "Couldn’t confirm a favorite change. Check the heart when you return to that song."
                    } else if result.is_err() {
                        "Couldn’t confirm a favorite change. If that song shows a refresh arrow, use it to check."
                    } else {
                        "Navidrome still shows that song’s previous favorite status. Try again later."
                    };
                    this.report(notice, message);
                } else if result.is_ok() {
                    this.resolve(notice);
                }
                let state = result.map_or(Favorite::Unavailable, Favorite::Ready);
                this.snapshot.favorites.0.insert(track.id.clone(), state);
                this.prune_favorites();
            },
        );
        self.favorite_tasks.pending.insert(id, task);
    }
}
