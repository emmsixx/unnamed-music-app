use super::Navidrome;
use music_http::{self as http, Error};
use reqwest::{Response, StatusCode, header};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{runtime::Handle, sync::watch, task::JoinHandle};

mod cache;
mod headers;
mod probes;
#[cfg(test)]
mod tests;
mod window;
use cache::SeekCache;
pub use window::BufferedAudio;

// Ahead of decoding and rate conversion, so changing speed stays responsive.
// Backpressure limits memory even for a long track or an indefinitely paused player.
const BUFFER_BYTES: usize = 2 * 1024 * 1024;
const RETRY_DELAYS_MS: [u64; 2] = [100, 350];
const RECOVERY_MS: u32 = 15_000;
const RECOVERY_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    Retrying(Error),
    Resumed,
    RetriesRestored,
    FirstRange,
    ReusedBytes(u64),
    /// Elapsed time for an additional, validated metadata range request.
    TrailerReadMs(u64),
    Buffered(BufferedAudio),
}

/// What to ask the server for. Only the original has a stable length and
/// validator, so every cached or conditional read is limited to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Original,
    /// At the bitrate the server chooses.
    Mp3,
    Mp3UpTo(u16),
}

impl Format {
    pub fn is_original(self) -> bool {
        self == Self::Original
    }

    fn name(self) -> &'static str {
        if self.is_original() { "raw" } else { "mp3" }
    }

    fn max_bit_rate(self) -> Option<String> {
        match self {
            Self::Mp3UpTo(kbps) => Some(kbps.to_string()),
            Self::Original | Self::Mp3 => None,
        }
    }
}

fn transient(error: Error) -> bool {
    matches!(
        error,
        Error::Interrupted
            | Error::Timeout
            | Error::Connection
            | Error::Status(408 | 500 | 502..=504)
    )
}

struct Media {
    server: Navidrome,
    track: String,
    format: Format,
    length: Option<u64>,
    ranges: bool,
    representation: headers::Representation,
    cache: Option<SeekCache>,
}

/// The original's account, server, length and validator travel together.
/// Keep only for seeks within the currently playing queue occurrence.
#[derive(Clone)]
pub struct SeekSource(Arc<Media>);

struct Resource {
    media: Arc<Media>,
    reopened: bool,
    received: AtomicBool,
    retries: AtomicU8,
    position_ms: Box<dyn Fn() -> u32 + Send + Sync>,
    report: Box<dyn Fn(StreamEvent) + Send + Sync>,
    failure: OnceLock<Error>,
    progress: std::sync::Mutex<Option<window::Progress>>,
    cancelled: watch::Sender<bool>,
}

/// Hold this outside the blocking decoder task. Superseding the async playback
/// job also unblocks a decoder waiting for a stalled response, even across seeks.
pub struct StreamGuard(Arc<Resource>);

impl StreamGuard {
    pub fn failure(&self) -> Option<Error> {
        self.0.failure.get().copied()
    }
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.0.cancelled.send_replace(true);
    }
}

struct ReadAhead {
    capture: probes::Reservation,
    input: window::Reader,
    task: JoinHandle<Result<(), Error>>,
}

impl Drop for ReadAhead {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The current stream may change byte windows while the decoder seeks.
/// This observer follows it without keeping a stream or credentials alive.
pub struct StreamBuffer(std::sync::Weak<Resource>);

impl StreamBuffer {
    /// Encoded bytes still ahead of the decoder. None when the transfer
    /// has finished. This is a scheduling hint, never a playback clock.
    pub fn available(&self) -> Option<u64> {
        let source = self.0.upgrade()?;
        if *source.cancelled.borrow() {
            return None;
        }
        let progress = source.progress.lock().unwrap();
        progress
            .as_ref()
            .map_or(Some(0), window::Progress::remaining)
    }
}

pub struct Stream {
    source: Arc<Resource>,
    runtime: Handle,
    reader: Option<ReadAhead>,
    cursor: u64,
    eof: bool,
    pub start_ms: u64,
}

/// The first response headers only. Don't start reading the body, allocating
/// an encoded window, or consuming the retry budget until the track is current.
pub struct StreamOpening {
    server: Navidrome,
    track: String,
    format: Format,
    seconds: u64,
    first: Result<(Response, headers::Representation), Error>,
}

fn accepts_ranges(response: &Response) -> bool {
    response
        .headers()
        .get(header::ACCEPT_RANGES)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"bytes"))
}

