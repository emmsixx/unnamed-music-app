//! Some servers assume the first MP3 frame's bitrate applies to the
//! entire song. This can cut a variable-bitrate track's seek bar in half.
//! Inspect only packets the player already has, without decoding them.

mod index;
pub(crate) use index::PREROLL_MS;
pub use index::{Mp3Index, Mp3Point};

use std::io::Read;
use symphonia::core::{
    codecs::audio::well_known::CODEC_ID_MP3,
    formats::{TrackType, probe::Hint},
    io::{MediaSourceStream, ReadBytes, ReadOnlySource},
};

/// Run on a worker. The reader must fail on a cancelled or incomplete body.
/// Report provisional whole seconds while reading. Once complete, return
/// the verified source length, even if it matches the library's whole seconds.
pub fn mp3_duration_ms(
    input: impl Read + Send + Sync,
    length: u64,
    reported: u32,
    provisional: impl FnMut(u32),
) -> Option<u32> {
    observe(input, length, reported, provisional, None, None)
}

impl Mp3Index {
    /// Follow the same original response as the decoder. A seek may
    /// continue the count from a previously verified frame.
    pub fn observe(
        &self,
        input: impl Read + Send + Sync,
        length: u64,
        reported: u32,
        provisional: impl FnMut(u32),
        from: Option<Mp3Point>,
    ) -> Option<u32> {
        observe(input, length, reported, provisional, Some(self), from)
    }
}

