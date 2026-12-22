//! Keep interactive search small. Album ownership and reindex checks need
//! all title matches before deciding that an album is absent or unique.
use crate::{Album, Error, Navidrome, Search, http::JsonBudget, response};
use serde::Deserialize;
use std::{
    collections::HashSet,
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::time::timeout;

const LIBRARY_PAGE: usize = 60;
const ALBUM_PAGE: usize = 250;
const MAX_HITS: usize = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Library,
    Albums,
    Songs,
    AlbumCheck,
}

/// Keep the server offset independent of any overlaps removed from the UI.
/// The query may be the quoted spelling that actually returned hits.
#[derive(Clone, Debug)]
pub struct SearchCursor {
    session: Weak<crate::Session>,
    term: Arc<str>,
    offset: usize,
    scope: Scope,
}

impl SearchCursor {
    /// A refreshed first page may have a new spelling after an index
    /// change. Keep the prior server offset only for the same collection.
    pub fn resume_from(&mut self, previous: &Self, visible: usize) {
        if self.session.ptr_eq(&previous.session) && self.scope == previous.scope {
            self.offset = previous.offset.max(visible);
        }
    }
}

// Ignore any unrequested song data on an album-only lookup.
#[derive(Deserialize)]
struct AlbumHits {
    #[serde(default, deserialize_with = "response::rows")]
    album: Vec<Album>,
}

impl Navidrome {
    pub async fn search(&self, query: &str) -> Result<Search, Error> {
        self.search_with_scope(query, Scope::Library).await
    }

    pub async fn continue_search(&self, cursor: &SearchCursor) -> Result<Search, Error> {
        if !cursor.session.ptr_eq(&Arc::downgrade(&self.session)) {
            return Err(Error::Interrupted);
        }
        if cursor.offset.checked_add(LIBRARY_PAGE).is_none() {
            return Err(Error::TooLarge);
        }
        self.search_page(
            &cursor.term,
            cursor.scope,
            cursor.offset,
            &mut JsonBudget::default(),
        )
        .await
    }

    pub async fn search_albums(&self, query: &str) -> Result<Vec<Album>, Error> {
        Ok(self
            .search_with_scope(query, Scope::AlbumCheck)
            .await?
            .albums)
    }

    async fn search_with_scope(&self, query: &str, scope: Scope) -> Result<Search, Error> {
        timeout(Duration::from_secs(30), self.search_pages(query, scope))
            .await
            .map_err(|_| Error::Timeout)?
    }

    async fn search_pages(&self, query: &str, scope: Scope) -> Result<Search, Error> {
        let mut budget = JsonBudget::default();
        let mut term = query;
        let mut results = self.search_page(term, scope, 0, &mut budget).await?;
        // Some Navidrome indexes skip a single unquoted character. Keep
        // valid unquoted matches, including Japanese album titles.
        let quoted;
        if results.albums.is_empty()
            && results.tracks.is_empty()
            && query.chars().count() == 1
            && query != "\""
            && !query.trim().is_empty()
        {
            quoted = format!("\"{query}\"");
            term = &quoted;
            results = self.search_page(term, scope, 0, &mut budget).await?;
        }
        if matches!(scope, Scope::Library) || results.albums.len() < ALBUM_PAGE {
            return Ok(results);
        }

        let mut seen = HashSet::new();
        let mut offset = 0;
        loop {
            // A server ignoring albumOffset or a changing library can
            // repeat IDs. Neither provides a safe basis for a write.
            let added = &results.albums[offset..];
            if added.iter().any(|album| !seen.insert(album.id.clone())) {
                return Err(Error::Response);
            }
            if added.len() < ALBUM_PAGE {
                return Ok(results);
            }
            offset = results.albums.len();
            let page = self.search_page(term, scope, offset, &mut budget).await?;
            if offset + page.albums.len() > MAX_HITS {
                return Err(Error::TooLarge);
            }
            results.albums.extend(page.albums);
        }
    }

    async fn search_page(
        &self,
        term: &str,
        scope: Scope,
        offset: usize,
        budget: &mut JsonBudget,
    ) -> Result<Search, Error> {
        let (albums, songs) = match scope {
            Scope::Library => (LIBRARY_PAGE, LIBRARY_PAGE),
            Scope::Albums => (LIBRARY_PAGE, 0),
            Scope::Songs => (0, LIBRARY_PAGE),
            Scope::AlbumCheck => (ALBUM_PAGE, 0),
        };
        let request = self.request(
            "search3",
            &[
                ("query", term),
                ("albumCount", &albums.to_string()),
                (
                    "albumOffset",
                    &if albums > 0 { offset } else { 0 }.to_string(),
                ),
                ("songCount", &songs.to_string()),
                (
                    "songOffset",
                    &if songs > 0 { offset } else { 0 }.to_string(),
                ),
                ("artistCount", "0"),
            ],
            false,
        )?;
        let mut results = if songs == 0 {
            let hits = response::read_with_budget::<AlbumHits>(request, budget)
                .await?
                .search_result3
                .ok_or(Error::Response)?;
            Search {
                albums: hits.album,
                ..Search::default()
            }
        } else {
            response::read_with_budget::<Search>(request, budget)
                .await?
                .search_result3
                .ok_or(Error::Response)?
        };
        if results.albums.len() > albums || results.tracks.len() > songs {
            return Err(Error::Response);
        }
        if results.albums.iter().any(|album| album.id.is_empty())
            || results.tracks.iter().any(|track| track.id.is_empty())
        {
            return Err(Error::Response);
        }
        if !matches!(scope, Scope::AlbumCheck) {
            let cursor = |scope| SearchCursor {
                session: Arc::downgrade(&self.session),
                term: Arc::from(term),
                offset: offset + LIBRARY_PAGE,
                scope,
            };
            if results.albums.len() == LIBRARY_PAGE {
                results.next_albums = Some(cursor(Scope::Albums));
            }
            if results.tracks.len() == LIBRARY_PAGE {
                results.next_songs = Some(cursor(Scope::Songs));
            }
        }
        Ok(results)
    }
}
