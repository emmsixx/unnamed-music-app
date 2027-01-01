//! Queue selection and transport commands run on the control worker.
mod decode;
mod events;
mod plays;
mod sleep;
pub(crate) use plays::{Listen, Plays};
pub use sleep::{SLEEP_MINUTES, Sleep};

use crate::{
    DurationHint, Transport,
    session::Timeline,
    worker::{Notice, Worker},
};
use music_audio::{Error, Mp3Index};
use music_navidrome::{BufferedAudio, Format, Navidrome, SeekSource, StreamEvent, StreamOpening};
use std::sync::Arc;
use std::time::{Duration, Instant};

enum PlaybackFailure {
    Network(music_http::Error),
    Audio(Error),
    Decoder,
}

pub(super) struct PendingSeek {
    from: u32,
    target: u32,
    pub(super) started: Instant,
    waiting_logged: bool,
}

impl PendingSeek {
    fn new(from: u32, target: u32) -> Self {
        Self {
            from,
            target,
            started: Instant::now(),
            waiting_logged: false,
        }
    }
}

pub(super) struct PendingStart {
    pub(super) started: Instant,
    opened: bool,
    waiting_logged: bool,
}

#[derive(Clone, Copy)]
pub(super) enum PlaybackTiming {
    Start(u64),
    Seek(u64),
}

impl PlaybackTiming {
    fn record(self, journal: &crate::Journal, event: &'static str) {
        match self {
            Self::Start(ms) => journal.record("audio.start", event, ms),
            Self::Seek(ms) => journal.record("audio.seek", event, ms),
        }
    }
}

pub(super) enum PlaybackEvent {
    Stream(StreamEvent),
    Opened {
        ranges: bool,
        offset_ms: u64,
        reused: bool,
        buffer: music_navidrome::StreamBuffer,
        length: Option<u64>,
    },
    Duration(DurationHint),
    Seekable(SeekableTrack),
    IndexHit(u32),
    LocalSeek,
    Transcoding(Format),
}

#[derive(Clone)]
pub(super) struct SeekableTrack {
    source: SeekSource,
    mp3: Option<Mp3Index>,
}

/// Exactly one way to reopen the current queue occurrence. Fallback
/// remembers the requested format, never the bytes of a transcode. The
/// original becomes a transcode on opening if the listener capped quality.
#[derive(Clone, Default)]
pub(super) enum PlaybackSource {
    #[default]
    Original,
    Buffered(BufferedAudio),
    Seekable(SeekableTrack),
    Transcode(Format),
}

impl PlaybackSource {
    fn format(&self) -> Format {
        match self {
            Self::Transcode(format) => *format,
            _ => Format::Original,
        }
    }
}

/// A single opening tied to a particular occurrence, never an album cache.
/// Also abort if playback is superseded while waiting for the headers.
pub(super) struct Upcoming {
    index: usize,
    track: crate::Track,
    format: Format,
    task: tokio::task::JoinHandle<StreamOpening>,
}

