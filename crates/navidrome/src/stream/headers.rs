//! One original stream and its validated range responses. Keep HTTP header
//! values private here. In particular, never include them in diagnostics.
use music_http::Error;
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use std::time::Duration;

pub(super) struct Representation {
    kind: Option<String>,
    tag: Option<HeaderValue>,
    modified: Option<HeaderValue>,
    conditional: bool,
}

// These fields all describe a single representation. Reject conflicting
// or repeated fields even when the first value looks valid.
fn single(headers: &HeaderMap, name: HeaderName) -> Result<Option<&HeaderValue>, Error> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(Error::Response);
    }
    Ok(first)
}

fn strong_tag(value: &HeaderValue) -> bool {
    // RFC 9110 §8.8.3. Never send a weak tag or a comma-joined list as If-Range.
    matches!(value.as_bytes(), [b'"', inner @ .., b'"']
        if inner.iter().all(|&c| matches!(c, 0x21 | 0x23..=0x7e | 0x80..=0xff)))
}

fn strong_date(headers: &HeaderMap, modified: &HeaderValue) -> bool {
    let parse = |v: &HeaderValue| httpdate::parse_http_date(v.to_str().ok()?).ok();
    let Some(sent) = single(headers, header::DATE).ok().flatten().and_then(parse) else {
        return false;
    };
    // The proxy and origin may have different clocks. Keep a minute's
    // margin before sharing header probes across seeks (RFC 9110 §8.8.2.2).
    parse(modified)
        .and_then(|time| sent.duration_since(time).ok())
        .is_some_and(|age| age >= Duration::from_secs(60))
}

fn audio_kind(headers: &HeaderMap) -> Result<Option<String>, Error> {
    // Range positions refer to the original bytes, never to a compressed
    // HTTP representation or multipart framing.
    if single(headers, header::CONTENT_ENCODING)?
        .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err(Error::Response);
    }
    let Some(value) = single(headers, header::CONTENT_TYPE)? else {
        return Ok(None);
    };
    let ty = value
        .to_str()
        .map_err(|_| Error::Response)?
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if ty.starts_with("text/")
        || ty.starts_with("multipart/")
        || ty.contains("json")
        || ty.contains("xml")
    {
        return Err(Error::Response);
    }
    Ok(match ty.as_str() {
        "" | "application/octet-stream" | "binary/octet-stream" => None,
        "audio/mp3" | "audio/x-mp3" => Some("audio/mpeg".into()),
        "audio/x-flac" => Some("audio/flac".into()),
        "audio/wave" | "audio/vnd.wave" | "audio/x-wav" => Some("audio/wav".into()),
        "audio/x-m4a" | "audio/m4a" => Some("audio/mp4".into()),
        "application/ogg" | "audio/opus" => Some("audio/ogg".into()),
        _ => Some(ty),
    })
}

impl Representation {
    pub fn read(headers: &HeaderMap) -> Result<Self, Error> {
        if headers.contains_key(header::CONTENT_RANGE) {
            return Err(Error::Response);
        }
        let tag = single(headers, header::ETAG)?.cloned();
        let modified = single(headers, header::LAST_MODIFIED)?.cloned();
        let conditional = match &tag {
            Some(tag) => strong_tag(tag),
            None => modified.as_ref().is_some_and(|v| strong_date(headers, v)),
        };
        Ok(Self {
            kind: audio_kind(headers)?,
            tag,
            modified,
            conditional,
        })
    }

    pub fn is_mp3(&self) -> bool {
        self.kind.as_deref() == Some("audio/mpeg")
    }

    pub fn is_ogg(&self) -> bool {
        self.kind.as_deref() == Some("audio/ogg")
    }

    pub fn may_probe_tail(&self) -> bool {
        self.is_ogg() || matches!(self.kind.as_deref(), Some("audio/mp4" | "video/mp4"))
    }

    pub fn if_range(&self) -> Option<&HeaderValue> {
        self.tag
            .as_ref()
            .or(self.modified.as_ref())
            .filter(|_| self.conditional)
    }

    pub fn validate_range(
        &self,
        headers: &HeaderMap,
        offset: u64,
        total: u64,
        reopened: bool,
    ) -> Result<(), Error> {
        let range = single(headers, header::CONTENT_RANGE)?.ok_or(Error::Range)?;
        if !range
            .as_bytes()
            .eq_ignore_ascii_case(format!("bytes {offset}-{}/{total}", total - 1).as_bytes())
            || self
                .kind
                .as_ref()
                .zip(audio_kind(headers)?.as_ref())
                .is_some_and(|(a, b)| a != b)
        {
            return Err(Error::Range);
        }
        // A 206 must repeat the original ETag. Last-Modified can be
        // omitted on a conditional reply (§15.3.7), but require a match
        // before combining older cached probes with a new response.
        let tag = single(headers, header::ETAG)?;
        let modified = single(headers, header::LAST_MODIFIED)?;
        if self.tag.as_ref().is_some_and(|v| tag != Some(v))
            || self.modified.as_ref().is_some_and(|v| match modified {
                Some(current) => v != current,
                None => self.tag.is_none() && (reopened || !self.conditional),
            })
        {
            return Err(Error::Range);
        }
        Ok(())
    }
}
