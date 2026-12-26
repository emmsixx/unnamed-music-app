//! Apply events on the control worker after it checks the playback
//! generation. Never put the per-buffer playback clock into a snapshot.
use super::{PlaybackEvent, PlaybackFailure, PlaybackSource, PlaybackTiming};
use crate::{
    DurationHint,
    worker::{Notice, Worker},
};
use music_audio::Error;
use music_navidrome::{BufferedAudio, StreamEvent};

impl Worker {
    fn keep_buffer(&mut self, audio: BufferedAudio) {
        self.source = PlaybackSource::Buffered(audio.clone());
        let Some(track) = self.queue.current() else {
            return;
        };
        let mp3 = track.suffix.eq_ignore_ascii_case("mp3");
        if !mp3
            && !["opus", "ogg", "oga"]
                .iter()
                .any(|ext| track.suffix.eq_ignore_ascii_case(ext))
        {
            return;
        }
        let reported = track.duration;
        let data = audio.clone();
        self.start(
            async move {
                tokio::task::spawn_blocking(move || {
                    let bytes = data.as_ref();
                    if mp3 {
                        music_audio::mp3_duration_ms(bytes, bytes.len() as u64, reported, |_| {})
                    } else {
                        music_audio::buffered_ogg_duration_ms(bytes)
                    }
                })
                .await
                .ok()
                .flatten()
            },
            move |this, measured| {
                // A seek can keep this same file. A track change or sign-out
                // cannot adopt the result of an old timing check.
                if let Some(ms) = measured
                    && matches!(&this.source, PlaybackSource::Buffered(current) if current == &audio)
                {
                    this.playback_event(PlaybackEvent::Duration(DurationHint::MeasuredMs(ms)), None);
                }
            },
        );
    }

    pub fn playback_event(&mut self, event: PlaybackEvent, timing: Option<PlaybackTiming>) {
        // The rejected original's timing reader and read-ahead task may
        // complete after fallback has already selected a different source.
        if matches!(self.source, PlaybackSource::Transcode(_))
            && matches!(
                event,
                PlaybackEvent::Stream(StreamEvent::Buffered(_))
                    | PlaybackEvent::Duration(_)
                    | PlaybackEvent::Seekable(_)
            )
        {
            return;
        }
        match event {
            PlaybackEvent::Stream(StreamEvent::Buffered(audio)) => self.keep_buffer(audio),
            PlaybackEvent::Duration(next) => {
                let current = self.snapshot.duration_hint;
                if current == Some(next) {
                    return;
                }
                let (key, value) = match next {
                    DurationHint::EstimatedSeconds(seconds) => {
                        if matches!(current, Some(DurationHint::MeasuredMs(_))) {
                            return;
                        }
                        ("estimated_seconds", seconds)
                    }
                    DurationHint::MeasuredMs(ms) => {
                        if current.is_none() && self.snapshot.duration_ms() == ms {
                            // Even a matching MP3 count tells us the endpoint
                            // is no longer an estimate from the first packet.
                            if self
                                .queue
                                .current()
                                .is_some_and(|track| track.suffix.eq_ignore_ascii_case("mp3"))
                            {
                                self.snapshot.duration_hint = Some(next);
                            }
                            return;
                        }
                        ("measured_ms", ms)
                    }
                };
                self.snapshot.duration_hint = Some(next);
                self.journal.record("audio", key, value.into());
            }
            PlaybackEvent::Seekable(index) => self.source = PlaybackSource::Seekable(index),
            PlaybackEvent::IndexHit(ms) => {
                self.journal
                    .record("audio.seek", "indexed_from_ms", ms.into())
            }
            PlaybackEvent::Transcoding => {
                self.covers.downloads.opening(false);
                if let Some(start) = &mut self.pending_start {
                    start.opened = false;
                }
                self.source =
                    PlaybackSource::Transcode(self.snapshot.preferences.quality.fallback());
                self.journal.record("navidrome.stream", "mp3_fallback", 0);
                self.snapshot.duration_hint = None;
            }
            PlaybackEvent::LocalSeek => {
                if let Some(start) = &mut self.pending_start {
                    start.opened = true;
                }
                if let Some(when) = timing {
                    when.record(&self.journal, "buffered_opened_after_ms");
                }
            }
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
            PlaybackEvent::Stream(StreamEvent::ReusedBytes(bytes)) => {
                if matches!(timing, Some(PlaybackTiming::Seek(_))) {
                    self.journal
                        .record("audio.seek", "window_reused_bytes", bytes);
                }
            }
            PlaybackEvent::Stream(StreamEvent::FirstRange) => {
                if let Some(when) = timing {
                    when.record(&self.journal, "range_received_after_ms");
                }
            }
            PlaybackEvent::Stream(StreamEvent::TrailerReadMs(ms)) => {
                self.journal
                    .record("navidrome.stream", "trailer_read_ms", ms);
            }
            PlaybackEvent::Opened {
                ranges,
                offset_ms,
                reused,
                buffer,
                length,
            } => {
                self.covers.downloads.streaming(buffer, length);
                if let Some(start) = &mut self.pending_start {
                    start.opened = true;
                }
                let Some(when) = timing else {
                    return;
                };
                let mode = if reused {
                    "source_reused_after_ms"
                } else if ranges {
                    "range_opened_after_ms"
                } else {
                    "sequential_opened_after_ms"
                };
                when.record(&self.journal, mode);
                if offset_ms > 0 && matches!(when, PlaybackTiming::Seek(_)) {
                    self.journal
                        .record("audio.seek", "server_offset_ms", offset_ms);
                }
            }
        }
    }

    pub(super) fn playback_failed(&mut self, failure: PlaybackFailure) {
        // Timing and read-ahead jobs can outlive the decoder. Retire
        // their generation before publishing a position for retry.
        self.observe_playback();
        self.retire_reader();
        if let Some(seek) = self.pending_seek.take() {
            self.journal
                .record("audio.seek", "failed_at_ms", seek.target.into());
            self.engine.begin(seek.from, false);
            self.snapshot.timeline_revision += 1;
            self.journal
                .record("audio.seek", "restored_ms", seek.from.into());
        }
        self.pause();
        self.ready = false;
        self.source = PlaybackSource::Original;
        self.journal.record(
            "audio",
            "stream_failed_at_ms",
            self.engine.position_ms().into(),
        );
        match failure {
            PlaybackFailure::Network(error) => {
                self.journal.network("navidrome.stream", error);
                self.report(
                    Notice::Playback,
                    format!("Navidrome playback failed. {error}"),
                );
            }
            PlaybackFailure::Audio(error) => {
                let event = match error {
                    Error::Unsupported => "unsupported_format",
                    Error::Stream => "decode_failed",
                    Error::Incomplete => "incomplete_audio",
                    Error::Seek => "position_unavailable",
                    Error::Resample => "resampling_failed",
                    Error::Disconnected => "output_unavailable",
                    Error::Cancelled => return,
                };
                self.journal.record("audio", event, 0);
                self.report(Notice::Playback, error);
            }
            PlaybackFailure::Decoder => {
                self.journal.record("audio", "decoder_stopped", 0);
                self.report(Notice::Playback, "The decoder stopped unexpectedly.");
            }
        }
    }
}