impl Drop for Upcoming {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A list to play from, kept while the listener is asked about it.
pub(super) struct Selection {
    pub tracks: Arc<[crate::Track]>,
    pub index: usize,
    pub playlist: Option<String>,
}

struct PlaybackInput {
    nav: Navidrome,
    track: crate::Track,
    duration: u32,
    opening: Option<OpeningBuffer>,
    source: PlaybackSource,
    /// In case the original cannot be decoded.
    fallback: Format,
    upcoming: Option<Upcoming>,
}

struct OpeningBuffer {
    speed: u16,
    competing_covers: bool,
}

impl OpeningBuffer {
    fn target(&self, length: Option<u64>, seconds: u32) -> Option<(u64, Duration)> {
        let rate = encoded_bytes_per_second(length, seconds.saturating_mul(1000), self.speed)?;
        // Several covers already on the wire can occupy the first few
        // response bursts. Let them finish without cancelling and refetching.
        if self.competing_covers {
            Some(((rate / 2).min(192 * 1024), Duration::from_millis(600)))
        } else if rate > 192 * 1024 {
            Some(((rate / 5).min(96 * 1024), Duration::from_millis(220)))
        } else {
            None
        }
    }
}

// For scheduling only. Source positions always come from the decoder.
pub(super) fn encoded_bytes_per_second(length: Option<u64>, ms: u32, speed: u16) -> Option<u64> {
    let bytes = length.filter(|&n| n != 0)?;
    bytes
        .saturating_mul(u64::from(speed) * 10)
        .checked_div(u64::from(ms))
}

impl Worker {
    pub fn observe_playback(&mut self) {
        let Some(start) = self.pending_start.as_mut() else {
            self.observe_seek();
            return;
        };
        let elapsed = start.started.elapsed().as_millis() as u64;
        if self.engine.rendered_position_ms().is_some() {
            self.journal
                .record("audio.start", "rendered_after_ms", elapsed);
            self.pending_start = None;
        } else if !start.waiting_logged && elapsed >= 2000 {
            start.waiting_logged = true;
            let event = if self.engine.output_full() || self.draining_since.is_some() {
                "waiting_for_device_ms"
            } else if start.opened {
                "waiting_for_audio_ms"
            } else {
                "waiting_for_stream_ms"
            };
            self.journal.record("audio.start", event, elapsed);
        }
    }

    // Poll the existing generation-stamped device clock on the worker.
    // Opening a stream or moving the UI clock is not evidence of output.
    fn observe_seek(&mut self) {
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
        // A seek or selection can be the first event after a new song
        // reached the device. Read its clock before changing generations.
        self.observe_playback();
        if let Some(previous) = self.pending_seek.take() {
            self.journal
                .record("audio.seek", "superseded_ms", previous.target.into());
            previous.from
        } else {
            self.engine.position_ms()
        }
    }

    pub fn restore_timeline(&mut self, saved: Timeline) {
        self.engine.begin(saved.position, false);
        self.plays = Plays::resume(self.snapshot.track_revision, saved.listen);
        if self.queue.current().is_some() {
            self.snapshot.duration_hint = saved.duration_hint;
            self.pending_seek = saved
                .seek_from
                .map(|from| PendingSeek::new(from, saved.position));
        }
    }

    pub fn save_playback(&mut self) {
        self.record_controls();
        let (position, seek_from) = match (self.engine.rendered_position_ms(), &self.pending_seek) {
            (None, Some(seek)) => (seek.target, Some(seek.from)),
            (Some(ms), _) => (ms, None),
            _ => (self.engine.position_ms(), None),
        };
        // A checkpoint or sign-out may be the very first event after
        // the callback consumed the end marker. The worker hasn't
        // necessarily observed it or scheduled the output deadline yet.
        let (position, seek_from, listen) = if self.engine.finished() {
            (0, None, Listen::default())
        } else {
            let listen = self.plays.listen(self.snapshot.track_revision);
            (position, seek_from, listen)
        };
        let timeline = Timeline {
            position,
            seek_from,
            duration_hint: self.snapshot.duration_hint,
            listen,
        };
        self.persist(timeline);
    }

    pub fn sync_queue(&mut self) {
        self.upcoming = None;
        // The question was about the queue before this change.
        self.snapshot.replacing = None;
        self.replacement = None;
        self.store.queue_changed();
        self.show_queue();
    }

    pub(super) fn show_queue(&mut self) {
        self.snapshot.queue = self.queue.ordered();
        self.snapshot.current = self.queue.current().map(|_| self.queue.cursor);
        self.snapshot.shuffled = self.queue.shuffled;
        self.snapshot.repeat = self.queue.repeat;
        if let Some(id) = self.queue.current().and_then(|t| t.cover_art.clone()) {
            self.artwork(id);
        }
    }

    pub fn play_track(&mut self, row: &crate::TrackRow, enqueue: bool) {
        // A different tab may have an album open while Library shows songs.
        // Validate the exact source list before using its occurrence.
        let song = row
            .get(&self.snapshot.tracks)
            .or_else(|| row.get(&self.snapshot.results));
        if enqueue {
            let Some(track) = song.or_else(|| row.get(&self.snapshot.playlists.tracks)) else {
                return;
            };
            self.play_request += 1;
            if self.queue.current().is_none() {
                self.snapshot.track_revision += 1;
            }
            self.queue.append(track.clone());
            self.sync_queue();
            self.save_playback();
        } else if song.is_some() {
            self.play_list(Selection {
                tracks: row.visible.clone(),
                index: row.index,
                playlist: None,
            });
        }
    }

