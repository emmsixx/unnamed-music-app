//! Keep one full queue and at most one replacement set of edits. The
//! original order never changes on append, shuffle or playlist removal.
use super::{Queue, Repeat, Track};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// A new full checkpoint bounds both restore work and the next edit's size.
const MAX_APPEND: usize = 128;

pub(crate) struct Base {
    pub id: u64,
    tracks: Arc<[Track]>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Edits {
    appended: Vec<Track>,
    shuffled: Option<Vec<usize>>,
    playlist_id: Option<String>,
    playlist_rows: Option<Rows>,
    /// Missing in older sessions.
    #[serde(default)]
    edited: Option<bool>,
}

// The usual case after appending to a playlist queue is the entire
// original prefix. Do not write thousands of consecutive integers for it.
#[derive(Serialize, Deserialize)]
enum Rows {
    Prefix(usize),
    Indices(Vec<usize>),
}

impl Base {
    pub fn new(id: u64, queue: &Queue) -> Self {
        Self {
            id,
            tracks: queue.tracks.clone(),
        }
    }

    pub fn edits(&self, queue: &Queue) -> Option<Edits> {
        let appended = queue.tracks.get(self.tracks.len()..)?;
        if appended.len() > MAX_APPEND
            || !self
                .tracks
                .iter()
                .zip(queue.tracks.iter())
                .all(|(a, b)| Arc::ptr_eq(a, b))
        {
            return None;
        }
        Some(Edits {
            appended: appended.to_vec(),
            shuffled: queue.shuffled.then(|| queue.order.clone()),
            playlist_id: queue.playlist_id.clone(),
            playlist_rows: queue.playlist_rows.as_ref().map(|rows| {
                if rows.iter().copied().eq(0..rows.len()) {
                    Rows::Prefix(rows.len())
                } else {
                    Rows::Indices(rows.clone())
                }
            }),
            edited: Some(queue.edited),
        })
    }

    pub fn apply(&self, edits: Edits, cursor: usize, repeat: Repeat) -> Option<Queue> {
        if edits.appended.len() > MAX_APPEND {
            return None;
        }
        let edited = edits.edited.unwrap_or(!edits.appended.is_empty());
        let tracks = if edits.appended.is_empty() {
            self.tracks.clone()
        } else {
            self.tracks.iter().cloned().chain(edits.appended).collect()
        };
        let playlist_rows = match edits.playlist_rows {
            Some(Rows::Prefix(n)) if n <= tracks.len() => Some((0..n).collect()),
            Some(Rows::Prefix(_)) => return None,
            Some(Rows::Indices(rows)) => Some(rows),
            None => None,
        };
        let queue = Queue {
            cursor,
            repeat,
            shuffled: edits.shuffled.is_some(),
            order: edits
                .shuffled
                .unwrap_or_else(|| (0..tracks.len()).collect()),
            tracks,
            playlist_id: edits.playlist_id,
            playlist_rows,
            edited,
        };
        queue.valid().then_some(queue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_must_share_the_original_prefix_and_describe_valid_occurrences() {
        let list: Vec<_> = (0..3).map(|_| Track::default()).collect();
        let mut queue = Queue::default();
        queue.replace(&list, 1, Some("mix"));
        let base = Base::new(1, &queue);
        queue.append(list[1].clone());
        let changes = || base.edits(&queue).unwrap();
        assert!(matches!(changes().playlist_rows, Some(Rows::Prefix(3))));
        assert!(base.apply(changes(), 4, Repeat::Off).is_none());
        // Sessions from before the flag still protect what was added.
        let mut old = changes();
        old.edited = None;
        assert!(base.apply(old, 0, Repeat::Off).unwrap().edited);
        let mut invalid = changes();
        invalid.playlist_rows = Some(Rows::Prefix(usize::MAX));
        assert!(base.apply(invalid, 0, Repeat::Off).is_none());
        let mut invalid = changes();
        invalid.shuffled = Some(vec![1, 2, 2, 3]);
        assert!(base.apply(invalid, 1, Repeat::All).is_none());
        queue.replace(
            &[Track::default(), Track::default(), Track::default()],
            0,
            None,
        );
        assert!(base.edits(&queue).is_none());
    }
}
