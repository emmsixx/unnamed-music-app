//! A bounded byte window written by the network and read by the decoder.
//! Keep consumed bytes until their space is needed. Frame searches can then
//! move in either direction without another HTTP request or a second cache.
use super::{BUFFER_BYTES, Error};
use std::{collections::VecDeque, fmt, io, sync::Arc};
use tokio::{runtime::Handle, sync::watch};

// Keep a small distance behind the decoder on large originals. Otherwise a
// fast network can evict the first packets before the MP3 timing worker even
// starts. The observer never controls the cursor or blocks the decoder.
pub(super) const HISTORY_BYTES: usize = 128 * 1024;

#[derive(Default)]
struct Window {
    start: u64,
    bytes: Arc<VecDeque<u8>>,
    closed: bool,
}

impl Window {
    fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    fn copy(&self, offset: u64, out: &mut [u8]) -> Option<usize> {
        let index = usize::try_from(offset.checked_sub(self.start)?).ok()?;
        if index >= self.bytes.len() {
            return Some(0);
        }
        let (a, b) = self.bytes.as_slices();
        let src = if index < a.len() {
            &a[index..]
        } else {
            &b[index - a.len()..]
        };
        let n = src.len().min(out.len());
        out[..n].copy_from_slice(&src[..n]);
        Some(n)
    }
}

/// An entire original that fit in one window. Reuse the same allocation for
/// seeks while this song is playing. No socket, credentials or disk cache.
#[derive(Clone)]
pub struct BufferedAudio(Arc<VecDeque<u8>>);

impl AsRef<[u8]> for BufferedAudio {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slices().0
    }
}

impl PartialEq for BufferedAudio {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for BufferedAudio {}

impl fmt::Debug for BufferedAudio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BufferedAudio")
            .field("len", &self.0.len())
            .finish()
    }
}

pub(super) struct Writer {
    window: watch::Sender<Window>,
    consumed: watch::Receiver<u64>,
    limit: usize,
    expected: Option<u64>,
}

/// A read-only view for scheduling lower-priority network downloads. The
/// receivers share the existing channels, never the byte allocation itself.
pub(super) struct Progress {
    window: watch::Receiver<Window>,
    consumed: watch::Receiver<u64>,
}

impl Progress {
    pub(super) fn remaining(&self) -> Option<u64> {
        // Keep the same lock order as Reader::read and Writer::write.
        let window = self.window.borrow();
        (!window.closed).then(|| window.end().saturating_sub(*self.consumed.borrow()))
    }
}

pub(super) struct Reader {
    window: watch::Receiver<Window>,
    consumed: watch::Sender<u64>,
    whole_file: bool,
}

/// Only kept for large, range-validated originals. Moving the deque under
/// the watch lock retires both the previous reader and its producer. A
/// seek can reuse the allocation even if the old task is still unwinding.
pub(super) struct Retained(watch::Sender<Window>);

impl Retained {
    pub(super) fn resume(self, offset: u64, length: u64, limit: usize) -> Option<(Reader, Writer)> {
        let mut window = self.0.send_replace(Window {
            closed: true,
            ..Window::default()
        });
        if !(window.start..window.end()).contains(&offset) {
            return None;
        }
        window.closed = false;
        Some(from_window(window, offset, Some(length), limit))
    }
}

/// A timing pass may follow the original bytes, but must never move the
/// decoder's cursor, hold up eviction or open a second HTTP request.
pub(super) struct Observer {
    window: watch::Receiver<Window>,
    runtime: Handle,
    offset: u64,
    length: u64,
}

impl io::Read for Observer {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.offset == self.length {
            return Ok(0);
        }
        loop {
            {
                let window = self.window.borrow_and_update();
                let n = window
                    .copy(self.offset, out)
                    .ok_or(io::ErrorKind::BrokenPipe)?;
                if n > 0 {
                    self.offset += n as u64;
                    return Ok(n);
                }
                if window.closed {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
            }
            // Cancellation, a jump to a different range and a lost socket
            // all invalidate an unfinished count. Only the real end is EOF.
            self.runtime
                .block_on(self.window.changed())
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
    }
}

#[cfg(test)]
pub(super) fn channel(offset: u64, length: Option<u64>) -> (Reader, Writer) {
    with_limit(offset, length, BUFFER_BYTES)
}

/// A server can deny range requests even for an M4A with its index at the
/// end. Waiting across a gap is safe only when no byte can be evicted and
/// the writer can reach EOF without depending on the decoder's cursor.
pub(super) fn whole_file(length: u64) -> (Reader, Writer) {
    debug_assert!(length <= BUFFER_BYTES as u64);
    let (mut input, output) = with_limit(0, Some(length), BUFFER_BYTES);
    input.whole_file = true;
    (input, output)
}

pub(super) fn with_limit(offset: u64, length: Option<u64>, limit: usize) -> (Reader, Writer) {
    debug_assert!((1..=BUFFER_BYTES).contains(&limit));
    let capacity = length
        .map(|len| len.saturating_sub(offset).min(limit as u64) as usize)
        .unwrap_or(limit);
    let window = Window {
        start: offset,
        bytes: Arc::new(VecDeque::with_capacity(capacity)),
        closed: false,
    };
    from_window(window, offset, length, limit)
}

fn from_window(window: Window, offset: u64, length: Option<u64>, limit: usize) -> (Reader, Writer) {
    let (tx, rx) = watch::channel(window);
    let (consumed, cursor) = watch::channel(offset);
    (
        Reader {
            window: rx,
            consumed,
            whole_file: false,
        },
        Writer {
            window: tx,
            consumed: cursor,
            limit,
            expected: length,
        },
    )
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Retained may outlive the producer. Wake blocked readers on every
        // exit, including cancellation and failed HTTP responses.
        self.window.send_modify(|window| window.closed = true);
    }
}

