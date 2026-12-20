use crate::{Album, Suggestion, worker::Worker};
use music_discovery::{Catalog, artist_seeds, match_album};
use std::sync::Arc;

impl Worker {
    pub fn library(&mut self, query: String, append: bool) {
        let Some(nav) = self.nav.clone() else {
            return;
        };
        let query = query.trim().to_owned();
        self.close_album();
        self.library_epoch += 1;
        let epoch = self.library_epoch;
        if let Some(task) = self.browse_task.take() {
            task.abort();
        }
        let offset = if append {
            self.snapshot.albums.len()
        } else {
            0
        };
        self.snapshot.busy = true;
        self.snapshot.query = query.clone();
        if !append {
            self.snapshot.more = false;
            self.snapshot.results = Arc::default();
            self.snapshot.albums = self
                .store
                .as_ref()
                .and_then(|db| db.albums(&query).ok())
                .unwrap_or_default()
                .into();
            if query.is_empty() {
                self.snapshot.artist_seeds = artist_seeds(&self.snapshot.albums).into();
            }
            self.load_covers();
        }
        let recent = query.is_empty();
        self.browse_task = Some(self.start(
            async move {
                if recent {
                    nav.recent(offset).await.map(|a| (a, vec![]))
                } else {
                    nav.search(&query).await.map(|r| (r.albums, r.tracks))
                }
            },
            move |this, result| {
                if epoch != this.library_epoch {
                    return;
                }
                this.snapshot.busy = false;
                match result {
                    Ok((mut albums, tracks)) => {
                        this.snapshot.more = recent && albums.len() == 60;
                        if let Some(db) = &mut this.store
                            && let Err(err) = db.index(&albums, recent.then_some(offset))
                        {
                            this.error(err);
                        }
                        if append {
                            let mut existing = this.snapshot.albums.to_vec();
                            existing.append(&mut albums);
                            albums = existing;
                        }
                        if recent {
                            this.snapshot.artist_seeds = artist_seeds(&albums).into();
                        }
                        this.snapshot.albums = albums.into();
                        this.snapshot.results = tracks.into();
                        this.load_covers();
                        this.journal
                            .record("library", "albums", this.snapshot.albums.len() as u64);
                    }
                    Err(err) => {
                        this.error(err);
                        this.journal.network("navidrome.library", err);
                    }
                }
            },
        ));
    }

    fn load_covers(&mut self) {
        let covers: Vec<_> = self
            .snapshot
            .albums
            .iter()
            .rev()
            .take(60)
            .rev()
            .filter_map(|a| a.cover_art.clone())
            .collect();
        for id in covers {
            self.artwork(id);
        }
    }

    /// True if a disk hit changed this snapshot. A network fetch publishes
    /// its own update on completion, and duplicate requests need no update.
    pub fn artwork(&mut self, id: String) -> bool {
        if self.snapshot.art.contains_key(&id) || self.fetching.contains_key(&id) {
            return false;
        }
        let (Some(db), Some(nav)) = (&self.store, self.nav.clone()) else {
            return false;
        };
        let file = db.art_path(&id);
        if file.is_file() {
            Arc::make_mut(&mut self.snapshot.art).insert(id, file.to_string_lossy().into_owned());
            return true;
        }
        let key = id.clone();
        let gate = self.art_gate.clone();
        let task = self.start(
            async move {
                let _permit = gate.acquire().await.expect("artwork semaphore");
                let result = nav.cover(&id).await;
                (id, result)
            },
            |this, (id, result)| {
                this.fetching.remove(&id);
                if let (Some(db), Ok(bytes)) = (&this.store, result)
                    && let Ok(path) = db.save_art(&id, &bytes)
                {
                    Arc::make_mut(&mut this.snapshot.art)
                        .insert(id, path.to_string_lossy().into_owned());
                }
            },
        );
        self.fetching.insert(key, task);
        false
    }

    pub fn close_album(&mut self) {
        self.album_epoch += 1;
        if let Some(task) = self.detail_task.take() {
            task.abort();
        }
        if self.snapshot.detail.is_some() {
            self.snapshot.busy = false;
        }
        self.snapshot.detail = None;
        self.snapshot.tracks = Arc::default();
    }

