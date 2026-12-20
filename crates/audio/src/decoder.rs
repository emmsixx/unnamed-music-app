use super::{Error, Voice, resample::Converter};
use std::io::{Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex};
use symphonia::core::{
    codecs::registry::CodecRegistry,
    formats::{SeekMode, SeekTo, TrackType, probe::Hint},
    io::{MediaSource, MediaSourceStream},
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
struct Source<R> {
    inner: Mutex<R>,
    len: Option<u64>,
}
impl<R: Read> Read for Source<R> {
    fn read(&mut self, dest: &mut [u8]) -> std::io::Result<usize> {
        self.inner.get_mut().expect("exclusive source").read(dest)
    }
}
impl<R: Seek> Seek for Source<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.inner.get_mut().expect("exclusive source").seek(to)
    }
}
impl<R: Read + Seek + Send> MediaSource for Source<R> {
    fn is_seekable(&self) -> bool {
        self.len.is_some()
    }
    fn byte_len(&self) -> Option<u64> {
        self.len
    }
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
        let source = Source {
            inner: Mutex::new(input),
            len: length,
        };
        let stream = MediaSourceStream::new(Box::new(source), Default::default());
        self.decode_stream(stream, extension, seek_ms, length.is_some())
    }

    fn decode_stream(
        &self,
        stream: MediaSourceStream<'static>,
        extension: &str,
        seek_ms: u32,
        allow_seek: bool,
    ) -> Result<(), Error> {
        let mut hint = Hint::new();
        if !extension.is_empty() {
            hint.with_extension(extension);
        }
        let mut format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|_| Error::Unsupported)?;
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
        let mut discard_seconds = f64::from(seek_ms) / 1000.;
        if seek_ms > 0
            && allow_seek
            && let Some(base) = time_base
        {
            let to = SeekTo::Time {
                time: Time::from_millis(i64::from(seek_ms)),
                track_id: Some(id),
            };
            match format.seek(SeekMode::Accurate, to) {
                Ok(pos) => {
                    discard_seconds = (base.calc_time_saturating(pos.required_ts).as_secs_f64()
                        - base.calc_time_saturating(pos.actual_ts).as_secs_f64())
                    .max(0.);
                    decoder.reset();
                }
                Err(symphonia::core::errors::Error::SeekError(_)) => {
                    // A failed index search can leave the demuxer anywhere,
                    // including EOF. Only discard from a known starting point.
                    let mut stream = format.into_inner();
                    stream.seek(SeekFrom::Start(0)).map_err(|_| Error::Stream)?;
                    return self.decode_stream(stream, extension, seek_ms, false);
                }
                Err(_) => return Err(Error::Stream),
            }
        }

        let mut converter = None;
        let mut interleaved = Vec::<f32>::new();
        let mut stereo = Vec::new();
        let mut discard = None;
        let mut rate = None;
        while self.active() {
            let Some(packet) = format.next_packet().map_err(|_| Error::Stream)? else {
                break;
            };
            if packet.track_id != id {
                continue;
            }
            let decoded = match decoder.decode(&packet) {
                Ok(buf) => buf,
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                Err(_) => return Err(Error::Stream),
            };
            let sample_rate = decoded.spec().rate();
            let channels = decoded.spec().channels().count();
            if channels == 0 || rate.is_some_and(|r| r != sample_rate) {
                return Err(Error::Unsupported);
            }
            rate = Some(sample_rate);
            let remaining = discard
                .get_or_insert_with(|| (discard_seconds * f64::from(sample_rate)).round() as usize);
            let skip = (*remaining).min(decoded.frames());
            *remaining -= skip;
            if skip == decoded.frames() {
                continue;
            }
            interleaved.resize(decoded.samples_interleaved(), 0.);
            decoded.copy_to_slice_interleaved(&mut interleaved);
            let data = &interleaved[skip * channels..];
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
        converter.ok_or(empty)?.finish()
    }
}
