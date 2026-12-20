//! A bounded byte window shared only by the network and decoder workers.
//! Keep consumed bytes until their space is needed. Frame searches can then
//! move in either direction without another HTTP request or a second cache.
use super::{BUFFER_BYTES, Error};
use std::collections::VecDeque;
use tokio::sync::watch;

struct Window {
    start: u64,
    bytes: VecDeque<u8>,
}

pub(super) struct Writer {
    window: watch::Sender<Window>,
    consumed: watch::Receiver<u64>,
}

pub(super) struct Reader {
    window: watch::Receiver<Window>,
    consumed: watch::Sender<u64>,
}

pub(super) fn channel(offset: u64) -> (Reader, Writer) {
    let (tx, rx) = watch::channel(Window {
        start: offset,
        bytes: VecDeque::with_capacity(BUFFER_BYTES),
    });
    let (consumed, cursor) = watch::channel(offset);
    (
        Reader {
            window: rx,
            consumed,
        },
        Writer {
            window: tx,
            consumed: cursor,
        },
    )
}

impl Writer {
    pub(super) async fn write(&mut self, mut data: &[u8]) -> Result<(), Error> {
        while !data.is_empty() {
            // Both halves access the window before the cursor. This keeps a
            // backward read and its new eviction boundary atomic to the writer.
            let wrote = self.window.send_if_modified(|window| {
                let consumed = (*self.consumed.borrow_and_update() - window.start) as usize;
                let free = BUFFER_BYTES - window.bytes.len();
                let n = data.len().min(free + consumed);
                let evict = n.saturating_sub(free);
                window.bytes.drain(..evict);
                window.start += evict as u64;
                window.bytes.extend(&data[..n]);
                data = &data[n..];
                n != 0
            });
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
    /// None means the decoder needs a fresh range. Wait for the producer
    /// only during sequential reads, never to fill a gap after a jump.
    pub(super) async fn read(&mut self, offset: u64, out: &mut [u8]) -> Option<usize> {
        loop {
            {
                let window = self.window.borrow_and_update();
                let index = usize::try_from(offset.checked_sub(window.start)?).ok()?;
                if index < window.bytes.len() {
                    let (a, b) = window.bytes.as_slices();
                    let src = if index < a.len() {
                        &a[index..]
                    } else {
                        &b[index - a.len()..]
                    };
                    let n = src.len().min(out.len());
                    out[..n].copy_from_slice(&src[..n]);
                    self.consumed.send_replace(offset + n as u64);
                    return Some(n);
                }
                if offset != *self.consumed.borrow() {
                    return None;
                }
            }
            if self.window.changed().await.is_err() {
                return Some(0);
            }
        }
    }
}
