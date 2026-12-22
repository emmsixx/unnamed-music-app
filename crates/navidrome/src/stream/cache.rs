//! Reuse validated bytes only within one original. The active decoder,
//! its read-ahead and its small container probes share a single byte budget.
use super::{BUFFER_BYTES, Error, Stream, headers::Representation, probes, window};
use std::sync::{Mutex, MutexGuard};
use tokio::sync::watch;

pub(super) struct SeekCache {
    total: u64,
    state: Mutex<State>,
}

struct State {
    active: Option<watch::Sender<bool>>,
    probes: Option<probes::Probes>,
    last: Option<(window::Retained, probes::Reservation)>,
    trailer_bytes: usize,
    trailer: Option<window::Reader>,
}

impl State {
    fn open(
        &mut self,
        total: u64,
        offset: u64,
    ) -> (probes::Reservation, window::Reader, window::Writer) {
        // Keep the original probe reservation with the deque so their sum
        // never exceeds the encoded audio budget, even on a backward seek.
        if let Some((last, capture)) = self.last.take()
            && let Some((input, output)) = last.resume(offset, total, BUFFER_BYTES - capture.bytes)
        {
            return (capture, input, output);
        }
        let mut capture = self
            .probes
            .as_mut()
            .map(|p| p.reserve(total, offset))
            .unwrap_or_default();
        capture.bytes += self.trailer_bytes;
        let (input, output) = window::with_limit(offset, Some(total), BUFFER_BYTES - capture.bytes);
        (capture, input, output)
    }
}

impl SeekCache {
    pub(super) fn new(total: u64, representation: &Representation) -> Option<Self> {
        representation.if_range()?;
        let large = total > BUFFER_BYTES as u64;
        // Never shrink the opening window below the size of a small file.
        // Use only the spare bytes for an independent metadata request so
        // the original can still finish and supply all subsequent seeks.
        let trailer_bytes = if !representation.may_probe_tail() {
            0
        } else if large {
            probes::TAIL as usize
        } else {
            (probes::TAIL as usize).min(BUFFER_BYTES - total as usize)
        };
        if !large && trailer_bytes == 0 {
            return None;
        }
        Some(Self {
            total,
            state: Mutex::new(State {
                active: None,
                probes: (large && !representation.is_mp3())
                    .then(|| probes::Probes::new(representation.is_ogg())),
                last: None,
                trailer_bytes,
                trailer: None,
            }),
        })
    }

    pub(super) fn reusable_window(&self) -> bool {
        self.total > BUFFER_BYTES as u64
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn claim(
        &self,
        cancelled: &watch::Sender<bool>,
        active: impl FnOnce() -> bool,
    ) -> Result<(), Error> {
        let mut state = self.state();
        // A superseded job can still reach this point after the next
        // seek. Check its voice while ownership cannot change.
        if !active() {
            return Err(Error::Interrupted);
        }
        if let Some(previous) = state.active.replace(cancelled.clone()) {
            previous.send_replace(true);
        }
        Ok(())
    }

    pub(super) fn start(
        &self,
        offset: u64,
        cancelled: &watch::Sender<bool>,
    ) -> Option<(probes::Reservation, window::Reader, window::Writer)> {
        let mut state = self.state();
        if *cancelled.borrow() {
            return None;
        }
        let (capture, input, output) = state.open(self.total, offset);
        if self.reusable_window() {
            state.last = Some((output.retain(), capture));
        }
        Some((capture, input, output))
    }

    pub(super) fn remember(&self, capture: &probes::Reservation, offset: u64, bytes: &[u8]) {
        if let Some(pages) = &mut self.state().probes {
            pages.remember(capture, offset, bytes);
        }
    }

    // MP4 and Ogg readers may inspect the end of a file before consuming
    // its opening packets. Fetch only the requested trailer, leaving the
    // original connection and decoder cursor alone. Charge the trailer
    // against the same memory limit when creating the main window.
    pub(super) fn probe(&self, stream: &Stream, output: &mut [u8]) -> Result<Option<usize>, Error> {
        let offset = stream.cursor;
        let size = self.total - offset;
        {
            let mut state = self.state();
            if let Some(input) = &state.trailer
                && let Some(n) = input.cached(offset, output)
            {
                return Ok(Some(n));
            }
            if let Some(pages) = &mut state.probes
                && let Some(n) = pages.read(offset, output)
            {
                return Ok(Some(n));
            }
            if size > state.trailer_bytes as u64
                || stream.source.reopened
                || state.trailer.is_some()
            {
                return Ok(None);
            }
        }
        // Do not hold the cache lock while waiting on the network. A
        // newer request must be able to claim the window and cancel us.
        if self.total <= BUFFER_BYTES as u64
            && let Some(reader) = &stream.reader
            && let Some(n) = stream
                .runtime
                .block_on(reader.input.pending_trailer(self.total, offset, output))
        {
            return Ok(Some(n));
        }
        let (input, writer) = window::with_limit(offset, Some(self.total), size as usize);
        let requested = std::time::Instant::now();
        stream
            .runtime
            .block_on(stream.source.fill_active(offset, None, writer))?;
        (stream.source.report)(super::StreamEvent::TrailerReadMs(
            requested.elapsed().as_millis() as u64,
        ));
        let mut state = self.state();
        if *stream.source.cancelled.borrow() {
            return Err(Error::Interrupted);
        }
        let n = input.cached(offset, output).ok_or(Error::Interrupted)?;
        state.trailer = Some(input);
        Ok(Some(n))
    }
}
