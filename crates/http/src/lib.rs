//! Shared transport rules. A request URL may contain Subsonic credentials.
//! Never expose a reqwest error, server response, or authenticated URL to UI/logs.
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use rustls_platform_verifier::ConfigVerifierExt;
use serde::de::DeserializeOwned;
use std::time::{Duration, SystemTime};
use url::Url;

#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    #[error("Enter an HTTP or HTTPS server address without credentials, a query or a fragment.")]
    Address,
    #[error("Check the server credentials and account permissions.")]
    Unauthorized,
    #[error("This item is no longer available on the server.")]
    NotFound,
    #[error("The server timed out. Check the address and network connection.")]
    Timeout,
    #[error("Connection failed. Check the server address, network and certificate.")]
    Connection,
    #[error("The connection dropped during playback. Press Play to resume.")]
    Interrupted,
    #[error("The server could not resume this track at the requested position.")]
    Range,
    #[error("The server returned HTTP {0}.")]
    Status(u16),
    #[error("Unexpected server response. Check the server address and version.")]
    Response,
    #[error("The response exceeded the size limit.")]
    TooLarge,
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else {
            Self::Connection
        }
    }
}

pub fn base_url(input: &str) -> Result<Url, Error> {
    let trimmed = input.trim();
    let mut url = Url::parse(trimmed).map_err(|_| Error::Address)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Address);
    }
    url.path_segments_mut()
        .map_err(|_| Error::Address)?
        .pop_if_empty()
        .push("");
    Ok(url)
}

pub fn client() -> Result<Client, Error> {
    // In particular, iOS uses Security.framework, not Unix CA directories.
    let tls = rustls::ClientConfig::with_platform_verifier().map_err(|_| Error::Connection)?;
    Ok(Client::builder()
        .use_preconfigured_tls(tls)
        .user_agent(concat!(
            "UnnamedMusic/",
            env!("CARGO_PKG_VERSION"),
            " (Navidrome music client)"
        ))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(20))
        .build()?)
}

pub fn check(response: Response) -> Result<Response, Error> {
    match response.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Error::Unauthorized),
        status if status.is_success() => Ok(response),
        status => Err(Error::Status(status.as_u16())),
    }
}

async fn send(request: RequestBuilder) -> Result<Response, Error> {
    Ok(request.timeout(Duration::from_secs(30)).send().await?)
}

pub async fn bytes(request: RequestBuilder, limit: usize) -> Result<Vec<u8>, Error> {
    body_bytes(send(request).await?, limit).await
}

async fn body_bytes(response: Response, limit: usize) -> Result<Vec<u8>, Error> {
    let mut response = check(response)?;
    let expected = response.content_length().unwrap_or(0);
    if expected > limit as u64 {
        return Err(Error::TooLarge);
    }
    let mut data = Vec::with_capacity(expected as usize);
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > limit - data.len() {
            return Err(Error::TooLarge);
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

pub async fn json<T: DeserializeOwned + Send + 'static>(
    request: RequestBuilder,
) -> Result<T, Error> {
    JsonBudget::default().read(request).await
}

/// Preserve a server's retry hint without exposing headers, URLs or bodies.
pub async fn json_with_retry_after<T: DeserializeOwned + Send + 'static>(
    request: RequestBuilder,
) -> Result<T, (Error, Option<Duration>)> {
    let response = send(request).await.map_err(|err| (err, None))?;
    let delay = match response.status().as_u16() {
        429 | 503 => retry_after(response.headers(), SystemTime::now()),
        _ => None,
    };
    JsonBudget::default()
        .read_response(response)
        .await
        .map_err(|err| (err, delay))
}

// RFC 9110 §10.2.3. Prefer the server's clock for absolute dates.
fn retry_after(headers: &reqwest::header::HeaderMap, now: SystemTime) -> Option<Duration> {
    use reqwest::header::{DATE, RETRY_AFTER};
    let mut fields = headers.get_all(RETRY_AFTER).iter();
    let value = fields.next()?.to_str().ok()?.trim();
    if fields.next().is_some() {
        return None;
    }
    let duration = if value.bytes().all(|b| b.is_ascii_digit()) {
        Duration::from_secs(value.parse().ok()?)
    } else {
        let sent = headers
            .get(DATE)
            .and_then(|v| httpdate::parse_http_date(v.to_str().ok()?).ok())
            .unwrap_or(now);
        httpdate::parse_http_date(value)
            .ok()?
            .duration_since(sent)
            .ok()?
    };
    // A malformed far-future date must not overflow a monotonic deadline.
    Some(duration.min(Duration::from_secs(24 * 3600)))
}

