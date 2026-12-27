use super::*;

fn login(server: &MockServer) -> Command {
    Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::Password {
            username: "Alex".into(),
            password: "private-password".into(),
        },
    })
}

/// One song above every cap, one below them, one that doesn't say.
async fn mixed_library(seconds: u32) -> MockServer {
    let server = fixture(seconds).await;
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{"coverArt":"sleeve","song":[
                {"id":"1","suffix":"wav","duration":seconds,"bitRate":1411},
                {"id":"2","suffix":"wav","duration":seconds,"bitRate":96},
                {"id":"3","suffix":"wav","duration":seconds}
            ]}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    server
}

async fn sign_in(client: &Client, server: &MockServer) -> Arc<Snapshot> {
    client.send(login(server));
    wait(client, |s| !s.albums.is_empty()).await
}

async fn play_album(client: &Client, index: usize) {
    client.send(Command::Album("album".into()));
    let album = wait(client, |s| s.tracks.len() == 3).await;
    client.send(Command::PlayTrack(TrackRow::new(&album.tracks, index)));
    wait(client, |s| s.playing && s.current == Some(index)).await;
}

async fn requests(server: &MockServer, method: &str) -> Vec<String> {
    let suffix = format!("/rest/{method}");
    let value = |request: &wiremock::Request, key: &str| {
        request
            .url
            .query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
            .unwrap_or_default()
    };
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == suffix)
        .map(|r| match method {
            "stream" => format!(
                "{}-{}{}",
                value(r, "id"),
                value(r, "format"),
                value(r, "maxBitRate")
            ),
            _ => value(r, "id"),
        })
        .collect()
}

#[tokio::test]
async fn a_quality_limit_converts_only_larger_songs_and_survives_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let server = mixed_library(1).await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    assert_eq!(
        sign_in(&client, &server).await.preferences,
        Preferences::default()
    );
    client.send(Command::Quality(Quality::Medium));
    play_album(&client, 0).await;
    // The next song opens while this one drains, in its own format.
    listen(&client, &mut out, 48_000 + 24_000).await;
    wait(&client, |s| s.current == Some(1)).await;
    assert_eq!(client.snapshot().duration_ms(), 1_000);
    listen(&client, &mut out, 48_000).await;
    wait(&client, |s| s.current == Some(2)).await;
    client.send(Command::Transport(Transport::Pause));
    wait(&client, |s| !s.playing).await;
    assert_eq!(
        requests(&server, "stream").await,
        ["1-mp3192", "2-raw", "3-mp3192"]
    );

    client.send(Command::SignOut);
    let away = wait(&client, |s| !s.connected).await;
    assert_eq!(away.preferences, Preferences::default());
    assert!(away.account.is_none() && away.cover_bytes.is_none());
    drop(client);
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    let back = sign_in(&client, &server).await;
    assert_eq!(back.preferences.quality, Quality::Medium);
    // A restored song resumes in the chosen quality as well.
    client.send(Command::Transport(Transport::Play));
    listen(&client, &mut out, 4_800).await;
    assert_eq!(
        requests(&server, "stream").await.last().unwrap(),
        "3-mp3192"
    );
}

#[tokio::test]
async fn a_new_quality_waits_for_the_next_listen() {
    let root = tempfile::tempdir().unwrap();
    let server = mixed_library(4).await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    sign_in(&client, &server).await;
    play_album(&client, 0).await;
    listen(&client, &mut out, 4_800).await;
    for quality in [Quality::Low, Quality::High, Quality::Low] {
        client.send(Command::Quality(quality));
    }
    client.checkpoint().await;
    // Nothing reopens, and the audio carries on where it was.
    listen(&client, &mut out, 9_600).await;
    // A seek opens the song again, but it is still the same listen.
    client.send(client.snapshot().seek(2_000));
    listen(&client, &mut out, 4_800).await;
    let sent = requests(&server, "stream").await;
    assert!(sent.iter().all(|request| request == "1-raw"), "{sent:?}");
    // From the top is another one.
    client.send(Command::PlayQueue(TrackRow::new(
        &client.snapshot().queue,
        0,
    )));
    client.checkpoint().await;
    listen(&client, &mut out, 4_800).await;
    client.send(Command::PlayQueue(TrackRow::new(
        &client.snapshot().queue,
        2,
    )));
    wait(&client, |s| s.current == Some(2)).await;
    listen(&client, &mut out, 4_800).await;
    client.send(Command::Quality(Quality::Original));
    client.send(Command::PlayQueue(TrackRow::new(
        &client.snapshot().queue,
        0,
    )));
    wait(&client, |s| s.current == Some(0)).await;
    listen(&client, &mut out, 4_800).await;
    assert_eq!(
        requests(&server, "stream").await[sent.len()..],
        ["1-mp3128", "3-mp3128", "1-raw"]
    );
}