impl Navidrome {
    async fn open_stream(
        &self,
        id: &str,
        format: Format,
        seconds: u64,
    ) -> Result<(Response, headers::Representation), Error> {
        let seconds = seconds.to_string();
        let limit = format.max_bit_rate();
        let mut params = vec![("id", id), ("format", format.name())];
        if let Some(limit) = &limit {
            params.push(("maxBitRate", limit));
        }
        if seconds != "0" {
            params.push(("timeOffset", &seconds));
        }
        let response = http::check(
            self.request("stream", &params, true)?
                .header(header::ACCEPT_ENCODING, "identity")
                .send()
                .await?,
        )?;
        if response.status() != StatusCode::OK {
            return Err(Error::Response);
        }
        let representation = headers::Representation::read(response.headers())?;
        Ok((response, representation))
    }

    /// Request the original by default. An MP3 is either the listener's
    /// chosen quality or the fallback for a format the decoder cannot open.
    /// Offsets are in source time.
    pub async fn stream(
        &self,
        id: &str,
        format: Format,
        position_ms: u64,
    ) -> Result<Stream, Error> {
        // Without a playback clock we cannot establish sustained progress.
        self.stream_with_events(id, format, position_ms, || 0, |_| {})
            .await
    }

    /// Read the rendered source position and report typed state changes on
    /// the network worker. Both callbacks must be non-blocking.
    pub async fn stream_with_events(
        &self,
        id: &str,
        format: Format,
        position_ms: u64,
        rendered_ms: impl Fn() -> u32 + Send + Sync + 'static,
        report: impl Fn(StreamEvent) + Send + Sync + 'static,
    ) -> Result<Stream, Error> {
        self.clone()
            .begin_stream(id.to_owned(), format, position_ms)
            .await
            .into_stream(rendered_ms, report)
            .await
    }

    /// Start just the first GET while the previous track's final PCM
    /// plays. Dropping the future or the opening cancels the request.
    pub async fn open_next(self, id: String, format: Format) -> StreamOpening {
        self.begin_stream(id, format, 0).await
    }

    async fn begin_stream(self, id: String, format: Format, position_ms: u64) -> StreamOpening {
        let seconds = if !format.is_original() && self.capabilities.transcode_offset {
            position_ms / 1000
        } else {
            0
        };
        let first = self.open_stream(&id, format, seconds).await;
        StreamOpening {
            server: self,
            track: id,
            format,
            seconds,
            first,
        }
    }
}

impl StreamOpening {
    pub async fn into_stream(
        self,
        rendered_ms: impl Fn() -> u32 + Send + Sync + 'static,
        report: impl Fn(StreamEvent) + Send + Sync + 'static,
    ) -> Result<Stream, Error> {
        let Self {
            server,
            track,
            format,
            seconds,
            first,
        } = self;
        // It is safe to reopen once before receiving any bytes, including
        // for non-seekable streams. This consumes the first retry.
        let (opened, retries) = match first {
            Err(error) if transient(error) => {
                report(StreamEvent::Retrying(error));
                tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[0])).await;
                (server.open_stream(&track, format, seconds).await?, 1)
            }
            result => (result?, 0),
        };
        // A server may return the original and ignore timeOffset. When ambiguous,
        // restart at zero and seek locally rather than misreporting the clock.
        let ((response, representation), start_ms) = if seconds > 0 && accepts_ranges(&opened.0) {
            drop(opened);
            (server.open_stream(&track, format, 0).await?, 0)
        } else {
            (opened, seconds * 1000)
        };
        // A proxy may keep Content-Length but remove range support. The
        // byte count still lets us time a sequential MP3 and replay a small
        // complete original, without authorizing a network seek or retry.
        let length = response.content_length();
        let ranges = accepts_ranges(&response);
        let cache = length
            .filter(|_| format.is_original() && ranges)
            .and_then(|total| SeekCache::new(total, &representation));
        let media = Arc::new(Media {
            server,
            track,
            format,
            length,
            ranges,
            representation,
            cache,
        });
        let source = Resource::new(media, false, retries, || true, rendered_ms, report)?;
        let runtime = Handle::current();
        let reader = source
            .start(&runtime, 0, Some(response))
            .ok_or(Error::Interrupted)?;
        Ok(Stream {
            source,
            runtime,
            reader: Some(reader),
            cursor: 0,
            eof: false,
            start_ms,
        })
    }
}

