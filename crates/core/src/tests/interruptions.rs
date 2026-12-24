mod mp3;

use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

// Serve the minimum library until the decoder requests the next audio body.
// A raw socket lets the fixture cut a real HTTP response between samples.
async fn next_stream(listener: &TcpListener, duration: u32) -> (TcpStream, Option<String>) {
    loop {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut lines = BufReader::new(&mut socket).lines();
        let url = lines.next_line().await.unwrap().unwrap();
        let mut range = None;
        while let Some(line) = lines.next_line().await.unwrap() {
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.to_lowercase().strip_prefix("range: ") {
                range = Some(value.to_owned());
            }
        }
        if url.starts_with("GET /rest/stream?") {
            assert!(url.contains("format=raw"));
            return (socket, range);
        }
        let payload = if url.starts_with("GET /rest/getAlbumList2?") {
            json!({"status":"ok","albumList2":{"album":[{"id":"record"}]}})
        } else if url.starts_with("GET /rest/getAlbum?") {
            json!({"status":"ok","album":{"song":[{"id":"song","suffix":"wav","duration":duration}]}})
        } else {
            json!({"status":"ok"})
        };
        let body = json!({"subsonic-response":payload}).to_string();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(reply.as_bytes()).await.unwrap();
    }
}

async fn range_request(
    listener: &TcpListener,
    total: usize,
    duration: u32,
) -> (TcpStream, usize, String) {
    let (socket, range) = next_stream(listener, duration).await;
    // Serve both the initial request and verified range resumes.
    let (offset, headers) = if let Some(range) = range {
        let offset: usize = range
            .strip_prefix("bytes=")
            .unwrap()
            .strip_suffix('-')
            .unwrap()
            .parse()
            .unwrap();
        (
            offset,
            format!(
                "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nContent-Range: bytes {offset}-{}/{total}\r\nContent-Length: {}\r\n\r\n",
                total - 1,
                total - offset
            ),
        )
    } else {
        (
            0,
            format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\n\r\n"
            ),
        )
    };
    (socket, offset, headers)
}

async fn play_fixture(client: &Client, server: String, speed: u16) {
    client.send(Command::Connect(Connection {
        server,
        credentials: Credentials::ApiKey("test".into()),
    }));
    let view = wait(client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album(view.albums[0].id.clone()));
    wait(client, |s| !s.tracks.is_empty()).await;
    client.send(Command::Speed(speed));
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    client.send(Command::Device(DeviceEvent::OutputReady));
}

#[tokio::test]
async fn fast_lossless_opening_keeps_the_first_burst_until_the_next_arrives() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let socket = tokio::spawn(async move { next_stream(&listener, 3).await.0 });
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    play_fixture(&client, server, MAX).await;
    let mut socket = socket.await.unwrap();
    // 3 seconds of 48 kHz stereo. Each channel is a 440 Hz tone.
    let mut audio = wave(220, 6);
    audio[22..24].copy_from_slice(&2u16.to_le_bytes());
    audio[28..32].copy_from_slice(&192_000u32.to_le_bytes());
    audio[32..34].copy_from_slice(&4u16.to_le_bytes());
    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\n\r\n",
        audio.len()
    );
    socket.write_all(headers.as_bytes()).await.unwrap();
    socket.write_all(&audio[..48_000]).await.unwrap();
    let start = Instant::now();
    // This burst can easily fill the normal 40 ms PCM startup threshold.
    // It would play for only 125 ms before a gap at double speed.
    while start.elapsed() < Duration::from_millis(65) {
        assert_eq!(out.render(480, |_, _, _| {}), 0);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(client.position_ms(), 0);
    socket.write_all(&audio[48_000..]).await.unwrap();
    // Check for starvation at the device cadence. At 48 kHz each render
    // consumes 10 ms of output, even when the source plays at double speed.
    let samples = listen_with_period(&client, &mut out, 4800, 480, Duration::from_millis(10)).await;
    assert!(samples.iter().any(|s| s.abs() > 0.1));
    assert_eq!(client.position_ms(), 200);
    assert_eq!(client.engine.underruns(), 0, "{}", client.diagnostics());
    assert!(!client.diagnostics().contains("underruns"));
}

