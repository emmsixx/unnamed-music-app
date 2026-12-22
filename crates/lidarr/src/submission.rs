//! Submitting a request is the only path allowed to mutate Lidarr. A lost
//! acknowledgment can confirm work already underway but never start more.
use super::{Candidate, Error, Lidarr, Method, PendingAlbum, Stage, http};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
enum AlbumSource {
    Existing,
    Added,
    Unconfirmed,
}

enum Next {
    Done(Stage),
    Monitor(u64),
    Search(u64),
}

impl Lidarr {
    pub async fn request(&self, item: &Candidate) -> Result<Stage, Error> {
        if item.group.trim().is_empty() || item.artist_id.trim().is_empty() {
            return Err(Error::Lookup);
        }
        let _artist = self.session.artist_requests.enter(&item.artist_id).await;
        let (album, source) = self.find_or_add(item).await?;
        let id = match self.next_step(item, &album, source).await? {
            Next::Done(stage) => return Ok(stage),
            Next::Search(id) => id,
            Next::Monitor(id) => {
                http::bytes(
                    self.endpoint(Method::PUT, "album/monitor")
                        .json(&json!({"albumIds":[id],"monitored":true})),
                    4 * 1024 * 1024,
                )
                .await
                .map_err(|_| Error::Unconfirmed)?;
                // A 2xx can arrive before the change is visible. Confirm the
                // same album and recheck for newly started work before POST.
                let saved = self.confirmed_album(item).await?;
                if saved["id"] != id {
                    return Err(Error::Unconfirmed);
                }
                match self.next_step(item, &saved, AlbumSource::Existing).await? {
                    Next::Done(stage) => return Ok(stage),
                    Next::Search(id) => id,
                    Next::Monitor(_) => return Err(Error::Unconfirmed),
                }
            }
        };
        http::bytes(
            self.endpoint(Method::POST, "command")
                .json(&json!({"name":"AlbumSearch","albumIds":[id]})),
            1024 * 1024,
        )
        .await
        .map_err(|_| Error::Unconfirmed)?;
        Ok(Stage::Searching)
    }

    async fn next_step(
        &self,
        item: &Candidate,
        album: &Value,
        source: AlbumSource,
    ) -> Result<Next, Error> {
        let Some(pending) = PendingAlbum::from_album(album, item)? else {
            return Ok(Next::Done(Stage::Indexing));
        };
        let id = pending.id;
        let queue = self.queue(&[id]).await?;
        if let Some(stage) = pending.queue_stage(&queue) {
            return Ok(Next::Done(stage));
        }
        // An unexpected response to a single-album filter cannot establish
        // that the download queue is empty for this particular album.
        if !queue.is_empty() || matches!(source, AlbumSource::Unconfirmed) {
            return Err(Error::Unconfirmed);
        }
        if self.active_search(id).await? {
            return Ok(Next::Done(Stage::Searching));
        }
        if album["artist"]["foreignArtistId"] != item.artist_id {
            return Err(Error::Lookup);
        }
        if matches!(source, AlbumSource::Existing) && !album["artist"]["addOptions"].is_null() {
            return Err(Error::ArtistScan);
        }
        match album["monitored"].as_bool() {
            Some(true) => Ok(Next::Search(id)),
            Some(false) => Ok(Next::Monitor(id)),
            None => Err(Error::Unconfirmed),
        }
    }

    async fn confirmed_album(&self, item: &Candidate) -> Result<Value, Error> {
        self.existing(&item.group)
            .await
            .map_err(|_| Error::Unconfirmed)?
            .filter(|saved| {
                saved["artist"]["foreignArtistId"] == item.artist_id && saved["monitored"] == true
            })
            .ok_or(Error::Unconfirmed)
    }

    async fn find_or_add(&self, item: &Candidate) -> Result<(Value, AlbumSource), Error> {
        let existing = match self.existing(&item.group).await? {
            Some(album) if album["artist"]["addOptions"].is_null() => {
                return Ok((album, AlbumSource::Existing));
            }
            Some(_) => true,
            None => false,
        };
        let artist = self.settled_artist(&item.artist_id).await?;
        // The scan can complete between the first album read and the artist
        // read. Resolve the latest ID and flags before deciding to add.
        if artist.is_some()
            && let Some(album) = self.existing(&item.group).await?
        {
            return Ok((album, AlbumSource::Existing));
        }
        if existing {
            return Err(Error::Unconfirmed);
        }
        // Preserve metadata from the exact lookup. Never trust a fuzzy first hit.
        let mut album = self
            .lookup_raw(&format!("lidarr:{}", item.group))
            .await?
            .into_iter()
            .find(|a| {
                a["foreignAlbumId"] == item.group
                    && a["artist"]["foreignArtistId"] == item.artist_id
            })
            .ok_or(Error::Lookup)?;
        if let Some(existing) = artist {
            if existing["id"].as_u64().is_none_or(|id| id == 0) {
                return Err(Error::Unconfirmed);
            }
            album["artist"] = existing;
        } else {
            let artist = &mut album["artist"];
            artist["id"] = json!(0);
            artist["path"] = Value::Null;
            artist["qualityProfileId"] = json!(self.session.root.default_quality_profile_id);
            artist["metadataProfileId"] = json!(self.session.root.default_metadata_profile_id);
            artist["rootFolderPath"] = json!(self.session.root.path);
            artist["monitored"] = json!(true);
            artist["monitorNewItems"] = json!("none");
            artist["addOptions"] = json!({
                "monitor":"unknown", "albumsToMonitor":[item.group],
                "monitored":true, "searchForMissingAlbums":false
            });
        }
        album["monitored"] = json!(true);
        album["anyReleaseOk"] = json!(true);
        // A new artist's first scan can skip the album-level search hook.
        // Use one explicit AlbumSearch for the confirmed album instead.
        album["addOptions"] = json!({"addType":"manual", "searchForNewAlbum":false});
        let result = http::bytes(
            self.endpoint(Method::POST, "album").json(&album),
            4 * 1024 * 1024,
        )
        .await;
        let saved = self.confirmed_album(item).await?;
        let source = if result.is_ok() {
            AlbumSource::Added
        } else {
            AlbumSource::Unconfirmed
        };
        Ok((saved, source))
    }
}
