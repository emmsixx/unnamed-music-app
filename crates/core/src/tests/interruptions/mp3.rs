use super::*;

// MPEG-1 Layer III, 48 kHz. A Xing frame declares 125 audio packets,
// exactly three seconds. Silence avoids shipping any encoded media.
fn mp3(packets: u32, tagged: bool) -> Vec<u8> {
    let mut frame = [0u8; 480];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0xa4, 0]);
    let mut data = Vec::new();
    if tagged {
        data.extend(frame);
        data[36..40].copy_from_slice(b"Xing");
        data[40..44].copy_from_slice(&1u32.to_be_bytes());
        data[44..48].copy_from_slice(&125u32.to_be_bytes());
    }
    for _ in 0..packets {
        data.extend(frame);
    }
    data
}

async fn album(duration: u32) -> MockServer {
    // Neither an unrelated library estimate nor the HTTP body length
    // proves whether the response contains all the encoded packets.
    let server = fixture(2).await;
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{"song":[
                {"id":"1","title":"Signal","suffix":"mp3","duration":duration},
                {"id":"2","title":"Next","suffix":"wav","duration":2}
            ]}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    server
}

async fn source(server: &MockServer, data: Vec<u8>, priority: u8) {
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "1"))
        .and(query_param("format", "raw"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(data, "audio/mpeg"))
        .with_priority(priority)
        .up_to_n_times(1)
        .expect(1)
        .mount(server)
        .await;
}

async fn play_first(client: &Client, server: &MockServer, out: &mut Output) -> usize {
    play_fixture(client, server.uri(), NORMAL).await;
    wait(client, |s| s.playing).await;
    let limit = Instant::now() + Duration::from_secs(6);
    let mut frames = 0;
    loop {
        let state = client.snapshot();
        if !state.playing || state.current != Some(0) {
            return frames;
        }
        let n = out.render(480, |_, _, _| {});
        frames += n;
        assert!(Instant::now() < limit, "{}", client.diagnostics());
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn a_short_mp3_with_a_clean_http_end_pauses_and_only_user_retry_reopens_it() {
    let root = tempfile::tempdir().unwrap();
    let server = album(91).await;
    source(&server, mp3(55, true), 1).await;
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    play_first(&client, &server, &mut out).await;
    let state = client.snapshot();
    let log = client.diagnostics();
    assert!(state.error.is_some() && !state.playing, "{log}");
    assert_eq!(state.current, Some(0));
    assert!(log.contains("audio  incomplete_audio"), "{log}");
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path() == "/rest/stream")
            .count(),
        1
    );
    let heard = client.position_ms();
    assert!((800..=1320).contains(&heard), "{heard}");

    source(&server, mp3(125, true), 2).await;
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    wait(&client, |s| s.playing).await;
    listen(&client, &mut out, 4_800).await;
    assert_eq!(client.position_ms(), heard + 100);
    assert_eq!(client.snapshot().current, Some(0));
}

#[tokio::test]
async fn a_remote_seek_beyond_a_verified_mp3_ends_at_the_last_millisecond() {
    // A user can release a lock-screen drag after a large server estimate
    // shrinks. A matching whole-second library duration can be verified too.
    for (tagged, seconds) in [(true, 91), (false, 91), (true, 3), (false, 3)] {
        let root = tempfile::tempdir().unwrap();
        let server = album(seconds).await;
        source(&server, mp3(125, tagged), 1).await;
        let (client, mut out) = Client::start(root.path().into(), 48_000, false);
        play_fixture(&client, server.uri(), NORMAL).await;
        listen(&client, &mut out, 4_800).await;
        wait(&client, |s| {
            s.duration_hint == Some(DurationHint::MeasuredMs(3_000))
        })
        .await;
        client.send(Command::Transport(Transport::Pause));
        client.send(Command::RemoteSeek(35_000));
        client.checkpoint().await;
        assert_eq!(client.position_ms(), 2_999, "{}", client.diagnostics());
        client.send(Command::Transport(Transport::Play));
        let last = listen(&client, &mut out, 48).await;
        assert!(
            last.into_iter().all(|n| n == 0.0),
            "advanced into the next song"
        );
        assert!(!client.diagnostics().contains("audio.seek  failed_at_ms"));
        server.verify().await;
    }
}

#[tokio::test]
async fn bad_library_seconds_do_not_stop_a_complete_mp3_or_one_without_a_frame_count() {
    for tagged in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let server = album(91).await;
        source(&server, mp3(125, tagged), 1).await;
        let (client, mut out) = Client::start(root.path().into(), 48_000, false);
        assert_eq!(play_first(&client, &server, &mut out).await, 144_000);
        assert!(
            client.snapshot().error.is_none(),
            "{}",
            client.diagnostics()
        );
        assert!(!client.diagnostics().contains("incomplete_audio"));
    }
}
