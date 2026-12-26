//! Decides when a song counts as played. Half of it, or four minutes for a
//! long one, must have been heard. Seeking over a part doesn't count it.
use crate::{DurationHint, worker::Worker};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

const LONG_ENOUGH_MS: u32 = 240_000;

#[derive(Default)]
pub(crate) struct Plays {
    /// The selection being timed, and the stream its clock belongs to.
    track: u64,
    generation: u64,
    clock: u32,
    listen: Listen,
}

/// Saved with the timeline, so a restart continues the same listen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listen {
    heard: u32,
    began_ms: u64,
    counted: bool,
}

impl Plays {
    /// A song picked up where it was left.
    pub fn resume(track: u64, listen: Listen) -> Self {
        Self {
            track,
            listen,
            ..Self::default()
        }
    }

    pub fn listen(&self, track: u64) -> Listen {
        if self.track == track {
            self.listen
        } else {
            Listen::default()
        }
    }

    /// Only what is heard from this position on can count, and a song that
    /// already has does not count again.
    pub fn restart(&mut self, track: u64, generation: u64, position: u32) {
        let counted = self.listen(track).counted;
        *self = Self {
            track,
            generation,
            clock: position,
            listen: Listen {
                counted,
                ..Listen::default()
            },
        };
    }

    /// Follow the rendered clock. True once, when the song has counted.
    fn observe(
        &mut self,
        track: u64,
        generation: u64,
        start: u32,
        clock: Option<u32>,
        duration: u32,
    ) -> bool {
        if self.track != track {
            *self = Self {
                track,
                ..Self::default()
            };
        }
        // A seek starts a new generation. The distance it jumped is not
        // listening, whichever way it went. The first look can come well
        // after the first sound, so count from where the stream began.
        if self.generation != generation {
            self.generation = generation;
            self.clock = start;
        }
        let Some(now) = clock else {
            return false;
        };
        let listen = &mut self.listen;
        if listen.began_ms == 0 {
            listen.began_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_millis() as u64);
        }
        let before = std::mem::replace(&mut self.clock, now);
        listen.heard = listen.heard.saturating_add(now.saturating_sub(before));
        let enough = match duration {
            0 => LONG_ENOUGH_MS,
            known => (known / 2).min(LONG_ENOUGH_MS),
        };
        if listen.counted || listen.heard < enough {
            return false;
        }
        listen.counted = true;
        true
    }
}

impl Worker {
    pub(crate) fn count_play(&mut self) {
        if !self.snapshot.preferences.report_plays || !self.snapshot.playing {
            return;
        }
        // Half of a first guess at an MP3's length may be far too early.
        let duration = match self.snapshot.duration_hint {
            Some(DurationHint::EstimatedSeconds(_)) => self
                .queue
                .current()
                .map_or(0, |track| track.duration.saturating_mul(1_000)),
            _ => self.snapshot.duration_ms(),
        };
        let counted = self.plays.observe(
            self.snapshot.track_revision,
            self.playback_epoch,
            self.engine.start_ms(),
            self.engine.rendered_position_ms(),
            duration,
        );
        let (true, Some(track), Some(nav)) = (counted, self.queue.current(), &self.nav) else {
            return;
        };
        let (nav, id, began) = (nav.clone(), track.id.clone(), self.plays.listen.began_ms);
        // On disk first, or a restart could count this listen again. Rather
        // lose one than count it twice.
        self.save_playback();
        let saved = self.store.saved();
        // One attempt. The server may have counted it before a reply was lost.
        self.start(
            async move {
                if saved.await {
                    Some(nav.report_play(&id, began).await)
                } else {
                    None
                }
            },
            |this, result| match result {
                Some(Ok(())) => this.journal.record("navidrome.plays", "reported", 0),
                Some(Err(error)) => this.journal.network("navidrome.plays", error),
                // The failed save has been logged and shown.
                None => {}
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
        let mut at = |epoch, start, ms| plays.observe(1, epoch, start, ms, 100_000);
        assert!(!at(1, 0, None));
        // Heard before the first look.
        assert!(!at(1, 0, Some(10_000)));
        assert!(!at(1, 0, Some(30_000)));
        // Forward over most of the song, then back again.
        assert!(!at(2, 95_000, None));
        assert!(!at(2, 95_000, Some(95_000)));
        assert!(!at(3, 10_000, Some(10_000)));
        assert!(!at(3, 10_000, Some(29_000)));
        assert!(at(3, 10_000, Some(30_000)));
        assert!(!at(3, 10_000, Some(99_000)));
        // Repeat One selects the same song again.
        assert!(!plays.observe(2, 4, 0, Some(0), 100_000));
        assert!(plays.observe(2, 4, 0, Some(50_000), 100_000));
        // Half a song adds up across a restart, and only once.
        plays.observe(3, 5, 0, Some(0), 100_000);
        plays.observe(3, 5, 0, Some(30_000), 100_000);
        let mut plays = Plays::resume(7, plays.listen(3));
        assert!(!plays.observe(7, 1, 30_000, Some(30_000), 100_000));
        assert!(plays.observe(7, 1, 30_000, Some(50_000), 100_000));
        plays.restart(7, 1, 50_000);
        assert!(!plays.observe(7, 1, 30_000, Some(100_000), 100_000));
        // What was heard before the switch in Settings never counts.
        plays.restart(8, 2, 60_000);
        assert!(!plays.observe(8, 2, 0, Some(100_000), 100_000));
    }

    #[test]
    fn a_long_or_unknown_song_counts_after_four_minutes() {
        let mut plays = Plays::default();
        plays.observe(1, 1, 0, Some(0), 3_600_000);
        assert!(!plays.observe(1, 1, 0, Some(239_000), 3_600_000));
        assert!(plays.observe(1, 1, 0, Some(240_000), 3_600_000));
        plays.observe(2, 2, 0, Some(0), 0);
        assert!(!plays.observe(2, 2, 0, Some(239_000), 0));
        assert!(plays.observe(2, 2, 0, Some(240_000), 0));
    }
}
