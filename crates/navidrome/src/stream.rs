use super::Navidrome;
use music_http::{self as http, Error};
use reqwest::{Response, StatusCode, header};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU8, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{runtime::Handle, sync::watch, task::JoinHandle};

#[cfg(test)]
mod tests;
mod window;

// Ahead of decoding and rate conversion, so changing speed stays responsive.
// Backpressure limits memory even for a long track or an indefinitely paused player.
const BUFFER_BYTES: usize = 2 * 1024 * 1024;
const RETRY_DELAYS_MS: [u64; 2] = [100, 350];
const RECOVERY_MS: u32 = 15_000;
const RECOVERY_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamEvent {
    Retrying(Error),
    Resumed,
    RetriesRestored,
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

struct Resource {
    server: Navidrome,
    track: String,
    format: &'static str,
    length: Option<u64>,
    validator: Option<(header::HeaderName, header::HeaderValue)>,
    retries: AtomicU8,
    position_ms: Box<dyn Fn() -> u32 + Send + Sync>,
    report: Box<dyn Fn(StreamEvent) + Send + Sync>,
    failure: OnceLock<Error>,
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
    input: window::Reader,
    task: JoinHandle<Result<(), Error>>,
}

impl Drop for ReadAhead {
    fn drop(&mut self) {
        self.task.abort();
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

fn accepts_ranges(response: &Response) -> bool {
    response
        .headers()
        .get(header::ACCEPT_RANGES)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"bytes"))
}

fn validator(response: &Response) -> Option<(header::HeaderName, header::HeaderValue)> {
    // If-Range requires a strong ETag or an HTTP date.
    let headers = response.headers();
    if let Some(tag) = headers.get(header::ETAG)
        && tag.as_bytes().starts_with(b"\"")
    {
        return Some((header::ETAG, tag.clone()));
    }
    headers
        .get(header::LAST_MODIFIED)
        .cloned()
        .map(|date| (header::LAST_MODIFIED, date))
}

fn check_audio(response: Response) -> Result<Response, Error> {
    let response = http::check(response)?;
    let ty = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ty.starts_with("text/") || ty.contains("json") || ty.contains("xml") {
        return Err(Error::Response);
    }
    Ok(response)
}

impl Navidrome {
    async fn open_stream(&self, id: &str, format: &str, seconds: u64) -> Result<Response, Error> {
        let seconds = seconds.to_string();
        let mut params = vec![("id", id), ("format", format)];
        if seconds != "0" {
            params.push(("timeOffset", &seconds));
        }
        let response = check_audio(self.request("stream", &params, true)?.send().await?)?;
        if response.status() != StatusCode::OK {
            return Err(Error::Response);
        }
        Ok(response)
    }

    /// Request the original by default. The explicit transcode fallback is only
    /// for formats the decoder cannot open. Offsets are in source time.
    pub async fn stream(
        &self,
        id: &str,
        transcode: bool,
        position_ms: u64,
    ) -> Result<Stream, Error> {
        // Without a playback clock we cannot establish sustained progress.
        self.stream_with_events(id, transcode, position_ms, || 0, |_| {})
            .await
    }

    /// Read the rendered source position and report typed state changes on
    /// the network worker. Both callbacks must be non-blocking.
    pub async fn stream_with_events(
        &self,
        id: &str,
        transcode: bool,
        position_ms: u64,
        rendered_ms: impl Fn() -> u32 + Send + Sync + 'static,
        report: impl Fn(StreamEvent) + Send + Sync + 'static,
    ) -> Result<Stream, Error> {
        let format = if transcode { "mp3" } else { "raw" };
        let seconds = if transcode && self.capabilities.transcode_offset {
            position_ms / 1000
        } else {
            0
        };
        // It is safe to reopen once before receiving any bytes, including
        // for non-seekable streams. This consumes the first retry.
        let (response, retries) = match self.open_stream(id, format, seconds).await {
            Err(error) if transient(error) => {
                report(StreamEvent::Retrying(error));
                tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[0])).await;
                (self.open_stream(id, format, seconds).await?, 1)
            }
            result => (result?, 0),
        };
        // A server may return the original and ignore timeOffset. When ambiguous,
        // restart at zero and seek locally rather than misreporting the clock.
        let (response, start_ms) = if seconds > 0 && accepts_ranges(&response) {
            drop(response);
            (self.open_stream(id, format, 0).await?, 0)
        } else {
            (response, seconds * 1000)
        };
        let source = Arc::new(Resource {
            server: self.clone(),
            track: id.to_owned(),
            format,
            length: response
                .content_length()
                .filter(|_| accepts_ranges(&response)),
            validator: validator(&response),
            retries: AtomicU8::new(retries),
            position_ms: Box::new(rendered_ms),
            report: Box::new(report),
            failure: OnceLock::new(),
            cancelled: watch::channel(false).0,
        });
        let runtime = Handle::current();
        let reader = source.start(&runtime, 0, Some(response));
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

impl Resource {
    async fn range(&self, offset: u64) -> Result<Response, Error> {
        let total = self
            .length
            .filter(|len| offset < *len)
            .ok_or(Error::Range)?;
        let mut request = self
            .server
            .request(
                "stream",
                &[("id", &self.track), ("format", self.format)],
                true,
            )?
            .header(header::RANGE, format!("bytes={offset}-"));
        if let Some((_, value)) = &self.validator {
            request = request.header(header::IF_RANGE, value);
        }
        let response = check_audio(request.send().await?)?;
        // A proxy ignoring Range, a changed file, or a different transcode
        // must never splice the beginning of another representation into audio.
        if response.status() != StatusCode::PARTIAL_CONTENT
            || response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                != Some(format!("bytes {offset}-{}/{total}", total - 1).as_str())
            || response
                .content_length()
                .is_some_and(|n| n != total - offset)
            || self.validator.as_ref().is_some_and(|(name, value)| {
                response.headers().get(name).is_some_and(|v| v != value)
            })
        {
            return Err(Error::Range);
        }
        Ok(response)
    }

    fn start(
        self: &Arc<Self>,
        runtime: &Handle,
        offset: u64,
        response: Option<Response>,
    ) -> ReadAhead {
        let (input, output) = window::channel(offset);
        let source = self.clone();
        let mut cancelled = self.cancelled.subscribe();
        let task = runtime.spawn(async move {
            tokio::select! {
                _ = cancelled.wait_for(|v| *v) => Err(Error::Interrupted),
                result = source.fill(offset, response, output) => result,
            }
        });
        ReadAhead { input, task }
    }

    // Start at the first good chunk of this response. A paused player can
    // download ahead, and a broken connection can coast on buffered audio.
    // Require both kinds of progress before granting another two attempts.
    fn note_progress(&self, baseline: &mut Option<(u64, u32)>, offset: u64) {
        let used = self.retries.load(Relaxed);
        if used == 0 || self.length.is_none() {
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
        let mut baseline = None;
        let mut response = match response {
            Some(response) => Ok(response),
            None => self.range(offset).await,
        };
        loop {
            let err = match &mut response {
                Ok(body) => {
                    // Use the early deadline only if we can actually retry.
                    // Otherwise let the transport's full read timeout apply.
                    let chunk = if self.length.is_some_and(|len| offset < len)
                        && usize::from(self.retries.load(Relaxed)) < RETRY_DELAYS_MS.len()
                    {
                        tokio::time::timeout(Duration::from_secs(5), body.chunk())
                            .await
                            .map_err(|_| Error::Timeout)
                            .and_then(|r| r.map_err(Error::from))
                    } else {
                        body.chunk().await.map_err(Error::from)
                    };
                    match chunk {
                        Ok(Some(bytes)) => {
                            if bytes.is_empty() {
                                continue;
                            }
                            if self
                                .length
                                .is_some_and(|len| bytes.len() as u64 > len - offset)
                            {
                                return Err(Error::Range);
                            }
                            out.write(&bytes).await?;
                            offset += bytes.len() as u64;
                            self.note_progress(&mut baseline, offset);
                            if retrying {
                                (self.report)(StreamEvent::Resumed);
                                retrying = false;
                            }
                            continue;
                        }
                        Ok(None) if self.length.is_none_or(|len| offset == len) => return Ok(()),
                        Ok(None) | Err(Error::Connection) => Error::Interrupted,
                        Err(err) => err,
                    }
                }
                Err(err) => *err,
            };
            let attempt = self.retries.load(Relaxed);
            if self.length.is_none_or(|len| offset >= len)
                || !transient(err)
                || usize::from(attempt) >= RETRY_DELAYS_MS.len()
            {
                return Err(err);
            }
            drop(response);
            tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[usize::from(attempt)])).await;
            // A probe can abandon its read to inspect a trailer. Only count
            // attempts actually made, after the cancellable backoff.
            self.retries
                .try_update(Relaxed, Relaxed, |used| {
                    (usize::from(used) < RETRY_DELAYS_MS.len()).then_some(used + 1)
                })
                .map_err(|_| err)?;
            (self.report)(StreamEvent::Retrying(err));
            // Offset counts bytes queued for decoding, including the bytes the
            // decoder has yet to consume. Restarting at its cursor repeats audio.
            response = self.range(offset).await;
            baseline = None;
            retrying = true;
        }
    }
}

impl Stream {
    pub fn byte_len(&self) -> Option<u64> {
        self.source.length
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
        let count = loop {
            let reader = self
                .reader
                .get_or_insert_with(|| self.source.start(&self.runtime, self.cursor, None));
            if let Some(n) = self
                .runtime
                .block_on(reader.input.read(self.cursor, output))
            {
                break n;
            }
            self.reader = None;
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
