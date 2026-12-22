mod jump;
mod mp4;
mod timing;
use timing::Timing;
pub use timing::buffered_ogg_duration_ms;

const OGG_LINEAR_MS: u32 = 8_000;
const OPUS_PREROLL_MS: u32 = 240;

use super::{Error, Mp3Point, Voice, mp3::PREROLL_MS, resample::Converter};
use std::io::{Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex, OnceLock};
use symphonia::core::{
    codecs::{
        audio::well_known::{
            CODEC_ID_AAC, CODEC_ID_FLAC, CODEC_ID_MP3, CODEC_ID_OPUS, CODEC_ID_VORBIS,
        },
        registry::CodecRegistry,
    },
    formats::{
        FormatReader, SeekMode, SeekTo, TrackType,
        probe::Hint,
        well_known::{FORMAT_ID_MP3, FORMAT_ID_OGG, FORMAT_ID_WAVE},
    },
    io::{MediaSource, MediaSourceStream},
    packet::Packet,
    units::Time,
};

static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
    codecs
});

// MediaSource requires Sync even though all stream reads are exclusive.
// get_mut exposes that exclusivity without locking the decoder's reader.
struct Source<'a, R> {
    edits: Option<mp4::Probe<'a>>,
    inner: Mutex<R>,
    origin: u64,
    seekable: bool,
    len: Option<u64>,
}
impl<R: Read> Read for Source<'_, R> {
    fn read(&mut self, dest: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.get_mut().expect("exclusive source").read(dest)?;
        if let Some(probe) = &mut self.edits
            && probe.read(&dest[..n]).is_none()
        {
            self.edits = None;
        }
        Ok(n)
    }
}
impl<R: Seek> Seek for Source<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let to = match to {
            SeekFrom::Start(n) => SeekFrom::Start(
                self.origin
                    .checked_add(n)
                    .ok_or(std::io::ErrorKind::InvalidInput)?,
            ),
            other => other,
        };
        let position = self
            .inner
            .get_mut()
            .expect("exclusive source")
            .seek(to)?
            .checked_sub(self.origin)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        if let Some(probe) = &mut self.edits {
            probe.position = position;
        }
        Ok(position)
    }
}
impl<R: Read + Seek + Send> MediaSource for Source<'_, R> {
    fn is_seekable(&self) -> bool {
        self.seekable
    }
    fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

#[derive(Clone, Copy)]
struct Selection<'a> {
    extension: &'a str,
    seek_ms: u32,
    point: Option<Mp3Point>,
    edit: Option<&'a OnceLock<mp4::Edit>>,
    duration: &'a dyn Fn(u32),
}

