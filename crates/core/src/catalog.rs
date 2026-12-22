//! The display row and its confirmation share an immutable selection on both
//! platforms. Newly arrived catalog data can enrich a row while a dialog is up.
use crate::{Album, Candidate, Client, Request, Snapshot, Stage, Suggestion};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

/// One request position per suggestion. The same table is shared by artwork,
/// desktop and mobile until either immutable source list changes.
#[derive(Clone, Default)]
pub struct CatalogLinks(Option<Arc<Links>>);

struct Links {
    suggestions: Weak<[Suggestion]>,
    requests: Weak<[Request]>,
    positions: Box<[Option<usize>]>,
}

fn identity(item: &Candidate) -> (&str, &str) {
    (&item.group, &item.artist_id)
}

fn positions(suggestions: &[Suggestion], requests: &[Request]) -> Box<[Option<usize>]> {
    // For a small search, direct comparisons cost less than a hash table.
    if suggestions.len() < 12 || requests.len() < 32 {
        return suggestions
            .iter()
            .map(|s| {
                requests
                    .iter()
                    .position(|r| identity(&r.item) == identity(&s.item))
            })
            .collect();
    }
    // Bound the scratch map by the result count, even on accounts with
    // years of history. Requests are newest first, so keep the first match.
    let mut matches: HashMap<_, _> = suggestions
        .iter()
        .map(|s| (identity(&s.item), None))
        .collect();
    let mut unmatched = matches.len();
    for (index, request) in requests.iter().enumerate() {
        if let Some(slot @ None) = matches.get_mut(&identity(&request.item)) {
            *slot = Some(index);
            unmatched -= 1;
            if unmatched == 0 {
                break;
            }
        }
    }
    suggestions
        .iter()
        .map(|s| matches[&identity(&s.item)])
        .collect()
}

impl CatalogLinks {
    pub(super) fn row<'a>(
        &self,
        suggestions: &'a Arc<[Suggestion]>,
        requests: &'a Arc<[Request]>,
        index: usize,
    ) -> Option<CatalogRow<'a>> {
        let row = suggestions.get(index)?;
        let request = match &self.0 {
            Some(links)
                if std::ptr::eq(links.suggestions.as_ptr(), Arc::as_ptr(suggestions))
                    && std::ptr::eq(links.requests.as_ptr(), Arc::as_ptr(requests)) =>
            {
                links.positions[index].map(|position| &requests[position])
            }
            // Unpublished snapshots may be in the middle of an update.
            _ => requests
                .iter()
                .find(|r| identity(&r.item) == identity(&row.item)),
        };
        Some(CatalogRow {
            item: &row.item,
            album: row
                .album
                .as_ref()
                .or_else(|| request.and_then(|r| r.album.as_ref())),
            request,
        })
    }
}

#[derive(Clone)]
pub struct DiscoveryRows {
    suggestions: Option<Arc<[Suggestion]>>,
    requests: Arc<[Request]>,
    links: CatalogLinks,
    session: u64,
}

pub struct CatalogRow<'a> {
    pub item: &'a Candidate,
    pub album: Option<&'a Album>,
    pub request: Option<&'a Request>,
}

#[derive(Clone)]
pub struct RequestTarget {
    visible: DiscoveryRows,
    index: usize,
}

impl Snapshot {
    pub(super) fn index_suggestions(&mut self) {
        self.catalog_links = CatalogLinks(
            (!self.suggestions.is_empty() && !self.requests.is_empty()).then(|| {
                Arc::new(Links {
                    suggestions: Arc::downgrade(&self.suggestions),
                    requests: Arc::downgrade(&self.requests),
                    positions: positions(&self.suggestions, &self.requests),
                })
            }),
        );
    }

    pub fn request_rows(&self) -> DiscoveryRows {
        DiscoveryRows {
            suggestions: None,
            requests: self.requests.clone(),
            links: CatalogLinks::default(),
            session: self.lidarr_session,
        }
    }

    pub fn suggestion_rows(&self) -> DiscoveryRows {
        DiscoveryRows {
            suggestions: Some(self.suggestions.clone()),
            links: self.catalog_links.clone(),
            ..self.request_rows()
        }
    }
}

impl DiscoveryRows {
    pub fn count(&self) -> usize {
        self.suggestions
            .as_ref()
            .map_or(self.requests.len(), |rows| rows.len())
    }

    pub fn at(&self, index: usize) -> Option<CatalogRow<'_>> {
        if let Some(suggestions) = &self.suggestions {
            self.links.row(suggestions, &self.requests, index)
        } else {
            let row = self.requests.get(index)?;
            Some(CatalogRow {
                item: &row.item,
                album: row.album.as_ref(),
                request: Some(row),
            })
        }
    }

    pub fn target(&self, index: usize) -> RequestTarget {
        RequestTarget {
            visible: self.clone(),
            index,
        }
    }
}

