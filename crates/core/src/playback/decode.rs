//! One playback attempt, including the optional fallback to a fresh MP3.
//! Only the blocking jobs touch the decoder. The async owner keeps the
//! stream guard so dropping it also wakes a decoder stuck in a network read.
use super::{PlaybackEvent, PlaybackFailure, PlaybackInput, PlaybackSource, SeekableTrack};
use crate::DurationHint;
use music_audio::{Error, Mp3Index, Mp3Point, Voice};
use music_navidrome::Stream;
use std::io::{Cursor, Read, Seek};

fn observe_mp3(
    stream: &mut Stream,
    index: Option<Mp3Index>,
    point: Option<Mp3Point>,
    duration: u32,
    report: impl Fn(PlaybackEvent) + Send + 'static,
) {
    if let Some((bytes, input)) = stream.timing_reader() {
        tokio::task::spawn_blocking(move || {
            let provisional =
                |s| report(PlaybackEvent::Duration(DurationHint::EstimatedSeconds(s)));
            let measured = match index {
                Some(index) => index.observe(input, bytes, duration, provisional, point),
                None => music_audio::mp3_duration_ms(input, bytes, duration, provisional),
            };
            if let Some(ms) = measured {
                report(PlaybackEvent::Duration(DurationHint::MeasuredMs(ms)));
            }
        });
    }
}

impl PlaybackInput {
    fn transcoding(&self) -> bool {
        matches!(self.source, PlaybackSource::Transcode(_))
    }

    async fn open(
        &mut self,
        voice: &Voice,
        position: u32,
        rendered_ms: impl Fn() -> u32 + Send + Sync + 'static,
        report: impl Fn(PlaybackEvent) + Clone + Send + Sync + 'static,
    ) -> Result<(Stream, Option<Mp3Point>), PlaybackFailure> {
        let transcode = self.transcoding();
        let events = report.clone();
        let forward = move |event| events(PlaybackEvent::Stream(event));
        let mp3 = !transcode && self.track.suffix.eq_ignore_ascii_case("mp3");
        let reused = matches!(self.source, PlaybackSource::Seekable(_));
        let (mut stream, index, point) = if let PlaybackSource::Seekable(file) = &self.source {
            let point = file.mp3.as_ref().and_then(|index| index.before(position));
            if let Some(frame) = point {
                report(PlaybackEvent::IndexHit(frame.position_ms()));
            }
            let stream = file
                .source
                .reopen(
                    point.map_or(0, Mp3Point::offset),
                    || voice.active(),
                    rendered_ms,
                    forward,
                )
                .map_err(PlaybackFailure::Network)?;
            (stream, file.mp3.clone(), point)
        } else {
            let stream = if let Some(mut opening) = self.upcoming.take() {
                let response = (&mut opening.task)
                    .await
                    .map_err(|_| PlaybackFailure::Decoder)?;
                response.into_stream(rendered_ms, forward).await
            } else {
                self.nav
                    .stream_with_events(
                        &self.track.id,
                        self.source.format(),
                        u64::from(position),
                        rendered_ms,
                        forward,
                    )
                    .await
            }
            .map_err(PlaybackFailure::Network)?;
            let seekable = stream.seek_source().map(|source| SeekableTrack {
                source,
                mp3: mp3.then(Mp3Index::default),
            });
            let index = seekable.as_ref().and_then(|file| file.mp3.clone());
            if let Some(file) = seekable {
                report(PlaybackEvent::Seekable(file));
            }
            (stream, index, None)
        };
        let length = stream.transfer_size();
        report(PlaybackEvent::Opened {
            ranges: stream.supports_ranges(),
            offset_ms: stream.start_ms,
            reused,
            buffer: stream.buffer(),
            length,
        });
        // Give a new original a head start without extending the PCM queue.
        if !reused
            && !transcode
            && let Some((bytes, limit)) = self
                .opening
                .as_ref()
                .and_then(|opening| opening.target(length, self.duration))
        {
            stream.prime(bytes, limit).await;
        }
        if mp3 {
            observe_mp3(&mut stream, index, point, self.duration, report);
        }

        Ok((stream, point))
    }

    fn decoder_job(
        &self,
        voice: Voice,
        input: impl Read + Seek + Send + 'static,
        length: Option<u64>,
        skip: u32,
        point: Option<Mp3Point>,
        report: impl Fn(PlaybackEvent) + Send + 'static,
    ) -> tokio::task::JoinHandle<(Result<(), Error>, Voice)> {
        let track = self.track.clone();
        let transcode = self.transcoding();
        tokio::task::spawn_blocking(move || {
            let result = if let Some(point) = point {
                voice.decode_mp3_from(input, skip, point)
            } else {
                let extension = if transcode { "mp3" } else { &track.suffix };
                voice.decode_with_duration(input, length, extension, skip, |ms| {
                    // A transcode can start partway through the original track.
                    if !transcode {
                        report(PlaybackEvent::Duration(DurationHint::MeasuredMs(ms)));
                    }
                })
            };
            (result, voice)
        })
    }

    pub(super) async fn decode(
        mut self,
        mut voice: Voice,
        position: u32,
        rendered_ms: impl Fn() -> u32 + Clone + Send + Sync + 'static,
        report: impl Fn(PlaybackEvent) + Clone + Send + Sync + 'static,
    ) -> Result<(), PlaybackFailure> {
        while voice.active() {
            let (job, guard) = if let PlaybackSource::Buffered(data) = &self.source {
                report(PlaybackEvent::LocalSeek);
                let length = Some(data.as_ref().len() as u64);
                (
                    self.decoder_job(
                        voice,
                        Cursor::new(data.clone()),
                        length,
                        position,
                        None,
                        report.clone(),
                    ),
                    None,
                )
            } else {
                let (stream, point) = self
                    .open(&voice, position, rendered_ms.clone(), report.clone())
                    .await?;
                let guard = stream.guard();
                let length = stream.byte_len();
                let skip = position.saturating_sub(stream.start_ms as u32);
                (
                    self.decoder_job(voice, stream, length, skip, point, report.clone()),
                    Some(guard),
                )
            };
            let (result, handle) = job.await.map_err(|_| PlaybackFailure::Decoder)?;
            // Probing and decoding can translate a failed read to Unsupported or
            // end-of-file. Neither should turn a dropped connection into a skip.
            if let Some(err) = guard.as_ref().and_then(|g| g.failure()) {
                return Err(PlaybackFailure::Network(err));
            }
            match result {
                Ok(()) | Err(Error::Cancelled) => return Ok(()),
                Err(Error::Unsupported) if !self.transcoding() => {
                    voice = handle;
                    report(PlaybackEvent::Transcoding(self.fallback));
                    self.source = PlaybackSource::Transcode(self.fallback);
                }
                Err(err) => return Err(PlaybackFailure::Audio(err)),
            }
        }
        Ok(())
    }
}