impl Voice {
    /// Blocks on network input and buffer backpressure. Always call from a
    /// worker, never from a UI thread or the device callback.
    pub fn decode<R: Read + Seek + Send + 'static>(
        &self,
        input: R,
        length: Option<u64>,
        extension: &str,
        seek_ms: u32,
    ) -> Result<(), Error> {
        self.decode_with_duration(input, length, extension, seek_ms, |_| {})
    }

    /// Like decode, reporting verified source milliseconds on this worker.
    /// Probing a seek again may report the same length more than once.
    pub fn decode_with_duration<R: Read + Seek + Send + 'static>(
        &self,
        input: R,
        length: Option<u64>,
        extension: &str,
        seek_ms: u32,
        duration: impl Fn(u32),
    ) -> Result<(), Error> {
        // Symphonia can skip Ogg packets sequentially. Near the beginning
        // this avoids both the initial EOF probe and a series of HTTP
        // requests to bisect the entire song.
        let forward = seek_ms <= OGG_LINEAR_MS
            && ["opus", "ogg", "oga"]
                .iter()
                .any(|ext| extension.eq_ignore_ascii_case(ext));
        let edit = OnceLock::new();
        let edits = ["m4a", "mp4", "m4b", "aac", "mov"]
            .iter()
            .any(|ext| extension.eq_ignore_ascii_case(ext))
            .then(|| mp4::Probe::new(&edit, length));
        let source = Source {
            edits,
            inner: Mutex::new(input),
            origin: 0,
            seekable: length.is_some() && !forward,
            // Symphonia otherwise extrapolates the first few MP3 frames to
            // the byte length and trims real audio beyond its estimate. Keep
            // accurate seeking, Xing timing and verified network ranges.
            len: length.filter(|_| !extension.eq_ignore_ascii_case("mp3")),
        };
        let stream = MediaSourceStream::new(Box::new(source), Default::default());
        self.decode_stream(
            stream,
            Selection {
                extension,
                seek_ms,
                point: None,
                edit: Some(&edit),
                duration: &duration,
            },
            true,
        )
    }

    /// The supplied reader is already at a range-verified frame. Expose
    /// it as logical byte zero so failed demuxer probes can rewind safely.
    pub fn decode_mp3_from<R: Read + Seek + Send + 'static>(
        &self,
        mut input: R,
        seek_ms: u32,
        point: Mp3Point,
    ) -> Result<(), Error> {
        point.verify(&mut input)?;
        let source = Source {
            edits: None,
            inner: Mutex::new(input),
            origin: point.offset(),
            seekable: true,
            len: None,
        };
        let stream = MediaSourceStream::new(Box::new(source), Default::default());
        self.decode_stream(
            stream,
            Selection {
                extension: "mp3",
                seek_ms,
                point: Some(point),
                edit: None,
                duration: &|_| {},
            },
            true,
        )
        .map_err(|e| {
            if e == Error::Unsupported {
                Error::Seek
            } else {
                e
            }
        })
    }

    fn decode_stream(
        &self,
        stream: MediaSourceStream<'_>,
        selection: Selection<'_>,
        allow_seek: bool,
    ) -> Result<(), Error> {
        let Selection {
            extension,
            seek_ms,
            point,
            ..
        } = selection;
        let mut hint = Hint::new();
        if !extension.is_empty() {
            hint.with_extension(extension);
        }
        let probe = |stream| {
            symphonia::default::get_probe()
                .probe(&hint, stream, Default::default(), Default::default())
                .map_err(|_| Error::Unsupported)
        };
        let length = stream.byte_len();
        let seekable = stream.is_seekable();
        let mut format = probe(stream)?;
        let timing = Timing::read(
            format.as_ref(),
            extension,
            point,
            selection.edit.and_then(OnceLock::get),
        );
        // These demuxers can move forward by reading frame headers and
        // skipping packets on a sequential response. They need no HTTP
        // ranges and no PCM decode of the whole prefix.
        let allow_seek = allow_seek
            && (seekable
                || matches!(
                    format.format_info().format,
                    FORMAT_ID_MP3 | FORMAT_ID_OGG | FORMAT_ID_WAVE
                ));
        if allow_seek
            && seekable
            && point.is_none()
            && let Some(jump) = jump::Jump::new(format.as_ref(), length, seek_ms)
        {
            let mut source = format.into_inner();
            if let Some(result) = jump.with_frame(&mut source, |region, packet| {
                self.decode_format(region, selection, timing, false, Some(packet))
            }) && !matches!(result, Err(Error::Seek))
            {
                return result;
            }
            // A variable bitrate or a long tag can put the estimate beyond
            // the target. Retry the ordinary indexed seek from the original.
            source.seek(SeekFrom::Start(0)).map_err(|_| Error::Stream)?;
            format = probe(source)?;
        }
        self.decode_format(format, selection, timing, allow_seek, None)
    }

    fn decode_format(
        &self,
        mut format: Box<dyn FormatReader + '_>,
        selection: Selection<'_>,
        timing: Timing,
        allow_seek: bool,
        mut first: Option<Packet>,
    ) -> Result<(), Error> {
        let Selection {
            extension,
            seek_ms,
            point,
            duration,
            ..
        } = selection;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(Error::Unsupported)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or(Error::Unsupported)?;
        let mut decoder = CODECS
            .make_audio_decoder(params, &Default::default())
            .map_err(|_| Error::Unsupported)?;
        let (id, time_base) = (track.id, track.time_base);
        let mp3_end = timing.mp3_end;
        if let Some(ms) = timing.duration_ms {
            duration(ms);
        }
        let target_frame = |rate: u32| (u64::from(seek_ms) * u64::from(rate) + 500) / 1_000;
        let mut local_ms = seek_ms;
        let mut source_left = u64::MAX;
        let mut priming = 0;
        if let Some(point) = point {
            if params.codec != CODEC_ID_MP3 || params.sample_rate != Some(point.rate) {
                return Err(Error::Seek);
            }
            // A mid-file stream no longer has the original Xing trimming
            // information. Preserve its delay and stop before the padding.
            let target = target_frame(point.rate);
            let frames = target.checked_sub(point.sample).ok_or(Error::Seek)?;
            local_ms = (frames * 1_000 / u64::from(point.rate)) as u32;
            if let Some(total) = point.total {
                source_left = total.checked_sub(target).ok_or(Error::Seek)?;
            }
        } else if let Some((delay, count)) = timing.aac_edit
            && let Some(rate) = params.sample_rate
        {
            // The demuxer reports AAC timestamps before the track edit.
            // Measure seeks and stop the last packet on the audible timeline.
            priming = delay;
            source_left = count.checked_sub(target_frame(rate)).ok_or(Error::Seek)?;
        } else if seek_ms > 0
            && params.codec == CODEC_ID_MP3
            && extension.eq_ignore_ascii_case("mp3")
            && let (Some(total), Some(rate)) = (track.num_frames, params.sample_rate)
            && target_frame(rate) >= total
        {
            // A length-less MP3 probe can only get this from the file's
            // own timing header. Avoid scanning the entire song past EOF.
            return Err(Error::Seek);
        }
        // MP3 frames can refer to earlier frame data in the bit reservoir.
        // Quiet VBR passages sometimes need more than the demuxer's four
        // reference frames. Prime the decoder before exposing any samples.
        let preroll = match params.codec {
            CODEC_ID_MP3 => PREROLL_MS,
            // Opus prediction can take longer to converge than transform overlap.
            CODEC_ID_OPUS => OPUS_PREROLL_MS,
            CODEC_ID_VORBIS | CODEC_ID_AAC => 120,
            _ => 0,
        };
        let packet_timing = matches!(params.codec, CODEC_ID_VORBIS | CODEC_ID_MP3 | CODEC_ID_FLAC);
        let anchored = first.is_some();
        let mut seeked = first
            .as_ref()
            .and_then(|packet| Some((time_base?, packet.pts)));
        if local_ms > preroll
            && allow_seek
            // The opening FLAC frames are already in the sequential window.
            && (params.codec != CODEC_ID_FLAC || local_ms > 500)
            && let Some(base) = time_base
        {
            let to = SeekTo::Time {
                time: Time::from_millis(i64::from(local_ms - preroll)),
                track_id: Some(id),
            };
            match format.seek(SeekMode::Accurate, to) {
                Ok(pos) => {
                    seeked = Some((base, pos.actual_ts));
                    decoder.reset();
                }
                Err(symphonia::core::errors::Error::SeekError(_)) => {
                    // A failed index search can leave the demuxer anywhere,
                    // including EOF. Only discard from a known starting point.
                    let mut stream = format.into_inner();
                    if !stream.is_seekable() {
                        return Err(Error::Seek);
                    }
                    stream.seek(SeekFrom::Start(0)).map_err(|_| Error::Stream)?;
                    return self.decode_stream(stream, selection, false);
                }
                Err(_) => return Err(Error::Stream),
            }
        }

        let mut packet_end = 0;
        let mut converter = None;
        let mut interleaved = Vec::<f32>::new();
        let mut stereo = Vec::new();
        let mut discard = None;
        let mut rate = None;
        while self.active() && source_left > 0 {
            let packet = match first.take() {
                Some(packet) => packet,
                None => match format.next_packet().map_err(|_| Error::Stream)? {
                    Some(packet) => packet,
                    None => break,
                },
            };
            if packet.track_id != id {
                continue;
            }
            if mp3_end.is_some() {
                packet_end = packet
                    .pts
                    .get()
                    .saturating_add_unsigned(packet.dur.get())
                    .max(0) as u64;
            }
            let decoded = match decoder.decode(&packet) {
                Ok(buf) => buf,
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                Err(_) => return Err(Error::Stream),
            };
            if decoded.frames() == 0 {
                continue;
            }
            let sample_rate = decoded.spec().rate();
            if anchored && discard.is_none() && packet.pts.get() > target_frame(sample_rate) as i64
            {
                return Err(Error::Seek);
            }
            let channels = decoded.spec().channels().count();
            if channels == 0 || rate.is_some_and(|r| r != sample_rate) {
                // Retrying as MP3 after output started would replay the
                // beginning behind the samples already in the ring.
                return Err(if converter.is_some() {
                    Error::Stream
                } else {
                    Error::Unsupported
                });
            }
            rate = Some(sample_rate);
            let remaining = discard.get_or_insert_with(|| {
                // After a reset Vorbis consumes the first packet for overlap
                // without returning audio. MP3 can start at a negative PTS
                // and trim its encoder delay. Count from the first audible
                // packet, rounding the target only once in source frames.
                let start = seeked.map_or(0, |(base, actual)| {
                    let ts = if packet_timing { packet.pts } else { actual };
                    let seconds = base.calc_time_saturating(ts).as_secs_f64().max(0.);
                    (seconds * f64::from(sample_rate)).round() as u64
                });
                target_frame(sample_rate)
                    .saturating_add(priming)
                    .saturating_sub(point.map_or(0, |p| p.sample))
                    .saturating_sub(start)
            });
            let skip = (*remaining).min(decoded.frames() as u64) as usize;
            *remaining -= skip as u64;
            if skip == decoded.frames() {
                continue;
            }
            interleaved.resize(decoded.samples_interleaved(), 0.);
            decoded.copy_to_slice_interleaved(&mut interleaved);
            let take = source_left.min((decoded.frames() - skip) as u64);
            source_left -= take;
            let data = &interleaved[skip * channels..(skip + take as usize) * channels];
            let data = if channels == 2 {
                data
            } else {
                stereo.clear();
                for frame in data.chunks_exact(channels) {
                    stereo
                        .extend_from_slice(&[frame[0], frame.get(1).copied().unwrap_or(frame[0])]);
                }
                &stereo
            };
            if converter.is_none() {
                converter = Some(Converter::new(self, sample_rate)?);
            }
            if let Some(stage) = &mut converter {
                stage.push(data)?;
            }
        }
        if !self.active() {
            return Err(Error::Cancelled);
        }
        // Exhausting a valid track while positioning is not a codec failure.
        let empty = if seek_ms > 0 {
            Error::Seek
        } else {
            Error::Unsupported
        };
        let converter = converter.ok_or(empty)?;
        // Allow two MPEG frames of encoder padding or header disagreement.
        // Check the original packet clock even when decoding began at a seek.
        if mp3_end.is_some_and(|end| end.saturating_sub(packet_end) > 2 * 1152) {
            return Err(Error::Incomplete);
        }
        converter.finish()
    }
}

