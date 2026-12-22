//! Resolve download and search state without inferring that an idle
//! monitored album is still being searched for.
use super::{Candidate, Error, HttpError, Lidarr, Method, PendingAlbum, STATUS_BATCH, Stage, http};
use futures_util::future::join_all;
use serde::Deserialize;
use std::collections::HashMap;
use tokio::sync::OnceCell;

/// Share one lazy command read across the batches of one refresh. Never
/// retain command resources, messages or unrelated command parameters.
pub struct StatusCheck {
    client: Lidarr,
    searches: OnceCell<Result<Searches, Error>>,
}

#[derive(Deserialize)]
struct Command {
    name: String,
    id: Option<u64>,
    status: Option<String>,
    result: Option<String>,
    body: Option<Body>,
}

#[derive(Deserialize)]
struct Body {
    #[serde(rename = "albumIds")]
    albums: Option<Vec<u64>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Search {
    Active,
    Completed,
    Failed,
}

type Searches = HashMap<u64, (u64, Search)>;

impl Lidarr {
    pub fn status_check(&self) -> StatusCheck {
        StatusCheck {
            client: self.clone(),
            searches: OnceCell::new(),
        }
    }

    async fn searches(&self) -> Result<Searches, Error> {
        let commands: Vec<Command> = http::json(self.endpoint(Method::GET, "command")).await?;
        let mut searches = Searches::new();
        for command in commands {
            if command.name != "AlbumSearch" {
                continue;
            }
            let id = command.id.filter(|id| *id > 0).ok_or(HttpError::Response)?;
            let albums = command
                .body
                .and_then(|body| body.albums)
                .ok_or(HttpError::Response)?;
            let state = match command.status.as_deref() {
                Some("started" | "queued") => Search::Active,
                Some("completed") if command.result.as_deref() != Some("unsuccessful") => {
                    Search::Completed
                }
                Some("completed" | "failed" | "aborted" | "cancelled" | "orphaned") => {
                    Search::Failed
                }
                _ => return Err(HttpError::Response.into()),
            };
            for album in albums {
                // API order is by status and priority. Any running search
                // wins, otherwise prefer the latest command for this album.
                let previous = searches.entry(album).or_insert((id, state));
                if state == Search::Active || (previous.1 != Search::Active && previous.0 < id) {
                    *previous = (id, state);
                }
            }
        }
        Ok(searches)
    }

    pub(super) async fn active_search(&self, album: u64) -> Result<bool, Error> {
        Ok(matches!(
            self.searches().await?.get(&album),
            Some((_, Search::Active))
        ))
    }
}

impl StatusCheck {
    async fn without_download(&self, album: PendingAlbum) -> Result<Stage, Error> {
        let history = self.client.history(album.id).await?;
        if let Some(stage) = history
            && stage != Stage::Attention
        {
            return Ok(stage);
        }
        let searches = self.searches.get_or_init(|| self.client.searches()).await;
        let searches = match searches {
            Ok(searches) => searches,
            Err(error) => return history.ok_or(*error),
        };
        Ok(match searches.get(&album.id).map(|(_, state)| state) {
            Some(Search::Active) => Stage::Searching,
            Some(Search::Failed) => Stage::Attention,
            // Completed searches eventually disappear from the command
            // list. Only claim continued monitoring from the album flags.
            _ if history.is_none() && album.monitored => Stage::Monitoring,
            _ => Stage::Attention,
        })
    }

    /// Results stay in input order. Queue errors cannot hide files that have
    /// already imported, and an album lookup failure affects only that row.
    pub async fn statuses(&self, items: &mut [Candidate]) -> Vec<Result<Stage, Error>> {
        let mut results = Vec::with_capacity(items.len());
        for batch in items.chunks_mut(STATUS_BATCH) {
            let pending =
                join_all(batch.iter_mut().map(|item| self.client.pending_album(item))).await;
            let ids: Vec<_> = pending
                .iter()
                .filter_map(|entry| entry.ok().flatten().map(|album| album.id))
                .collect();
            let queue = self.client.queue(&ids).await;
            let queue = queue.as_deref().map_err(|err| *err);
            results.extend(
                join_all(pending.into_iter().map(|entry| async move {
                    let Some(album) = entry? else {
                        return Ok(Stage::Indexing);
                    };
                    if let Some(stage) = album.queue_stage(queue?) {
                        return Ok(stage);
                    }
                    self.without_download(album).await
                }))
                .await,
            );
        }
        results
    }
}
