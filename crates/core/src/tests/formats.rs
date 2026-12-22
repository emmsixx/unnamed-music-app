//! Optional codec integration check. Generate the signals locally so no
//! copyrighted music, network access, or binary fixtures are needed.
use super::*;

fn encode(codec: &str, ext: &str, rate: u32, options: &str, input: &str) -> Vec<u8> {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join(format!("test.{ext}"));
    let status = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", input])
        .args(["-ar", &rate.to_string(), "-ac", "2", "-c:a", codec])
        .args(options.split_whitespace())
        .arg(&file)
        .status()
        .expect("install FFmpeg to run the codec tests");
    assert!(status.success(), "{codec} {options}");
    std::fs::read(&file).unwrap()
}

fn level(samples: &[f32], hz: f64) -> f64 {
    let (mut x, mut y) = (0., 0.);
    for (i, sample) in samples.iter().enumerate() {
        let angle = std::f64::consts::TAU * hz * i as f64 / 48_000.;
        let (sin, cos) = angle.sin_cos();
        x += sin * f64::from(*sample);
        y += cos * f64::from(*sample);
    }
    2. * x.hypot(y) / samples.len() as f64
}

#[tokio::test]
#[ignore = "requires FFmpeg with libmp3lame, libopus and libvorbis"]
async fn seek_formats_render_the_selected_second_at_the_selected_pitch() {
    for (codec, ext, rate, options) in [
        ("libmp3lame", "mp3", 44_100, "-q:a 1"),
        ("libmp3lame", "mp3", 44_100, "-q:a 4 -write_xing 0"),
        ("aac", "m4a", 48_000, "-b:a 192k"),
        ("alac", "m4a", 44_100, ""),
        ("libopus", "opus", 48_000, "-b:a 160k"),
        ("libvorbis", "ogg", 44_100, "-q:a 7"),
        ("flac", "flac", 96_000, ""),
        ("pcm_s16le", "wav", 48_000, ""),
    ] {
        // Each source second has a different frequency. Advancing the UI
        // clock, silence, or replaying the first part cannot pass this test.
        let input = "aevalsrc=0.4*sin(t*2*PI*(280+floor(t)*113)):s=96000:d=8.317";
        let audio = encode(codec, ext, rate, options, input);
        assert!(audio.len() <= 2 * 1024 * 1024);
        if ext == "m4a" {
            // FFmpeg puts the index after the audio. Reading it on a
            // sequential proxy must not request an MP3 transcode.
            exercise_track(codec, ext, options, audio.clone(), false).await;
        }
        exercise_track(codec, ext, options, audio, true).await;
    }
}

