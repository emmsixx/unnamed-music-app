//! FLAC frames and Ogg Opus pages carry source positions. Estimate a byte
//! range, then seek by the timestamp the demuxer reads from that range.
use super::{OGG_LINEAR_MS, OPUS_PREROLL_MS};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use symphonia::core::{
    checksum::Crc32,
    codecs::audio::well_known::CODEC_ID_OPUS,
    formats::{
        FormatId, FormatReader, TrackType,
        probe::Hint,
        well_known::{FORMAT_ID_FLAC, FORMAT_ID_OGG},
    },
    io::{MediaSource, MediaSourceStream, Monitor, ReadBytes, ReadOnlySource},
    packet::Packet,
};

pub(super) struct Jump {
    format: FormatId,
    track: u32,
    prefix: Vec<u8>,
    total: u64,
    rate: u64,
    target: u64,
}

// A damaged frame or a large trailing tag should not make a speculative
// probe scan to EOF. Lift the limit on the very same reader after a
// timestamp is accepted, preserving its read-ahead and HTTP connection.
const SCAN_LIMIT: u64 = 256 * 1024;
// An Ogg page has a 27-byte header, up to 255 lacing values and up
// to 255 bytes per segment (RFC 3533 §6). Starting at least two pages
// before EOF lets us read the timestamp preceding any final padding.
const OGG_TAIL: u64 = 2 * (27 + 255 + 255 * 255);

struct Scan<'a, R> {
    input: io::Take<R>,
    accepted: &'a AtomicBool,
}

impl<R: Read> Read for Scan<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.accepted.load(Relaxed) {
            self.input.get_mut().read(buf)
        } else if self.input.limit() == 0 && !buf.is_empty() {
            Err(io::ErrorKind::InvalidData.into())
        } else {
            self.input.read(buf)
        }
    }
}

// Start a local demuxer with the original OpusHead and an empty tag list.
// No server metadata is rewritten. Use only single-segment headers and let
// Symphonia validate the pages, serial and timestamps of the actual audio.
fn opus_prefix(serial: u32, head: &[u8]) -> Option<Vec<u8>> {
    if !head.starts_with(b"OpusHead") || !(19..255).contains(&head.len()) {
        return None;
    }
    let mut data = Vec::with_capacity(head.len() + 72);
    for (seq, packet) in [head, b"OpusTags\0\0\0\0\0\0\0\0"].into_iter().enumerate() {
        let start = data.len();
        data.extend_from_slice(b"OggS");
        data.extend_from_slice(&[0, if seq == 0 { 2 } else { 0 }]);
        data.extend_from_slice(&0_u64.to_le_bytes());
        data.extend_from_slice(&serial.to_le_bytes());
        data.extend_from_slice(&(seq as u32).to_le_bytes());
        data.extend_from_slice(&[0, 0, 0, 0, 1, packet.len() as u8]);
        data.extend_from_slice(packet);
        let mut crc = Crc32::new(0);
        crc.process_buf_bytes(&data[start..]);
        data[start + 22..start + 26].copy_from_slice(&crc.crc().to_le_bytes());
    }
    Some(data)
}

impl Jump {
    pub fn new(format: &dyn FormatReader, length: Option<u64>, ms: u32) -> Option<Self> {
        let length = length?;
        let container = format.format_info().format;
        if !match container {
            FORMAT_ID_FLAC => length > 2 * 1024 * 1024 && ms > 500,
            FORMAT_ID_OGG => length > OGG_TAIL && ms > OGG_LINEAR_MS,
            _ => false,
        } {
            return None;
        }
        let track = format.default_track(TrackType::Audio)?;
        let params = track.codec_params.as_ref()?.audio()?;
        let rate = u64::from(params.sample_rate?);
        let total = track.num_frames?;
        let target = (u64::from(ms) * rate + 500) / 1_000;
        if rate == 0 || target >= total || track.time_base.is_none() {
            return None;
        }
        let extra = params.extra_data.as_deref()?;
        let prefix = match container {
            FORMAT_ID_FLAC if extra.len() == 34 => {
                // The original STREAMINFO is the sole metadata block.
                [b"fLaC\x80\0\0\x22".as_slice(), extra].concat()
            }
            FORMAT_ID_OGG
                if params.codec == CODEC_ID_OPUS
                    && rate == 48_000
                    && format.tracks().len() == 1
                    && track.start_ts.get() == 0 =>
            {
                opus_prefix(track.id, extra)?
            }
            _ => return None,
        };
        Some(Self {
            format: container,
            track: track.id,
            prefix,
            total,
            rate,
            target,
        })
    }

