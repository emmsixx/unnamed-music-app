use crate::{Album, Request, Stage, Suggestion, worker::Worker};
use music_http::Error;
use music_navidrome::{AlbumContents, Navidrome};
use std::sync::Arc;

/// The normal path still takes one request. Only a confirmed missing ID
/// permits one new search on the same Navidrome server.
pub(super) async fn load(
    nav: Navidrome,
    album: Album,
    requests: Arc<[Request]>,
    suggestions: Arc<[Suggestion]>,
) -> Result<(Option<Album>, AlbumContents), Error> {
    match nav.album_contents(&album.id).await {
        Err(Error::NotFound) if !album.name.trim().is_empty() => {}
        result => return result.map(|contents| (None, contents)),
    }
    let hits = nav.search_albums(&album.name).await?;
    let replacement = music_discovery::reindexed_album(&album, &hits).ok_or(Error::NotFound)?;
    // The retired Navidrome record may have been untagged. A saved request
    // or a visible catalog result can still rule out a different edition.
    let known = requests
        .iter()
        .map(|r| (&r.album, &r.item))
        .chain(suggestions.iter().map(|s| (&s.album, &s.item)));
    for (source, item) in known {
        if source.as_ref().is_some_and(|a| a.id == album.id)
            && music_discovery::match_album(item, std::slice::from_ref(replacement)).is_none()
        {
            return Err(Error::NotFound);
        }
    }
    let contents = nav.album_contents(&replacement.id).await?;
    if contents.tracks.is_empty() {
        return Err(Error::NotFound);
    }
    Ok((Some(replacement.clone()), contents))
}

impl Worker {
    /// Called only for the currently open detail generation. Keep the queue
    /// and saved playlists intact even when the album has disappeared.
    pub(super) fn repair_album(&mut self, replacement: Option<Album>) {
        let Some(old) = self.snapshot.detail.as_ref() else {
            return;
        };
        let id = old.id.clone();
        let stale = |album: &Option<Album>| album.as_ref().is_some_and(|a| a.id == id);
        if self.snapshot.requests.iter().any(|row| stale(&row.album)) {
            for row in Arc::make_mut(&mut self.snapshot.requests)
                .iter_mut()
                .filter(|r| stale(&r.album))
            {
                row.album = replacement.clone();
                if row.album.is_none() {
                    row.stage = Stage::Indexing;
                }
            }
            self.save_requests();
        }
        if self
            .snapshot
            .suggestions
            .iter()
            .any(|row| stale(&row.album))
        {
            for row in Arc::make_mut(&mut self.snapshot.suggestions)
                .iter_mut()
                .filter(|r| stale(&r.album))
            {
                row.album = replacement.clone();
            }
        }
        let stale_id = id.clone();
        self.update_cache(move |db| db.forget_album(&stale_id));
        let visible = self.snapshot.albums.iter().any(|a| a.id == id);
        if self.recent.by_id.remove(&id).is_some() {
            self.recent.albums = self
                .recent
                .albums
                .iter()
                .filter(|a| a.id != id)
                .cloned()
                .collect();
            self.recent.offset = self.recent.offset.saturating_sub(1);
            if self.snapshot.query.is_empty() {
                self.show_recent();
            }
        }
        if visible && !self.snapshot.query.is_empty() {
            self.snapshot.albums = self
                .snapshot
                .albums
                .iter()
                .filter(|a| a.id != id)
                .cloned()
                .collect();
        }
        if let Some(album) = replacement {
            self.journal.record("navidrome.album", "reindexed", 0);
            self.snapshot.detail = Some(album.clone());
            if let Some(art) = album.cover_art.clone() {
                self.artwork(art);
            }
        }
        if visible {
            self.refresh_after_import();
        }
    }
}
