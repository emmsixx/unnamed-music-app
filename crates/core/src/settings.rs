//! What the listener chose for this account, apart from the listening
//! session. Colors, motion and the output device belong to each native app.
use crate::worker::Worker;
use music_navidrome::{Format, ReplayGain};
use music_storage::Store;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

const KEY: &str = "preferences";
const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leveling {
    #[default]
    Off,
    Song,
    Album,
}

impl Leveling {
    /// If only one gain was tagged, use it in either mode. Attenuation
    /// needs no headroom, but a boost needs the song's own measured peak.
    fn multiplier(self, tags: ReplayGain) -> f32 {
        let (db, album) = match (self, tags.track_gain, tags.album_gain) {
            (Self::Off, ..) | (_, None, None) => return 1.,
            (Self::Song, Some(db), _) | (_, Some(db), None) => (db, false),
            (_, _, Some(db)) => (db, true),
        };
        // Limit the adjustment after choosing the tag. A large song gain
        // must not accidentally select a quieter album gain.
        let scale = 10_f32.powf(f32::from(db.clamp(-6000, 2400)) / 2000.);
        if scale <= 1. {
            return scale;
        }
        // Use the loudest song's ceiling throughout an album, even on its
        // quieter songs. A contradictory album peak can't override the song.
        let peak = match (tags.track_peak, album, tags.album_peak) {
            (Some(song), false, _) => song,
            (Some(song), true, Some(loudest)) => song.max(loudest),
            _ => return 1.,
        };
        if peak >= ReplayGain::FULL_SCALE {
            return 1.;
        }
        // Leave room for the half unit lost when rounding a peak to millionths.
        scale.min(ReplayGain::FULL_SCALE as f32 / (peak as f32 + 0.5))
    }
}

/// A cap applies to songs whose own bitrate is above it. Anything smaller
/// still arrives as the original, so nothing is encoded twice for no gain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    Original,
    High,
    Medium,
    Low,
}

impl Quality {
    pub const ALL: [Self; 4] = [Self::Original, Self::High, Self::Medium, Self::Low];

    pub fn kbps(self) -> Option<u16> {
        match self {
            Self::Original => None,
            Self::High => Some(320),
            Self::Medium => Some(192),
            Self::Low => Some(128),
        }
    }

    pub(crate) fn format_for(self, track: &crate::Track) -> Format {
        match self.kbps() {
            Some(cap) if track.bit_rate.is_none_or(|rate| rate > cap.into()) => {
                Format::Mp3UpTo(cap)
            }
            _ => Format::Original,
        }
    }

    /// For a song that has to be converted anyway.
    pub(crate) fn fallback(self) -> Format {
        self.kbps().map_or(Format::Mp3, Format::Mp3UpTo)
    }
}

/// Sizes offered for the covers kept on this device, in MiB.
pub const COVER_LIMITS: [u32; 4] = [128, 256, 512, 1024];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub quality: Quality,
    pub leveling: Leveling,
    /// Off until the listener asks for it, as it changes the server.
    pub report_plays: bool,
    pub cover_limit: u32,
    /// Ask before replacing a queue that has songs added by hand.
    pub ask_replace: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            quality: Quality::Original,
            leveling: Leveling::Off,
            report_plays: false,
            cover_limit: COVER_LIMITS[0],
            ask_replace: true,
        }
    }
}

impl Preferences {
    pub(crate) fn restore(db: &Store) -> Result<Self, music_storage::Error> {
        let mut saved: Self = db.get(KEY)?.unwrap_or_default();
        if !COVER_LIMITS.contains(&saved.cover_limit) {
            saved.cover_limit = COVER_LIMITS[0];
        }
        Ok(saved)
    }

    pub(crate) fn cover_bytes(self) -> u64 {
        u64::from(self.cover_limit) * MIB
    }
}

/// Who is signed in, for Settings. Never a password, a key or a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub server: String,
    /// None when signed in with an API key.
    pub username: Option<String>,
    pub version: Option<Arc<str>>,
}

impl Worker {
    fn change_preferences(&mut self, change: impl FnOnce(&mut Preferences)) -> bool {
        let mut next = self.snapshot.preferences;
        change(&mut next);
        if next == self.snapshot.preferences {
            return false;
        }
        self.snapshot.preferences = next;
        self.update_cache(move |db| db.put(KEY, &next));
        true
    }

    /// The current song keeps the quality it began with.
    pub fn set_quality(&mut self, quality: Quality) {
        if self.change_preferences(|p| p.quality = quality) {
            self.upcoming = None;
            let kbps = quality.kbps().unwrap_or(0);
            self.journal.record("audio", "quality_kbps", kbps.into());
        }
    }

    pub fn set_leveling(&mut self, mode: Leveling) {
        if self.change_preferences(|p| p.leveling = mode) {
            self.apply_leveling();
            self.engine.prepare_adjustment();
        }
    }