    pub fn with_frame<R>(
        self,
        source: &mut MediaSourceStream<'_>,
        decode: impl FnOnce(Box<dyn FormatReader + '_>, Packet) -> R,
    ) -> Option<R> {
        // Only use the compression ratio to pick a byte range. Each
        // successful probe gives us both an absolute sample number and
        // the local bytes per sample, even if bitrate varies substantially.
        let first = source.pos();
        let length = source.byte_len()?;
        let mut offset = first;
        let mut sample = 0;
        let mut ratio = length.checked_sub(first)? as f64 / self.total as f64;
        let opus = self.format == FORMAT_ID_OGG;
        let lead = if opus {
            u64::from(OPUS_PREROLL_MS) * 48
        } else {
            0
        };
        let latest = self.target.checked_sub(lead)?;
        let distance = self.rate * if opus { 5 } else { 2 };
        let before = self.target.checked_sub(if opus {
            self.rate * 5 / 2
        } else {
            self.rate / 2
        })?;
        for _ in 0..3 {
            let mut next = (offset as f64 + (before as f64 - sample as f64) * ratio) as u64;
            if opus {
                next = next.min(length.saturating_sub(OGG_TAIL));
            }
            if next == offset || !(first..length).contains(&next) {
                break;
            }
            let accepted = AtomicBool::new(false);
            let (mut format, mut packet) = self.read_frame(source, next, &accepted)?;
            offset = next;
            sample = u64::try_from(packet.pts.get()).ok()?;
            if opus && sample == 0 {
                // A last page without its predecessor has no trustworthy
                // start timestamp because its granule excludes the padding.
                return None;
            }
            let close = self.target.saturating_sub(sample) <= distance;
            if sample <= latest && (close || (opus && length - next <= OGG_TAIL)) {
                if opus {
                    // Skip complete packets, then prime the decoder with the
                    // same amount of history as an ordinary indexed seek.
                    while sample.checked_add(packet.dur.get())? < latest {
                        let expected = sample.checked_add(packet.dur.get())?;
                        packet = format.next_packet().ok()??;
                        if packet.track_id != self.track
                            || u64::try_from(packet.pts.get()).ok()? != expected
                            || expected <= sample
                        {
                            return None;
                        }
                        sample = expected;
                    }
                }
                accepted.store(true, Relaxed);
                return Some(decode(format, packet));
            }
            if sample >= self.total || packet.dur.get() == 0 {
                break;
            }
            if !opus {
                ratio = packet.data.len() as f64 / packet.dur.get() as f64;
            }
        }
        None
    }

    fn read_frame<'a>(
        &'a self,
        source: &'a mut MediaSourceStream<'_>,
        offset: u64,
        accepted: &'a AtomicBool,
    ) -> Option<(Box<dyn FormatReader + 'a>, Packet)> {
        source.seek(SeekFrom::Start(offset)).ok()?;
        let region = Cursor::new(self.prefix.as_slice()).chain(Scan {
            input: source.take(SCAN_LIMIT),
            accepted,
        });
        let stream =
            MediaSourceStream::new(Box::new(ReadOnlySource::new(region)), Default::default());
        let mut hint = Hint::new();
        hint.with_extension(if self.format == FORMAT_ID_OGG {
            "opus"
        } else {
            "flac"
        });
        let mut format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .ok()?;
        if format.format_info().format != self.format {
            return None;
        }
        let packet = format.next_packet().ok()??;
        (packet.track_id == self.track).then_some((format, packet))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_cannot_read_past_its_budget_until_a_timestamp_is_accepted() {
        let accepted = AtomicBool::new(false);
        let mut scan = Scan {
            input: Cursor::new(b"123456789").take(3),
            accepted: &accepted,
        };
        let mut bytes = [0; 9];
        assert_eq!(scan.read(&mut bytes).unwrap(), 3);
        assert_eq!(
            scan.read(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        accepted.store(true, Relaxed);
        scan.read_exact(&mut bytes[3..]).unwrap();
        assert_eq!(&bytes, b"123456789");
    }
}
