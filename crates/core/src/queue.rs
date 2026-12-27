pub(crate) mod edits;

use crate::Track;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Queue {
    tracks: Arc<[Track]>,
    // Original indices keep duplicates distinct when leaving shuffle mode.
    order: Vec<usize>,
    pub cursor: usize,
    pub shuffled: bool,
    pub repeat: Repeat,
    #[serde(default)]
    pub playlist_id: Option<String>,
    // Playlist row -> original queue occurrence. They are identical until a
    // verified removal or a queue-only append. Never reorder playback to
    // match a later server edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    playlist_rows: Option<Vec<usize>>,
    /// Songs were added by hand, which no album or playlist can bring back.
    #[serde(default)]
    pub edited: bool,
}

impl Queue {
    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn valid(&self) -> bool {
        if self.cursor >= self.len().max(1) || self.order.len() != self.len() {
            return false;
        }
        if let Some(rows) = &self.playlist_rows
            && (self.playlist_id.is_none()
                || rows.last().is_some_and(|i| *i >= self.len())
                || !rows.windows(2).all(|w| w[0] < w[1]))
        {
            return false;
        }
        if !self.shuffled {
            return self.order.iter().copied().eq(0..self.len());
        }
        let mut seen = vec![false; self.len()];
        self.order
            .iter()
            .all(|&i| i < seen.len() && !std::mem::replace(&mut seen[i], true))
    }
    pub fn current(&self) -> Option<&Track> {
        self.order
            .get(self.cursor)
            .and_then(|i| self.tracks.get(*i))
    }
    pub fn ordered(&self) -> Arc<[Track]> {
        if self.shuffled {
            self.order.iter().map(|&i| self.tracks[i].clone()).collect()
        } else {
            self.tracks.clone()
        }
    }
    pub fn original_index(&self) -> Option<usize> {
        self.order.get(self.cursor).copied()
    }

    pub fn playlist_position(&self) -> Option<usize> {
        self.playlist_id.as_ref()?;
        let index = self.original_index()?;
        match &self.playlist_rows {
            Some(rows) => rows.binary_search(&index).ok(),
            None => Some(index),
        }
    }

    /// Only a confirmed removal identifies which occurrence disappeared.
    /// A server reorder or unknown removal makes the marker ambiguous. An
    /// append on the server leaves the original prefix intact.
    pub fn reconcile_playlist(
        &mut self,
        id: &str,
        songs: &[Track],
        removed: Option<usize>,
    ) -> bool {
        if self.playlist_id.as_deref() != Some(id) {
            return false;
        }
        let mut changed = false;
        if let Some(index) = removed
            && index < self.playlist_rows.as_ref().map_or(self.len(), Vec::len)
        {
            self.playlist_rows
                .get_or_insert_with(|| (0..self.tracks.len()).collect())
                .remove(index);
            changed = true;
        }
        let matches = |(row, i): (usize, usize)| {
            songs
                .get(row)
                .is_some_and(|song| song.id == self.tracks[i].id)
        };
        let aligned = match &self.playlist_rows {
            Some(rows) => rows.iter().copied().enumerate().all(matches),
            None => (0..self.len()).enumerate().all(matches),
        };
        if !aligned {
            self.playlist_rows = None;
            self.playlist_id = None;
            return true;
        }
        changed
    }

    pub fn changes_with(&self, tracks: &[Track], playlist: Option<&str>) -> bool {
        self.shuffled
            || self.playlist_id.as_deref() != playlist
            || self.playlist_rows.is_some()
            || self.tracks.as_ref() != tracks
    }

    /// Returns whether the list changed. Tapping another song from an
    /// unchanged, ordered collection only moves the cursor.
    pub fn replace(&mut self, tracks: &[Track], index: usize, playlist: Option<&str>) -> bool {
        if index >= tracks.len() {
            return false;
        }
        self.cursor = index;
        if !self.changes_with(tracks, playlist) {
            return false;
        }
        self.edited = false;
        // Give the queue its own identity, independent of a playlist that
        // can change or close. The normal queue view shares this allocation.
        self.tracks = Arc::from(tracks);
        self.order = (0..tracks.len()).collect();
        self.playlist_id = playlist.map(str::to_owned);
        self.playlist_rows = None;
        if self.shuffled {
            self.reshuffle();
        }
        true
    }