impl SeekSource {
    /// Replace the previous decoder for this queue occurrence. Open lazily.
    /// Every cache miss goes through the same conditional range checks as
    /// a network recovery.
    pub fn reopen(
        &self,
        offset: u64,
        active: impl FnOnce() -> bool,
        rendered_ms: impl Fn() -> u32 + Send + Sync + 'static,
        report: impl Fn(StreamEvent) + Send + Sync + 'static,
    ) -> Result<Stream, Error> {
        if self.0.length.is_none_or(|total| offset >= total) {
            return Err(Error::Range);
        }
        Ok(Stream {
            source: Resource::new(self.0.clone(), true, 0, active, rendered_ms, report)?,
            runtime: Handle::current(),
            reader: None,
            cursor: offset,
            eof: false,
            start_ms: 0,
        })
    }
}

impl Media {
    fn range_length(&self) -> Option<u64> {
        self.length.filter(|_| self.ranges)
    }

    fn local_length(&self) -> Option<u64> {
        self.length.filter(|&n| {
            !self.ranges && self.format.is_original() && (1..=BUFFER_BYTES as u64).contains(&n)
        })
    }

    async fn range(&self, offset: u64, reopened: bool) -> Result<Response, Error> {
        let total = self
            .range_length()
            .filter(|len| offset < *len)
            .ok_or(Error::Range)?;
        // The same cap, or the server would answer with other bytes.
        let limit = self.format.max_bit_rate();
        let mut params = vec![("id", self.track.as_str()), ("format", self.format.name())];
        if let Some(limit) = &limit {
            params.push(("maxBitRate", limit));
        }
        let mut request = self
            .server
            .request("stream", &params, true)?
            .header(header::ACCEPT_ENCODING, "identity")
            .header(header::RANGE, format!("bytes={offset}-"));
        if let Some(value) = self.representation.if_range() {
            request = request.header(header::IF_RANGE, value);
        }
        let response = http::check(request.send().await?)?;
        // A proxy ignoring Range, a changed file, or a different transcode
        // must never splice the beginning of another representation into audio.
        if response.status() != StatusCode::PARTIAL_CONTENT
            || response
                .content_length()
                .is_some_and(|n| n != total - offset)
        {
            return Err(Error::Range);
        }
        self.representation
            .validate_range(response.headers(), offset, total, reopened)
            .map_err(|_| Error::Range)?;
        Ok(response)
    }
}

impl Resource {
    fn retry_delay(&self, used: u8) -> Option<Duration> {
        let delay = *RETRY_DELAYS_MS.get(usize::from(used))?;
        (used == 0 || self.received.load(Relaxed)).then(|| Duration::from_millis(delay))
    }

    // A proxy can stall before a range's headers as well as between chunks.
    // Bound only the pending read. Pausing on a full buffer must not use
    // this deadline, and the last attempt gets the full transport timeout.
    async fn read_with_deadline<T, E: Into<Error>>(
        &self,
        offset: u64,
        read: impl Future<Output = Result<T, E>>,
    ) -> Result<T, Error> {
        let result = if self.media.range_length().is_some_and(|len| offset < len)
            && self.retry_delay(self.retries.load(Relaxed)).is_some()
        {
            tokio::time::timeout(Duration::from_secs(5), read)
                .await
                .map_err(|_| Error::Timeout)?
        } else {
            read.await
        };
        result.map_err(Into::into)
    }

    async fn read_range(&self, offset: u64, verify_identity: bool) -> Result<Response, Error> {
        self.read_with_deadline(offset, self.media.range(offset, verify_identity))
            .await
    }

