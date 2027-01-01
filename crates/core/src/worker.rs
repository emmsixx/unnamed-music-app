use crate::{
    Command, DeviceEvent, Journal, Queue, SharedView, Snapshot,
    artwork::{Cover, Covers, SavedCover},
    favorites::FavoriteTasks,
    library::{Recent, SearchPages},
    playback::{
        PendingSeek, PendingStart, PlaybackEvent, PlaybackSource, PlaybackTiming, Plays, Selection,
        Upcoming,
    },
    requests::RequestTasks,
    session::{Login, LoginSource, Vault},
    settings::Quality,
};
use music_audio::{Engine, NORMAL, Output, OutputChange};
use music_discovery::Catalog;
use music_lidarr::Lidarr;
use music_navidrome::Navidrome;
use std::{
    future::Future,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use storage::Storage;
use tokio::{runtime::Runtime, task::JoinHandle};

mod credentials;
mod login;
mod output;
#[cfg(test)]
mod restore;
mod storage;
use output::{BufferingNotice, OutputWatch};

const OUTPUT_ERROR: &str =
    "Audio output unavailable. Check the playback device and press Play to retry.";

// Recovery of one service must not dismiss an unrelated error.
#[derive(PartialEq, Eq, Default)]
pub(super) enum Notice {
    #[default]
    General,
    Playback,
    Output,
    Credentials,
    Favorite(String),
    LidarrConnection,
    RequestHistory,
}

pub(super) enum Event {
    Command(Option<u64>, Command),
    Artwork(std::sync::Weak<Cover>),
    CoverReady(u64, tokio::task::Id, String, Option<SavedCover>),
    Apply(u64, Box<dyn FnOnce(&mut Worker) + Send>),
    Playback(u64, PlaybackEvent, Option<PlaybackTiming>),
    ConfigureOutput(Box<Output>, u32, mpsc::Sender<Output>),
    Checkpoint(tokio::sync::oneshot::Sender<()>),
    Shutdown,
}

pub(super) struct Worker {
    root: PathBuf,
    vault: Option<Arc<Vault>>,
    credential_write: Option<credentials::Pending>,
    login_task: Option<JoinHandle<()>>,
    pub login: Option<Login>,
    pub nav: Option<Navidrome>,
    pub lid: Option<Lidarr>,
    pub store: Storage,
    pub catalog: Option<Catalog>,
    pub queue: Queue,
    /// What to play if the listener agrees to replace the queue.
    pub replacement: Option<Selection>,
    pub questions: u64,
    /// A slow collection read must yield to a later playback or queue choice.
    pub play_request: u64,
    pub engine: Engine,
    pub journal: Journal,
    pub snapshot: Snapshot,
    pub covers: Covers,
    pub cover_sweeps: u64,
    /// Bytes downloaded since the last sweep began.
    pub covers_saved: u64,
    pub plays: Plays,
    pub recent: Recent,
    pub search_pages: SearchPages,
    pub import_refresh_pending: bool,
    pub search_slot: Arc<tokio::sync::Semaphore>,
    pub browse_task: Option<JoinHandle<()>>,
    pub detail_task: Option<JoinHandle<()>>,
    pub discover_task: Option<JoinHandle<()>>,
    pub play_task: Option<JoinHandle<()>>,
    pub upcoming: Option<Upcoming>,
    pub draining_since: Option<Instant>,
    pub output_until: Option<Instant>,
    pub route_delay: Duration,
    output_watch: OutputWatch,
    buffering_notice: BufferingNotice,
    pub source: PlaybackSource,
    /// The setting the source was opened with.
    pub source_quality: Option<Quality>,
    /// The current song has been opened since it was selected.
    pub listening: bool,
    pub pending_seek: Option<PendingSeek>,
    pub pending_start: Option<PendingStart>,
    pub playlist_read: Option<JoinHandle<()>>,
    pub playlist_write: Option<JoinHandle<()>>,
    pub playlist_epoch: u64,
    pub favorite_tasks: FavoriteTasks,
    pub lid_generation: u64,
    pub request_tasks: RequestTasks,
    pub foreground: bool,
    pub ready: bool,
    notice: Notice,
    pub library_epoch: u64,
    pub discovery_epoch: u64,
    pub discovery_by_artist: bool,
    pub playback_epoch: u64,
    controls_changed: Option<Instant>,
    speed_changed: bool,
    epoch: u64,
    pub(super) rt: Runtime,
    tx: mpsc::Sender<Event>,
    view: SharedView,
}

impl Worker {
    pub fn new(
        root: PathBuf,
        engine: Engine,
        journal: Journal,
        tx: mpsc::Sender<Event>,
        view: SharedView,
        remember: bool,
    ) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .thread_name("music-io")
            .build()
            .expect("start network runtime");
        Self {
            vault: remember.then(|| Arc::new(Vault::new(&root))),
            credential_write: None,
            login_task: None,
            root,
            engine,
            journal,
            rt,
            tx,
            view,
            login: None,
            nav: None,
            lid: None,
            store: Storage::default(),
            catalog: None,
            queue: Queue::default(),
            replacement: None,
            questions: 0,
            play_request: 0,
            snapshot: Snapshot {
                speed: NORMAL,
                ..Default::default()
            },
            covers: Covers::default(),
            cover_sweeps: 0,
            covers_saved: 0,
            plays: Plays::default(),
            recent: Recent::default(),
            search_pages: SearchPages::default(),
            import_refresh_pending: false,
            search_slot: Arc::new(tokio::sync::Semaphore::new(1)),
            browse_task: None,
            detail_task: None,
            discover_task: None,
            play_task: None,
            upcoming: None,
            draining_since: None,
            output_until: None,
            route_delay: Duration::ZERO,
            output_watch: OutputWatch::default(),
            buffering_notice: BufferingNotice::default(),
            source: PlaybackSource::Original,
            source_quality: None,
            listening: false,
            pending_seek: None,
            pending_start: None,
            playlist_read: None,
            playlist_write: None,
            playlist_epoch: 0,
            favorite_tasks: FavoriteTasks::default(),
            lid_generation: 0,
            request_tasks: RequestTasks::default(),
            foreground: true,
            ready: false,
            notice: Notice::General,
            library_epoch: 0,
            discovery_epoch: 0,
            discovery_by_artist: false,
            playback_epoch: 0,
            controls_changed: None,
            speed_changed: false,
            epoch: 0,
        }
    }

    /// Complete all mutations on one owner thread. Tag each asynchronous
    /// response so a sign-out can never attach it to another account.
    pub fn reply<T: Send + 'static>(
        &self,
        apply: impl FnOnce(&mut Self, T) + Send + 'static,
    ) -> impl FnOnce(T) + Send + 'static {
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        move |value| {
            let _ = tx.send(Event::Apply(
                epoch,
                Box::new(move |worker| apply(worker, value)),
            ));
        }
    }

    pub fn start<F, T>(
        &self,
        future: F,
        apply: impl FnOnce(&mut Self, T) + Send + 'static,
    ) -> JoinHandle<()>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let reply = self.reply(apply);
        self.rt.spawn(async move { reply(future.await) })
    }

    pub fn start_cover(
        &self,
        id: String,
        load: impl Future<Output = Option<SavedCover>> + Send + 'static,
    ) -> JoinHandle<()> {
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        self.rt.spawn(async move {
            let _ = tx.send(Event::CoverReady(epoch, tokio::task::id(), id, load.await));
        })
    }

    pub fn publish(&mut self) {
        self.follow_favorite();
        self.covers.published();
        // A search or page and an album read can finish in either order.
        // The single-pane view follows the detail until explicitly closed.
        self.snapshot.library_busy = self.browse_task.is_some();
        self.snapshot.busy = if self.snapshot.detail.is_some() {
            self.detail_task.is_some()
        } else {
            self.snapshot.library_busy
        };
        let buffering = self.engine.buffering();
        if self.snapshot.buffering != buffering {
            self.snapshot.buffering = buffering;
            self.snapshot.timeline_revision += 1;
        }
        self.buffering_notice
            .update(&mut self.snapshot, Instant::now());
        self.snapshot.can_skip_next = self.queue.next_index(false).is_some();
        self.snapshot.can_skip_back = self.queue.previous_index().is_some();
        self.snapshot.playlists.current = self.playlist_position();
        self.snapshot.revision += 1;
        {
            let previous = self.view.borrow();
            let lists_changed = !self.snapshot.same_artwork_sources(&previous);
            if lists_changed {
                self.snapshot.artwork_revision = self.snapshot.revision;
            }
            if lists_changed
                || self.snapshot.track_revision != previous.track_revision
                || self.snapshot.detail != previous.detail
            {
                self.snapshot.playing_album = self
                    .snapshot
                    .now_playing()
                    .and_then(|track| track.album_id.as_deref())
                    .and_then(|id| self.find_album(id));
            }
            let changed = !Arc::ptr_eq(&self.snapshot.requests, &previous.requests);
            if changed || !Arc::ptr_eq(&self.snapshot.suggestions, &previous.suggestions) {
                self.snapshot.index_suggestions();
            }
            if changed {
                self.request_tasks.rows_changed(&self.snapshot.requests);
            }
        }
        self.view.send_replace(Arc::new(self.snapshot.clone()));
    }

    pub fn playback_reporter(
        &self,
    ) -> impl Fn(PlaybackEvent) + Clone + Send + Sync + 'static + use<> {
        let tx = self.tx.clone();
        let generation = self.playback_epoch;
        let clock = self.engine.clone();
        let seek = self.pending_seek.as_ref().map(|s| s.started);
        let start = self.pending_start.as_ref().map(|s| s.started);
        move |event| {
            // Stamp at the source. The first render can reach the worker
            // before it processes a message describing the stream opening.
            let timing = if clock.rendered_position_ms().is_some() {
                None
            } else if let Some(when) = seek {
                Some(PlaybackTiming::Seek(when.elapsed().as_millis() as u64))
            } else {
                start.map(|when| PlaybackTiming::Start(when.elapsed().as_millis() as u64))
            };
            let _ = tx.send(Event::Playback(generation, event, timing));
        }
    }
    pub fn error(&mut self, message: impl ToString) {
        self.report(Notice::General, message);
    }

    pub fn report(&mut self, source: Notice, message: impl ToString) {
        self.notice = source;
        self.snapshot.error = Some(message.to_string());
    }

    pub fn resolve(&mut self, source: Notice) {
        if self.notice == source {
            self.snapshot.error = None;
        }
    }

    fn next_wakeup(&self) -> Duration {
        let mut delay = if let Some(until) = self.output_until {
            until.saturating_duration_since(Instant::now())
        } else if !self.snapshot.playing {
            Duration::MAX
        } else if self
            .draining_since
            .is_some_and(|at| at.elapsed() < Duration::from_millis(600))
        {
            // Only the short PCM tail needs closer observation. An audio
            // callback must never signal the worker to start the next song.
            Duration::from_millis(3)
        } else {
            Duration::from_millis(40)
        };
        if let Some(at) = self.controls_changed {
            delay = delay.min(Duration::from_millis(300).saturating_sub(at.elapsed()));
        }
        delay
            .min(self.covers.publish_in())
            .min(self.covers.settle_in())
            .min(self.request_delay())
            .min(self.sleep_in())
    }

    pub fn run(mut self, rx: mpsc::Receiver<Event>) {
        self.journal.load();
        self.journal.app_started();
        self.restore_login();
        let mut last_save = Instant::now();
        let mut underruns = 0;
        loop {
            // With nothing to play, save, publish or check, sleep until a
            // command or asynchronous result arrives, including shutdown.
            let delay = self.next_wakeup();
            let event = if delay == Duration::MAX {
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                rx.recv_timeout(delay)
            };
            // Before anything can start another song. The device may also have
            // slept past the timer, which must not stop what comes next.
            let slept = self.sleep_in().is_zero() && self.sleep_now();
            match event {
                Ok(Event::Command(track, command))
                    if track.is_none_or(|revision| {
                        revision == self.snapshot.track_revision && self.queue.current().is_some()
                    }) =>
                {
                    // A pause or a seek ends the stretch heard so far.
                    self.count_play();
                    // That tap was on a Pause button.
                    if !(slept && matches!(command, Command::Transport(crate::Transport::Toggle))) {
                        self.handle(command);
                    }
                }
                Ok(Event::Artwork(cover)) => self.queue_cover(cover),
                Ok(Event::ConfigureOutput(mut output, rate, reply)) => {
                    self.observe_playback();
                    self.count_play();
                    self.settle_finished_song();
                    let change = self.engine.configure_output(&mut output, rate);
                    if change != OutputChange::Unchanged {
                        self.journal.record("audio", "output_rate_hz", rate.into());
                    }
                    if change == OutputChange::RestartVoice {
                        self.resume_after_output_change();
                        self.publish();
                    }
                    let _ = reply.send(*output);
                }
                Ok(Event::CoverReady(epoch, task, id, path)) if epoch == self.epoch => {
                    self.cover_finished(task, id, path);
                }
                Ok(Event::Apply(epoch, apply)) if epoch == self.epoch => {
                    apply(&mut self);
                    self.publish();
                }
                Ok(Event::Playback(generation, event, timing))
                    if generation == self.playback_epoch =>
                {
                    let before = self.snapshot.duration_hint;
                    self.playback_event(event, timing);
                    if self.snapshot.duration_hint != before {
                        self.publish();
                    }
                }
                Ok(Event::Checkpoint(ack)) => {
                    self.observe_playback();
                    self.count_play();
                    self.save_playback();
                    let ack = self.after_credentials(ack);
                    self.store.checkpoint(&self.rt, ack);
                }
                Ok(Event::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            self.observe_playback();
            self.count_play();
            if self.covers.settle_in().is_zero() {
                self.settle_covers();
            }
            let now = Instant::now();
            if self.output_watch.stalled(
                now,
                &self.snapshot,
                &self.engine,
                self.draining_since.is_some(),
            ) {
                self.journal.record(
                    "audio",
                    self.output_watch.failure(),
                    self.engine.position_ms().into(),
                );
                self.handle(Command::Device(DeviceEvent::OutputError));
            }
            let current = self.engine.underruns();
            let interrupted = underruns != current;
            if interrupted {
                underruns = current;
                self.journal
                    .record("audio", "underruns", u64::from(current));
                // A brief stall can start and finish between worker checks.
                self.snapshot.timeline_revision += 1;
            }
            if self.snapshot.playing
                && self.engine.finished()
                && self.output_until.is_none_or(|until| now >= until)
            {
                // The song may have ended since the count above.
                self.count_play();
                self.advance(true);
                self.publish();
            } else if interrupted
                || self.snapshot.buffering != self.engine.buffering()
                || self.buffering_notice.due(now)
                || self.covers.publish_in().is_zero()
            {
                self.publish();
            }
            self.load_covers();
            if self
                .controls_changed
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(300))
            {
                self.save_playback();
            }
            if last_save.elapsed() >= Duration::from_secs(5) {
                if self.snapshot.playing {
                    self.save_playback();
                }
                last_save = Instant::now();
            }
            if self.request_delay().is_zero() {
                self.refresh_requests(false);
            }
        }
        self.save_playback();
        self.engine.stop();
        self.rt.shutdown_timeout(Duration::from_millis(250));
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Connect(nav) if !self.snapshot.connected && !self.snapshot.connecting => self
                .connect(
                    Login {
                        navidrome: nav,
                        lidarr: None,
                    },
                    LoginSource::User,
                ),
            Command::RetryLogin if self.snapshot.can_retry_login && !self.snapshot.connecting => {
                self.journal.record("navidrome", "retry_login", 0);
                self.restore_login();
            }
            Command::SignOut => self.sign_out(),
            Command::WindowUnavailable => self.journal.record("app", "window_unavailable", 0),
            Command::DismissError => self.snapshot.error = None,
            Command::Foreground(active) => {
                self.foreground = active;
                if active {
                    self.flush_import_refresh();
                    self.refresh_requests(true);
                } else {
                    self.save_playback();
                }
            }
            Command::Device(event) => {
                let value = match event {
                    DeviceEvent::OutputUnderruns(count) => count,
                    DeviceEvent::OutputLatency(ms) => u64::from(ms),
                    _ => 0,
                };
                self.journal.record("audio", event.name(), value);
                match event {
                    DeviceEvent::OutputLatency(ms) => {
                        // Only hosts without a callback timestamp provide a
                        // route estimate. Bound bad reports from the driver.
                        self.route_delay = Duration::from_millis(u64::from(ms.min(2_000)));
                    }
                    DeviceEvent::OutputError
                    | DeviceEvent::Interrupted
                    | DeviceEvent::HeadphonesDisconnected => {
                        self.output_watch = OutputWatch::default();
                        self.snapshot.output_stops += 1;
                        self.play_request += 1;
                        self.halt();
                        if matches!(event, DeviceEvent::OutputError) {
                            self.report(Notice::Output, OUTPUT_ERROR);
                        }
                    }
                    DeviceEvent::OutputOpening if self.snapshot.playing => {
                        self.output_watch.start(true);
                    }
                    DeviceEvent::OutputReady if self.snapshot.playing => {
                        self.output_watch.start(false);
                        self.resolve(Notice::Output);
                    }
                    DeviceEvent::RouteChanged => self.snapshot.timeline_revision += 1,
                    _ => {}
                }
            }
            _ if !self.snapshot.connected => {}
            Command::ConnectLidarr(config) => self.connect_lidarr(config, LoginSource::User),
            Command::RetryLidarr
                if self.snapshot.can_retry_lidarr && !self.snapshot.lidarr_connecting =>
            {
                if let Some(config) = self.login.as_ref().and_then(|login| login.lidarr.clone()) {
                    self.journal.record("lidarr", "retry_login", 0);
                    self.connect_lidarr(config, LoginSource::Restore);
                }
            }
            Command::DisconnectLidarr => self.disconnect_lidarr(),
            Command::Library(query) => self.library(query),
            Command::More => self.more_albums(),
            Command::MoreSongs => self.more_songs(),
            Command::Album(id) => self.open_album(&id, None),
            Command::OpenAndPlayAlbum(visible, index) => {
                if Arc::ptr_eq(&visible, &self.snapshot.albums)
                    && let Some(album) = visible.get(index)
                {
                    self.play_request += 1;
                    self.open_album(&album.id, Some(self.play_request));
                }
            }
            Command::CloseAlbum => self.close_album(),
            Command::RefreshPlaylists => self.refresh_playlists(),
            Command::OpenPlaylist(id) => self.open_playlist(&id, None),
            Command::OpenAndPlayPlaylist(visible, index) => {
                if !self.snapshot.playlists.saving
                    && Arc::ptr_eq(&visible, &self.snapshot.playlists.items)
                    && let Some(list) = visible.get(index)
                    && list.song_count != 0
                {
                    self.play_request += 1;
                    self.open_playlist(&list.id, Some(self.play_request));
                }
            }
            Command::ClosePlaylist => self.close_playlist(),
            Command::PlayPlaylist(row) => self.play_playlist(&row),
            Command::EditPlaylist(change) => self.edit_playlist(change),
            Command::RefreshFavorite { track_revision } => {
                self.current_favorite(track_revision, None);
            }
            Command::SetFavorite {
                track_revision,
                favorite,
            } => {
                self.current_favorite(track_revision, Some(favorite));
            }
            Command::CheckFavorite(row) => self.row_favorite(&row, None),
            Command::SetRowFavorite { row, favorite } => self.row_favorite(&row, Some(favorite)),
            Command::Discover { query, by_artist } => self.discover(query, by_artist),
            Command::RetryDiscovery => self.retry_discovery(),
            Command::Request(target) => self.request(target),
            Command::RefreshRequests => self.refresh_requests(true),
            Command::PlayTrack(row) => self.play_track(&row, false),
            Command::Enqueue(row) => self.play_track(&row, true),
            Command::PlayQueue(row) => {
                if row.get(&self.snapshot.queue).is_some() && self.queue.select(row.index) {
                    self.play_request += 1;
                    self.play_selection(false);
                }
            }
            Command::Transport(action) => self.transport(action),
            Command::Seek { ms, track_revision } => {
                if self.snapshot.track_revision == track_revision {
                    self.seek(ms, false);
                } else {
                    self.journal
                        .record("audio.seek", "track_changed_ms", ms.into());
                }
            }
            Command::RemoteSeek(position) => self.seek(position, true),
            Command::Volume(_) | Command::VolumeBy(_) | Command::ToggleMute => {
                let before = self.snapshot.volume;
                match command {
                    Command::Volume(level) => self.snapshot.volume.set(level),
                    Command::VolumeBy(step) => self.snapshot.volume.step(step),
                    _ => self.snapshot.volume.toggle_mute(),
                }
                // Pointer motion can report the same step many times. Don't
                // redraw both views or keep postponing the pending save.
                if self.snapshot.volume == before {
                    return;
                }
                self.engine.set_volume(self.snapshot.volume.percent());
                self.controls_changed = Some(Instant::now());
            }
            Command::Speed(rate) => {
                self.engine.set_speed(rate);
                let speed = self.engine.speed();
                if self.snapshot.speed == speed {
                    return;
                }
                self.snapshot.speed = speed;
                self.speed_changed = true;
                self.controls_changed = Some(Instant::now());
            }
            Command::Quality(quality) => self.set_quality(quality),
            Command::Leveling(mode) => self.set_leveling(mode),
            Command::ReportPlays(on) => self.set_report_plays(on),
            Command::CoverLimit(mib) => self.set_cover_limit(mib),
            Command::AskReplace(on) => self.set_ask_replace(on),
            Command::ReplaceQueue { question, replace } => self.answer_replace(question, replace),
            Command::Sleep(sleep) => self.set_sleep(sleep),
            Command::MeasureCovers => self.sweep_covers(),
            Command::ClearCovers => self.clear_covers(),
            _ => {}
        }
        self.publish();
    }

    // A seek, pause, checkpoint or sign-out can precede the slider's
    // quiet period. Record its last value whenever that state is saved.
    pub(super) fn record_controls(&mut self) {
        self.controls_changed = None;
        if std::mem::take(&mut self.speed_changed) {
            self.journal
                .record("audio", "speed_percent", u64::from(self.snapshot.speed));
        }
    }

    fn sign_out(&mut self) {
        if let Some(task) = self.login_task.take() {
            task.abort();
        }
        self.save_playback();
        self.output_watch = OutputWatch::default();
        self.supersede_seek();
        self.epoch += 1;
        self.playback_epoch += 1;
        self.pending_start = None;
        self.engine.stop();
        self.engine.set_speed(NORMAL);
        self.engine.set_volume(100);
        self.engine.set_replay_gain(1.);
        for task in [
            &mut self.browse_task,
            &mut self.detail_task,
            &mut self.discover_task,
            &mut self.play_task,
            &mut self.playlist_read,
            &mut self.playlist_write,
        ] {
            if let Some(task) = task.take() {
                task.abort();
            }
        }
        self.ready = false;
        self.upcoming = None;
        self.draining_since = None;
        self.output_until = None;
        self.reset_source();
        self.notice = Notice::General;
        self.nav = None;
        self.lid = None;
        self.store.close();
        self.login = None;
        self.catalog = None;
        self.covers.reset();
        self.plays = Plays::default();
        self.recent = Recent::default();
        self.search_pages = SearchPages::default();
        self.import_refresh_pending = false;
        self.request_tasks = RequestTasks::default();
        self.favorite_tasks = FavoriteTasks::default();
        self.queue = Queue::default();
        self.replacement = None;
        self.snapshot = Snapshot {
            revision: self.snapshot.revision,
            album_revision: self.snapshot.album_revision + 1,
            track_revision: self.snapshot.track_revision + 1,
            timeline_revision: self.snapshot.timeline_revision + 1,
            output_stops: self.snapshot.output_stops,
            speed: NORMAL,
            ..Default::default()
        };
        self.clear_login();
        self.journal.record("session", "signed_out", 0);
    }
}
