use crate::{
    Album, Candidate, LidarrConnection, Request, Stage,
    session::LoginSource,
    worker::{Notice, Worker},
};
use futures_util::future::join_all;
use music_discovery::match_album;
use music_lidarr::{Lidarr, STATUS_BATCH, StatusCheck};
use music_navidrome::Navidrome;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;

mod timing;

type SavedRequests = Result<music_storage::History<Request>, music_storage::Error>;

#[derive(Default)]
pub(super) struct RequestTasks {
    connect: Option<JoinHandle<()>>,
    poll: Option<JoinHandle<()>>,
    checks: Checks,
    polls: timing::Polls,
    submitting: HashMap<String, JoinHandle<()>>,
}

impl RequestTasks {
    pub(super) fn rows_changed(&mut self, rows: &[Request]) {
        self.polls
            .update(rows.iter().map(|r| r.stage), Instant::now());
    }
}

#[derive(Default)]
struct Checks {
    pending: VecDeque<Candidate>,
    status: Option<Arc<StatusCheck>>,
    scheduled: HashSet<String>,
    include_attention: bool,
    retried: HashSet<String>,
}

impl Drop for RequestTasks {
    fn drop(&mut self) {
        for task in self
            .connect
            .iter()
            .chain(self.poll.iter())
            .chain(self.submitting.values())
        {
            task.abort();
        }
    }
}

#[derive(Clone, Copy)]
enum RequestError {
    LibraryCheck(music_http::Error),
    IndexCheck(music_http::Error),
    Lidarr(music_lidarr::Error),
}

impl RequestError {
    fn report(self, journal: &crate::Journal) -> String {
        match self {
            Self::LibraryCheck(err) | Self::IndexCheck(err) => {
                journal.network("navidrome.index", err);
                format!("Navidrome check failed. {err}")
            }
            Self::Lidarr(err) => {
                journal.lidarr(err);
                err.to_string()
            }
        }
    }
}

async fn playable(nav: &Navidrome, item: &Candidate) -> Result<Option<Album>, music_http::Error> {
    let found = nav.search_albums(&item.title).await?;
    let Some(album) = match_album(item, &found) else {
        return Ok(None);
    };
    if nav.tracks(&album.id).await?.is_empty() {
        return Ok(None);
    }
    Ok(Some(album.clone()))
}

async fn submit(
    nav: Navidrome,
    lid: Lidarr,
    item: Candidate,
) -> Result<(Stage, Option<Album>), RequestError> {
    if let Some(album) = playable(&nav, &item)
        .await
        .map_err(RequestError::LibraryCheck)?
    {
        return Ok((Stage::Ready, Some(album)));
    }
    Ok((
        lid.request(&item).await.map_err(RequestError::Lidarr)?,
        None,
    ))
}

type Outcome = Result<(Stage, Option<Album>), RequestError>;

async fn check_batch(
    nav: Navidrome,
    status: Arc<StatusCheck>,
    mut items: Vec<Candidate>,
) -> Vec<(Candidate, Outcome)> {
    let states = status.statuses(&mut items).await;
    let nav = &nav;
    join_all(
        items
            .into_iter()
            .zip(states)
            .map(|(item, result)| async move {
                let outcome = match result {
                    Ok(Stage::Indexing) => playable(nav, &item)
                        .await
                        .map_err(RequestError::IndexCheck)
                        .map(|album| {
                            let stage = if album.is_some() {
                                Stage::Ready
                            } else {
                                Stage::Indexing
                            };
                            (stage, album)
                        }),
                    Ok(stage) => Ok((stage, None)),
                    Err(err) => Err(RequestError::Lidarr(err)),
                };
                (item, outcome)
            }),
    )
    .await
}

impl Request {
    fn reconcile(&mut self, outcome: Outcome, journal: &crate::Journal) {
        match outcome {
            Ok((stage, album)) => {
                self.stage = stage;
                self.album = album;
                self.detail = (stage == Stage::Attention)
                    .then(|| "Check the download or import in Lidarr.".into());
            }
            Err(err) => {
                // A transient outage while checking a previously submitted
                // request must not offer a second write. Recheck on resume.
                match err {
                    // Lidarr confirmed the import even if Navidrome is
                    // unreachable. Keep it awaiting indexing, never Retry.
                    RequestError::IndexCheck(_) => self.stage = Stage::Indexing,
                    RequestError::Lidarr(
                        music_lidarr::Error::Unconfirmed | music_lidarr::Error::Lookup,
                    ) => self.stage = Stage::Attention,
                    _ => {}
                }
                self.detail = Some(err.report(journal));
            }
        }
    }
}

