use crate::{Queue, Transport, Volume, worker::Worker};
use music_audio::{Error, Voice};
use music_navidrome::{Navidrome, StreamEvent};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Serialize)]
struct Checkpoint<'a> {
    queue: &'a Queue,
    position: u32,
    speed: u16,
    volume: Volume,
}

enum PlaybackFailure {
    Network(music_http::Error),
    Audio(Error),
    Decoder,
}

pub(super) struct PendingSeek {
    from: u32,
    target: u32,
    started: Instant,
    waiting_logged: bool,
}

pub(super) enum PlaybackEvent {
    Stream(StreamEvent),
    Opened { ranges: bool, offset_ms: u64 },
}

async fn decode(
    nav: Navidrome,
    voice: Voice,
    id: String,
    suffix: String,
    position: u32,
    rendered_ms: impl Fn() -> u32 + Clone + Send + Sync + 'static,
    report: impl Fn(PlaybackEvent) + Clone + Send + Sync + 'static,
) -> Result<(), PlaybackFailure> {
    // Retry once as MP3 only when probing the original format failed.
    let mut voice = voice;
    let mut transcode = false;
    loop {
        if !voice.active() {
            return Ok(());
        }
        let events = report.clone();
        let stream = nav
            .stream_with_events(
                &id,
                transcode,
                u64::from(position),
                rendered_ms.clone(),
                move |event| events(PlaybackEvent::Stream(event)),
            )
            .await
            .map_err(PlaybackFailure::Network)?;
        let guard = stream.guard();
        let length = stream.byte_len();
        report(PlaybackEvent::Opened {
            ranges: length.is_some(),
            offset_ms: stream.start_ms,
        });
        let skip = position.saturating_sub(stream.start_ms as u32);
        let ext = if transcode {
            "mp3".into()
        } else {
            suffix.clone()
        };
        let (result, handle) = tokio::task::spawn_blocking(move || {
            let result = voice.decode(stream, length, &ext, skip);
            (result, voice)
        })
        .await
        .map_err(|_| PlaybackFailure::Decoder)?;
        // Probing and decoding can translate a failed read to Unsupported or
        // end-of-file. Neither should turn a dropped connection into a skip.
        if let Some(err) = guard.failure() {
            return Err(PlaybackFailure::Network(err));
        }
        match result {
            Ok(()) | Err(Error::Cancelled) => return Ok(()),
            Err(Error::Unsupported) if !transcode => {
                voice = handle;
                transcode = true;
            }
            Err(err) => return Err(PlaybackFailure::Audio(err)),
        }
    }
}

impl Worker {
    pub fn playback_event(&mut self, event: PlaybackEvent) {
        match event {
            PlaybackEvent::Stream(StreamEvent::Retrying(err)) => {
                self.journal.network("navidrome.stream.retry", err)
            }
            PlaybackEvent::Stream(StreamEvent::Resumed) => self.journal.record(
                "navidrome.stream",
                "resumed_at_ms",
                self.engine.position_ms().into(),
            ),
            PlaybackEvent::Stream(StreamEvent::RetriesRestored) => self.journal.record(
                "navidrome.stream",
                "retries_restored_at_ms",
                self.engine.position_ms().into(),
            ),
            PlaybackEvent::Opened { ranges, offset_ms } => {
                let Some(seek) = &self.pending_seek else {
                    return;
                };
                let mode = if ranges {
                    "range_opened_after_ms"
                } else {
                    "sequential_opened_after_ms"
                };
                self.journal.record(
                    "audio.seek",
                    mode,
                    seek.started.elapsed().as_millis() as u64,
                );
                if offset_ms > 0 {
                    self.journal
                        .record("audio.seek", "server_offset_ms", offset_ms);
                }
            }
        }
    }