    /// Songs added by hand only exist in this queue. Ask before losing them,
    /// and leave everything as it is until the answer.
    pub fn play_list(&mut self, list: Selection) {
        self.play_request += 1;
        if self.snapshot.preferences.ask_replace
            && self.queue.edited
            && self
                .queue
                .changes_with(&list.tracks, list.playlist.as_deref())
        {
            self.questions += 1;
            self.snapshot.replacing = Some(self.questions);
            self.replacement = Some(list);
        } else {
            self.replace_queue(list);
        }
    }

    pub fn answer_replace(&mut self, question: u64, replace: bool) {
        // An answer to an earlier question must not replace anything.
        if self.snapshot.replacing != Some(question) {
            return;
        }
        self.play_request += 1;
        self.snapshot.replacing = None;
        let Some(mut list) = self.replacement.take().filter(|_| replace) else {
            return;
        };
        // The playlist may have changed in the meantime. Play what was
        // chosen, but no longer claim that its rows match.
        if !Arc::ptr_eq(&list.tracks, &self.snapshot.playlists.tracks) {
            list.playlist = None;
        }
        self.replace_queue(list);
    }

    fn replace_queue(&mut self, list: Selection) {
        let replaced = self
            .queue
            .replace(&list.tracks, list.index, list.playlist.as_deref());
        self.play_selection(replaced);
    }

    pub fn play_selection(&mut self, queue_replaced: bool) {
        self.select(queue_replaced, true);
    }

    fn select(&mut self, queue_replaced: bool, playing: bool) {
        // A restart of the same occurrence (including Repeat One) can
        // reuse the original. An equal ID elsewhere in the queue cannot.
        if queue_replaced || self.snapshot.current != Some(self.queue.cursor) {
            self.reset_source();
            self.snapshot.duration_hint = None;
        }
        self.listening = false;
        if queue_replaced {
            self.sync_queue();
        }
        self.snapshot.track_revision += 1;
        self.supersede_seek();
        self.load(0, playing);
    }

    fn retire_reader(&mut self) {
        self.pending_start = None;
        self.upcoming = None;
        self.playback_epoch += 1;
        self.draining_since = None;
        self.output_until = None;
        if let Some(task) = self.play_task.take() {
            task.abort();
        }
    }

    fn open_next(&mut self) {
        // Only a successful decode with audio still on its way to the
        // device can overlap the next GET. Don't act on duration estimates.
        if !self.snapshot.playing
            || self.engine.finished()
            || self.engine.rendered_position_ms().is_none()
            || self.sleeps_after_song()
        {
            return;
        }
        let Some(index) = self
            .queue
            .next_index(true)
            .filter(|&i| i != self.queue.cursor)
        else {
            return;
        };
        let (Some(track), Some(nav)) = (self.snapshot.queue.get(index), self.nav.clone()) else {
            return;
        };
        let format = self.snapshot.preferences.quality.format_for(track);
        self.upcoming = Some(Upcoming {
            index,
            track: track.clone(),
            format,
            task: self.rt.spawn(nav.open_next(track.id.clone(), format)),
        });
    }

    /// A listen keeps the quality it began with. Seeks and output changes
    /// also load, and must not switch in the middle of a song.
    fn choose_quality(&mut self) {
        let Some(track) = self.queue.current() else {
            return;
        };
        let quality = self.snapshot.preferences.quality;
        let format = quality.format_for(track);
        // The same song again can use the source it already has, unless
        // that was opened in another quality.
        if std::mem::replace(&mut self.listening, true) || self.source_quality == Some(quality) {
            return;
        }
        self.source = PlaybackSource::Original;
        self.source_quality = Some(quality);
        self.forget_estimate();
        if let Format::Mp3UpTo(kbps) = format {
            self.journal
                .record("navidrome.stream", "limited_to_kbps", kbps.into());
            self.source = PlaybackSource::Transcode(format);
        }
    }

