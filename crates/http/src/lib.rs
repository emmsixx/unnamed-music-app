//! Shared transport rules. A request URL may contain Subsonic credentials.
//! Never expose a reqwest error, server response, or authenticated URL to UI/logs.
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use rustls_platform_verifier::ConfigVerifierExt;
use serde::de::DeserializeOwned;
use std::time::Duration;
use url::Url;

#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    #[error("Enter an HTTP or HTTPS server address without credentials, a query or a fragment.")]
    Address,
    #[error("Check the server credentials and account permissions.")]
    Unauthorized,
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

pub async fn bytes(request: RequestBuilder, limit: usize) -> Result<Vec<u8>, Error> {
    let mut response = check(request.timeout(Duration::from_secs(30)).send().await?)?;
    if response
        .content_length()
        .is_some_and(|size| size > limit as u64)
    {
        return Err(Error::TooLarge);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > limit {
            return Err(Error::TooLarge);
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

pub async fn json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, Error> {
    let body = bytes(request, 16 * 1024 * 1024).await?;
    serde_json::from_slice(&body).map_err(|_| Error::Response)
}

#[cfg(test)]
mod tests {
    use super::*;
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