#[cfg(test)]
mod tests {
    use crate::Engine;
    use std::io::Cursor;

    /// Ten seconds of MPEG-1 Layer III silence at 48 kHz, no Xing header.
    /// The first half-second uses 320 kb/s and the rest uses 32 kb/s.
    fn variable_bitrate() -> Vec<u8> {
        let mut data = Vec::new();
        for n in 0..417 {
            let (rate, index) = if n < 21 { (320, 14) } else { (32, 1) };
            let bytes = 144 * rate / 48;
            data.extend_from_slice(&[0xff, 0xfb, index << 4 | 4, 0]);
            data.resize(data.len() + bytes - 4, 0);
        }
        data
    }

    #[test]
    fn a_complete_packet_count_includes_the_fraction_after_the_last_second() {
        let mp3_duration_ms = |data: Vec<u8>, reported| {
            crate::mp3_duration_ms(&data[..], data.len() as u64, reported, |_| {
                panic!("short sample should be counted exactly")
            })
        };
        let mp3 = variable_bitrate();
        for reported in [0, 3, 9, 10] {
            assert_eq!(mp3_duration_ms(mp3.clone(), reported), Some(10_008));
        }
        assert_eq!(mp3_duration_ms(vec![0; 128], 9), None);
    }

    #[test]
    fn unindexed_mp3_can_render_past_the_opening_bitrate_estimate() {
        let mp3 = variable_bitrate();
        let (engine, mut output) = Engine::new(48_000);
        let voice = engine.begin(9_950, true);
        let length = Some(mp3.len() as u64);
        voice
            .decode(Cursor::new(mp3), length, "mp3", 9_950)
            .unwrap();
        let played = output.render(4096, |_, _, _| {});
        assert!(played.abs_diff(2_784) <= 1, "{played} frames");
        assert!(engine.finished());
    }
}
