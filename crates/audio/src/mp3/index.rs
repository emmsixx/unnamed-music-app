//! A sparse index of frames already seen on one original response. Nothing
//! here retains audio, URLs or credentials. All access is on playback workers.
use crate::Error;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Seek, SeekFrom},
    sync::{Arc, Mutex},
};

pub(crate) const PREROLL_MS: u32 = 350;
const MAX_POINTS: usize = 4096;

/// A known MPEG frame and its presentation time in source samples. A
/// timestamp can fall between two milliseconds at e.g. 44.1 kHz.
#[derive(Clone, Copy)]
pub struct Mp3Point {
    pub(crate) offset: u64,
    pub(crate) sample: u64,
    pub(crate) rate: u32,
    pub(crate) total: Option<u64>,
    bytes: u16,
    fingerprint: u64,
}

fn fingerprint(packet: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    packet.hash(&mut hasher);
    hasher.finish()
}

impl Mp3Point {
    pub fn offset(self) -> u64 {
        self.offset
    }

    pub fn position_ms(self) -> u32 {
        (self.sample * 1000 / u64::from(self.rate)).min(u64::from(u32::MAX)) as u32
    }

    // HTTP validators cover representation changes. Also check that the
    // packet really starts at this byte before relying on its timestamp.
    pub(crate) fn verify(self, input: &mut (impl Read + Seek)) -> Result<(), Error> {
        let mut frame = vec![0; self.bytes.into()];
        input.read_exact(&mut frame).map_err(|_| Error::Stream)?;
        if fingerprint(&frame) != self.fingerprint {
            return Err(Error::Seek);
        }
        input
            .seek(SeekFrom::Start(self.offset))
            .map_err(|_| Error::Stream)?;
        Ok(())
    }
}

#[derive(Default)]
struct Points {
    entries: Vec<Mp3Point>,
    stride: u64,
}

/// The owner must scope this to one track and one validated representation.
#[derive(Clone, Default)]
pub struct Mp3Index(Arc<Mutex<Points>>);

impl Mp3Index {
    pub fn before(&self, target_ms: u32) -> Option<Mp3Point> {
        let limit = target_ms.checked_sub(PREROLL_MS)?;
        let points = self.0.lock().ok()?;
        let end = points.entries.partition_point(|p| p.position_ms() < limit);
        end.checked_sub(1).map(|i| points.entries[i])
    }

    /// Return the earliest sample worth indexing next. Overlapping
    /// observations may finish out of order after a rapid series of seeks.
    pub(super) fn remember(
        &self,
        offset: u64,
        sample: u64,
        rate: u32,
        total: Option<u64>,
        data: &[u8],
    ) -> Option<u64> {
        let mut points = self.0.lock().ok()?;
        if points.stride == 0 {
            points.stride = u64::from(rate) * 2;
        }
        if let Some(last) = points.entries.last() {
            if last.rate != rate || last.total != total {
                return None;
            }
            if sample < last.sample + points.stride {
                return Some(last.sample + points.stride);
            }
            if offset <= last.offset {
                return None;
            }
        }
        // Keep the first and most recent regions of long mixes accessible.
        if points.entries.len() == MAX_POINTS {
            let mut every_other = false;
            points.entries.retain(|_| {
                every_other = !every_other;
                every_other
            });
            points.stride *= 2;
        }
        points.entries.push(Mp3Point {
            offset,
            sample,
            rate,
            total,
            bytes: u16::try_from(data.len()).ok()?,
            fingerprint: fingerprint(data),
        });
        Some(sample + points.stride)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn offsets_leave_decoder_preroll_and_a_changed_frame_is_rejected() {
        let index = Mp3Index::default();
        for n in 1..=4 {
            index
                .remember(n * 4, n * 2 * 44_100, 44_100, None, b"abcd")
                .unwrap();
        }
        assert!(index.before(2_349).is_none());
        let point = index.before(6_300).unwrap();
        assert_eq!((point.position_ms(), point.offset()), (4_000, 8));
        let mut original = Cursor::new(b"12345678abcd");
        original.set_position(point.offset());
        point.verify(&mut original).unwrap();
        assert_eq!(original.position(), point.offset());
        let mut other = Cursor::new(b"12345678abce");
        other.set_position(point.offset());
        assert_eq!(point.verify(&mut other), Err(Error::Seek));
    }

    #[test]
    fn the_index_stays_bounded_and_keeps_both_ends_of_long_recordings() {
        let index = Mp3Index::default();
        for n in 1..=20_000 {
            index
                .remember(n * 400, n * 96_000, 48_000, None, b"abcd")
                .unwrap();
        }
        assert!(index.0.lock().unwrap().entries.len() <= MAX_POINTS);
        assert_eq!(index.before(2_400).unwrap().offset(), 400);
        assert!(index.before(40_000_000).unwrap().position_ms() >= 39_980_000);
    }
}
