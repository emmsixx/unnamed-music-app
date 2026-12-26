//! Stop playback after a while. It lives with the player and never on
//! disk, so a restart or another account always begins without one.
use crate::worker::Worker;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleep {
    /// By the wall clock, as the other one stops while the device sleeps.
    At(SystemTime),
    EndOfSong,
    EndOfAlbum,
}

/// Offered in both apps.
pub const SLEEP_MINUTES: [u16; 4] = [15, 30, 45, 60];

impl Sleep {
    pub fn after(minutes: u16) -> Self {
        Self::At(SystemTime::now() + Duration::from_secs(u64::from(minutes) * 60))
    }

    /// None when it waits for a song or an album instead.
    pub fn remaining(self) -> Option<Duration> {
        match self {
            Self::At(until) => Some(until.duration_since(SystemTime::now()).unwrap_or_default()),
            Self::EndOfSong | Self::EndOfAlbum => None,
        }
    }
}

impl Worker {
    pub fn set_sleep(&mut self, sleep: Option<Sleep>) {
        self.snapshot.sleep = sleep;
        if self.sleeps_after_song() {
            self.upcoming = None;
        }
    }

    /// Whether to stop where the next song would start by itself. Skipping
    /// by hand keeps the timer for whatever plays then.
    pub(super) fn sleeps_after_song(&self) -> bool {
        match self.snapshot.sleep {
            Some(Sleep::EndOfSong) => true,
            Some(Sleep::EndOfAlbum) => {
                // Some servers leave the ID out of an album's own songs.
                let album = |index: usize| {
                    let song = self.snapshot.queue.get(index)?;
                    let id = song.album_id.as_deref().filter(|id| !id.is_empty());
                    id.or(Some(song.album.as_str()).filter(|name| !name.is_empty()))
                };
                // Repeat starts the song or the queue over, which also
                // ends the album.
                self.queue
                    .next_index(true)
                    .filter(|&next| next > self.queue.cursor)
                    .is_none_or(|next| {
                        album(next).is_none() || album(next) != album(self.queue.cursor)
                    })
            }
            _ => false,
        }
    }

    /// The song has ended and only its last buffer still plays.
    pub(super) fn about_to_sleep(&self) -> bool {
        self.snapshot.playing && self.output_until.is_some() && self.sleeps_after_song()
    }

    /// Wait on the next song, so Play carries on from there.
    pub(super) fn sleep_after_song(&mut self) {
        self.slept();
        if self.queue.advance(true) {
            self.select(false, false);
        } else {
            self.pause();
        }
    }

    pub fn sleep_in(&self) -> Duration {
        self.snapshot
            .sleep
            .and_then(Sleep::remaining)
            .unwrap_or(Duration::MAX)
    }

    pub fn sleep_now(&mut self) {
        if self.snapshot.playing && self.engine.finished() {
            return self.sleep_after_song();
        }
        self.slept();
        if self.snapshot.playing {
            self.pause();
        }
    }

    fn slept(&mut self) {
        self.snapshot.sleep = None;
        self.journal.record("audio", "sleep_timer", 0);
    }
}