#[tokio::test]
async fn plays_are_reported_only_when_asked_and_once_for_each_listen() {
    let root = tempfile::tempdir().unwrap();
    let server = mixed_library(2).await;
    // Navidrome may have counted it before the error. Never send it again.
    Mock::given(path("/rest/scrobble"))
        .respond_with(ResponseTemplate::new(502))
        .mount(&server)
        .await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    sign_in(&client, &server).await;
    play_album(&client, 0).await;
    listen(&client, &mut out, 72_000).await;
    client.checkpoint().await;
    assert!(requests(&server, "scrobble").await.is_empty());

    client.send(Command::ReportPlays(true));
    client.checkpoint().await;
    assert!(client.snapshot().preferences.report_plays);
    listen(&client, &mut out, 24_000 + 24_000).await;
    wait(&client, |s| s.current == Some(1)).await;
    // The first song had only a quarter left after the change.
    assert!(requests(&server, "scrobble").await.is_empty());
    listen(&client, &mut out, 60_000).await;
    let until = Instant::now() + Duration::from_secs(5);
    while !client.diagnostics().contains("navidrome.plays") {
        assert!(Instant::now() < until, "{}", client.diagnostics());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    listen(&client, &mut out, 9_600).await;
    assert_eq!(requests(&server, "scrobble").await, ["2"]);
    // Losing a count is not worth interrupting anyone for.
    assert!(client.snapshot().playing && client.snapshot().error.is_none());
}

#[tokio::test]
async fn one_listen_counts_once_across_a_restart_and_a_replay_counts_again() {
    let root = tempfile::tempdir().unwrap();
    let server = mixed_library(2).await;
    Mock::given(path("/rest/scrobble"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":{"status":"ok"}})),
        )
        .mount(&server)
        .await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    sign_in(&client, &server).await;
    client.send(Command::ReportPlays(true));
    play_album(&client, 2).await;
    listen(&client, &mut out, 57_600).await;
    // The same listen, heard again from the start.
    client.send(Command::ReportPlays(false));
    client.send(Command::ReportPlays(true));
    client.send(client.snapshot().seek(0));
    listen(&client, &mut out, 57_600).await;
    client.checkpoint().await;
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    drop(client);

    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    sign_in(&client, &server).await;
    client.send(client.snapshot().seek(0));
    client.send(Command::Transport(Transport::Play));
    listen(&client, &mut out, 96_000).await;
    assert_eq!(requests(&server, "scrobble").await, ["3"]);

    // Another output can take over just as the last song ends.
    out.render(480, |_, _, _| {});
    let mut out = client.configure_output(out, 44_100).unwrap();
    let ended = wait(&client, |s| !s.playing).await;
    assert!(ended.error.is_none(), "{:?}", ended.error);
    // The replay is a new listen, in what is chosen by then.
    client.send(Command::Quality(Quality::Low));
    client.send(Command::Transport(Transport::Play));
    listen(&client, &mut out, 52_920).await;
    let until = Instant::now() + Duration::from_secs(5);
    while requests(&server, "scrobble").await.len() < 2 {
        assert!(Instant::now() < until, "{}", client.diagnostics());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let sent = requests(&server, "stream").await;
    assert_eq!(sent.last().unwrap(), "3-mp3128");

    // A listen the disk refuses would count again after a restart.
    fixture_db(&root)
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON state BEGIN SELECT RAISE(FAIL, 'full'); END;",
        )
        .unwrap();
    client.send(Command::Transport(Transport::PreviousTrack));
    wait(&client, |s| s.current == Some(1) && s.playing).await;
    let until = Instant::now() + Duration::from_secs(5);
    while client.position_ms() < 1_500 {
        assert!(Instant::now() < until, "{}", client.diagnostics());
        out.render(480, |_, _, _| {});
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    client.checkpoint().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(requests(&server, "scrobble").await, ["3", "3"]);
}

#[tokio::test]
async fn clearing_covers_keeps_the_playing_one_and_lets_rows_ask_again() {
    let root = tempfile::tempdir().unwrap();
    let server = mixed_library(4).await;
    Mock::given(path("/rest/getAlbumList2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","albumList2":{"album":[
                {"id":"album","name":"Demo","coverArt":"sleeve"},
                {"id":"other","name":"Other","coverArt":"other"}
            ]}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let library = sign_in(&client, &server).await;
    wait(&client, |s| s.cover_bytes == Some(0)).await;
    play_album(&client, 0).await;
    client.send(Command::CloseAlbum);
    let _row = client.request_album_artwork(&library.albums, 1);
    let shown = wait(&client, |s| s.art.len() == 2 && s.detail.is_none()).await;
    let kept = shown.artwork(Some("sleeve")).unwrap().to_owned();
    let cleared = shown.artwork(Some("other")).unwrap().to_owned();
    client.send(Command::MeasureCovers);
    let size = PNG.len() as u64;
    wait(&client, |s| s.cover_bytes == Some(2 * size)).await;

    client.send(Command::ClearCovers);
    // Opening Settings again must not stop it halfway.
    client.send(Command::MeasureCovers);
    let after = wait(&client, |s| {
        !s.clearing_covers && s.cover_bytes == Some(size)
    })
    .await;
    assert_eq!(after.artwork(Some("sleeve")), Some(kept.as_str()));
    assert!(after.artwork(Some("other")).is_none());
    assert!(after.artwork_revision > shown.artwork_revision);
    assert!(std::path::Path::new(&kept).exists());
    assert!(!std::path::Path::new(&cleared).exists());
    let _again = client.request_album_artwork(&after.albums, 1);
    wait(&client, |s| s.artwork(Some("other")).is_some()).await;
    assert!(std::path::Path::new(&cleared).exists());

    client.send(Command::CoverLimit(512));
    client.send(Command::CoverLimit(3));
    client.checkpoint().await;
    assert_eq!(client.snapshot().preferences.cover_limit, 512);
}

#[tokio::test]
async fn settings_name_the_account_without_its_secret() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    Mock::given(path("/rest/ping"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","serverVersion":"0.58.0 (af2c8b1)"}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let state = sign_in(&client, &server).await;
    let account = state.account.as_ref().unwrap();
    assert_eq!(account.server, server.uri());
    assert_eq!(account.username.as_deref(), Some("Alex"));
    assert_eq!(account.version.as_deref(), Some("0.58.0"));
    assert!(!format!("{account:?}").contains("private"));
    for shown in ["Alex", "0.58.0", &server.uri()] {
        assert!(!client.diagnostics().contains(shown));
    }
}

#[tokio::test]
async fn unreadable_settings_fall_back_to_the_defaults() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    sign_in(&client, &server).await;
    client.send(Command::Quality(Quality::Low));
    client.checkpoint().await;
    client.send(Command::SignOut);
    client.checkpoint().await;
    fixture_db(&root)
        .execute(
            "UPDATE state SET data=?1 WHERE key='preferences'",
            [br#"{"quality":"Lossless XL"}"#.as_slice()],
        )
        .unwrap();
    let state = sign_in(&client, &server).await;
    assert_eq!(state.preferences, Preferences::default());
    assert!(client.diagnostics().contains("preferences_unreadable"));
}

#[tokio::test]
async fn leveling_changes_live_and_restores_the_tagged_queue() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(4).await;
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{"song":[
                {"id":"1","suffix":"wav","duration":4,"replayGain":{
                    "trackGain":-6.02,"albumGain":12,"trackPeak":0.4,"albumPeak":0.8
                }},
                {"id":"2","suffix":"wav","duration":4,"replayGain":{"trackGain":6}},
                {"id":"3","suffix":"wav","duration":4}
            ]}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    assert_eq!(
        sign_in(&client, &server).await.preferences.leveling,
        Leveling::Off
    );
    client.send(Command::Volume(50));
    play_album(&client, 0).await;

    // The fixture peaks at 10,000. The app's 50% slider applies a quarter
    // gain. Wait out the existing PCM and the short gain ramp on each switch.
    let check = |samples: &[f32], multiplier: f32| {
        let peak = samples.iter().copied().fold(0., f32::max);
        assert!(
            (peak - 2500. / 32768. * multiplier).abs() < 0.0001,
            "{peak}"
        );
    };
    for (mode, multiplier) in [
        (Leveling::Off, 1.),
        (Leveling::Song, 0.5),
        (Leveling::Album, 1.25),
    ] {
        client.send(Command::Leveling(mode));
        client.checkpoint().await;
        let samples = listen(&client, &mut out, 14_400).await;
        check(&samples[9600..], multiplier);
    }
    assert_eq!(requests(&server, "stream").await, ["1-raw"]);
    assert_eq!(client.position_ms(), 900);
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    drop(client);

    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    let back = sign_in(&client, &server).await;
    assert_eq!(back.preferences.leveling, Leveling::Album);
    client.send(Command::Transport(Transport::Play));
    check(&listen(&client, &mut out, 4800).await, 1.25);
    for index in 1..=2 {
        client.send(Command::Transport(Transport::Next));
        wait(&client, |s| s.current == Some(index)).await;
        check(&listen(&client, &mut out, 4800).await, 1.);
    }
    assert_eq!(requests(&server, "getAlbum").await.len(), 1);
}