/// A multi-page lookup shares the same response limit as a single JSON request.
pub struct JsonBudget {
    remaining: usize,
}

impl Default for JsonBudget {
    fn default() -> Self {
        Self {
            remaining: 16 * 1024 * 1024,
        }
    }
}

impl JsonBudget {
    pub async fn read<T: DeserializeOwned + Send + 'static>(
        &mut self,
        request: RequestBuilder,
    ) -> Result<T, Error> {
        if self.remaining == 0 {
            return Err(Error::TooLarge);
        }
        self.read_response(send(request).await?).await
    }

    async fn read_response<T: DeserializeOwned + Send + 'static>(
        &mut self,
        response: Response,
    ) -> Result<T, Error> {
        let body = body_bytes(response, self.remaining).await?;
        self.remaining -= body.len();
        let large = body.len() >= 128 * 1024;
        let parse = move || serde_json::from_slice(&body).map_err(|_| Error::Response);
        if large {
            // The same runtime must keep pumping the audio stream while a
            // multi-megabyte playlist or Lidarr library is being decoded.
            tokio::task::spawn_blocking(parse)
                .await
                .map_err(|_| Error::Response)?
        } else {
            parse()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_hints_handle_clock_skew_and_ignore_ambiguous_headers() {
        use reqwest::header::{DATE, HeaderMap, RETRY_AFTER};
        let now = SystemTime::UNIX_EPOCH;
        let mut headers = HeaderMap::new();
        headers.insert(DATE, "Wed, 21 Oct 2015 07:28:00 GMT".parse().unwrap());
        headers.insert(
            RETRY_AFTER,
            "Wed, 21 Oct 2015 07:29:30 GMT".parse().unwrap(),
        );
        assert_eq!(retry_after(&headers, now), Some(Duration::from_secs(90)));
        headers.remove(DATE);
        headers.insert(
            RETRY_AFTER,
            "Thu, 01 Jan 1970 00:02:00 GMT".parse().unwrap(),
        );
        assert_eq!(retry_after(&headers, now), Some(Duration::from_secs(120)));
        for invalid in ["-1", "+3", "2.5", "5, 12", ""] {
            headers.insert(RETRY_AFTER, invalid.parse().unwrap());
            assert_eq!(retry_after(&headers, now), None);
        }
        headers.insert(RETRY_AFTER, u64::MAX.into());
        assert_eq!(retry_after(&headers, now), Some(Duration::from_secs(86400)));
        headers.append(RETRY_AFTER, "5".parse().unwrap());
        assert_eq!(retry_after(&headers, now), None);
    }

    #[tokio::test]
    async fn json_limit_is_shared_between_requests() {
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(123))
            .expect(3)
            .mount(&server)
            .await;
        let client = client().unwrap();
        let request = || client.get(server.uri());
        let mut budget = JsonBudget { remaining: 5 };
        assert_eq!(budget.read::<u32>(request()).await, Ok(123));
        assert_eq!(budget.read::<u32>(request()).await, Err(Error::TooLarge));
        assert_eq!(json::<u32>(request()).await, Ok(123));
    }

    #[test]
    fn preserves_proxy_prefix_and_rejects_secrets() {
        for input in ["https://music.test/n%20d", "https://music.test/n%20d/"] {
            assert_eq!(
                base_url(input).unwrap().join("rest/ping").unwrap().as_str(),
                "https://music.test/n%20d/rest/ping"
            );
        }
        for invalid in [
            "http://me:key@music.test",
            "file:///tmp",
            "ftp://host",
            "https://host?apiKey=secret",
            "http://host#fragment",
        ] {
            assert_eq!(base_url(invalid), Err(Error::Address));
        }
    }
}
