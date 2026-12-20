use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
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
    // The format probe also reads the tail for tags, then seeks back.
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
    wait(client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("record".into()));
    wait(client, |s| !s.tracks.is_empty()).await;
    client.send(Command::Speed(speed));
    client.send(Command::PlayTrack("song".into()));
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
    let mut samples = listen_with_period(&client, &mut out, 24000, period).await;
    assert_eq!(client.position_ms(), 1000);
    resume.send(()).unwrap();
    samples.extend(listen_with_period(&client, &mut out, 72000, period).await);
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
    assert_eq!(client.engine.underruns(), 0, "{log}");
    assert!(!log.contains("stream_failed"), "{log}");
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
    let mut samples = listen(&client, &mut out, 15 * 48000).await;
    assert_eq!(client.position_ms(), 16_350);
    progress.send(()).unwrap();
    samples.extend(listen(&client, &mut out, 5 * 48000).await);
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
    client.send(Command::PlayTrack("1".into()));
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
