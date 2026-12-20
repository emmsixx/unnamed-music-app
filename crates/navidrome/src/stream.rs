use super::Navidrome;
use bytes::Bytes;
use music_http::{self as http, Error};
use reqwest::{Response, StatusCode, header};
use std::io::{self, Read, Seek, SeekFrom};
use tokio::runtime::Handle;

/// A lazy, bounded reader for the decoder thread. Only the current HTTP chunk is
/// held here. An ordinary decoder seek reopens the same resource at a byte range.
pub struct Stream {
    server: Navidrome,
    track: String,
    format: &'static str,
    runtime: Handle,
    response: Option<Response>,
    chunk: Bytes,
    cursor: u64,
    len: Option<u64>,
    pub start_ms: u64,
}

impl Navidrome {
    async fn open_stream(
        &self,
        id: &str,
        format: &str,
        seconds: u64,
        offset: u64,
    ) -> Result<Response, Error> {
        let seconds = seconds.to_string();
        let mut params = vec![("id", id), ("format", format)];
        if seconds != "0" {
            params.push(("timeOffset", &seconds));
        }
        let mut request = self.request("stream", &params, true)?;
        if offset > 0 {
            request = request.header(header::RANGE, format!("bytes={offset}-"));
        }
        let response = http::check(request.send().await?)?;
        if offset > 0 {
            let valid = response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with(&format!("bytes {offset}-")));
            if response.status() != StatusCode::PARTIAL_CONTENT || !valid {
                return Err(Error::Response);
            }
        }
        let ty = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if ty.starts_with("text/") || ty.contains("json") || ty.contains("xml") {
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
        let format = if transcode { "mp3" } else { "raw" };
        let seconds = if transcode && self.capabilities.transcode_offset {
            position_ms / 1000
        } else {
            0
        };
        let response = self.open_stream(id, format, seconds, 0).await?;
        let has_ranges = response
            .headers()
            .get(header::ACCEPT_RANGES)
            .is_some_and(|v| v == "bytes");
        // A server may return the original and ignore timeOffset. When ambiguous,
        // restart at zero and seek locally rather than misreporting the clock.
        let (response, start_ms) = if seconds > 0 && has_ranges {
            (self.open_stream(id, format, 0, 0).await?, 0)
        } else {
            (response, seconds * 1000)
        };
        let len = response.content_length().filter(|_| has_ranges);
        Ok(Stream {
            server: self.clone(),
            track: id.to_owned(),
            runtime: Handle::current(),
            format,
            response: Some(response),
            cursor: 0,
            chunk: Bytes::new(),
            len,
            start_ms,
        })
    }
}

impl Stream {
    pub fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

impl Read for Stream {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.len.is_some_and(|len| self.cursor >= len) {
            return Ok(0);
        }
        if self.response.is_none() {
            let response = self
                .runtime
                .block_on(
                    self.server
                        .open_stream(&self.track, self.format, 0, self.cursor),
                )
                .map_err(io::Error::other)?;
            self.response = Some(response);
        }
        let response = self.response.as_mut().expect("response opened above");
        while self.chunk.is_empty() {
            let Some(bytes) = self
                .runtime
                .block_on(response.chunk())
                .map_err(|_| io::Error::other("Audio stream interrupted."))?
            else {
                if self.len.is_some_and(|len| self.cursor < len) {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                return Ok(0);
            };
            self.chunk = bytes;
        }
        let n = output.len().min(self.chunk.len());
        output[..n].copy_from_slice(&self.chunk.split_to(n));
        self.cursor += n as u64;
        Ok(n)
    }
}

impl Seek for Stream {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.cursor.checked_add_signed(n),
            SeekFrom::End(n) => self.len.and_then(|len| len.checked_add_signed(n)),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        if next != self.cursor {
            if self.len.is_none() {
                return Err(io::ErrorKind::Unsupported.into());
            }
            self.response = None;
            self.chunk = Bytes::new();
            self.cursor = next;
        }
        Ok(next)
    }
}