async fn exercise_track(codec: &str, ext: &str, options: &str, audio: Vec<u8>, ranges: bool) {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(8).await;
    let reported = if options.contains("write_xing") { 2 } else { 8 };
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{"song":[
                {"id":"1","title":"Signal","suffix":ext,"duration":reported}
            ]}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .respond_with(move |req: &wiremock::Request| {
            if !ranges {
                ResponseTemplate::new(200).set_body_raw(audio.clone(), "audio/mp4")
            } else if req.headers.contains_key("Range") {
                range_response(req, &audio, "application/octet-stream")
            } else {
                ResponseTemplate::new(200)
                    .insert_header("Accept-Ranges", "bytes")
                    .set_body_raw(audio.clone(), "application/octet-stream")
            }
        })
        .with_priority(1)
        .mount(&server)
        .await;
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("local-fixture".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    listen(&client, &mut out, 4_800).await;
    let view = wait(&client, |s| s.duration_ms() > 8_000).await;
    assert_eq!(view.tracks[0].duration, reported);
    if options.contains("write_xing") {
        // Without encoder metadata the full MPEG packets include padding.
        assert!((8_317..=8_400).contains(&view.duration_ms()));
    } else {
        assert_eq!(view.duration_ms(), 8_317, "{codec} {options}");
    }
    // The last target is beyond the whole seconds returned by the library.
    for (target, speed) in [
        (6_800, 100),
        (800, 150),
        (4_800, 50),
        (2_800, 200),
        (8_120, 100),
    ] {
        let second = target / 1_000;
        client.send(Command::Speed(speed));
        client.send(client.snapshot().seek(target));
        client.checkpoint().await;
        let samples = listen(&client, &mut out, 3_840).await;
        let hz = f64::from(280 + second * 113) * f64::from(speed) / 100.;
        let amplitude = level(&samples, hz);
        assert!(
            amplitude > 0.15,
            "{codec} {options} at {target} ms, {hz} Hz level {amplitude}"
        );
        assert_eq!(client.position_ms(), target + u32::from(speed) * 80 / 100);
    }
    if !ranges {
        let requests = server.received_requests().await.unwrap();
        let mut streams = requests.iter().filter(|r| r.url.path() == "/rest/stream");
        let first = streams.next().unwrap();
        assert!(!first.headers.contains_key("Range"));
        assert!(
            first
                .url
                .query_pairs()
                .any(|(key, value)| key == "format" && value == "raw")
        );
        assert!(streams.next().is_none(), "{codec} was reopened");
    }
}

#[test]
#[ignore = "requires FFmpeg with libmp3lame, libopus and libvorbis"]
fn seek_formats_indexed_and_direct_match_linear_playback_through_the_final_sample() {
    use music_audio::{Engine, Mp3Index, Mp3Point};
    use std::io::{self, Cursor, Read, Seek, SeekFrom};

    struct ForwardOnly(Cursor<Arc<[u8]>>);
    impl Read for ForwardOnly {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.0.read(out)
        }
    }
    impl Seek for ForwardOnly {
        fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
            panic!("a sequential response cannot seek by byte position");
        }
    }

    #[derive(Clone, Copy)]
    enum Source {
        Seekable,
        Sequential,
        Frame(Mp3Point),
    }

    fn render(bytes: Arc<[u8]>, ext: &'static str, rate: u32, ms: u32, mode: Source) -> Vec<f32> {
        let (engine, mut out) = Engine::new(rate);
        let voice = engine.begin(ms, true);
        let decode = std::thread::spawn(move || {
            let size = bytes.len() as u64;
            let mut source = Cursor::new(bytes);
            match mode {
                Source::Seekable => voice.decode(source, Some(size), ext, ms),
                Source::Sequential => voice.decode(ForwardOnly(source), None, ext, ms),
                Source::Frame(point) => {
                    source.set_position(point.offset());
                    voice.decode_mp3_from(source, ms, point)
                }
            }
        });
        let mut samples = Vec::new();
        let until = Instant::now() + Duration::from_secs(15);
        while !engine.finished() && Instant::now() < until {
            let done = decode.is_finished();
            let before = samples.len();
            let n = out.render(1024, |_, l, _| samples.push(l));
            samples.truncate(before + n);
            if n == 0 {
                if done && !engine.finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert!(
            engine.finished(),
            "decoder did not reach the end of the test file"
        );
        decode.join().unwrap().unwrap();
        samples
    }

    for (codec, ext, rate, options) in [
        ("libmp3lame", "mp3", 44_100, "-q:a 1"),
        ("libmp3lame", "mp3", 48_000, "-q:a 2"),
        ("libmp3lame", "mp3", 22_050, "-q:a 2"),
        ("libmp3lame", "mp3", 44_100, "-q:a 4 -write_xing 0"),
        ("aac", "m4a", 48_000, "-b:a 192k"),
        ("aac", "m4a", 44_100, "-b:a 192k -movflags +faststart"),
        ("alac", "m4a", 44_100, ""),
        ("libopus", "opus", 48_000, "-b:a 160k"),
        (
            "libopus",
            "ogg",
            48_000,
            "-b:a 480k -vbr off -frame_duration 10",
        ),
        (
            "libopus",
            "ogg",
            48_000,
            "-b:a 160k -vbr off -page_duration 3000000",
        ),
        ("libvorbis", "ogg", 44_100, "-q:a 7"),
        ("flac", "flac", 96_000, ""),
        ("flac", "flac", 44_100, ""),
        ("flac", "flac", 192_000, "-sample_fmt s32"),
        ("pcm_s16le", "wav", 44_100, ""),
        ("pcm_s16le", "wav", 48_000, ""),
    ] {
        // Two chirps make a single-sample shift measurable. Fractional
        // durations exercise container delay and end padding separately.
        let large_flac = ext == "flac" && rate == 192_000;
        let long_opus = codec == "libopus" && ext == "ogg";
        let signal = if large_flac {
            // Keep this original outside the 2 MiB window and change its
            // compression ratio halfway through. Byte position alone is
            // deliberately a poor predictor of the requested sample.
            format!(
                "anoisesrc=sample_rate={rate}:d=8.317:a=0.24:seed=5293,aeval=exprs='val(0)*gt(t,3.6)+0.4*sin(2*PI*(100*t+23*t*t))'"
            )
        } else if long_opus {
            // Check both sides of the linear seek cutoff and a padded
            // final page. A jump onto that page alone can give the right
            // length but shift every sample in the last few milliseconds.
            "aevalsrc=0.4*sin(2*PI*(280*t+31*t*t))+0.07*sin(2*PI*(580*t+57*t*t)):s=48000:d=36.223"
                .into()
        } else {
            format!(
                "aevalsrc=0.4*sin(2*PI*(280*t+31*t*t))+0.07*sin(2*PI*(580*t+57*t*t)):s={rate}:d=8.317"
            )
        };
        let bytes: Arc<[u8]> = encode(codec, ext, rate, options, &signal).into();
        if large_flac {
            assert!(bytes.len() > 2 * 1024 * 1024);
        }
        let full = render(bytes.clone(), ext, rate, 0, Source::Seekable);
        if codec == "aac" {
            let source_frames = (8.317 * f64::from(rate)).round() as usize;
            assert_eq!(
                full.len(),
                source_frames,
                "encoder delay or packet padding at {rate}"
            );
            // The first 12 ms of the chirp must already be audible. Cutting
            // the correct duration solely from the end leaves priming here.
            let first = &full[..(rate * 12 / 1000) as usize];
            let power = first.iter().map(|s| s * s).sum::<f32>() / first.len() as f32;
            assert!(power > 0.02, "AAC starts with silence at {rate}: {power}");
        }
        let index = Mp3Index::default();
        if ext == "mp3" {
            index.observe(&bytes[..], bytes.len() as u64, 8, |_| {}, None);
        }
        let compare = |target: u32, mode: Source| {
            let jumped = render(bytes.clone(), ext, rate, target, mode);
            let first = ((u64::from(target) * u64::from(rate) + 500) / 1_000) as usize;
            let expected = &full[first..];
            let origin = match mode {
                Source::Seekable => "seekable",
                Source::Sequential => "sequential",
                Source::Frame(_) => "indexed",
            };
            let message = format!("{codec} {options} {rate} Hz at {target} ms, {origin}");
            assert_eq!(jumped.len(), expected.len(), "{message}");
            // Exclude the transport fades. Allow small prediction-history
            // differences on lossy codecs while still detecting shifted audio.
            let guard = (rate as usize / 350).min(jumped.len() / 4);
            let end = jumped.len() - guard;
            let peak = jumped[guard..end]
                .iter()
                .zip(&expected[guard..end])
                .map(|(a, b)| (a - b).abs())
                .fold(0., f32::max);
            let tolerance = if codec == "libopus" { 0.01 } else { 0.0001 };
            assert!(peak < tolerance, "{message}, peak difference {peak}");
        };
        let positions: &[u32] = if long_opus {
            &[8_000, 8_001, 25_989, 36_150, 36_190]
        } else {
            &[121, 351, 1_001, 2_375, 3_725, 7_891, 8_301]
        };
        for &target in positions {
            compare(target, Source::Seekable);
        }
        if matches!(ext, "mp3" | "opus" | "ogg" | "wav") || options.contains("faststart") {
            compare(*positions.last().unwrap(), Source::Sequential);
        }
        if ext == "mp3" {
            for target in [3_725, 7_891] {
                let point = index.before(target).expect("sufficient decoder history");
                compare(target, Source::Frame(point));
            }
        }
    }
}
