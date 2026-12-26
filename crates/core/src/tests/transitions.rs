use super::{
    seeking::{assert_tone, start_track},
    *,
};

async fn streams(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|request| request.url.path() == "/rest/stream")
        .map(|request| {
            request
                .url
                .query_pairs()
                .find(|(key, _)| key == "id")
                .unwrap()
                .1
                .into_owned()
        })
        .collect()
}

#[tokio::test]
async fn delayed_buffering_notice_leaves_the_clock_and_transport_immediate() {
    let server = fixture(3).await;
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "2"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(900))
                .set_body_raw(wave(660, 3), "audio/wav"),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    // The first song was drained faster than a device would.
    let before = client.engine.underruns();
    client.send(Command::Transport(Transport::Next));
    let opened = wait(&client, |s| s.current == Some(1) && s.buffering).await;
    assert!(!opened.show_buffering && !opened.can_skip_next && opened.can_skip_back);
    let visible = wait(&client, |s| s.show_buffering).await;
    assert!(visible.playing && visible.buffering);
    assert_eq!(visible.timeline_revision, opened.timeline_revision);
    assert_eq!(client.position_ms(), 0);
    // Play at device speed. Draining faster can outrun the decoder on a busy
    // machine, and a dropout changes the timeline as well.
    let period = Duration::from_millis(10);
    let samples = listen_with_period(&client, &mut out, 4800, 480, period).await;
    assert_tone(&samples, 66);
    let audible = wait(&client, |s| !s.buffering).await;
    assert!(!audible.show_buffering);
    assert_eq!(
        client.engine.underruns(),
        before,
        "{}",
        client.diagnostics()
    );
    // Resuming the raw clock is the only timeline change during the wait.
    assert_eq!(audible.timeline_revision, opened.timeline_revision + 1);
    assert_eq!(client.position_ms(), 100);
    assert_eq!(streams(&server).await, ["1", "2"]);
}