    fn new(
        media: Arc<Media>,
        reopened: bool,
        retries: u8,
        active: impl FnOnce() -> bool,
        rendered_ms: impl Fn() -> u32 + Send + Sync + 'static,
        report: impl Fn(StreamEvent) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, Error> {
        let cancelled = watch::channel(false).0;
        if let Some(cache) = &media.cache {
            cache.claim(&cancelled, active)?;
        }
        Ok(Arc::new(Self {
            media,
            reopened,
            // A 200 response with headers alone can still be interrupted.
            // Count it as an opening failure until a byte is actually queued.
            received: AtomicBool::new(false),
            retries: AtomicU8::new(retries),
            position_ms: Box::new(rendered_ms),
            report: Box::new(report),
            failure: OnceLock::new(),
            progress: std::sync::Mutex::default(),
            cancelled,
        }))
    }

    fn start(
        self: &Arc<Self>,
        runtime: &Handle,
        offset: u64,
        response: Option<Response>,
    ) -> Option<ReadAhead> {
        let (capture, input, output) = if let Some(cache) = &self.media.cache {
            cache.start(offset, &self.cancelled)?
        } else {
            let (input, output) = match self.media.local_length() {
                Some(total) => window::whole_file(total),
                None => window::with_limit(offset, self.media.length, BUFFER_BYTES),
            };
            (probes::Reservation::default(), input, output)
        };
        *self.progress.lock().unwrap() = Some(output.progress());
        let next = output.end();
        if next > offset {
            (self.report)(StreamEvent::ReusedBytes(next - offset));
        }
        let source = self.clone();
        let task = runtime.spawn(async move { source.fill_active(next, response, output).await });
        Some(ReadAhead {
            capture,
            input,
            task,
        })
    }

    async fn fill_active(
        &self,
        next: u64,
        response: Option<Response>,
        output: window::Writer,
    ) -> Result<(), Error> {
        let mut cancelled = self.cancelled.subscribe();
        tokio::select! {
            biased;
            _ = cancelled.wait_for(|v| *v) => Err(Error::Interrupted),
            result = self.fill(next, response, output) => result,
        }
    }

    // Start at the first good chunk of this response. A paused player can
    // download ahead, and a broken connection can coast on buffered audio.
    // Require both kinds of progress before granting another two attempts.
    fn note_progress(&self, baseline: &mut Option<(u64, u32)>, offset: u64) {
        let used = self.retries.load(Relaxed);
        if used == 0 || self.media.range_length().is_none() {
            return;
        }
        let Some((start, rendered)) = *baseline else {
            *baseline = Some((offset, (self.position_ms)()));
            return;
        };
        if offset - start >= RECOVERY_BYTES
            && (self.position_ms)().saturating_sub(rendered) >= RECOVERY_MS
            && self
                .retries
                .compare_exchange(used, 0, Relaxed, Relaxed)
                .is_ok()
        {
            *baseline = None;
            (self.report)(StreamEvent::RetriesRestored);
        }
    }

    async fn fill(
        &self,
        mut offset: u64,
        response: Option<Response>,
        mut out: window::Writer,
    ) -> Result<(), Error> {
        let mut retrying = response.is_some() && self.retries.load(Relaxed) != 0;
        let verify_identity = self.reopened || (response.is_none() && self.media.cache.is_some());
        let mut baseline = None;
        let mut response = match response {
            Some(response) => Ok(response),
            None if self.media.length == Some(offset) => return Ok(()),
            None => {
                // MP3 timing indexes advance with read-ahead. Keep those
                // bytes coming so a subsequent distant jump can use them.
                if !self.media.representation.is_mp3() {
                    out.wait_for_refill(offset).await?;
                }
                self.read_range(offset, verify_identity).await
            }
        };
        loop {
            let err = match &mut response {
                Ok(body) => match self.read_with_deadline(offset, body.chunk()).await {
                    Ok(Some(bytes)) => {
                        if bytes.is_empty() {
                            continue;
                        }
                        if self
                            .media
                            .length
                            .is_some_and(|len| bytes.len() as u64 > len - offset)
                        {
                            return Err(Error::Range);
                        }
                        out.write(&bytes).await?;
                        offset += bytes.len() as u64;
                        if !self.received.load(Relaxed)
                            && !self.received.swap(true, Relaxed)
                            && self.reopened
                        {
                            (self.report)(StreamEvent::FirstRange);
                        }
                        self.note_progress(&mut baseline, offset);
                        if retrying {
                            (self.report)(StreamEvent::Resumed);
                            retrying = false;
                        }
                        continue;
                    }
                    Ok(None) if self.media.length.is_none_or(|len| offset == len) => {
                        if self.media.format.is_original()
                            && let Some(audio) = out.complete()
                        {
                            (self.report)(StreamEvent::Buffered(audio));
                        }
                        return Ok(());
                    }
                    Ok(None) | Err(Error::Connection) => Error::Interrupted,
                    Err(err) => err,
                },
                Err(err) => *err,
            };
            if self.media.range_length().is_none_or(|len| offset >= len) || !transient(err) {
                return Err(err);
            }
            let delay = self.retry_delay(self.retries.load(Relaxed)).ok_or(err)?;
            drop(response);
            // Space out fast failures. A timed-out read already waited
            // much longer than either backoff. Another 350 ms here can
            // exhaust the remaining read-ahead at double speed.
            if err != Error::Timeout {
                tokio::time::sleep(delay).await;
            }
            // Charge only attempts actually made. The opening stream and
            // its trailer may be waiting for the same remaining retry.
            self.retries
                .try_update(Relaxed, Relaxed, |used| {
                    self.retry_delay(used).map(|_| used + 1)
                })
                .map_err(|_| err)?;
            (self.report)(StreamEvent::Retrying(err));
            // Offset counts bytes queued for decoding, including the bytes the
            // decoder has yet to consume. Restarting at its cursor repeats audio.
            response = self.read_range(offset, verify_identity).await;
            baseline = None;
            retrying = true;
        }
    }
}

impl Stream {
    pub fn seek_source(&self) -> Option<SeekSource> {
        let media = &self.source.media;
        media
            .cache
            .as_ref()
            .filter(|cache| cache.reusable_window())
            .map(|_| SeekSource(media.clone()))
    }