impl Client {
    pub fn request_discovery_artwork(
        &self,
        visible: &DiscoveryRows,
        index: usize,
    ) -> crate::ArtworkRequest {
        if let Some(suggestions) = &visible.suggestions {
            self.request_suggestion_artwork(suggestions, index)
        } else {
            self.request_import_artwork(&visible.requests, index)
        }
    }
}

impl RequestTarget {
    pub(super) fn resolve<'a>(
        &self,
        current: &'a Snapshot,
    ) -> Result<Option<&'a Candidate>, &'static str> {
        const CHANGED: &str = "The album details changed. Check the album and try again.";
        let Some(confirmed) = self.visible.at(self.index) else {
            return Ok(None);
        };
        if self.visible.session != current.lidarr_session || self.visible.session == 0 {
            return Err("The Lidarr connection changed. Confirm the album again.");
        }
        let original = confirmed.item;
        let previous = current.request_for(&original.group);
        if previous.is_some_and(|r| r.item.artist_id != original.artist_id) {
            return Err("This release has a different artist in Requests. Check the album there.");
        }
        if confirmed.album.is_some()
            || confirmed
                .request
                .is_some_and(|r| r.stage != Stage::Attention)
            || previous.is_some_and(|r| r.stage != Stage::Attention)
        {
            return Ok(None);
        }
        // An old confirmation cannot authorize a retry, even if a new
        // attempt has already failed and shows the same message.
        if confirmed.request.map(|r| r.submission_revision)
            != previous.map(|r| r.submission_revision)
        {
            return Ok(None);
        }
        let latest = if self.visible.suggestions.is_some() {
            let row = current
                .suggestions
                .iter()
                .find(|r| r.item.group == original.group)
                .ok_or(CHANGED)?;
            if row.album.is_some() {
                return Ok(None);
            }
            &row.item
        } else {
            &previous.ok_or(CHANGED)?.item
        };
        // Allow extra edition IDs from the other catalog. They make the
        // read-only library check more accurate without changing the album.
        if latest.artist_id != original.artist_id
            || latest.artist != original.artist
            || latest.title != original.title
            || latest.year != original.year
        {
            return Err(CHANGED);
        }
        Ok(Some(latest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AlbumInfo;

    fn suggestion(group: usize) -> Suggestion {
        Suggestion {
            item: Candidate {
                group: format!("group-{group}"),
                artist_id: "artist".into(),
                ..Default::default()
            },
            album: None,
        }
    }

    fn request(group: usize, id: &str) -> Request {
        Request {
            item: suggestion(group).item,
            album: Some(Album::new(AlbumInfo {
                id: id.into(),
                ..Default::default()
            })),
            stage: Stage::Ready,
            detail: None,
            submission_revision: 1,
        }
    }

    #[test]
    fn both_lookup_paths_require_the_artist_and_keep_the_first_matching_request() {
        for (n, m) in [(4, 6), (20, 4100)] {
            let mut suggestions = (0..n).map(suggestion).collect::<Vec<_>>();
            suggestions[3] = suggestion(1);
            let mut requests = (0..m).map(|i| request(i, "first")).collect::<Vec<_>>();
            requests[0].item.artist_id = "other".into();
            requests[m - 1] = request(1, "older");
            let mut state = Snapshot {
                suggestions: suggestions.into(),
                requests: requests.into(),
                ..Default::default()
            };
            state.index_suggestions();
            let rows = state.suggestion_rows();
            assert!(rows.at(0).unwrap().request.is_none());
            for i in [1, 3] {
                let row = rows.at(i).unwrap();
                assert_eq!(row.album.unwrap().id, "first");
                assert!(std::ptr::eq(row.request.unwrap(), &state.requests[1]));
            }
            assert!(rows.at(n).is_none());
        }
    }

    #[test]
    fn replacing_either_source_never_reuses_an_old_position() {
        let mut state = Snapshot {
            suggestions: vec![suggestion(1), suggestion(2)].into(),
            requests: vec![request(1, "one"), request(2, "two")].into(),
            ..Default::default()
        };
        state.index_suggestions();
        let old = state.suggestion_rows();
        Arc::make_mut(&mut state.requests).swap(0, 1);
        let first = |rows: &DiscoveryRows| rows.at(0).unwrap().album.unwrap().id.clone();
        assert_eq!(first(&state.suggestion_rows()), "one");
        state.index_suggestions();
        Arc::make_mut(&mut state.suggestions).swap(0, 1);
        assert_eq!(first(&state.suggestion_rows()), "two");
        state.index_suggestions();
        assert_eq!(first(&state.suggestion_rows()), "two");
        state.requests = Arc::default();
        state.index_suggestions();
        assert!(state.catalog_links.0.is_none());
        assert!(state.suggestion_rows().at(0).unwrap().album.is_none());
        assert_eq!(first(&old), "one");
    }
}