fn request_key(config: &LidarrConnection) -> String {
    format!(
        "requests:{:x}",
        Sha256::digest(config.server.trim().trim_end_matches('/').as_bytes())
    )
}

impl Worker {
    fn request_key(&self) -> Option<String> {
        Some(request_key(self.login.as_ref()?.lidarr.as_ref()?))
    }

    pub(super) fn save_requests(&mut self) {
        if !self.snapshot.requests_unavailable
            && let Some(key) = self.request_key()
        {
            let rows = self.snapshot.requests.clone();
            self.update_cache(move |db| db.put(&key, &rows));
        }
    }

    pub fn connect_lidarr(&mut self, mut config: LidarrConnection, source: LoginSource) {
        if self.snapshot.lidarr_connecting || self.snapshot.lidarr_connected {
            return;
        }
        config.server = config.server.trim().to_owned();
        config.api_key = config.api_key.trim().to_owned();
        config.root = config.root.trim().to_owned();
        self.snapshot.lidarr_connecting = true;
        self.resolve(Notice::LidarrConnection);
        self.lid_generation += 1;
        let generation = self.lid_generation;
        self.request_tasks.connect = Some(self.start(
            async move {
                let result = Lidarr::connect(&config.server, &config.api_key, &config.root).await;
                (config, result)
            },
            move |this, (config, result)| {
                if generation != this.lid_generation {
                    return;
                }
                this.request_tasks.connect = None;
                match result {
                    Ok(lid) => this.open_requests(lid, config, source),
                    Err(err) => {
                        this.snapshot.lidarr_connecting = false;
                        this.snapshot.can_retry_lidarr |= source == LoginSource::Restore;
                        this.report(
                            Notice::LidarrConnection,
                            format!("Couldn’t connect to Lidarr. {err}"),
                        );
                        this.journal.lidarr(err);
                    }
                }
            },
        ));
    }

    // History recovery can repair local data. Start only after this specific
    // server connection succeeds, and ignore replies after Disconnect.
    fn open_requests(&mut self, lid: Lidarr, config: LidarrConnection, source: LoginSource) {
        let generation = self.lid_generation;
        let history = self.history(request_key(&config));
        self.request_tasks.connect = Some(self.start(history, move |this, history| {
            if generation != this.lid_generation {
                return;
            }
            this.request_tasks.connect = None;
            this.lid = Some(lid);
            this.snapshot.lidarr_connecting = false;
            this.snapshot.lidarr_connected = true;
            this.snapshot.lidarr_session = generation;
            this.snapshot.can_retry_lidarr = false;
            if let Some(login) = this.login.as_mut() {
                login.lidarr = Some(config);
            }
            if source == LoginSource::User {
                this.save_login();
            }
            this.restore_requests(history);
            this.journal.record("lidarr", "connected", 0);
        }));
    }

    fn history(&mut self, key: String) -> impl Future<Output = SavedRequests> + Send + use<> {
        self.store.call(move |db| db.history::<Request>(&key))
    }

    fn restore_requests(&mut self, history: SavedRequests) {
        let Ok(history) = history else {
            self.snapshot.requests_unavailable = true;
            self.journal.record("storage", "requests_unreadable", 0);
            return;
        };
        self.resolve(Notice::RequestHistory);
        self.snapshot.requests_unavailable = false;
        self.snapshot.requests = history.rows;
        if history.recovered {
            self.journal.record("storage", "requests_partial", 0);
            if self.snapshot.error.is_none() {
                self.report(
                    Notice::RequestHistory,
                    "Some saved requests couldn’t be read. Check Lidarr for missing albums.",
                );
            }
        }
        self.refresh_requests(true);
    }

    // Retry only the local read. A new confirmation is required for any
    // request that was blocked while its earlier history was unknown.
    fn reload_requests(&mut self) {
        let Some(key) = self.request_key() else {
            return;
        };
        let history = self.history(key);
        let generation = self.lid_generation;
        self.snapshot.refreshing_requests = true;
        self.request_tasks.poll = Some(self.start(history, move |this, history| {
            if this.lid_generation != generation {
                return;
            }
            this.request_tasks.poll = None;
            this.snapshot.refreshing_requests = false;
            this.restore_requests(history);
        }));
    }