    /// Follow the bytes of an original too large to be retained in full.
    /// Must be requested before decoding. Read only on a blocking worker.
    pub fn timing_reader(&mut self) -> Option<(u64, impl Read + Send + Sync + 'static + use<>)> {
        let length = self.source.media.length?;
        if !self.source.media.format.is_original() || length <= BUFFER_BYTES as u64 {
            return None;
        }
        if self.reader.is_none() {
            self.reader = self.source.start(&self.runtime, self.cursor, None);
        }
        let reader = self.reader.as_ref()?;
        Some((
            length,
            reader
                .input
                .observer(self.runtime.clone(), length, self.cursor),
        ))
    }

    /// The decoder can also seek within a single small original. In that
    /// case a read past the current frontier waits for the same response.
    pub fn byte_len(&self) -> Option<u64> {
        let media = &self.source.media;
        media.range_length().or_else(|| media.local_length())
    }

    pub fn supports_ranges(&self) -> bool {
        self.source.media.range_length().is_some()
    }

    /// Size of this HTTP response for bandwidth estimates only. A known
    /// length does not grant permission to seek or request a byte range.
    pub fn transfer_size(&self) -> Option<u64> {
        self.source.media.length
    }

    /// Give a high-bitrate original a head start without moving its cursor.
    /// Never start an HTTP request or wait beyond the caller's time budget.
    pub async fn prime(&mut self, bytes: u64, limit: Duration) {
        if self.cursor == 0
            && let Some(reader) = &mut self.reader
        {
            let _ = tokio::time::timeout(limit, reader.input.wait_for_prefix(bytes)).await;
        }
    }

    pub fn buffer(&self) -> StreamBuffer {
        StreamBuffer(Arc::downgrade(&self.source))
    }

    pub fn guard(&self) -> StreamGuard {
        StreamGuard(self.source.clone())
    }
}

impl Read for Stream {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.eof || self.byte_len().is_some_and(|len| self.cursor >= len) {
            return Ok(0);
        }
        if let Some(&err) = self.source.failure.get() {
            return Err(io::Error::other(err));
        }
        // Resolve seeks on the first actual read. Length probes often
        // seek to EOF and back without reading anything there.
        let media = &self.source.media;
        let count = loop {
            if *self.source.cancelled.borrow() {
                return Err(io::Error::other(Error::Interrupted));
            }
            if let Some(reader) = &mut self.reader
                && let Some(n) = self
                    .runtime
                    .block_on(reader.input.read(self.cursor, output))
            {
                if self.cursor < reader.capture.end
                    && let Some(cache) = &media.cache
                {
                    cache.remember(&reader.capture, self.cursor, &output[..n]);
                }
                break n;
            }
            if let Some(cache) = &media.cache {
                match cache.probe(self, output) {
                    Ok(Some(n)) => break n,
                    Ok(None) => {}
                    Err(err) => {
                        let _ = self.source.failure.set(err);
                        return Err(io::Error::other(err));
                    }
                }
            }
            if !self.supports_ranges() {
                let _ = self.source.failure.set(Error::Interrupted);
                return Err(io::Error::other(Error::Interrupted));
            }
            self.reader = None;
            self.reader = self.source.start(&self.runtime, self.cursor, None);
        };
        if count == 0 {
            let mut reader = self.reader.take().expect("active reader");
            let result = self
                .runtime
                .block_on(&mut reader.task)
                .unwrap_or(Err(Error::Interrupted));
            if let Err(err) = result {
                // Some format probes erase I/O errors. Record it only after the
                // decoder has consumed all bytes that preceded the failure.
                let _ = self.source.failure.set(err);
                return Err(io::Error::other(err));
            }
            self.eof = true;
        }
        self.cursor += count as u64;
        Ok(count)
    }
}

impl Seek for Stream {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.cursor.checked_add_signed(n),
            SeekFrom::End(n) => self.byte_len().and_then(|len| len.checked_add_signed(n)),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        if next != self.cursor {
            if self.byte_len().is_none() {
                return Err(io::ErrorKind::Unsupported.into());
            }
            self.eof = false;
            self.cursor = next;
        }
        Ok(next)
    }
}
