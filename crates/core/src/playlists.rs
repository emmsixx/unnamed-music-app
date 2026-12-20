//! Playlists live on Navidrome. Playback takes a snapshot of the ordered
//! songs, so subsequent edits cannot move the current track or interrupt it.
use crate::{Playlist, Track, worker::Worker};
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
    },
}

impl Playlists {
    fn showing(&self, id: &str) -> bool {
        self.selected.as_ref().is_some_and(|p| p.id == id)
    }

    fn update(&mut self, contents: PlaylistContents) {
        let info = contents.info;
        if self.showing(&info.id) {
            self.selected = Some(info.clone());
            self.tracks = contents.tracks.into();
        }
        if let Some(index) = self.items.iter().position(|p| p.id == info.id) {
            Arc::make_mut(&mut self.items)[index] = info;
        } else {
            let mut items = self.items.to_vec();
            items.push(info);
            items.sort_by_cached_key(|p| p.name.to_lowercase());
            self.items = items.into();
        }
    }
}

impl Worker {
    pub fn playlist_position(&self) -> Option<usize> {
        let list = &self.snapshot.playlists;
        let index = self.queue.original_index()?;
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
                    Ok(items) => {
                        let covers: Vec<_> = items
                            .iter()
                            .take(60)
                            .filter_map(|p| p.cover_art.clone())
                            .collect();
                        this.snapshot.playlists.items = items.into();
                        for id in covers {
                            this.artwork(id);
                        }
                    }
                    Err(error) => this.playlist_error(error.into()),
                }
            },
        ));
    }

    pub fn open_playlist(&mut self, id: &str) {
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
                    Ok(contents) => this.update_playlist(contents),
                    Err(error) => this.playlist_error(error.into()),
                }
            },
        ));
    }

    fn update_playlist(&mut self, contents: PlaylistContents) {
        if let Some(cover) = &contents.info.cover_art {
            self.artwork(cover.clone());
        }
        self.snapshot.playlists.update(contents);
    }

    pub fn play_playlist(&mut self, id: &str, index: usize) {
        let list = &self.snapshot.playlists;
        if !list.showing(id) || index >= list.tracks.len() {
            return;
        }
        self.queue.replace(list.tracks.to_vec(), index);
        self.queue.playlist_id = Some(id.to_owned());
        self.sync_queue();
        self.play_from(0, true);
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
        if let PlaylistAction::Remove { id, index, track } = &change
            && (!lists.showing(id)
                || lists
                    .tracks
                    .get(*index)
                    .is_none_or(|song| &song.id != track))
        {
            self.playlist_error(PlaylistError::Changed);
            return;
        }
        let visible = lists.tracks.clone();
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
                    PlaylistAction::Remove { id, index, .. } => {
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
            |this, result| {
                this.snapshot.playlists.saving = false;
                match result {
                    Ok(contents) => {
                        this.update_playlist(contents);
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
                                this.open_playlist(&selected.id);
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
