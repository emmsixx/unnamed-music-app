//! Share artwork handles already supplied by Navidrome. Never derive
//! an artwork ID from a song title, album name or parent ID.
use crate::{Album, Track, worker::Worker};
use std::{collections::HashMap, sync::Arc};

fn cover(album: &Album) -> Option<&Arc<str>> {
    album.cover_art.as_ref().filter(|id| !id.is_empty())
}

/// A list may have refreshed while the detail request was in flight.
/// Leave its explicit cover and the rest of its metadata untouched.
fn fill_missing(list: &mut Arc<[Album]>, id: &str, art: &Arc<str>) -> Option<Album> {
    let index = list.iter().position(|a| a.id == id && cover(a).is_none())?;
    let album = &mut Arc::make_mut(list)[index];
    Arc::make_mut(album).cover_art = Some(art.clone());
    Some(album.clone())
}

impl Worker {
    pub(super) fn learn_album_cover(&mut self, art: Arc<str>) {
        let Some(album) = &mut self.snapshot.detail else {
            return;
        };
        if cover(album) == Some(&art) {
            return;
        }
        Arc::make_mut(album).cover_art = Some(art.clone());
        let id = &album.id;
        let recent = Arc::ptr_eq(&self.snapshot.albums, &self.recent.albums);
        if let Some(known) = self.recent.by_id.get_mut(id)
            && cover(known).is_none()
            && let Some(updated) = fill_missing(&mut self.recent.albums, id, &art)
        {
            *known = updated;
            if recent {
                self.snapshot.albums = self.recent.albums.clone();
            }
        }
        if !recent {
            fill_missing(&mut self.snapshot.albums, id, &art);
        }
        fill_missing(&mut self.snapshot.artist_seeds, id, &art);
        self.artwork(art);
    }

    /// The album response has already verified every song's parent. A
    /// mixed list needs an exact ID match. Build a small lookup for the
    /// current search only if we actually encounter a missing cover.
    pub fn fill_song_artwork(&self, tracks: &mut [Track], parent: Option<&Album>) {
        let mut matches = None;
        for track in tracks {
            if track.cover_art.as_deref().is_some_and(|id| !id.is_empty()) {
                continue;
            }
            let art = match parent {
                Some(album) => cover(album),
                None => {
                    let Some(id) = track.album_id.as_deref().filter(|id| !id.is_empty()) else {
                        continue;
                    };
                    let visible = matches.get_or_insert_with(|| {
                        let mut known = HashMap::new();
                        let search = if self.snapshot.query.is_empty() {
                            &[][..]
                        } else {
                            &self.snapshot.albums[..]
                        };
                        for album in search.iter().chain(self.snapshot.detail.iter()) {
                            if let Some(art) = cover(album) {
                                known.insert(album.id.as_str(), art);
                            }
                        }
                        known
                    });
                    visible
                        .get(id)
                        .copied()
                        .or_else(|| self.recent.by_id.get(id).and_then(cover))
                }
            };
            if let Some(art) = art {
                Arc::make_mut(track).cover_art = Some(art.clone());
            }
        }
    }
}
