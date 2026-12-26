//! Decides when a song counts as played. Half of it, or four minutes for a
//! long one, must have been heard. Seeking over a part doesn't count it.
use crate::worker::Worker;
use std::time::{SystemTime, UNIX_EPOCH};

const LONG_ENOUGH_MS: u32 = 240_000;

#[derive(Default)]
pub(crate) struct Plays {
    /// The selection being timed, and the stream its clock belongs to.
    track: u64,
    generation: u64,
    clock: Option<u32>,
    heard: u32,
    began_ms: u64,
    counted: bool,
}

impl Plays {
    /// A song picked up where it was left, maybe after it had counted.
    pub fn resume(track: u64, counted: bool) -> Self {
        Self {
            track,
            counted,
            ..Self::default()
        }
    }

    pub fn counted(&self, track: u64) -> bool {
        self.counted && self.track == track
    }

    /// Follow the rendered clock. True once, when the song has counted.
    fn observe(&mut self, track: u64, generation: u64, clock: Option<u32>, duration: u32) -> bool {
        if self.track != track {
            *self = Self {
                track,
                ..Self::default()
            };
        }
        // A seek starts a new generation. The distance it jumped is not
        // listening, whichever way it went.
        if self.generation != generation {
            self.generation = generation;
            self.clock = None;
        }
        let Some(now) = clock else {
            return false;
        };
        if self.began_ms == 0 {
            self.began_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_millis() as u64);
        }
        let before = self.clock.replace(now).unwrap_or(now);
        self.heard = self.heard.saturating_add(now.saturating_sub(before));
        if self.counted || duration == 0 || self.heard < (duration / 2).min(LONG_ENOUGH_MS) {
            return false;
        }
        self.counted = true;
        true
    }
}

impl Worker {
    pub(crate) fn count_play(&mut self) {
        if !self.snapshot.preferences.report_plays || !self.snapshot.playing {
            return;
        }
        let counted = self.plays.observe(
            self.snapshot.track_revision,
            self.playback_epoch,
            self.engine.rendered_position_ms(),
            self.snapshot.duration_ms(),
        );
        let (true, Some(track), Some(nav)) = (counted, self.queue.current(), &self.nav) else {
            return;
        };
        let (nav, id, began) = (nav.clone(), track.id.clone(), self.plays.began_ms);
        // One attempt. The server may have counted it before a reply was lost.
        self.start(
            async move { nav.report_play(&id, began).await },
            |this, result| match result {
                Ok(()) => this.journal.record("navidrome.plays", "reported", 0),
                Err(error) => this.journal.network("navidrome.plays", error),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::Plays;

    #[test]
    fn half_a_song_counts_once_and_seeking_does_not() {
        let mut plays = Plays::default();
        let mut at = |epoch, ms| plays.observe(1, epoch, ms, 100_000);
        assert!(!at(1, None));
        assert!(!at(1, Some(0)));
        assert!(!at(1, Some(30_000)));
        // Forward over most of the song, then back again.
        assert!(!at(2, None));
        assert!(!at(2, Some(95_000)));
        assert!(!at(3, Some(10_000)));
        assert!(!at(3, Some(29_000)));
        assert!(at(3, Some(30_000)));
        assert!(!at(3, Some(99_000)));
        // Repeat One selects the same song again.
        assert!(!plays.observe(2, 4, Some(0), 100_000));
        assert!(plays.observe(2, 4, Some(50_000), 100_000));
    }

    #[test]
    fn a_long_song_counts_after_four_minutes_and_an_unknown_one_never() {
        let mut plays = Plays::default();
        plays.observe(1, 1, Some(0), 3_600_000);
        assert!(!plays.observe(1, 1, Some(239_000), 3_600_000));
        assert!(plays.observe(1, 1, Some(240_000), 3_600_000));
        plays.observe(2, 2, Some(0), 0);
        assert!(!plays.observe(2, 2, Some(900_000), 0));
    }
}
