//! Playlists live on Navidrome. Playback takes a snapshot of the ordered
//! songs, so subsequent edits cannot move the current track or interrupt it.
use crate::{Playlist, Track, playback::Selection, worker::Worker};
use music_navidrome::{PlaylistContents, PlaylistEdit, PlaylistError};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Playlists {
    pub items: Arc<[Playlist]>,
    pub selected: Option<Playlist>,
    pub tracks: Arc<[Track]>,
    pub current: Option<usize>,
    pub loading: bool,
    pub saving: bool,
    pub error: Option<String>,
    /// Acknowledges a confirmed write, including one reconciled after a lost reply.
    pub saved: u64,
}

pub enum PlaylistAction {
    Create {
        name: String,
        track: Option<String>,
    },
    Add {
        id: String,
        track: String,
    },
    Remove {
        id: String,
        index: usize,
        track: String,
        visible: Arc<[Track]>,
    },
}

impl Playlists {
    fn showing(&self, id: &str) -> bool {
        self.selected.as_ref().is_some_and(|p| p.id == id)
    }

    fn replace_index(&mut self, mut items: Vec<Playlist>) {
        // Keep both browsers and the song picker in the same order when
        // a refresh follows a save. Songs retain their exact server order.
        items.sort_by_cached_key(|p| p.name.to_lowercase());
        if self.items.as_ref() != items.as_slice() {
            self.items = items.into();
        }
    }

    fn update(&mut self, contents: PlaylistContents) {
        let info = contents.info;
        if self.showing(&info.id) {
            self.selected = Some(info.clone());
            // Row taps and in-flight covers are tied to this allocation.
            // Preserve it only when every occurrence and its metadata match.
            if self.tracks.as_ref() != contents.tracks {
                self.tracks = contents.tracks.into();
            }
        }
        let index = self.items.iter().position(|p| p.id == info.id);
        if let Some(i) = index
            && self.items[i].name == info.name
        {
            if self.items[i] != info {
                Arc::make_mut(&mut self.items)[i] = info;
            }
            return;
        }
        let mut items = self.items.to_vec();
        match index {
            Some(i) => items[i] = info,
            None => items.push(info),
        }
        self.replace_index(items);
    }
}

impl Worker {
    pub fn playlist_position(&self) -> Option<usize> {
        let list = &self.snapshot.playlists;
        let index = self.queue.playlist_position()?;
        (list.showing(self.queue.playlist_id.as_ref()?)
            && list.tracks.get(index)?.id == self.queue.current()?.id)
            .then_some(index)
    }

    fn cancel_playlist_read(&mut self) {
        self.playlist_epoch += 1;
        if let Some(read) = self.playlist_read.take() {
            read.abort();
        }
        self.snapshot.playlists.loading = false;
        self.snapshot.playlists.error = None;
    }

    pub fn close_playlist(&mut self) {
        self.cancel_playlist_read();
        self.snapshot.playlists.selected = None;
        self.snapshot.playlists.tracks = Arc::default();
    }

    pub fn refresh_playlists(&mut self) {
        let Some(nav) = self.nav.clone() else { return };
        if self.snapshot.playlists.saving {
            return;
        }
        self.cancel_playlist_read();
        let epoch = self.playlist_epoch;
        self.snapshot.playlists.loading = true;
        self.playlist_read = Some(self.start(
            async move { nav.playlists().await },
            move |this, result| {
                if epoch != this.playlist_epoch {
                    return;
                }
                this.snapshot.playlists.loading = false;
                match result {
                    Ok(items) => this.snapshot.playlists.replace_index(items),
                    Err(error) => this.playlist_error(error.into()),
                }
            },
        ));
    }

    pub fn open_playlist(&mut self, id: &str, play: Option<u64>) {
        let Some(nav) = self.nav.clone() else { return };
        if self.snapshot.playlists.saving {
            return;
        }
        let Some(info) = self
            .snapshot
            .playlists
            .items
            .iter()
            .find(|p| p.id == id)
            .cloned()
        else {
            return;
        };
        if self.snapshot.playlists.showing(id) {
            self.cancel_playlist_read();
        } else {
            self.close_playlist();
        }
        let epoch = self.playlist_epoch;
        self.snapshot.playlists.selected = Some(info);
        self.snapshot.playlists.loading = true;
        let id = id.to_owned();
        self.playlist_read = Some(self.start(
            async move { nav.playlist(&id).await },
            move |this, result| {
                if epoch != this.playlist_epoch {
                    return;
                }
                this.snapshot.playlists.loading = false;
                match result {
                    Ok(contents) => {
                        this.update_playlist(contents, None);
                        if play == Some(this.play_request) {
                            this.play_playlist(&crate::TrackRow::new(
                                &this.snapshot.playlists.tracks,
                                0,
                            ));
                        }
                    }
                    Err(error) => this.playlist_error(error.into()),
                }
            },
        ));
    }