#[tokio::test]
async fn headers_without_any_audio_are_distinct_from_a_stalled_device() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let socket = tokio::spawn(async move { next_stream(&listener, 3).await.0 });
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    play_fixture(&client, server, NORMAL).await;
    let mut socket = socket.await.unwrap();
    let audio = wave(440, 3);
    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\n\r\n",
        audio.len()
    );
    socket.write_all(headers.as_bytes()).await.unwrap();
    wait(&client, |_| {
        client.diagnostics().contains("audio.start  waiting_")
    })
    .await;
    let log = client.diagnostics();
    assert!(log.contains("audio.start  waiting_for_audio_ms"), "{log}");
    assert!(!log.contains("rendered_after_ms"), "{log}");
    socket.write_all(&audio).await.unwrap();
    listen(&client, &mut out, 4800).await;
    client.checkpoint().await;
    let log = client.diagnostics();
    assert_eq!(log.matches("audio.start  waiting_").count(), 1);
    assert_eq!(log.matches("audio.start  rendered_after_ms").count(), 1);
    assert!(!log.contains("output_stalled"), "{log}");
}

#[tokio::test]
async fn a_late_duration_from_a_failed_stream_cannot_change_the_seek_bar() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let socket = tokio::spawn(async move { next_stream(&listener, 30).await.0 });
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    play_fixture(&client, server, NORMAL).await;
    let mut socket = socket.await.unwrap();

    // Hold the same reporter as a delayed timing job from this attempt.
    let (tx, rx) = oneshot::channel();
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(move |worker| {
                let _ = tx.send(worker.playback_reporter());
            }),
        ))
        .unwrap();
    let report = rx.await.unwrap();
    socket
        .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
        .await
        .unwrap();
    let failed = wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(failed.duration_ms(), 30_000);
    report(crate::playback::PlaybackEvent::Duration(
        DurationHint::MeasuredMs(9_321),
    ));
    client.checkpoint().await;
    assert_eq!(client.snapshot().duration_ms(), 30_000);
}

#[tokio::test]
async fn sign_out_closes_stalled_next_headers_before_and_after_the_track_boundary() {
    for advance in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let fixture = tokio::spawn(async move {
            let audio = wave(440, 1);
            let (mut first, _, headers) = range_request(&listener, audio.len(), 1).await;
            first.write_all(headers.as_bytes()).await.unwrap();
            first.write_all(&audio).await.unwrap();
            drop(first);
            next_stream(&listener, 1).await.0
        });
        let (client, mut out) = Client::start(root.path().into(), 48_000, false);
        play_fixture(&client, server, NORMAL).await;
        wait(&client, |s| s.playing).await;
        // Two occurrences of the same track still need independent streams.
        client.send(Command::Enqueue(TrackRow::new(
            &client.snapshot().tracks,
            0,
        )));
        wait(&client, |s| s.queue.len() == 2).await;
        listen(&client, &mut out, 45_600).await;
        let deadline = Duration::from_secs(3);
        let mut second = tokio::time::timeout(deadline, fixture)
            .await
            .unwrap()
            .unwrap();
        if advance {
            listen(&client, &mut out, 2400).await;
            wait(&client, |s| s.current == Some(1)).await;
        }
        client.send(Command::SignOut);
        wait(&client, |s| !s.connected).await;
        let read = tokio::time::timeout(deadline, second.read(&mut [0]))
            .await
            .expect("the next opening outlived sign-out");
        match read {
            Ok(n) => assert_eq!(n, 0),
            Err(error) => assert!(matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            )),
        }
        assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
    }
}

#[tokio::test]
async fn playback_uses_buffered_audio_while_a_broken_stream_reconnects() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let (requested, reconnect) = oneshot::channel();
    let (resume, resumed) = oneshot::channel();
    let fixture = tokio::spawn(async move {
        let audio = wave(440, 4);
        let cut = 192_045; // two source seconds, in the middle of a sample
        loop {
            let (mut socket, offset, headers) = range_request(&listener, audio.len(), 4).await;
            if offset == cut {
                requested.send(()).unwrap();
                resumed.await.unwrap();
                socket.write_all(headers.as_bytes()).await.unwrap();
                socket.write_all(&audio[cut..]).await.unwrap();
                break;
            }
            socket.write_all(headers.as_bytes()).await.unwrap();
            let end = if offset < cut { cut } else { audio.len() };
            let _ = socket.write_all(&audio[offset..end]).await;
        }
    });
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    play_fixture(&client, server, MAX).await;
    tokio::time::timeout(Duration::from_secs(5), reconnect)
        .await
        .unwrap()
        .unwrap();
    // Measure underruns at device speed (480 frames per 10 ms at 48 kHz).
    // No more network bytes are available until we release the server.
    let period = Duration::from_millis(10);
    let mut samples = listen_with_period(&client, &mut out, 24000, 480, period).await;
    assert_eq!(client.position_ms(), 1000);
    resume.send(()).unwrap();
    samples.extend(listen_with_period(&client, &mut out, 72000, 480, period).await);
    fixture.await.unwrap();
    // The last period ended exactly on a frame boundary. The following
    // hardware callback consumes the end marker and must return only silence.
    assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
    wait(&client, |s| !s.playing).await;
    let cycles = samples
        .windows(2)
        .filter(|p| p[0] < 0. && p[1] >= 0.)
        .count();
    assert!(cycles.abs_diff(1760) <= 2, "{cycles} cycles");
    let log = client.diagnostics();
    assert!(
        log.contains("navidrome.stream.retry  body_interrupted"),
        "{log}"
    );
    assert!(log.contains("navidrome.stream  resumed_at_ms"), "{log}");
    assert!(!log.contains("output_stalled"), "{log}");
    assert_eq!(client.engine.underruns(), 0, "{log}");
    assert!(!log.contains("stream_failed"), "{log}");
}