    // Poll the existing generation-stamped device clock on the worker.
    // Opening a stream or moving the UI clock is not evidence of output.
    pub fn observe_seek(&mut self) {
        let Some(seek) = self.pending_seek.as_mut() else {
            return;
        };
        let elapsed = seek.started.elapsed();
        if let Some(position) = self.engine.rendered_position_ms() {
            self.journal
                .record("audio.seek", "rendered_at_ms", position.into());
            self.journal
                .record("audio.seek", "latency_ms", elapsed.as_millis() as u64);
            self.pending_seek = None;
        } else if self.snapshot.playing && !seek.waiting_logged && elapsed >= Duration::from_secs(2)
        {
            seek.waiting_logged = true;
            self.journal
                .record("audio.seek", "waiting_at_ms", seek.target.into());
        }
    }

    pub fn supersede_seek(&mut self) -> u32 {
        self.observe_seek();
        if let Some(previous) = self.pending_seek.take() {
            self.journal
                .record("audio.seek", "superseded_ms", previous.target.into());
            previous.from
        } else {
            self.engine.position_ms()
        }
    }

    pub fn save_playback(&mut self) {
        if let Some(store) = &self.store {
            let saved = Checkpoint {
                queue: &self.queue,
                position: self.engine.position_ms(),
                speed: self.engine.speed(),
                volume: self.snapshot.volume,
            };
            if let Err(err) = store.put("session", &saved) {
                self.error(err);
            }
        }
    }

    pub fn sync_queue(&mut self) {
        self.snapshot.queue = self.queue.ordered().into();
        self.snapshot.current = self.queue.current().map(|_| self.queue.cursor);
        self.snapshot.shuffled = self.queue.shuffled;
        self.snapshot.repeat = self.queue.repeat;
        if let Some(id) = self.queue.current().and_then(|t| t.cover_art.clone()) {
            self.artwork(id);
        }
    }

    pub fn play_track(&mut self, id: &str, enqueue: bool) {
        let tracks = if self.snapshot.detail.is_some() {
            &self.snapshot.tracks
        } else {
            &self.snapshot.results
        };
        if enqueue {
            let Some(track) = tracks
                .iter()
                .chain(self.snapshot.playlists.tracks.iter())
                .find(|t| t.id == id)
            else {
                return;
            };
            self.queue.append(track.clone());
            self.sync_queue();
            self.save_playback();
        } else if let Some(index) = tracks.iter().position(|t| t.id == id) {
            self.queue.replace(tracks.to_vec(), index);
            self.sync_queue();
            self.play_from(0);
        }
    }

    pub fn play_from(&mut self, position: u32) {
        self.supersede_seek();
        self.load(position, true);
    }