    pub(super) fn apply_leveling(&self) {
        let mode = self.snapshot.preferences.leveling;
        let gain = self
            .queue
            .current()
            .and_then(|track| track.replay_gain)
            .map_or(1., |tags| mode.multiplier(tags));
        self.engine.set_replay_gain(gain);
    }

    pub fn set_report_plays(&mut self, on: bool) {
        if self.change_preferences(|p| p.report_plays = on) {
            self.plays.restart(
                self.snapshot.track_revision,
                self.playback_epoch,
                self.engine.position_ms(),
            );
        }
    }

    pub fn set_ask_replace(&mut self, on: bool) {
        self.change_preferences(|p| p.ask_replace = on);
    }

    pub fn set_cover_limit(&mut self, mib: u32) {
        if COVER_LIMITS.contains(&mib) && self.change_preferences(|p| p.cover_limit = mib) {
            self.sweep_covers();
        }
    }

    /// Measure the covers on disk and bring them back under the limit.
    pub fn sweep_covers(&mut self) {
        // Clearing goes below any limit and ends with a count. A second
        // sweep would replace it halfway.
        if !self.snapshot.clearing_covers {
            self.sweep(self.snapshot.preferences.cover_bytes(), false);
        }
    }

    /// A download reached the disk. Go a little below the limit, so a full
    /// cache isn't scanned again for every cover.
    pub fn cover_saved(&mut self, bytes: u64) {
        // One read from the disk changes nothing.
        if bytes == 0 {
            return;
        }
        self.covers_saved += bytes;
        let Some(used) = &mut self.snapshot.cover_bytes else {
            return;
        };
        *used += bytes;
        let limit = self.snapshot.preferences.cover_bytes();
        if *used > limit && !self.snapshot.clearing_covers {
            self.sweep(limit - limit / 16, false);
            // Unknown until this sweep ends, which also keeps it the only one.
            self.snapshot.cover_bytes = None;
        }
    }

    pub fn clear_covers(&mut self) {
        if self.snapshot.clearing_covers {
            return;
        }
        self.snapshot.clearing_covers = true;
        self.journal.record("storage", "covers_cleared", 0);
        self.sweep(0, true);
    }

    fn sweep(&mut self, limit: u64, clearing: bool) {
        let Some(cache) = self.store.covers() else {
            self.snapshot.clearing_covers = false;
            return;
        };
        let keep: HashSet<PathBuf> = self
            .covers_in_use()
            .into_iter()
            .map(|id| cache.path(&id))
            .collect();
        self.cover_sweeps += 1;
        self.covers_saved = 0;
        let before = self.snapshot.cover_bytes;
        let current = self.cover_sweeps;
        let work = cache.sweep(limit, keep);
        self.start(
            async move { tokio::task::spawn_blocking(work).await },
            move |this, result| {
                let latest = current == this.cover_sweeps;
                if let Ok(Ok(swept)) = result {
                    this.forget_covers(&swept.removed);
                    // A later sweep has taken over the count.
                    if latest && swept.complete {
                        // The scan may have missed a download. Counting one
                        // twice only brings the next sweep forward.
                        this.snapshot.cover_bytes = Some(swept.bytes + this.covers_saved);
                    }
                } else {
                    if clearing {
                        this.journal.record("storage", "write_failed", 0);
                        this.error("Could not clear the saved covers.");
                    }
                    // Keep counting, so the next download tries again.
                    if latest && this.snapshot.cover_bytes.is_none() {
                        this.snapshot.cover_bytes = before.map(|used| used + this.covers_saved);
                    }
                }
                if latest {
                    this.snapshot.clearing_covers = false;
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn leveling_only_boosts_with_headroom_for_this_song() {
        for (tags, song, album) in [
            (json!({"trackGain": -6.02}), 0.5, 0.5),
            (json!({"albumGain": -6.02, "trackGain": 0}), 1., 0.5),
            (json!({"albumGain": 12, "albumPeak": 0.5}), 1., 1.),
            (json!({"albumGain": 12, "trackPeak": 0.5}), 1., 1.),
            (json!({"trackGain": 12, "trackPeak": 0}), 1., 1.),
            (json!({"trackGain": 0.01, "trackPeak": 1.15}), 1., 1.),
            (
                json!({"trackGain": 25, "albumGain": -6.02, "trackPeak": 0.04}),
                15.849,
                0.5,
            ),
            (
                json!({"albumGain": 12, "albumPeak": 0.4, "trackPeak": 0.8}),
                1.25,
                1.25,
            ),
            (
                json!({"trackGain": 6.02, "trackPeak": 0.4, "albumPeak": 1}),
                2.,
                2.,
            ),
        ] {
            let track: crate::TrackInfo =
                serde_json::from_value(json!({"replayGain":tags})).unwrap();
            let gain = track.replay_gain.unwrap();
            for (mode, expected) in [(Leveling::Song, song), (Leveling::Album, album)] {
                assert!(
                    (mode.multiplier(gain) - expected).abs() < 0.001,
                    "{mode:?} {tags}"
                );
            }
        }
    }
}
