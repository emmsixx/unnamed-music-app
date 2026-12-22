//! Report timing from the original container, before any synthetic seek
//! header replaces it. Never use the playback rate to scale source time.
use super::{Mp3Point, mp4};
use std::io::Cursor;
use symphonia::core::{
    codecs::audio::well_known::{
        CODEC_ID_AAC, CODEC_ID_ALAC, CODEC_ID_MP3, CODEC_ID_OPUS, CODEC_ID_VORBIS,
    },
    formats::{
        FormatReader, TrackType,
        probe::Hint,
        well_known::{
            FORMAT_ID_FLAC, FORMAT_ID_ISOMP4, FORMAT_ID_MP3, FORMAT_ID_OGG, FORMAT_ID_WAVE,
        },
    },
    io::MediaSourceStream,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Timing {
    pub duration_ms: Option<u32>,
    pub mp3_end: Option<u64>,
    pub aac_edit: Option<(u64, u64)>,
}

impl Timing {
    pub fn read(
        format: &dyn FormatReader,
        extension: &str,
        point: Option<Mp3Point>,
        edit: Option<&mp4::Edit>,
    ) -> Self {
        let mut timing = Self::default();
        if let Some(p) = point {
            timing.mp3_end = p.total.and_then(|n| n.checked_sub(p.sample));
        } else {
            timing.duration_ms = timing.inspect(format, extension, edit);
        }
        timing
    }

    fn inspect(
        &mut self,
        format: &dyn FormatReader,
        extension: &str,
        edit: Option<&mp4::Edit>,
    ) -> Option<u32> {
        let track = format.default_track(TrackType::Audio)?;
        let params = track.codec_params.as_ref()?.audio()?;
        let rate = params.sample_rate?;
        let base = track.time_base?;
        if base.numer.get() != 1 || base.denom.get() != rate {
            return None;
        }
        let total = track.num_frames?;
        let samples = match format.format_info().format {
            // With the byte length hidden on an MP3 source this can only
            // come from a Xing, Info or VBRI header, never an estimated bitrate.
            FORMAT_ID_MP3
                if params.codec == CODEC_ID_MP3 && extension.eq_ignore_ascii_case("mp3") =>
            {
                self.mp3_end = Some(total);
                total
            }
            FORMAT_ID_ISOMP4 if params.codec == CODEC_ID_AAC => {
                self.aac_edit = edit?.samples(format, track, rate);
                self.aac_edit?.1
            }
            FORMAT_ID_ISOMP4 if params.codec == CODEC_ID_ALAC => total,
            FORMAT_ID_FLAC | FORMAT_ID_WAVE => total,
            FORMAT_ID_OGG if format.tracks().len() == 1 => {
                match params.codec {
                    // The Opus final granule includes pre-skip. The Vorbis
                    // granule already names the last audible sample.
                    CODEC_ID_OPUS if track.start_ts.get() == 0 => {
                        total.checked_sub(u64::from(track.delay.unwrap_or(0)))?
                    }
                    CODEC_ID_VORBIS
                        if track.start_ts.get() == 0
                            || track.start_ts.get() == -i64::from(track.delay?) =>
                    {
                        total
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        crate::duration_ms(samples, rate)
    }
}

/// A sequential Ogg opening avoids a network probe for the final page.
/// Inspect it locally only once the whole file fits in the encoded window.
pub fn buffered_ogg_duration_ms(bytes: &[u8]) -> Option<u32> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("ogg");
    let format = symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .ok()?;
    if format.format_info().format != FORMAT_ID_OGG {
        return None;
    }
    Timing::read(format.as_ref(), "ogg", None, None).duration_ms
}
