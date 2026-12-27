use super::*;

#[test]
fn sessions_from_before_volume_keep_the_original_level() {
    let saved: session::SavedSession = serde_json::from_value(json!({
        "queue": Queue::default(), "position": 3_000, "speed": 120,
    }))
    .unwrap();
    assert_eq!(saved.volume.percent(), 100);
    assert_eq!(saved.timeline.position, 3_000);
}

#[tokio::test]
async fn repeated_slider_positions_do_not_republish_or_lose_the_last_level() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("volume-fixture".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    let start = client.snapshot().revision;
    for _ in 0..250 {
        client.send(Command::Speed(NORMAL));
        client.send(Command::Volume(255));
    }
    client.checkpoint().await;
    assert_eq!(client.snapshot().revision, start);

    client.send(Command::Volume(38));
    for _ in 0..250 {
        client.send(Command::Volume(0));
        client.send(Command::Speed(u16::MAX));
    }
    client.checkpoint().await;
    let muted = client.snapshot();
    assert_eq!(muted.revision, start + 3);
    assert_eq!(muted.volume.percent(), 0);
    assert_eq!(muted.speed, MAX);

    // Nothing changes while muted, so nothing is published or saved.
    client.send(Command::VolumeBy(-5));
    client.checkpoint().await;
    assert_eq!(client.snapshot().revision, start + 3);
    client.send(Command::VolumeBy(5));
    client.checkpoint().await;
    assert_eq!(client.snapshot().volume.percent(), 38);
    for (step, presses, level) in [(5, 3, 53), (5, 20, 100), (-5, 19, 5), (-5, 3, 0), (5, 1, 5)] {
        for _ in 0..presses {
            client.send(Command::VolumeBy(step));
        }
        client.checkpoint().await;
        assert_eq!(client.snapshot().volume.percent(), level);
    }
    let log = client.diagnostics();
    assert_eq!(log.matches("audio  speed_percent  200").count(), 1, "{log}");
    client.send(Command::Speed(75));
    client.send(Command::SignOut);
    client.checkpoint().await;
    let log = client.diagnostics();
    assert_eq!(log.matches("audio  speed_percent  75").count(), 1, "{log}");
    assert!(
        log.find("audio  speed_percent  75").unwrap() < log.find("session  signed_out").unwrap()
    );
}

#[tokio::test]
async fn live_volume_and_mute_preserve_the_stream_time_and_speed() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(6).await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    let login = Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("volume-fixture".into()),
    };
    client.send(Command::Connect(login.clone()));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::Volume(50));
    client.send(Command::Speed(DOUBLE));
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    wait(&client, |s| s.playing).await;

    for (action, percent) in [
        (Command::Volume(50), 50),
        (Command::Volume(255), 100),
        (Command::Volume(25), 25),
        (Command::ToggleMute, 0),
        (Command::ToggleMute, 25),
        (Command::Volume(0), 0),
        (Command::Volume(60), 60),
    ] {
        client.send(action);
        client.checkpoint().await;
        assert_eq!(client.snapshot().volume.percent(), percent);
        let before = client.position_ms();
        let samples = listen(&client, &mut out, 14400).await;
        assert_eq!(client.position_ms(), before + 450);
        assert_eq!(client.snapshot().speed, DOUBLE);
        let peak = samples[9600..].iter().copied().fold(0., f32::max);
        let expected = 10_000. / 32768. * (f32::from(percent) / 100.).powi(2);
        assert!((peak - expected).abs() < 0.002, "{percent}% yielded {peak}");
        if percent == 0 {
            assert!(samples.iter().all(|&s| s == 0.));
        }
    }
    assert_eq!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/rest/stream")
            .count(),
        1
    );
    client.send(Command::ToggleMute);
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    assert_eq!(client.snapshot().volume.percent(), 100);
    client.send(Command::Connect(login));
    wait(&client, |s| s.connected && s.current.is_some()).await;
    assert_eq!(client.snapshot().volume.percent(), 0);
    client.send(Command::ToggleMute);
    client.checkpoint().await;
    assert_eq!(client.snapshot().volume.percent(), 60);
    assert!(!client.snapshot().playing);
    client.send(client.snapshot().seek(500));
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    let samples = listen(&client, &mut out, 4800).await;
    assert_eq!(client.position_ms(), 650);
    let peak = samples.iter().copied().fold(0., f32::max);
    assert!((peak - 0.11).abs() < 0.002, "{peak}");
}
