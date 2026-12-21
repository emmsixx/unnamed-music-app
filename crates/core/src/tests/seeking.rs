use super::*;

async fn tones() -> (tempfile::TempDir, MockServer, Client, Output) {
    let server = fixture(6).await;
    let mut audio = wave(440, 6);
    audio[44 + 3 * 96_000..].copy_from_slice(&wave(880, 3)[44..]);
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(audio, "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    start_track(server).await
}

async fn start_track(server: MockServer) -> (tempfile::TempDir, MockServer, Client, Output) {
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-seek-key".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack("1".into()));
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    (root, server, client, out)
}

#[tokio::test]
async fn distant_seek_checks_the_range_and_rejects_a_proxy_replaying_the_start() {
    let server = fixture(30).await;
    let mut audio = wave(440, 30);
    audio[44 + 24 * 96_000..].copy_from_slice(&wave(880, 6)[44..]);
    let full = ResponseTemplate::new(200)
        .insert_header("Accept-Ranges", "bytes")
        .set_body_raw(audio.clone(), "audio/wav");
    // Only the first range is honored. Further ranges get the original 200.
    Mock::given(path("/rest/stream"))
        .and(header_exists("Range"))
        .respond_with(move |req: &wiremock::Request| {
            let offset: usize = req.headers["range"]
                .to_str()
                .unwrap()
                .strip_prefix("bytes=")
                .unwrap()
                .strip_suffix('-')
                .unwrap()
                .parse()
                .unwrap();
            let len = audio.len();
            ResponseTemplate::new(206)
                .insert_header("Content-Range", format!("bytes {offset}-{}/{len}", len - 1))
                .set_body_raw(audio[offset..].to_vec(), "audio/wav")
        })
        .up_to_n_times(1)
        .expect(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .respond_with(full)
        .with_priority(2)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    for (target, cycles) in [(25_250, 88), (0, 44)] {
        client.send(Command::Seek(target));
        client.checkpoint().await;
        assert_tone(&listen(&client, &mut out, 4800).await, cycles);
        assert_eq!(client.position_ms(), target + 100);
    }
    client.send(Command::Seek(26_000));
    wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(client.position_ms(), 100);
    let log = client.diagnostics();
    assert!(log.contains("navidrome.stream  invalid_range"), "{log}");
    assert!(log.contains("audio.seek  restored_ms  100"), "{log}");
    assert_eq!(
        log.matches("audio.seek  rendered_at_ms").count(),
        2,
        "{log}"
    );
    let requests = server.received_requests().await.unwrap();
    let streams = requests.iter().filter(|r| r.url.path() == "/rest/stream");
    // Four starts including two searches beyond the 2 MiB window. No tag probes.
    assert_eq!(streams.clone().count(), 6);
    assert_eq!(
        streams.filter(|r| r.headers.contains_key("range")).count(),
        2
    );
}

fn assert_tone(samples: &[f32], expected: usize) {
    let cycles = samples
        .windows(2)
        .filter(|s| s[0] < 0. && s[1] >= 0.)
        .count();
    assert!(
        cycles.abs_diff(expected) <= 1,
        "{cycles} cycles, expected {expected}"
    );
}

#[tokio::test]
async fn previous_track_changes_the_sound_after_the_button_restart_threshold() {
    let server = fixture(6).await;
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(880, 6), "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, _server, client, mut out) = start_track(server).await;

    client.send(Command::Transport(Transport::Next));
    client.send(Command::Seek(4000));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    assert_eq!(client.position_ms(), 4100);

    // The button and remote still restart the current song after three seconds.
    client.send(Command::Transport(Transport::Previous));
    client.checkpoint().await;
    assert_eq!(client.snapshot().current, Some(1));
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    assert_eq!(client.position_ms(), 100);

    client.send(Command::Seek(4000));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    client.send(Command::Transport(Transport::PreviousTrack));
    client.checkpoint().await;
    assert_eq!(client.snapshot().current, Some(0));
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    assert_eq!(client.position_ms(), 100);

    // With no previous entry a swipe must leave the current audio alone.
    client.send(Command::Transport(Transport::PreviousTrack));
    client.checkpoint().await;
    assert_eq!(client.position_ms(), 100);
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    assert_eq!(client.position_ms(), 200);
}

#[tokio::test]
async fn a_backward_seek_moves_the_sound_and_the_clock_together() {
    let (_root, server, client, mut out) = tones().await;
    for (rate, target, cycles) in [(150, 4250, 132), (75, 750, 33), (100, 0, 44)] {
        client.send(Command::Speed(rate));
        client.send(Command::Seek(target));
        client.checkpoint().await;
        assert_eq!(client.position_ms(), target);
        assert!(
            !client
                .diagnostics()
                .contains(&format!("rendered_at_ms  {target}\n"))
        );
        assert_tone(&listen(&client, &mut out, 4800).await, cycles);
        assert_eq!(client.position_ms(), target + u32::from(rate));
        client.checkpoint().await;
    }
    let log = client.diagnostics();
    assert_eq!(log.matches("audio.seek  requested_ms").count(), 3, "{log}");
    assert_eq!(
        log.matches("audio.seek  rendered_at_ms").count(),
        3,
        "{log}"
    );
    assert!(log.contains("audio.seek  requested_ms  750"), "{log}");
    assert!(!log.contains("private-seek-key") && !log.contains(&server.uri()));
}

#[tokio::test]
async fn paused_scrubbing_opens_only_the_last_position_on_play() {
    let (_root, server, client, mut out) = tones().await;
    client.send(Command::Transport(Transport::Pause));
    for target in [4700, 250, 3400] {
        client.send(Command::Seek(target));
        client.checkpoint().await;
        assert_eq!(client.position_ms(), target);
        assert!(!client.snapshot().playing);
        assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
    }
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    assert_eq!(client.position_ms(), 3500);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path() == "/rest/stream")
            .count(),
        2
    );
    let log = client.diagnostics();
    assert!(log.contains("audio.seek  paused_at_ms  3400"), "{log}");
    assert_eq!(log.matches("audio.seek  superseded_ms").count(), 2, "{log}");
}