impl Writer {
    pub(super) fn progress(&self) -> Progress {
        Progress {
            window: self.window.subscribe(),
            consumed: self.consumed.clone(),
        }
    }

    pub(super) fn retain(&self) -> Retained {
        Retained(self.window.clone())
    }

    pub(super) fn end(&self) -> u64 {
        self.window.borrow().end()
    }

    /// A drag or repeated skip can briefly start several decoders. If there
    /// is plenty of audio ready, give the cursor a chance to settle before
    /// starting another GET. Never delay reads from the retained bytes.
    pub(super) async fn wait_for_refill(&mut self, end: u64) -> Result<(), Error> {
        let refill_at = end.saturating_sub(512 * 1024);
        if *self.consumed.borrow() < refill_at {
            let ready = self.consumed.wait_for(|&cursor| cursor >= refill_at);
            if let Ok(Err(_)) = tokio::time::timeout(super::Duration::from_millis(180), ready).await
            {
                return Err(Error::Interrupted);
            }
        }
        Ok(())
    }

    pub(super) fn complete(self) -> Option<BufferedAudio> {
        let length = self.expected?;
        let window = self.window.borrow();
        // No start offset or eviction, so the deque has never wrapped.
        (window.start == 0 && length != 0 && window.bytes.as_slices().0.len() as u64 == length)
            .then(|| BufferedAudio(window.bytes.clone()))
    }

    pub(super) async fn write(&mut self, mut data: &[u8]) -> Result<(), Error> {
        let history = if self.expected.is_some_and(|len| len > BUFFER_BYTES as u64) {
            HISTORY_BYTES.min(self.limit / 8)
        } else {
            0
        };
        while !data.is_empty() {
            // Both halves access the window before the cursor. This keeps a
            // backward read and its new eviction boundary atomic to the writer.
            let mut retired = false;
            let wrote = self.window.send_if_modified(|window| {
                if window.closed {
                    retired = true;
                    return false;
                }
                let consumed = (*self.consumed.borrow_and_update() - window.start) as usize;
                let free = self.limit - window.bytes.len();
                let n = data.len().min(free + consumed.saturating_sub(history));
                let evict = n.saturating_sub(free);
                // Only complete() shares the allocation, consuming the writer.
                let bytes = Arc::get_mut(&mut window.bytes).expect("exclusive window writer");
                bytes.drain(..evict);
                window.start += evict as u64;
                bytes.extend(&data[..n]);
                data = &data[n..];
                n != 0
            });
            if retired {
                return Err(Error::Interrupted);
            }
            if !wrote {
                self.consumed
                    .changed()
                    .await
                    .map_err(|_| Error::Interrupted)?;
            }
        }
        Ok(())
    }
}

impl Reader {
    pub(super) async fn wait_for_prefix(&mut self, bytes: u64) {
        // Do not consume, pin or copy any bytes. A failed transfer must
        // also release the decoder to read the valid prefix and its error.
        let _ = self
            .window
            .wait_for(|window| window.closed || window.end() >= bytes)
            .await;
    }

    pub(super) fn cached(&self, offset: u64, out: &mut [u8]) -> Option<usize> {
        self.window.borrow().copy(offset, out).filter(|&n| n != 0)
    }

    /// A short original can already be in the socket when a decoder
    /// jumps past its first packet. Give the writer a chance to catch up
    /// without moving the main cursor or waiting on a distant download.
    pub(super) async fn pending_trailer(
        &self,
        total: u64,
        offset: u64,
        out: &mut [u8],
    ) -> Option<usize> {
        let mut input = self.window.clone();
        {
            let window = input.borrow();
            if window.start != 0 || total.saturating_sub(window.end()) > 256 * 1024 {
                return None;
            }
        }
        // Only wait once. A partial chunk must not renew the deadline.
        let ready = input.wait_for(|window| window.closed || window.end() == total);
        let window = tokio::time::timeout(super::Duration::from_millis(4), ready)
            .await
            .ok()?
            .ok()?;
        if window.end() != total {
            return None;
        }
        window.copy(offset, out)
    }

    pub(super) fn observer(&self, runtime: Handle, length: u64, offset: u64) -> Observer {
        Observer {
            window: self.window.clone(),
            runtime,
            offset,
            length,
        }
    }

    /// None means the decoder needs a fresh range. A rolling window may
    /// wait for sequential reads only, never to fill a gap after a jump.
    pub(super) async fn read(&mut self, offset: u64, out: &mut [u8]) -> Option<usize> {
        loop {
            {
                let window = self.window.borrow_and_update();
                let n = window.copy(offset, out)?;
                if n > 0 {
                    self.consumed.send_replace(offset + n as u64);
                    return Some(n);
                }
                if !self.whole_file && offset != *self.consumed.borrow() {
                    return None;
                }
                if window.closed {
                    return Some(0);
                }
            }
            if self.window.changed().await.is_err() {
                return Some(0);
            }
        }
    }
}