fn observe(
    input: impl Read + Send + Sync,
    length: u64,
    reported: u32,
    mut provisional: impl FnMut(u32),
    index: Option<&Mp3Index>,
    from: Option<Mp3Point>,
) -> Option<u32> {
    // With no length hint, a duration here comes from the file's own
    // Xing/Info/VBRI timing, never the demuxer's opening bitrate guess.
    let stream = MediaSourceStream::new(Box::new(ReadOnlySource::new(input)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probe = symphonia::default::get_probe();
    let format = probe
        .probe(&hint, stream, Default::default(), Default::default())
        .ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let params = track.codec_params.as_ref()?.audio()?;
    let rate = params.sample_rate.filter(|r| *r > 0)?;
    if params.codec != CODEC_ID_MP3 || from.is_some_and(|p| p.rate != rate) {
        return None;
    }
    let base = track.time_base?;
    let delay = u64::from(track.delay.unwrap_or(0));
    let total = from.and_then(|p| p.total).or(track.num_frames);
    if let Some(duration) = total
        && index.is_none()
    {
        return crate::duration_ms(duration, rate);
    }
    // The decoder reports tagged lengths at probe time. An index still
    // needs to follow the packets even if no estimate is necessary.

    // For an unindexed file the demuxer is positioned at the first
    // packet. Account for ID3 artwork even when it takes up most of the
    // file. Re-probing the same buffered stream does not rewind the reader.
    let stream = format.into_inner();
    let origin = from.map_or(0, |p| p.offset);
    let first_byte = origin.checked_add(stream.pos())?;
    let audio_bytes = length.checked_sub(first_byte)?;
    let mut format = probe
        .probe(&hint, stream, Default::default(), Default::default())
        .ok()?;
    let mut bytes = 0_u64;
    let mut ticks = from.map_or(0, |p| p.sample);
    let mut next_point = ticks + u64::from(rate) * 2;
    let mut next_check = 256 * 1024;
    let mut first_estimate = None;
    let mut estimate = None;
    while let Some(packet) = format.next_packet().ok()? {
        let sample = ticks.saturating_sub(delay);
        if let Some(index) = index
            && sample >= next_point
        {
            next_point = index.remember(
                first_byte.checked_add(bytes)?,
                sample,
                rate,
                total,
                &packet.data,
            )?;
        }
        bytes = bytes.checked_add(packet.data.len() as u64)?;
        ticks = ticks.checked_add(packet.dur.get())?;
        if total.is_some()
            || from.is_some()
            || bytes == 0
            || (first_estimate.is_some() && bytes < next_check)
        {
            continue;
        }
        let time = base.calc_duration(ticks.into())?.as_secs_f64();
        let projected = (time * audio_bytes as f64 / bytes as f64).round() as u32;
        let first = *first_estimate.get_or_insert(projected);
        if bytes < next_check || bytes >= audio_bytes {
            continue;
        }
        next_check = next_check.saturating_mul(2);
        // A quiet intro can be misleading too. Only replace a server
        // estimate that looks like a first-frame guess, or one disproved
        // by the amount of audio we've already seen.
        let looks_like_first = reported.abs_diff(first) <= (reported / 20).max(2);
        let suspect = reported == 0
            || time > f64::from(reported) + 1.
            || (looks_like_first && reported.abs_diff(projected) > (reported / 8).max(3));
        if suspect && projected > 0 && estimate.is_none_or(|s: u32| s.abs_diff(projected) > 2) {
            provisional(projected);
            estimate = Some(projected);
        }
    }
    // An evicted prefix or an I/O error must not shorten the timeline.
    if total.is_some() || origin.checked_add(format.into_inner().pos())? != length {
        return None;
    }
    crate::duration_ms(ticks, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 120 seconds of MPEG-1 Layer III silence at 48 kHz. The first frame
    // is 320 kb/s, the others are 160 kb/s. Prepend 512 KiB of ID3 padding.
    fn large_mp3() -> Vec<u8> {
        let mut data = b"ID3\x04\0\0\0\x20\0\0".to_vec();
        data.resize(10 + 512 * 1024, 0);
        for frame in 0..5_000 {
            let (index, size) = if frame == 0 { (14, 960) } else { (10, 480) };
            data.extend_from_slice(&[0xff, 0xfb, index << 4 | 4, 0]);
            data.resize(data.len() + size - 4, 0);
        }
        data
    }

    #[test]
    fn early_estimate_excludes_id3_and_is_confirmed_only_after_the_last_packet() {
        let mp3 = large_mp3();
        let len = mp3.len() as u64;
        let mut provisional = Vec::new();
        let measured = mp3_duration_ms(&mp3[..], len, 60, |n| provisional.push(n));
        assert_eq!(provisional, [120]);
        assert_eq!(measured, Some(120_000));
        let accurate = mp3_duration_ms(&mp3[..], len, 120, |_| panic!("trust accurate tags"));
        assert_eq!(accurate, Some(120_000));
        provisional.clear();
        let cut = &mp3[..1024 * 1024];
        let partial = mp3_duration_ms(cut, len, 60, |n| provisional.push(n));
        assert_eq!(provisional, [120]);
        assert_eq!(partial, None);
    }

    #[test]
    fn an_indexed_tail_checks_the_original_frame_count_from_the_point_it_reopens() {
        use crate::{Engine, Error};
        use std::io::Cursor;
        let mut data = large_mp3();
        let tag = 10 + 512 * 1024 + 36;
        data[tag..tag + 4].copy_from_slice(b"Info");
        data[tag + 4..tag + 8].copy_from_slice(&1u32.to_be_bytes());
        data[tag + 8..tag + 12].copy_from_slice(&4999u32.to_be_bytes());
        let index = Mp3Index::default();
        index.observe(&data[..], data.len() as u64, 120, |_| {}, None);
        for omitted in [0, 1, 100] {
            // Open just two packets before the end of the supplied bytes.
            // A missing packet can mean padding. A missing 2.4 s cannot.
            let target = (4999 - omitted - 2) * 24;
            let point = index.before(target).unwrap();
            let mut file = Cursor::new(data[..data.len() - omitted as usize * 480].to_vec());
            file.set_position(point.offset());
            let (engine, mut output) = Engine::new(48_000);
            let voice = engine.begin(target, true);
            let result = voice.decode_mp3_from(file, target, point);
            if omitted == 100 {
                assert_eq!(result, Err(Error::Incomplete));
            } else {
                result.unwrap();
                assert_eq!(output.render(2400, |_, _, _| {}), 2304);
                assert!(engine.finished());
            }
        }
    }

    #[test]
    fn a_variable_intro_alone_does_not_replace_reliable_metadata() {
        let mut mp3 = large_mp3();
        let first = 10 + 512 * 1024;
        // Significantly faster bit consumption for the first ten seconds.
        for frame in 1..400 {
            let start = first + frame * 960;
            mp3[start..start + 4].copy_from_slice(&[0xff, 0xfb, 0xe4, 0]);
        }
        let len = mp3.len() as u64;
        let accurate = mp3_duration_ms(&mp3[..], len, 110, |_| panic!("brief intro"));
        assert_eq!(accurate, Some(110_424));
    }
}