    fn find_album(&self, id: &str) -> Option<Album> {
        self.snapshot
            .albums
            .iter()
            .chain(
                self.snapshot
                    .requests
                    .iter()
                    .filter_map(|r| r.album.as_ref()),
            )
            .chain(
                self.snapshot
                    .suggestions
                    .iter()
                    .filter_map(|s| s.album.as_ref()),
            )
            .find(|item| item.id == id)
            .cloned()
    }

    pub fn open_album(&mut self, id: &str) {
        let (Some(album), Some(nav)) = (self.find_album(id), self.nav.clone()) else {
            return;
        };
        self.close_album();
        if let Some(task) = self.browse_task.take() {
            task.abort();
        }
        self.library_epoch += 1;
        self.snapshot.busy = true;
        let epoch = self.album_epoch;
        self.snapshot.detail = Some(album.clone());
        if let Some(art) = album.cover_art.clone() {
            self.artwork(art);
        }
        self.detail_task = Some(self.start(
            async move { nav.tracks(&album.id).await },
            move |this, result| {
                if epoch != this.album_epoch {
                    return;
                }
                this.snapshot.busy = false;
                match result {
                    Ok(tracks) => this.snapshot.tracks = tracks.into(),
                    Err(err) => {
                        this.error(err);
                        this.journal.network("navidrome.album", err);
                    }
                }
            },
        ));
    }

    pub fn discover(&mut self, query: String, by_artist: bool) {
        let Some(nav) = self.nav.clone() else {
            return;
        };
        self.close_album();
        self.discovery_epoch += 1;
        let epoch = self.discovery_epoch;
        if let Some(task) = self.discover_task.take() {
            task.abort();
        }
        let query = query.trim().to_owned();
        self.snapshot.discovery_query = query.clone();
        self.snapshot.discovery_error = None;
        self.snapshot.suggestions = Arc::default();
        self.snapshot.discovering = !query.is_empty();
        if query.is_empty() {
            return;
        }
        if self.catalog.is_none() {
            self.catalog = Catalog::new().ok();
        }
        let Some(catalog) = self.catalog.clone() else {
            self.snapshot.discovering = false;
            self.snapshot.discovery_error = Some("Could not start catalog search.".into());
            return;
        };
        let lid = self.lid.clone();
        self.discover_task = Some(self.start(
            async move {
                let (candidates, library) = tokio::join!(
                    catalog.search(lid.as_ref(), &query, by_artist),
                    nav.search(&query)
                );
                (candidates, library)
            },
            move |this, (candidates, library)| {
                if epoch != this.discovery_epoch {
                    return;
                }
                this.snapshot.discovering = false;
                let mut albums = match library {
                    Ok(data) => data.albums,
                    Err(err) => {
                        this.journal.network("navidrome.search", err);
                        vec![]
                    }
                };
                if let Some(err) = candidates.musicbrainz_error {
                    this.journal.network("musicbrainz", err);
                }
                if let Some(err) = candidates.lidarr_error {
                    this.journal.lidarr(err);
                }
                for album in this.snapshot.albums.iter() {
                    if !albums.iter().any(|a| a.id == album.id) {
                        albums.push(album.clone());
                    }
                }
                match candidates.into_result() {
                    Ok(items) => {
                        let mut suggestions: Vec<Suggestion> = items
                            .into_iter()
                            .map(|item| {
                                let album = match_album(&item, &albums).cloned();
                                Suggestion { item, album }
                            })
                            .collect();
                        if by_artist {
                            // Catalog order is newest-first for an artist. Lead
                            // with releases absent from this library.
                            suggestions.sort_by_key(|row| row.album.is_some());
                        }
                        this.snapshot.suggestions = suggestions.into();
                    }
                    Err(err) => {
                        this.snapshot.discovery_error = Some(format!(
                            "MusicBrainz search failed. {err} Try again shortly."
                        ));
                    }
                }
            },
        ));
    }
}
