//! Schedule cache misses on the control worker. Waiting for more audio
//! holds no async task, network reservation or slot for reading local files.
use crate::Snapshot;
use music_navidrome::StreamBuffer;
use std::time::Duration;

#[derive(Default)]
pub(crate) enum Downloads {
    #[default]
    Local,
    Opening,
    Streaming {
        buffer: StreamBuffer,
        length: Option<u64>,
    },
}

impl Downloads {
    pub(crate) fn opening(&mut self, local: bool) {
        *self = if local { Self::Local } else { Self::Opening };
    }

    pub(crate) fn streaming(&mut self, buffer: StreamBuffer, length: Option<u64>) {
        *self = Self::Streaming { buffer, length };
    }

    pub(super) fn budget(&self, state: &Snapshot) -> Budget {
        match self {
            _ if !state.playing => Budget::Parallel,
            Self::Local => Budget::Parallel,
            Self::Opening => Budget::Wait,
            Self::Streaming { buffer, length } => match buffer.available() {
                None => Budget::Parallel,
                Some(bytes) => allowance(bytes, *length, state.duration_ms(), state.speed),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum Budget {
    Wait,
    Single,
    Parallel,
}

impl Budget {
    pub(super) fn allows(self, downloading: usize, waited: Duration) -> bool {
        match self {
            // Permit one transfer at a time even if an opening stalls.
            Self::Wait => downloading == 0 && waited >= Duration::from_secs(3),
            Self::Single => downloading == 0,
            Self::Parallel => true,
        }
    }
}

// Estimate only for artwork priority. VBR timing and seek accuracy always
// come from the decoder. Leave room for probes and history in the 2 MiB window.
fn allowance(ahead: u64, length: Option<u64>, ms: u32, speed: u16) -> Budget {
    let reserve = crate::playback::encoded_bytes_per_second(length, ms, speed)
        .unwrap_or(96 * 1024 * u64::from(speed) / 100)
        .clamp(64 * 1024, 384 * 1024);
    if ahead < reserve {
        Budget::Wait
    } else if ahead < reserve * 4 {
        Budget::Single
    } else {
        Budget::Parallel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_budget_follows_source_consumption_and_stays_inside_the_window() {
        let len = Some(192_000 * 180);
        assert_eq!(allowance(200_000, len, 180_000, 50), Budget::Single);
        assert_eq!(allowance(200_000, len, 180_000, 100), Budget::Single);
        assert_eq!(allowance(200_000, len, 180_000, 200), Budget::Wait);
        assert_eq!(allowance(768_000, len, 180_000, 100), Budget::Parallel);
        assert_eq!(allowance(768_000, len, 180_000, 200), Budget::Single);
        assert_eq!(allowance(96 * 1024, None, 0, 100), Budget::Single);
        assert_eq!(allowance(96 * 1024, len, 0, 200), Budget::Wait);
        assert_eq!(allowance(60 * 1024, Some(10), 300_000, 50), Budget::Wait);
        assert_eq!(
            allowance(1536 * 1024, Some(u64::MAX), 1, 200),
            Budget::Parallel
        );
    }

    #[test]
    fn a_stall_releases_only_one_download_and_pausing_releases_all() {
        let budget = Downloads::Opening;
        let mut state = Snapshot {
            playing: true,
            ..Default::default()
        };
        assert!(!budget.budget(&state).allows(0, Duration::from_millis(2999)));
        assert!(budget.budget(&state).allows(0, Duration::from_secs(3)));
        assert!(!budget.budget(&state).allows(1, Duration::from_secs(30)));
        assert!(!Budget::Single.allows(1, Duration::ZERO));
        assert!(Downloads::Local.budget(&state).allows(3, Duration::ZERO));
        state.playing = false;
        assert!(budget.budget(&state).allows(3, Duration::ZERO));
    }
}
