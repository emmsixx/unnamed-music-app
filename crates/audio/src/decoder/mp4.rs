//! Symphonia 0.6 exposes MP4 sample-table duration but not track edits.
//! Observe the demuxer's own reads. Never scan media payload, fetch another
//! range, or allocate based on a box size.
use std::sync::OnceLock;
use symphonia::core::formats::{FormatReader, Track, well_known::FORMAT_ID_ISOMP4};

const PATH: [&[u8; 4]; 4] = [b"moov", b"trak", b"edts", b"elst"];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Edit {
    duration: u64,
    start: u64,
}

impl Edit {
    fn parse(body: &[u8]) -> Option<Self> {
        // Only a single, non-empty edit at normal rate can describe a
        // simple encoder lead-in. Signed negative times are empty edits.
        if body.get(1..8)? != [0, 0, 0, 0, 0, 0, 1] || !body.ends_with(&[0, 1, 0, 0]) {
            return None;
        }
        let (duration, start) = match (body[0], body.len()) {
            (0, 20) => (
                u64::from(u32::from_be_bytes(body[8..12].try_into().ok()?)),
                u64::try_from(i32::from_be_bytes(body[12..16].try_into().ok()?)).ok()?,
            ),
            (1, 28) => (
                u64::from_be_bytes(body[8..16].try_into().ok()?),
                u64::try_from(i64::from_be_bytes(body[16..24].try_into().ok()?)).ok()?,
            ),
            _ => return None,
        };
        (start > 0 && duration > 0).then_some(Self { duration, start })
    }

    pub fn samples(
        &self,
        format: &dyn FormatReader,
        track: &Track,
        rate: u32,
    ) -> Option<(u64, u64)> {
        let movie = format.media_info();
        let base = movie.time_base?;
        if format.format_info().format != FORMAT_ID_ISOMP4
            || format.tracks().len() != 1
            || track.start_ts.get() != 0
            || track.delay.is_some()
            || track.padding.is_some()
            || track.time_base?.numer.get() != 1
            || track.time_base?.denom.get() != rate
            || base.numer.get() != 1
        {
            return None;
        }
        self.frames(
            track.num_frames?,
            rate,
            base.denom.get(),
            movie.duration?.get(),
        )
    }

    fn frames(&self, total: u64, rate: u32, scale: u32, movie: u64) -> Option<(u64, u64)> {
        // Media time uses samples. Duration uses the coarser movie clock.
        // Keep sample-table precision only when both endpoints agree to
        // within one movie tick. Ignore arbitrary cuts and inconsistent tags.
        let count = total.checked_sub(self.start)?;
        let samples = u128::from(count) * u128::from(scale);
        // Some muxers round the movie up and the edit down, e.g. at
        // 44.1 kHz. Check each against the exact sample count.
        let agrees =
            |ticks: u64| samples.abs_diff(u128::from(ticks) * u128::from(rate)) < u128::from(rate);
        (count > 0 && self.start <= u64::from(rate) && agrees(movie) && agrees(self.duration))
            .then_some((self.start, count))
    }
}

/// Walk only the box headers on the edit path and copy at most one entry.
/// Absolute offsets let the demuxer seek over an mdat of any size.
pub(super) struct Probe<'a> {
    result: &'a OnceLock<Edit>,
    pub position: u64,
    next: u64,
    limit: u64,
    depth: usize,
    bytes: [u8; 28],
    used: usize,
    needed: usize,
}

impl<'a> Probe<'a> {
    pub fn new(result: &'a OnceLock<Edit>, length: Option<u64>) -> Self {
        Self {
            result,
            position: 0,
            next: 0,
            limit: length.unwrap_or(u64::MAX),
            depth: 0,
            bytes: [0; 28],
            used: 0,
            needed: 8,
        }
    }

    // None retires the observer on success or on any unsupported layout.
    pub fn read(&mut self, bytes: &[u8]) -> Option<()> {
        let base = self.position;
        self.position = base.checked_add(bytes.len() as u64)?;
        while self.next < self.position {
            let start = usize::try_from(self.next.checked_sub(base)?).ok()?;
            let take = (self.needed - self.used).min(bytes.len() - start);
            self.bytes[self.used..self.used + take].copy_from_slice(&bytes[start..start + take]);
            self.next += take as u64;
            self.used += take;
            if self.used < self.needed {
                break;
            }
            if self.depth == PATH.len() {
                let _ = self.result.set(Edit::parse(&self.bytes[..self.used])?);
                return None;
            }
            let size = match u32::from_be_bytes(self.bytes[..4].try_into().ok()?) {
                0 => return None,
                1 if self.used == 8 => {
                    self.needed = 16;
                    continue;
                }
                1 => u64::from_be_bytes(self.bytes[8..16].try_into().ok()?),
                other => u64::from(other),
            };
            let body = size.checked_sub(self.used as u64)?;
            let end = self.next.checked_add(body)?;
            if end > self.limit {
                return None;
            }
            self.used = 0;
            self.needed = 8;
            if &self.bytes[4..8] == PATH[self.depth] {
                self.depth += 1;
                self.limit = end;
                if self.depth == PATH.len() {
                    if !matches!(body, 20 | 28) {
                        return None;
                    }
                    self.needed = body as usize;
                }
            } else {
                self.next = end;
            }
            if self.limit - self.next < self.needed as u64 {
                return None;
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests;