#[tokio::test]
#[ignore = "real-time 2x playback through two consecutive socket stalls"]
async fn max_speed_stays_audible_during_consecutive_proxy_idle_timeouts() {
    // A 96 kHz / 16-bit mono body has the same byte rate as CD-style
    // 48 kHz stereo. At 2x the five-second timeout costs 1,920,000 bytes.
    // Keep this at real output cadence. Accelerating the consumer would
    // defeat the purpose of the test.
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let mut audio = wave(440, 80);
    audio[24..28].copy_from_slice(&96_000u32.to_le_bytes());
    audio[28..32].copy_from_slice(&192_000u32.to_le_bytes());
    let fixture = tokio::spawn(async move {
        // Each cut is between sample bytes. There is enough time to
        // refill, but not enough rendered progress to earn a fresh retry.
        let cuts = [2_883_585, 5_368_217];
        let headers =
            |s: String| s.replace("Connection: close", "Connection: close\r\nETag: \"one\"");
        let mut held = Vec::new();
        let mut start = 0;
        for end in cuts.into_iter().chain([audio.len()]) {
            let (mut socket, offset, response) = range_request(&listener, audio.len(), 40).await;
            assert_eq!(offset, start);
            tokio::time::sleep(Duration::from_millis(45)).await;
            socket
                .write_all(headers(response).as_bytes())
                .await
                .unwrap();
            socket.write_all(&audio[start..end]).await.unwrap();
            held.push(socket);
            start = end;
        }
    });
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    play_fixture(&client, server, MAX).await;
    let mut audio = Vec::with_capacity(1_600 * 480);
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    // A late scheduler tick must not turn into several back-to-back reads.
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let deadline = Instant::now() + Duration::from_secs(25);
    while audio.len() < 1_600 * 480 {
        tick.tick().await;
        assert!(Instant::now() < deadline, "{}", client.diagnostics());
        let n = out.render(480, |_, l, _| audio.push(l));
        if n == 0 && audio.len() == 480 {
            audio.clear();
            continue;
        }
        assert_eq!(n, 480, "{}", client.diagnostics());
    }
    fixture.await.unwrap();
    let log = client.diagnostics();
    assert_eq!(
        log.matches("navidrome.stream.retry  timeout").count(),
        2,
        "{log}"
    );
    assert_eq!(
        log.matches("navidrome.stream  resumed_at_ms").count(),
        2,
        "{log}"
    );
    assert!(!log.contains("retries_restored"), "{log}");
    assert!(!log.contains("output_stalled"), "{log}");
    assert_eq!(client.engine.underruns(), 0, "{log}");
    assert_eq!(client.position_ms(), 32_000);
    let cycles = audio.windows(2).filter(|p| p[0] < 0. && p[1] >= 0.).count();
    assert!(cycles.abs_diff(880 * 32) <= 2, "{cycles} cycles");
}