    fn load(&mut self, position: u32, playing: bool) {
        let Some(track) = self.queue.current() else {
            return;
        };
        let Some(nav) = self.nav.clone() else {
            return;
        };
        let (id, ext, art) = (
            track.id.clone(),
            track.suffix.clone(),
            track.cover_art.clone(),
        );
        // Starting a new stream retires a previous playback failure, but must
        // leave unrelated connection, device and storage notices visible.
        if std::mem::take(&mut self.error_from_playback) {
            self.snapshot.error = None;
        }
        self.playback_epoch += 1;
        let current = self.playback_epoch;
        if let Some(task) = self.play_task.take() {
            task.abort();
        }
        let voice = self.engine.begin(position, playing);
        let clock = self.engine.clone();
        self.snapshot.current = Some(self.queue.cursor);
        self.snapshot.playing = playing;
        self.ready = playing;
        // A paused seek needs no reader. Opening it now can leave a blocked
        // decoder behind the previous song's full ring until the next Play.
        if !playing {
            self.journal
                .record("audio.seek", "paused_at_ms", position.into());
            self.save_playback();
            return;
        }
        self.journal
            .record("audio", "load_position_ms", u64::from(position));
        self.play_task = Some(self.start(
            decode(
                nav,
                voice,
                id,
                ext,
                position,
                move || clock.position_ms(),
                self.playback_reporter(),
            ),
            move |this, result| {
                if current != this.playback_epoch {
                    return;
                }
                let Err(failure) = result else { return };
                this.observe_seek();
                if let Some(seek) = this.pending_seek.take() {
                    this.journal
                        .record("audio.seek", "failed_at_ms", seek.target.into());
                    this.engine.begin(seek.from, false);
                    this.journal
                        .record("audio.seek", "restored_ms", seek.from.into());
                }
                this.pause();
                this.ready = false;
                this.journal.record(
                    "audio",
                    "stream_failed_at_ms",
                    this.engine.position_ms().into(),
                );
                match failure {
                    PlaybackFailure::Network(error) => {
                        this.journal.network("navidrome.stream", error);
                        this.error(format!("Navidrome playback failed. {error}"));
                    }
                    PlaybackFailure::Audio(error) => {
                        let event = match error {
                            Error::Unsupported => "unsupported_format",
                            Error::Stream => "decode_failed",
                            Error::Seek => "position_unavailable",
                            Error::Resample => "resampling_failed",
                            Error::Disconnected => "output_unavailable",
                            Error::Cancelled => return,
                        };
                        this.journal.record("audio", event, 0);
                        this.error(error);
                    }
                    PlaybackFailure::Decoder => {
                        this.journal.record("audio", "decoder_stopped", 0);
                        this.error("The decoder stopped unexpectedly.");
                    }
                }
                this.error_from_playback = true;
            },
        ));
        if let Some(art) = art {
            self.artwork(art);
        }
        self.save_playback();
    }

    pub fn seek(&mut self, ms: u32, remote: bool) {
        let Some(track) = self.queue.current() else {
            self.journal.record("audio.seek", "no_track_ms", ms.into());
            return;
        };
        let limit = track.duration.saturating_mul(1000).saturating_sub(1);
        let target = if limit > 0 { ms.min(limit) } else { ms };
        let from = self.supersede_seek();
        self.journal.record("audio.seek", "from_ms", from.into());
        let event = if remote {
            "remote_requested_ms"
        } else {
            "requested_ms"
        };
        self.journal.record("audio.seek", event, ms.into());
        if target != ms {
            self.journal
                .record("audio.seek", "clamped_ms", target.into());
        }
        self.pending_seek = Some(PendingSeek {
            from,
            target,
            started: Instant::now(),
            waiting_logged: false,
        });
        self.load(target, self.snapshot.playing);
    }

    pub fn advance(&mut self, automatic: bool) {
        if self.queue.advance(automatic) {
            self.play_from(0);
        } else if automatic {
            self.engine.stop();
            self.ready = false;
            self.snapshot.playing = false;
            self.save_playback();
        }
    }

    pub fn pause(&mut self) {
        self.engine.set_playing(false);
        self.snapshot.playing = false;
        self.save_playback();
    }

    pub fn transport(&mut self, action: Transport) {
        match action {
            Transport::Pause => self.pause(),
            Transport::Toggle if self.snapshot.playing => self.pause(),
            Transport::Play | Transport::Toggle => {
                if let Some(seek) = &mut self.pending_seek
                    && !self.snapshot.playing
                {
                    seek.started = Instant::now();
                    seek.waiting_logged = false;
                }
                if self.ready {
                    self.engine.set_playing(true);
                    self.snapshot.playing = true;
                } else {
                    self.load(self.engine.position_ms(), true);
                }
            }
            Transport::Previous => {
                self.queue.previous(self.engine.position_ms());
                self.play_from(0);
            }
            Transport::PreviousTrack => {
                if self.queue.previous_track() {
                    self.play_from(0);
                }
            }
            Transport::Next => self.advance(false),
            Transport::Shuffle => {
                self.queue.toggle_shuffle();
                self.sync_queue();
                self.save_playback();
            }
            Transport::Repeat => {
                self.queue.cycle_repeat();
                self.snapshot.repeat = self.queue.repeat;
                self.save_playback();
            }
        }
    }
}