    fn update_playlist(&mut self, mut contents: PlaylistContents, removed: Option<usize>) {
        self.fill_song_artwork(&mut contents.tracks, None);
        if self
            .queue
            .reconcile_playlist(&contents.info.id, &contents.tracks, removed)
        {
            // The origin changed, but the queue, cursor and audio did not.
            // Keep the original queue view alive for the UI and artwork.
            self.store.queue_changed();
            self.save_playback();
        }
        let cover = contents.info.cover_art.clone();
        self.snapshot.playlists.update(contents);
        if let Some(cover) = cover {
            self.artwork(cover);
        }
    }

    pub fn play_playlist(&mut self, row: &crate::TrackRow) {
        let list = &self.snapshot.playlists;
        let Some(info) = &list.selected else { return };
        if row.get(&list.tracks).is_none() {
            return;
        }
        self.play_list(Selection {
            tracks: list.tracks.clone(),
            index: row.index,
            playlist: Some(info.id.clone()),
        });
    }

    fn playlist_error(&mut self, error: PlaylistError) {
        match error {
            PlaylistError::Http(err) => self.journal.network("navidrome.playlists", err),
            PlaylistError::Unconfirmed(err) => {
                self.journal.network("navidrome.playlists", err);
                self.journal
                    .record("navidrome.playlists", "write_unconfirmed", 0);
            }
            PlaylistError::Changed => {
                self.journal
                    .record("navidrome.playlists", "order_changed", 0)
            }
            PlaylistError::Incomplete => {
                self.journal
                    .record("navidrome.playlists", "incomplete_playlist", 0)
            }
            _ => {}
        }
        self.snapshot.playlists.error = Some(error.to_string());
    }

    pub fn edit_playlist(&mut self, change: PlaylistAction) {
        let Some(nav) = self.nav.clone() else { return };
        let lists = &self.snapshot.playlists;
        if lists.loading || lists.saving {
            return;
        }
        let track = match &change {
            PlaylistAction::Create { track, .. } => track.as_ref(),
            PlaylistAction::Add { id, track } | PlaylistAction::Remove { id, track, .. } => {
                if !lists.items.iter().any(|p| &p.id == id && !p.readonly) {
                    self.playlist_error(PlaylistError::ReadOnly);
                    return;
                }
                Some(track)
            }
        };
        // A stale native menu must not write a track from another account.
        if let Some(track) = track
            && !self
                .snapshot
                .tracks
                .iter()
                .chain(self.snapshot.results.iter())
                .chain(self.snapshot.queue.iter())
                .chain(lists.tracks.iter())
                .any(|t| &t.id == track)
        {
            self.snapshot.playlists.error = Some("Choose a song from your current library.".into());
            return;
        }
        let removed = match &change {
            PlaylistAction::Remove {
                id,
                index,
                track,
                visible,
            } => {
                if !lists.showing(id)
                    || !Arc::ptr_eq(visible, &lists.tracks)
                    || visible.get(*index).is_none_or(|song| &song.id != track)
                {
                    self.playlist_error(PlaylistError::Changed);
                    return;
                }
                Some(*index)
            }
            _ => None,
        };
        self.snapshot.playlists.saving = true;
        self.snapshot.playlists.error = None;
        self.playlist_write = Some(self.start(
            async move {
                match change {
                    PlaylistAction::Create { name, track } => {
                        nav.create_playlist(&name, track.as_deref()).await
                    }
                    PlaylistAction::Add { id, track } => {
                        nav.edit_playlist(&id, PlaylistEdit::Append(&track)).await
                    }
                    PlaylistAction::Remove {
                        id, index, visible, ..
                    } => {
                        nav.edit_playlist(
                            &id,
                            PlaylistEdit::Remove {
                                index,
                                visible: &visible,
                            },
                        )
                        .await
                    }
                }
            },
            move |this, result| {
                this.snapshot.playlists.saving = false;
                match result {
                    Ok(contents) => {
                        this.update_playlist(contents, removed);
                        this.snapshot.playlists.saved += 1;
                        this.journal.record("navidrome.playlists", "saved", 0);
                    }
                    Err(err) => {
                        if matches!(
                            err,
                            PlaylistError::Changed
                                | PlaylistError::Unconfirmed(_)
                                | PlaylistError::ReadOnly
                        ) {
                            if let Some(selected) = this.snapshot.playlists.selected.clone() {
                                this.open_playlist(&selected.id, None);
                            } else {
                                this.refresh_playlists();
                            }
                        }
                        this.playlist_error(err);
                    }
                }
            },
        ));
    }
}