    pub fn append(&mut self, track: Track) {
        if self.playlist_id.is_some() && self.playlist_rows.is_none() {
            self.playlist_rows = Some((0..self.len()).collect());
        }
        self.edited = true;
        self.order.push(self.tracks.len());
        self.tracks = self
            .tracks
            .iter()
            .cloned()
            .chain(std::iter::once(track))
            .collect();
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index >= self.order.len() {
            return false;
        }
        self.cursor = index;
        true
    }

    fn reshuffle(&mut self) {
        if !self.order.is_empty() {
            self.order.swap(0, self.cursor);
            self.order[1..].shuffle(&mut rand::rng());
            self.cursor = 0;
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffled = !self.shuffled;
        if self.shuffled {
            self.reshuffle();
        } else {
            self.cursor = self.order.get(self.cursor).copied().unwrap_or_default();
            self.order = (0..self.tracks.len()).collect();
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    pub fn next_index(&self, automatic: bool) -> Option<usize> {
        self.current()?;
        if automatic && self.repeat == Repeat::One {
            Some(self.cursor)
        } else if self.cursor + 1 < self.order.len() {
            Some(self.cursor + 1)
        } else if self.repeat == Repeat::All {
            Some(0)
        } else {
            None
        }
    }

    pub fn advance(&mut self, automatic: bool) -> bool {
        let Some(next) = self.next_index(automatic) else {
            return false;
        };
        self.cursor = next;
        true
    }

    pub fn previous(&mut self, position_ms: u32) {
        if position_ms <= 3000 {
            self.previous_track();
        }
    }

    pub fn previous_index(&self) -> Option<usize> {
        self.current()?;
        self.cursor
            .checked_sub(1)
            .or_else(|| (self.repeat == Repeat::All).then(|| self.order.len() - 1))
    }

    pub fn previous_track(&mut self) -> bool {
        let Some(previous) = self.previous_index() else {
            return false;
        };
        self.cursor = previous;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(id: &str) -> Track {
        Track::new(crate::TrackInfo {
            id: id.into(),
            ..Default::default()
        })
    }

    #[test]
    fn playlist_origin_keeps_only_confirmed_occurrences_across_restore_and_shuffle() {
        let mut queue = Queue::default();
        let list = [track("x"), track("x"), track("y"), track("x")];
        queue.replace(&list, 1, Some("mix"));
        let original = queue.ordered();
        assert!(queue.reconcile_playlist("mix", &list[1..], Some(0)));
        assert!(Arc::ptr_eq(&original, &queue.ordered()));
        assert_eq!(queue.playlist_position(), Some(0));
        queue.select(0);
        assert_eq!(queue.playlist_position(), None);
        queue.select(3);
        queue.toggle_shuffle();
        assert_eq!(queue.playlist_position(), Some(2));
        assert!(queue.reconcile_playlist("mix", &[track("x"), track("x")], Some(1)));
        assert_eq!(queue.playlist_position(), Some(1));
        let mut queue: Queue =
            serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap();
        assert!(queue.valid());
        assert_eq!(queue.playlist_position(), Some(1));
        queue.toggle_shuffle();
        assert_eq!(queue.cursor, 3);
        assert_eq!(queue.playlist_position(), Some(1));
        queue.append(track("x"));
        queue.select(4);
        assert!(!queue.reconcile_playlist("mix", &[track("x"), track("x"), track("x")], None));
        assert_eq!(queue.playlist_position(), None);
        queue.select(3);
        assert!(queue.reconcile_playlist("mix", &[track("y"), track("x")], None));
        assert_eq!(queue.playlist_position(), None);
        assert_eq!(queue.current().unwrap().id, "x");
        assert!(queue.valid());
    }

    #[test]
    fn a_queue_only_append_cannot_take_a_new_playlist_rows_marker() {
        let mut queue = Queue::default();
        let list = [track("a"), track("a")];
        queue.replace(&list[..1], 0, Some("mix"));
        queue.append(track("a"));
        queue.select(1);
        assert!(!queue.reconcile_playlist("mix", &list, None));
        assert_eq!(queue.playlist_position(), None);
        assert!(queue.replace(&list, 1, Some("mix")));
        assert_eq!(queue.playlist_position(), Some(1));
    }

    #[test]
    fn selecting_another_song_in_the_same_list_reuses_the_queue_view() {
        let mut queue = Queue::default();
        let list: Arc<[Track]> = Arc::from([track("a"), track("b"), track("a")]);
        assert!(queue.replace(&list, 0, Some("first")));
        let before = queue.ordered();
        assert!(!Arc::ptr_eq(&before, &list));
        assert!(!queue.replace(&list, 2, Some("first")));
        assert!(Arc::ptr_eq(&before, &queue.ordered()));
        assert_eq!(queue.original_index(), Some(2));
        assert!(queue.replace(&list, 0, Some("second")));
        assert!(!Arc::ptr_eq(&before, &queue.ordered()));
        assert_eq!(queue.playlist_id.as_deref(), Some("second"));
        queue.append(track("last"));
        assert_eq!(queue.ordered().len(), 4);
        assert_eq!(list.len(), 3);
        assert_eq!(before.len(), 3);
        assert!(queue.replace(&list, 2, Some("second")));
        assert_eq!(queue.ordered().len(), 3);
    }

    #[test]
    fn reject_invalid_saved_orders_without_indexing_tracks() {
        assert!(Queue::default().valid());
        let mut queue = Queue::default();
        queue.replace(&[track("a"), track("b")], 0, None);
        queue.order = vec![1, 0];
        assert!(!queue.valid());
        queue.shuffled = true;
        assert!(queue.valid());
        for bad in [vec![1, 1], vec![0], vec![1, usize::MAX], vec![0, 1, 2]] {
            queue.order = bad;
            assert!(!queue.valid());
        }
        queue.order = vec![0, 1];
        queue.cursor = 2;
        assert!(!queue.valid());
    }
    #[test]
    fn shuffle_preserves_occurrence_and_restores_order_across_launches() {
        let mut queue = Queue::default();
        queue.replace(&[track("a"), track("b"), track("a")], 2, None);
        queue.toggle_shuffle();
        queue.append(track("c"));
        let mut saved: Queue =
            serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap();
        assert!(saved.valid());
        assert_eq!(saved.current().unwrap().id, "a");
        saved.toggle_shuffle();
        assert_eq!(saved.cursor, 2);
        assert!(saved.advance(false));
        assert_eq!(saved.current().unwrap().id, "c");
        assert!(!saved.advance(true));
    }
    #[test]
    fn repeat_one_allows_manual_next_and_restart_threshold() {
        let mut queue = Queue::default();
        queue.replace(&[track("a"), track("b")], 0, None);
        queue.repeat = Repeat::One;
        assert!(queue.advance(true));
        assert_eq!(queue.cursor, 0);
        assert!(queue.advance(false));
        assert_eq!(queue.cursor, 1);
        queue.previous(3001);
        assert_eq!(queue.cursor, 1);
        queue.previous(3000);
        assert_eq!(queue.cursor, 0);
        assert!(queue.advance(false));
        queue.repeat = Repeat::All;
        assert!(queue.advance(true));
        assert_eq!(queue.cursor, 0);
        queue.previous(0);
        assert_eq!(queue.cursor, 1);
    }

    #[test]
    fn previous_track_follows_occurrences_and_only_wraps_with_repeat_all() {
        let mut queue = Queue::default();
        assert!(!queue.previous_track());
        queue.replace(&[track("a"), track("a"), track("b")], 1, None);
        queue.repeat = Repeat::One;
        assert!(queue.previous_track());
        assert_eq!(queue.original_index(), Some(0));
        assert!(!queue.previous_track());
        queue.repeat = Repeat::Off;
        assert!(!queue.previous_track());
        queue.toggle_shuffle();
        queue.repeat = Repeat::All;
        let last = queue.order[2];
        assert!(queue.previous_track());
        assert_eq!(queue.original_index(), Some(last));
        assert!(queue.advance(false));
        assert_eq!(queue.original_index(), Some(0));
    }
}
