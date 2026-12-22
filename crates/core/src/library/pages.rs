//! Album and song search pages advance independently. Cursors stay in the
//! worker and include the server offset before local deduplication.
use crate::worker::Worker;
use music_navidrome::{Search, SearchCursor};
use std::{collections::HashSet, sync::Arc};

#[derive(Default)]
pub(crate) struct SearchPages {
    pub(super) albums: Option<SearchCursor>,
    pub(super) songs: Option<SearchCursor>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Browse {
    Open,
    Import,
    MoreAlbums,
    MoreSongs,
}

impl Browse {
    pub(super) fn append(self) -> bool {
        matches!(self, Self::MoreAlbums | Self::MoreSongs)
    }
}

// The server can prepend newly imported rows before previously loaded
// results. Only keep the tail if the new page confirms its old prefix.
pub(super) fn overlap<T>(
    current: &[T],
    page: &[T],
    id: impl Fn(&T) -> &str,
    known: impl Fn(&str) -> bool,
) -> Option<usize> {
    if page.is_empty() || current.len() < page.len() {
        return None;
    }
    let added = page.iter().position(|row| id(row) == id(&current[0]))?;
    let (new, confirmed) = page.split_at(added);
    if !confirmed.iter().zip(current).all(|(a, b)| id(a) == id(b))
        || new.iter().any(|item| known(id(item)))
    {
        return None;
    }
    Some(confirmed.len())
}

fn first_page<T: Clone + Eq>(
    list: &mut Arc<[T]>,
    cursor: &mut Option<SearchCursor>,
    mut page: Vec<T>,
    mut next: Option<SearchCursor>,
    mode: Browse,
    id: impl Fn(&T) -> &str,
) {
    if mode == Browse::Import
        && let Some(fresh) = &mut next
        && (list.len() > page.len() || cursor.is_some())
        && let Some(overlap) = overlap(list, &page, &id, |key| list.iter().any(|t| id(t) == key))
    {
        if !list.starts_with(&page) {
            page.extend_from_slice(&list[overlap..]);
            *list = page.into();
        }
        if let Some(previous) = cursor {
            fresh.resume_from(previous, list.len());
            *cursor = next;
        }
        return;
    }
    if list.as_ref() != page {
        *list = page.into();
    }
    *cursor = next;
}

// Preserve the old list identity if nothing arrived. A repeated full
// page ends pagination even when the server ignored our offset.
fn append<T: Clone>(list: &mut Arc<[T]>, rows: &[T], id: impl Fn(&T) -> &str) -> bool {
    if rows.is_empty() {
        return false;
    }
    let mut known: HashSet<_> = list.iter().map(&id).collect();
    let mut new = rows.iter().filter(|row| known.insert(id(row))).peekable();
    if new.peek().is_none() {
        return false;
    }
    *list = list.iter().chain(new).cloned().collect();
    true
}

impl Worker {
    pub fn more_albums(&mut self) {
        if self.snapshot.more && !self.snapshot.busy && self.snapshot.detail.is_none() {
            self.browse(self.snapshot.query.clone(), Browse::MoreAlbums);
        }
    }

    pub fn more_songs(&mut self) {
        if self.snapshot.more_songs && !self.snapshot.busy && self.snapshot.detail.is_none() {
            self.browse(self.snapshot.query.clone(), Browse::MoreSongs);
        }
    }

    pub(super) fn install_search(&mut self, mut page: Search, mode: Browse) {
        if mode == Browse::MoreAlbums {
            let added = append(&mut self.snapshot.albums, &page.albums, |album| &album.id);
            self.search_pages.albums = page.next_albums.filter(|_| added);
        } else if mode == Browse::MoreSongs {
            self.fill_song_artwork(&mut page.tracks, None);
            let added = append(&mut self.snapshot.results, &page.tracks, |track| &track.id);
            self.search_pages.songs = page.next_songs.filter(|_| added);
        } else {
            first_page(
                &mut self.snapshot.albums,
                &mut self.search_pages.albums,
                page.albums,
                page.next_albums,
                mode,
                |album| &album.id,
            );
            self.fill_song_artwork(&mut page.tracks, None);
            first_page(
                &mut self.snapshot.results,
                &mut self.search_pages.songs,
                page.tracks,
                page.next_songs,
                mode,
                |track| &track.id,
            );
        }
        self.snapshot.more = self.search_pages.albums.is_some();
        self.snapshot.more_songs = self.search_pages.songs.is_some();
    }
}