#[tokio::test]
async fn sustained_playback_restores_retries_during_the_same_track() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let (progress, rendered) = oneshot::channel();
    let fixture = tokio::spawn(async move {
        let audio = wave(440, 22);
        let mut rendered = Some(rendered);
        // Cut in the middle of a sample after the 44-byte WAV header.
        // Two immediate cuts, then a third after sustained playback.
        let [first, hold, third] = [2, 18, 20].map(|seconds| 44 + seconds * 96_000 + 1);
        loop {
            let (mut socket, offset, headers) = range_request(&listener, audio.len(), 22).await;
            socket.write_all(headers.as_bytes()).await.unwrap();
            if offset == first {
                socket.write_all(&audio[first..first + 1]).await.unwrap();
            } else if offset == first + 1 {
                socket.write_all(&audio[offset..hold]).await.unwrap();
                rendered.take().unwrap().await.unwrap();
                socket.write_all(&audio[hold..third]).await.unwrap();
            } else if offset == third {
                socket.write_all(&audio[third..]).await.unwrap();
                break;
            } else {
                let end = if offset < first { first } else { audio.len() };
                let _ = socket.write_all(&audio[offset..end]).await;
            }
        }
    });
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    play_fixture(&client, server, 109).await;
    wait(&client, |_| {
        client.diagnostics().matches("resumed_at_ms").count() == 2
    })
    .await;
    // Keep the usual 5× test cadence with 40 ms blocks. On coarse Windows
    // timers, 1,500 individual sleeps can outlast the held response.
    let period = Duration::from_millis(8);
    let mut samples = listen_with_period(&client, &mut out, 15 * 48000, 1920, period).await;
    assert_eq!(client.position_ms(), 16_350);
    progress.send(()).unwrap();
    samples.extend(listen_with_period(&client, &mut out, 5 * 48000, 1920, period).await);
    fixture.await.unwrap();
    assert_eq!(client.position_ms(), 21_800);
    let cycles = samples
        .windows(2)
        .filter(|p| p[0] < 0. && p[1] >= 0.)
        .count();
    assert!(cycles.abs_diff(440 * 21_800 / 1000) <= 2, "{cycles} cycles");
    let log = client.diagnostics();
    assert_eq!(log.matches("retries_restored_at_ms").count(), 1, "{log}");
    assert_eq!(log.matches("resumed_at_ms").count(), 3, "{log}");
    assert!(!log.contains("stream_failed"), "{log}");
}

#[tokio::test]
async fn manual_resume_after_non_seekable_cut_uses_the_last_audible_position() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let fixture = tokio::spawn(async move {
        // The first second sounds different, so a clock-only resume cannot pass.
        let mut audio = wave(880, 4);
        audio[44..96_044].copy_from_slice(&wave(440, 1)[44..]);
        let headers = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            audio.len()
        );
        for end in [192_045, audio.len()] {
            let (mut socket, range) = next_stream(&listener, 4).await;
            assert!(range.is_none());
            socket.write_all(headers.as_bytes()).await.unwrap();
            socket.write_all(&audio[..end]).await.unwrap();
        }
    });
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    play_fixture(&client, server, NORMAL).await;
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        let state = client.snapshot();
        if state.error.is_some() {
            assert!(!state.playing);
            assert_eq!(state.current, Some(0));
            break;
        }
        assert!(Instant::now() < until, "{}", client.diagnostics());
        out.render(480, |_, _, _| {});
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let position = client.position_ms();
    assert!((1_000..2_000).contains(&position), "{position}");
    let log = client.diagnostics();
    assert!(log.contains("navidrome.stream  body_interrupted"), "{log}");
    assert!(!log.contains("navidrome.stream.retry"), "{log}");
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    let samples = listen(&client, &mut out, 4800).await;
    let cycles = samples
        .windows(2)
        .filter(|p| p[0] < 0. && p[1] >= 0.)
        .count();
    assert!(cycles.abs_diff(88) <= 2, "{cycles} cycles");
    assert_eq!(client.position_ms(), position + 100);
    fixture.await.unwrap();
}

#[tokio::test]
async fn service_failures_are_distinguishable_without_logging_private_data() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    Mock::given(path("/api/v1/rootfolder"))
        .respond_with(ResponseTemplate::new(401).set_body_string("private-response"))
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(503).set_body_string("private-response"))
        .with_priority(1)
        .up_to_n_times(2)
        .expect(2)
        .mount(&server)
        .await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-key".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::ConnectLidarr(LidarrConnection {
        server: server.uri(),
        api_key: "private-lidarr-key".into(),
        root: String::new(),
    }));
    wait(&client, |s| s.error.is_some()).await;
    client.send(Command::DismissError);
    client.checkpoint().await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    let state = wait(&client, |s| s.error.is_some() && !s.playing).await;
    assert!(state.error.as_ref().unwrap().contains("503"));
    let log = client.diagnostics();
    assert!(log.contains("lidarr  access_denied"), "{log}");
    assert!(log.contains("navidrome.stream  http_status  503"), "{log}");
    assert!(log.contains("stream_failed_at_ms"), "{log}");
    for secret in ["private-", "apiKey", &server.uri()] {
        assert!(!log.contains(secret) && !state.error.as_ref().unwrap().contains(secret));
    }

    // The initial request and its one retry failed. An explicit Play must
    // start a fresh request and retire the stale playback error.
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    let audio = listen(&client, &mut out, 4800).await;
    assert!(audio.iter().any(|sample| sample.abs() > 0.1));
    assert!(client.snapshot().playing);
    assert_eq!(client.position_ms(), 100);
}