    pub fn disconnect_lidarr(&mut self) {
        self.resolve(Notice::RequestHistory);
        self.snapshot.requests_unavailable = false;
        self.resolve(Notice::LidarrConnection);
        self.lid_generation += 1;
        self.lid = None;
        self.snapshot.lidarr_connected = false;
        self.snapshot.lidarr_session = 0;
        self.snapshot.lidarr_connecting = false;
        self.snapshot.can_retry_lidarr = false;
        self.snapshot.requests = Arc::default();
        self.snapshot.refreshing_requests = false;
        self.request_tasks = RequestTasks::default();
        if let Some(task) = self.discover_task.take() {
            task.abort();
            self.discovery_epoch += 1;
            self.snapshot.discovering = false;
            self.snapshot.discovery_error = None;
            self.snapshot.discovery_query.clear();
            self.snapshot.suggestions = Arc::default();
        }
        if let Some(login) = self.login.as_mut() {
            login.lidarr = None;
        }
        self.save_login();
    }

    pub fn request(&mut self, target: crate::RequestTarget) {
        let (Some(nav), Some(lid)) = (self.nav.clone(), self.lid.clone()) else {
            self.error("Connect Lidarr in Settings to request an album.");
            return;
        };
        if self.snapshot.requests_unavailable {
            self.report(
                Notice::RequestHistory,
                "Couldn’t load saved requests. Open Requests and retry before adding an album.",
            );
            return;
        }
        let item = match target.resolve(&self.snapshot) {
            Ok(Some(item)) => item.clone(),
            Ok(None) => return,
            Err(message) => {
                self.journal.record("lidarr", "confirmation_expired", 0);
                self.error(message);
                return;
            }
        };
        let group = item.group.clone();
        if self.request_tasks.submitting.contains_key(&group) {
            return;
        }
        let request = Request {
            item: item.clone(),
            stage: Stage::Requesting,
            album: None,
            detail: None,
            submission_revision: self.snapshot.revision + 1,
        };
        if self.request_tasks.poll.is_some() {
            // A read that began before this explicit retry must never
            // overwrite its outcome, even if the write finishes first.
            self.request_tasks.checks.retried.insert(group.clone());
            self.request_tasks
                .checks
                .pending
                .retain(|row| row.group != group);
        }
        self.snapshot.requests = std::iter::once(request)
            .chain(
                self.snapshot
                    .requests
                    .iter()
                    .filter(|r| r.item.group != group)
                    .cloned(),
            )
            .collect();
        // Wait for durable intent before any remote work. Recheck the
        // connection on the worker after a slow write or a disconnect.
        let Some(key) = self.request_key() else {
            Arc::make_mut(&mut self.snapshot.requests)[0].stage = Stage::Attention;
            self.error("Can't save request status. Check local storage.");
            return;
        };
        let rows = self.snapshot.requests.clone();
        let saved = self.store.call(move |db| db.put(&key, &rows));
        let generation = self.lid_generation;
        let pending = group.clone();
        let task = self.start(saved, move |this, result| {
            if generation != this.lid_generation {
                return;
            }
            if let Err(err) = result {
                this.request_tasks.submitting.remove(&group);
                if let Some(row) = Arc::make_mut(&mut this.snapshot.requests)
                    .iter_mut()
                    .find(|r| r.item.group == group)
                {
                    row.stage = Stage::Attention;
                }
                this.journal.record("storage", "request_save_failed", 0);
                this.error(err);
                return;
            }
            this.submit_request(nav, lid, item);
        });
        self.request_tasks.submitting.insert(pending, task);
    }

    fn submit_request(&mut self, nav: Navidrome, lid: Lidarr, item: Candidate) {
        self.journal.record("lidarr", "request_submitted", 0);
        let generation = self.lid_generation;
        let group = item.group.clone();
        let key = group.clone();
        let task = self.start(submit(nav, lid, item), move |this, result| {
            if generation != this.lid_generation {
                return;
            }
            this.request_tasks.submitting.remove(&group);
            let indexed = matches!(result, Ok((Stage::Ready, Some(_))));
            if let Some(row) = Arc::make_mut(&mut this.snapshot.requests)
                .iter_mut()
                .find(|r| r.item.group == group)
            {
                let failed = result.is_err();
                row.reconcile(result, &this.journal);
                if failed {
                    row.stage = Stage::Attention;
                }
            }
            this.save_requests();
            if indexed {
                this.refresh_after_import();
            }
        });
        self.request_tasks.submitting.insert(key, task);
    }