    pub(super) fn reset_source(&mut self) {
        self.source = PlaybackSource::Original;
        self.source_quality = None;
        self.listening = false;
    }

    // A transcode never reports a length that could correct it.
    fn forget_estimate(&mut self) {
        if matches!(
            self.snapshot.duration_hint,
            Some(DurationHint::EstimatedSeconds(_))
        ) {
            self.snapshot.duration_hint = None;
        }
    }

    /// Nothing of a finished song is left to move to another output. A new
    /// sample rate would otherwise reload it past its last sample.
    pub(super) fn settle_finished_song(&mut self) {
        if !self.snapshot.playing || !self.engine.finished() {
            return;
        }
        if self.output_until.is_none() {
            self.advance(true);
        }
        if self.output_until.is_some() {
            self.advance(true);
        }
        self.publish();
    }

    pub(super) fn resume_after_output_change(&mut self) {
        // The old PCM cannot be used at the new rate. Reuse the encoded
        // source and any unconfirmed seek, preserving the active occurrence.
        if self.snapshot.playing {
            self.load(self.engine.position_ms(), true);
        } else if self.ready {
            self.retire_reader();
            self.ready = false;
        }
    }

    fn load(&mut self, position: u32, playing: bool) {
        if playing {
            self.choose_quality();
        }
        let Some(track) = self.queue.current() else {
            return;
        };
        let Some(nav) = self.nav.clone() else {
            return;
        };
        let upcoming = self.upcoming.take().filter(|opening| {
            playing
                && position == 0
                && opening.index == self.queue.cursor
                && opening.format == self.source.format()
                && Arc::ptr_eq(&opening.track, track)
        });
        let track = track.clone();
        // Starting a new stream retires a previous playback failure, but must
        // leave unrelated connection, device and storage notices visible.
        self.resolve(Notice::Playback);
        self.retire_reader();
        let current = self.playback_epoch;
        let voice = self.engine.begin(position, playing);
        self.apply_leveling();
        self.snapshot.timeline_revision += 1;
        self.snapshot.current = Some(self.queue.cursor);
        self.snapshot.playing = playing;
        self.ready = playing;
        if let Some(art) = &track.cover_art {
            self.artwork(art.clone());
        }
        // A paused seek needs no reader. Opening it now can leave a blocked
        // decoder behind the previous song's full ring until the next Play.
        if !playing {
            if self.pending_seek.is_some() {
                self.journal
                    .record("audio.seek", "paused_at_ms", position.into());
            }
            self.save_playback();
            return;
        }
        self.covers
            .downloads
            .opening(matches!(self.source, PlaybackSource::Buffered(_)));
        if self.pending_seek.is_none() {
            self.pending_start = Some(PendingStart {
                started: Instant::now(),
                opened: false,
                waiting_logged: false,
            });
        }
        self.journal
            .record("audio", "load_position_ms", u64::from(position));
        let clock = self.engine.clone();
        let input = PlaybackInput {
            nav,
            track: track.clone(),
            duration: self.snapshot.duration(),
            opening: (position == 0 && self.pending_seek.is_none()).then(|| OpeningBuffer {
                speed: self.snapshot.speed,
                competing_covers: self.covers.network_requests() > 1,
            }),
            source: self.source.clone(),
            fallback: self.source_quality.unwrap_or_default().fallback(),
            upcoming,
        };
        self.play_task = Some(self.start(
            input.decode(
                voice,
                position,
                move || clock.position_ms(),
                self.playback_reporter(),
            ),
            move |this, result| {
                if current != this.playback_epoch {
                    return;
                }
                let Err(failure) = result else {
                    this.draining_since = Some(Instant::now());
                    this.open_next();
                    return;
                };
                this.playback_failed(failure);
            },
        ));
        self.save_playback();
    }