// Stop pulling with 50 ms left in the PCM ring. The decoder has room to
// finish, but the next track cannot own the clock or device yet.
async fn leave_tail(server: &MockServer, client: &Client, out: &mut Output) {
    assert_eq!(streams(server).await, ["1"]);
    listen(client, out, 40_800).await;
    let deadline = Instant::now() + Duration::from_secs(3);
    while streams(server).await.len() < 2 {
        assert!(
            Instant::now() < deadline,
            "opening waited for the last sample"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(streams(server).await, ["1", "2"]);
    assert_eq!(client.snapshot().current, Some(0));
    assert_eq!(client.position_ms(), 950);
}

#[tokio::test]
async fn opening_overlaps_only_the_rendered_tail_and_keeps_the_last_sample() {
    let server = fixture(1).await;
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(660, 1), "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    let initial = client.snapshot();
    leave_tail(&server, &client, &mut out).await;
    assert_eq!(client.snapshot().track_revision, initial.track_revision);
    assert_tone(&listen(&client, &mut out, 2400).await, 22);
    wait(&client, |s| s.current == Some(1)).await;
    assert_tone(&listen(&client, &mut out, 4800).await, 66);
    assert_eq!(client.position_ms(), 100);
    assert_eq!(streams(&server).await, ["1", "2"]);
}

#[tokio::test]
async fn an_early_error_cannot_interrupt_the_outgoing_track_or_gain_a_retry() {
    let server = fixture(1).await;
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "2"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    leave_tail(&server, &client, &mut out).await;
    // Even the opening retry belongs to playback of the selected song.
    tokio::time::sleep(Duration::from_millis(180)).await;
    assert_eq!(streams(&server).await, ["1", "2"]);
    assert_tone(&listen(&client, &mut out, 2400).await, 22);
    let failed = wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(failed.current, Some(1));
    assert_eq!(streams(&server).await, ["1", "2", "2"]);
    assert_eq!(client.position_ms(), 0);
}

#[tokio::test]
async fn pause_seek_and_shuffle_cancel_the_opening_even_if_next_is_unchanged() {
    for command in [
        Command::Transport(Transport::Pause),
        Command::RemoteSeek(0),
        Command::Transport(Transport::Shuffle),
    ] {
        let server = fixture(1).await;
        Mock::given(path("/rest/stream"))
            .and(query_param("id", "2"))
            .respond_with(ResponseTemplate::new(401))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server)
            .await;
        let (_root, server, client, mut out) = start_track(server).await;
        leave_tail(&server, &client, &mut out).await;
        client.send(command);
        client.send(Command::Transport(Transport::Next));
        wait(&client, |s| s.current == Some(1)).await;
        assert_tone(&listen(&client, &mut out, 4800).await, 44);
        assert_eq!(streams(&server).await, ["1", "2", "2"]);
    }
}

#[tokio::test]
async fn repeat_one_never_opens_the_following_song() {
    let (_root, server, client, mut out) = start_track(fixture(1).await).await;
    let initial = client.snapshot();
    client.send(Command::Transport(Transport::Repeat));
    client.send(Command::Transport(Transport::Repeat));
    wait(&client, |s| s.repeat == Repeat::One).await;
    listen(&client, &mut out, 43_200).await;
    wait(&client, |s| s.track_revision > initial.track_revision).await;
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    assert_eq!(streams(&server).await, ["1"]);
}

#[tokio::test]
async fn startup_timings_separate_slow_headers_from_first_render_and_seeking() {
    let server = fixture(3).await;
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(wave(440, 3), "audio/wav")
                .set_delay(Duration::from_millis(2200)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, _server, client, mut output) = start_track(server).await;
    client.checkpoint().await;
    let log = client.diagnostics();
    let elapsed = |event: &str| {
        let marker = format!("audio.start  {event}  ");
        let values: Vec<u64> = log
            .lines()
            .filter_map(|line| line.split_once(&marker))
            .map(|(_, value)| value.parse().unwrap())
            .collect();
        assert_eq!(values.len(), 1, "Missing or repeated {event}\n{log}");
        values[0]
    };
    assert!(elapsed("waiting_for_stream_ms") >= 2000);
    let headers = elapsed("sequential_opened_after_ms");
    assert!(headers >= 2100);
    assert!(elapsed("rendered_after_ms") >= headers);
    assert!(!log.contains("audio.seek"));
    let before = client.snapshot().timeline_revision;
    client.send(Command::RemoteSeek(1200));
    wait(&client, |s| s.timeline_revision > before && s.playing).await;
    client.checkpoint().await;
    listen(&client, &mut output, 4800).await;
    client.checkpoint().await;
    let after = client.diagnostics();
    assert_eq!(after.matches("audio.start  rendered_after_ms").count(), 1);
    assert!(after.contains("audio.seek  rendered_at_ms"));
    assert!(!after.contains("private-seek-key"));
}

#[tokio::test]
async fn a_full_ring_waits_for_the_device_and_pause_cancels_startup_timing() {
    let (_root, _server, client, mut output) = start_track(fixture(3).await).await;
    client.checkpoint().await;
    client.send(Command::Transport(Transport::Next));
    wait(&client, |s| {
        s.current == Some(1) && client.diagnostics().contains("audio.start  waiting_")
    })
    .await;
    let log = client.diagnostics();
    assert!(log.contains("audio.start  waiting_for_device_ms"), "{log}");
    assert_eq!(log.matches("audio.start  rendered_after_ms").count(), 1);
    client.send(Command::Transport(Transport::Pause));
    wait(&client, |s| !s.playing).await;
    client.send(Command::Transport(Transport::Play));
    wait(&client, |s| s.playing).await;
    assert_tone(&listen(&client, &mut output, 4800).await, 44);
    client.checkpoint().await;
    let after = client.diagnostics();
    assert_eq!(after.matches("audio.start  waiting_").count(), 1);
    assert_eq!(after.matches("audio.start  rendered_after_ms").count(), 1);
    assert!(!after.contains("audio.seek"), "{after}");
}