#[tokio::test]
async fn a_remote_seek_can_replace_a_stalled_seek_without_waiting_for_timeout() {
    let (_root, server, client, mut out) = tones().await;
    server.reset().await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(503).set_delay(Duration::from_secs(15)))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(440, 6), "audio/wav"))
        .mount(&server)
        .await;
    client.send(Command::Seek(4200));
    wait(&client, |_| {
        client
            .diagnostics()
            .contains("audio.seek  waiting_at_ms  4200")
    })
    .await;
    assert!(client.buffering());
    assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
    client.send(Command::RemoteSeek(200));
    client.checkpoint().await;
    let samples = tokio::time::timeout(Duration::from_secs(3), listen(&client, &mut out, 4800))
        .await
        .unwrap();
    assert_tone(&samples, 44);
    client.checkpoint().await;
    assert_eq!(client.position_ms(), 300);
    let log = client.diagnostics();
    assert!(
        log.contains("audio.seek  remote_requested_ms  200"),
        "{log}"
    );
    assert!(log.contains("audio.seek  superseded_ms  4200"), "{log}");
    assert_eq!(
        log.matches("audio.seek  rendered_at_ms").count(),
        1,
        "{log}"
    );
    assert!(
        !log.contains("stream_failed") && !log.contains("http_status"),
        "{log}"
    );
}

#[tokio::test]
async fn a_shorter_than_advertised_track_restores_the_last_audible_position_without_transcoding() {
    let (_root, server, client, _out) = tones().await;
    let heard = client.position_ms();
    server.reset().await;
    Mock::given(path("/rest/stream"))
        .and(query_param("format", "raw"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(440, 2), "audio/wav"))
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::Seek(7_500));
    wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(client.position_ms(), heard);
    let log = client.diagnostics();
    assert!(log.contains("audio.seek  clamped_ms  5999"), "{log}");
    assert!(log.contains("audio.seek  failed_at_ms  5999"), "{log}");
    assert!(
        log.contains(&format!("audio.seek  restored_ms  {heard}")),
        "{log}"
    );
    assert!(log.contains("audio  position_unavailable"), "{log}");
    assert!(!log.contains("rendered_at_ms"), "{log}");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}