    pub fn seek(&mut self, ms: u32, remote: bool) {
        let Some(track) = self.queue.current() else {
            self.journal.record("audio.seek", "no_track_ms", ms.into());
            return;
        };
        self.play_request += 1;
        let duration = self.snapshot.duration_ms();
        // A lock-screen seek can arrive before enough MP3 packets have
        // arrived to disprove a bad first-frame duration. Let the decoder
        // validate an explicit position beyond that estimate. A drag to
        // the exact end of the slider still targets the last millisecond.
        let beyond_mp3_estimate = ms > duration
            && track.suffix.eq_ignore_ascii_case("mp3")
            && self.source.format().is_original()
            && !matches!(
                self.snapshot.duration_hint,
                Some(DurationHint::MeasuredMs(_))
            );
        let target = if duration == 0 || beyond_mp3_estimate {
            ms
        } else {
            ms.min(duration - 1)
        };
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
        self.pending_seek = Some(PendingSeek::new(from, target));
        self.load(target, self.snapshot.playing);
    }

    pub fn advance(&mut self, automatic: bool) {
        let sleeping = automatic && self.sleeps_after_song();
        if sleeping && self.output_until.is_some() {
            self.sleep_after_song();
        } else if !sleeping && self.queue.advance(automatic) {
            self.play_selection(false);
        } else if automatic {
            // Render hands a buffer to the OS before it is heard. Stop the
            // device only at the end of the queue, or where the sleep timer
            // wants it, and after that buffer has played. A new selection or
            // seek supersedes this deadline.
            if self.output_until.is_none() {
                self.output_until =
                    Some(Instant::now() + self.engine.output_tail() + self.route_delay);
            } else {
                self.pause();
            }
        }
    }

    pub fn pause(&mut self) {
        // A tap may arrive before the next worker poll observes the first block.
        self.observe_playback();
        self.pending_start = None;
        self.upcoming = None;
        if self.engine.finished() {
            self.output_until = None;
            // Pause can beat the next worker poll. Account for a seek
            // rendered in that final block before stop resets the clock.
            self.supersede_seek();
            self.engine.stop();
            self.ready = false;
            // Play starts the song over, which is another listen.
            self.plays = Plays::default();
            self.listening = false;
        } else {
            self.engine.set_playing(false);
        }
        if self.snapshot.playing {
            self.snapshot.timeline_revision += 1;
        }
        self.snapshot.playing = false;
        self.save_playback();
    }

    /// Stop for the listener or the device. A song that was about to end in
    /// sleep must not start over.
    pub fn halt(&mut self) {
        if self.about_to_sleep() {
            self.sleep_after_song();
        } else {
            self.pause();
        }
    }

    pub fn transport(&mut self, action: Transport) {
        let changes_playback = match action {
            Transport::Shuffle | Transport::Repeat => false,
            Transport::Next => self.queue.next_index(false).is_some(),
            Transport::PreviousTrack => self.queue.previous_index().is_some(),
            _ => true,
        };
        if changes_playback {
            self.play_request += 1;
        }
        if matches!(action, Transport::Play) && self.about_to_sleep() {
            self.snapshot.sleep = None;
            if self.queue.advance(true) {
                return self.play_selection(false);
            }
        }
        match action {
            Transport::Pause => self.halt(),
            Transport::Stop if self.about_to_sleep() => self.sleep_after_song(),
            // Commit a paused restart. A seek would keep the old position
            // as a fallback if the next Play failed before its first frame.
            Transport::Stop => self.select(false, false),
            Transport::Toggle if self.snapshot.playing => self.halt(),
            Transport::Play if self.output_until.is_some() => self.play_selection(false),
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
                self.play_selection(false);
            }
            Transport::PreviousTrack => {
                if self.queue.previous_track() {
                    self.play_selection(false);
                }
            }
            Transport::Next => self.advance(false),
            Transport::Shuffle => {
                self.queue.toggle_shuffle();
                self.sync_queue();
                self.save_playback();
            }
            Transport::Repeat => {
                self.upcoming = None;
                self.queue.cycle_repeat();
                self.snapshot.repeat = self.queue.repeat;
                self.save_playback();
            }
        }
    }
}