    pub(super) fn request_delay(&self) -> Duration {
        if !self.foreground
            || self.lid.is_none()
            || self.nav.is_none()
            || self.request_tasks.poll.is_some()
            || self.snapshot.requests_unavailable
        {
            return Duration::MAX;
        }
        self.request_tasks.polls.delay(Instant::now())
    }

    pub fn refresh_requests(&mut self, include_attention: bool) {
        if !self.foreground || self.lid.is_none() || self.nav.is_none() {
            return;
        }
        let running = self.request_tasks.poll.is_some();
        if self.snapshot.requests_unavailable {
            if include_attention && !running {
                self.reload_requests();
            }
            return;
        }
        let checks = &mut self.request_tasks.checks;
        // Check active work first. Idle albums may remain monitored for
        // months. Refresh them less often, but always on an explicit check.
        // A foreground refresh can extend an existing pass without issuing
        // a second read for a row that changed stage during that pass.
        if running && (!include_attention || checks.include_attention) {
            return;
        }
        checks.include_attention = include_attention;
        let monitor = self
            .request_tasks
            .polls
            .start(include_attention, Instant::now());
        let mut idle = Vec::new();
        for row in self.snapshot.requests.iter() {
            let eligible = match row.stage {
                Stage::Ready => false,
                Stage::Attention => include_attention,
                Stage::Monitoring => monitor,
                _ => !running,
            };
            if eligible
                && !self.request_tasks.submitting.contains_key(&row.item.group)
                && !checks.retried.contains(&row.item.group)
                && checks.scheduled.insert(row.item.group.clone())
            {
                if matches!(row.stage, Stage::Monitoring | Stage::Attention) {
                    idle.push(row.item.clone());
                } else {
                    checks.pending.push_back(row.item.clone());
                }
            }
        }
        checks.pending.extend(idle);
        if !running && !checks.pending.is_empty() {
            self.snapshot.refreshing_requests = true;
            self.poll_batch(false);
        }
    }

    fn poll_batch(&mut self, indexed: bool) {
        let (Some(nav), Some(lid)) = (self.nav.clone(), self.lid.clone()) else {
            return;
        };
        let checks = &mut self.request_tasks.checks;
        let status = checks
            .status
            .get_or_insert_with(|| Arc::new(lid.status_check()))
            .clone();
        let pending = &mut checks.pending;
        let items = pending.drain(..pending.len().min(STATUS_BATCH)).collect();
        let generation = self.lid_generation;
        self.request_tasks.poll = Some(self.start(
            check_batch(nav, status, items),
            move |this, results| {
                if generation != this.lid_generation {
                    return;
                }
                let mut changed = false;
                let mut indexed = indexed;
                for (item, outcome) in results {
                    if this.request_tasks.checks.retried.contains(&item.group) {
                        continue;
                    }
                    let Some(index) = this
                        .snapshot
                        .requests
                        .iter()
                        .position(|r| r.item.group == item.group)
                    else {
                        continue;
                    };
                    let current = &this.snapshot.requests[index];
                    // Monitoring alone cannot confirm an uncertain write.
                    // A live search, download or import can.
                    if current.stage == Stage::Attention
                        && matches!(outcome, Ok((Stage::Monitoring, _)))
                    {
                        continue;
                    }
                    let mut next = Request {
                        item,
                        stage: current.stage,
                        album: None,
                        detail: None,
                        submission_revision: current.submission_revision,
                    };
                    next.reconcile(outcome, &this.journal);
                    if *current == next {
                        continue;
                    }
                    if next.stage == Stage::Ready {
                        this.journal.record("lidarr", "indexed", 0);
                        indexed = true;
                    }
                    Arc::make_mut(&mut this.snapshot.requests)[index] = next;
                    changed = true;
                }
                if changed {
                    this.save_requests();
                }
                if this.foreground && !this.request_tasks.checks.pending.is_empty() {
                    this.poll_batch(indexed);
                    return;
                }
                this.request_tasks.checks = Checks::default();
                this.request_tasks.poll = None;
                this.snapshot.refreshing_requests = false;
                if indexed {
                    this.refresh_after_import();
                }
            },
        ));
    }
}
