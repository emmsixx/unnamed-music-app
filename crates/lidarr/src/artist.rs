use crate::{Error, Lidarr};
use reqwest::Method;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::sync::{Mutex, OwnedMutexGuard};

/// Two albums can both need to create the same artist. Serialize that
/// artist's checks and writes across client clones without blocking others.
#[derive(Default)]
pub(super) struct ArtistRequests {
    active: Mutex<HashMap<String, Weak<Mutex<()>>>>,
}

impl ArtistRequests {
    pub async fn enter(&self, id: &str) -> OwnedMutexGuard<()> {
        let gate = {
            let mut active = self.active.lock().await;
            active.retain(|_, gate| gate.strong_count() > 0);
            active.get(id).and_then(Weak::upgrade).unwrap_or_else(|| {
                let gate = Arc::new(Mutex::new(()));
                active.insert(id.to_owned(), Arc::downgrade(&gate));
                gate
            })
        };
        gate.lock_owned().await
    }
}

impl Lidarr {
    async fn artist(&self, id: &str) -> Result<Option<Value>, Error> {
        let artists: Vec<Value> =
            music_http::json(self.endpoint(Method::GET, "artist").query(&[("mbId", id)])).await?;
        super::filtered_row(artists, "foreignArtistId", id)
    }

    /// The initial artist scan creates the other albums and then applies
    /// its own monitoring selection. Writing a second selection too early
    /// can silently undo it at the end of that scan.
    pub(super) async fn settled_artist(&self, id: &str) -> Result<Option<Value>, Error> {
        let Some(mut artist) = self.artist(id).await? else {
            return Ok(None);
        };
        // Count scan time only after a successful read. A slow first
        // connection should still report a transport error.
        tokio::time::timeout(Duration::from_secs(12), async {
            let mut delay = Duration::from_millis(100);
            while !artist["addOptions"].is_null() {
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(1));
                // Don't recreate a disappearing artist in the same request.
                artist = self.artist(id).await?.ok_or(Error::Unconfirmed)?;
            }
            Ok(Some(artist))
        })
        .await
        .map_err(|_| Error::ArtistScan)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unrelated_artists_can_proceed_and_cancelled_requests_release_their_slot() {
        let requests = ArtistRequests::default();
        let first = requests.enter("one").await;
        {
            let cancelled = requests.enter("one");
            tokio::pin!(cancelled);
            assert!(futures_util::poll!(&mut cancelled).is_pending());
        }
        let second = requests.enter("one");
        tokio::pin!(second);
        assert!(futures_util::poll!(&mut second).is_pending());
        let other = requests.enter("two");
        tokio::pin!(other);
        assert!(futures_util::poll!(&mut other).is_ready());
        drop(first);
        drop(second.await);
        let _next = requests.enter("three").await;
        assert_eq!(requests.active.lock().await.len(), 1);
    }
}
