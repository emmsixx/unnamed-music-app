use crate::Track;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Queue {
    tracks: Vec<Track>,
    // Original indices keep duplicates distinct when leaving shuffle mode.
    order: Vec<usize>,
    pub cursor: usize,
    pub shuffled: bool,
    pub repeat: Repeat,
    #[serde(default)]
    pub playlist_id: Option<String>,
}

impl Queue {
    pub fn valid(&self) -> bool {
        let mut indices = self.order.clone();
        indices.sort_unstable();
        self.cursor < self.tracks.len().max(1) && indices.into_iter().eq(0..self.tracks.len())
    }
    pub fn current(&self) -> Option<&Track> {
        self.order
            .get(self.cursor)
            .and_then(|i| self.tracks.get(*i))
    }
    pub fn ordered(&self) -> Vec<Track> {
        self.order.iter().map(|&i| self.tracks[i].clone()).collect()
    }
    pub fn original_index(&self) -> Option<usize> {
        self.order.get(self.cursor).copied()
    }

    pub fn replace(&mut self, tracks: Vec<Track>, index: usize) {
        if index >= tracks.len() {
            return;
        }
        self.order = (0..tracks.len()).collect();
        self.playlist_id = None;
        self.cursor = index;
        self.tracks = tracks;
        if self.shuffled {
            self.reshuffle();
        }
    }

    pub fn append(&mut self, track: Track) {
        self.order.push(self.tracks.len());
        self.tracks.push(track);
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

    pub fn advance(&mut self, automatic: bool) -> bool {
        if self.current().is_none() {
            return false;
        }
        if automatic && self.repeat == Repeat::One {
            return true;
        }
        if self.cursor + 1 < self.order.len() {
            self.cursor += 1;
            true
        } else if self.repeat == Repeat::All {
            self.cursor = 0;
            true
        } else {
            false
        }
    }

    pub fn previous(&mut self, position_ms: u32) {
        if position_ms <= 3000 {
            self.previous_track();
        }
    }

    pub fn previous_track(&mut self) -> bool {
        if self.cursor > 0 {
            self.cursor -= 1;
        } else if self.repeat == Repeat::All && !self.order.is_empty() {
            self.cursor = self.order.len() - 1;
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            ..Default::default()
        }
    }
    #[test]
    fn shuffle_preserves_occurrence_and_restores_order_across_launches() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b"), track("a")], 2);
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
        queue.replace(vec![track("a"), track("b")], 0);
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
        queue.replace(vec![track("a"), track("a"), track("b")], 1);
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
