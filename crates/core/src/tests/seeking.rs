use super::*;
mod duration;
mod fallback;

async fn tones() -> (tempfile::TempDir, MockServer, Client, Output) {
    sequential_tones(6).await
}

// A six-second response fits in memory. Use 24 seconds when the test
// needs to exercise an actual second HTTP request on an uncached song.
async fn sequential_tones(seconds: u32) -> (tempfile::TempDir, MockServer, Client, Output) {
    let server = fixture(seconds).await;
    let mut audio = wave(440, seconds);
    audio[44 + 3 * 96_000..].copy_from_slice(&wave(880, seconds - 3)[44..]);
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(audio, "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    start_track(server).await
}

pub(super) async fn start_track(
    server: MockServer,
) -> (tempfile::TempDir, MockServer, Client, Output) {
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-seek-key".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    (root, server, client, out)
}

#[tokio::test]
async fn system_controls_only_act_on_the_displayed_occurrence() {
    let (_root, _server, client, _out) = tones().await;
    let first = client.snapshot().track_revision;
    client.send_for_track(first, Command::Transport(Transport::Next));
    client.send_for_track(first, Command::Transport(Transport::Previous));
    client.send_for_track(first, Command::RemoteSeek(2_000));
    client.send_for_track(first, Command::Transport(Transport::Pause));
    client.checkpoint().await;
    let next = client.snapshot();
    assert_eq!(next.current, Some(1));
    assert!(next.playing);
    assert_eq!(client.position_ms(), 0);

    client.send_for_track(next.track_revision, Command::Transport(Transport::Pause));
    client.send_for_track(next.track_revision, Command::RemoteSeek(1_500));
    client.checkpoint().await;
    assert_eq!(client.position_ms(), 1_500);
    assert!(!client.snapshot().playing);
    client.send_for_track(next.track_revision, Command::Transport(Transport::Stop));
    client.checkpoint().await;
    assert_eq!(client.position_ms(), 0);
    assert!(!client.snapshot().playing);
}

#[tokio::test]
async fn system_controls_stop_commits_zero_even_if_the_next_play_fails() {
    let (root, server, original, output) = tones().await;
    let revision = original.snapshot().track_revision;
    original.send_for_track(revision, Command::Transport(Transport::Pause));
    // Even when the slider is already at zero, an unrendered seek still
    // remembers the last heard position for recovery.
    original.send_for_track(revision, Command::RemoteSeek(0));
    original.send_for_track(revision, Command::Transport(Transport::Stop));
    original.checkpoint().await;
    drop(original);
    drop(output);

    let (client, _output) = Client::start(root.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-seek-key".into()),
    }));
    let restored = wait(&client, |s| s.current == Some(0)).await;
    assert!(!restored.playing);
    assert_eq!(client.position_ms(), 0);
    server.reset().await;
    client.send_for_track(restored.track_revision, Command::Transport(Transport::Play));
    wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(client.position_ms(), 0);
}

#[tokio::test]
async fn changing_output_rate_preserves_speed_the_current_song_and_a_paused_seek() {
    let (_root, server, client, mut out) = tones().await;
    client.send(Command::Speed(150));
    client.send(Command::Volume(75));
    client.checkpoint().await;
    let first = wait(&client, |s| s.playing && !s.buffering).await;
    assert_eq!(client.position_ms(), 100);
    // A driver that is already at the right rate must not discard PCM.
    out = client.configure_output(out, 48_000).unwrap();
    assert_eq!(client.snapshot().timeline_revision, first.timeline_revision);
    out = client.configure_output(out, 44_100).unwrap();
    assert_eq!(out.sample_rate(), 44_100);
    assert_eq!(client.position_ms(), 100);
    assert_eq!(client.snapshot().track_revision, first.track_revision);
    let samples = listen(&client, &mut out, 4410).await;
    assert_tone(&samples, 66);
    assert_eq!(client.position_ms(), 250);
    assert_eq!(client.snapshot().volume.percent(), 75);

    client.send(Command::Transport(Transport::Pause));
    client.send(client.snapshot().seek(4_000));
    client.checkpoint().await;
    out = client.configure_output(out, 48_000).unwrap();
    assert!(!client.snapshot().playing);
    assert_eq!(client.position_ms(), 4_000);
    assert_eq!(out.render(480, |_, _, _| {}), 0);
    client.send(Command::Transport(Transport::Play));
    assert_tone(&listen(&client, &mut out, 4800).await, 132);
    client.checkpoint().await;
    assert_eq!(client.position_ms(), 4_150);
    let log = client.diagnostics();
    assert!(log.contains("audio  output_rate_hz  44100"), "{log}");
    assert!(log.contains("audio.seek  rendered_at_ms"), "{log}");
    assert!(!log.contains("stream_failed"), "{log}");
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
}

#[tokio::test]
async fn an_output_rate_change_while_a_seek_is_in_flight_reuses_that_range_request() {
    let server = fixture(30).await;
    let mut audio = wave(440, 30);
    audio[44 + 24 * 96_000..].copy_from_slice(&wave(880, 6)[44..]);
    let full = ResponseTemplate::new(200)
        .insert_header("Accept-Ranges", "bytes")
        .insert_header("ETag", "\"original\"")
        .set_body_raw(audio.clone(), "audio/wav");
    let requested = Arc::new(tokio::sync::Notify::new());
    let signal = requested.clone();
    Mock::given(path("/rest/stream"))
        .and(header_exists("Range"))
        .respond_with(move |req: &wiremock::Request| {
            signal.notify_one();
            range_response(req, &audio, "audio/wav")
                .insert_header("ETag", "\"original\"")
                .set_delay(Duration::from_millis(350))
        })
        .expect(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .respond_with(full)
        .expect(1)
        .with_priority(2)
        .mount(&server)
        .await;
    let (_root, _server, client, out) = start_track(server).await;
    client.send(Command::Transport(Transport::Pause));
    client.send(client.snapshot().seek(25_000));
    client.send(Command::Transport(Transport::Play));
    tokio::time::timeout(Duration::from_secs(5), requested.notified())
        .await
        .unwrap();
    let mut out = client.configure_output(out, 44_100).unwrap();
    assert_eq!(client.position_ms(), 25_000);
    assert_tone(&listen(&client, &mut out, 4410).await, 88);
    assert_eq!(client.position_ms(), 25_100);
    let log = client.diagnostics();
    assert_eq!(
        log.matches("audio  load_position_ms  25000").count(),
        1,
        "{log}"
    );
}

#[tokio::test]
async fn a_silent_device_stall_pauses_and_retries_the_same_seek_on_play() {
    let (_root, _server, client, mut out) = tones().await;
    client.send(Command::Device(DeviceEvent::OutputReady));
    client.send(client.snapshot().seek(4_000));
    client.checkpoint().await;
    // The driver accepted Play but then stopped asking for samples. A
    // ready decoder can only wait for space in the full PCM ring.
    let paused = wait(&client, |s| !s.playing && s.output_stops == 1).await;
    assert!(paused.error.as_deref().unwrap().contains("Audio output"));
    assert_eq!(client.position_ms(), 4_000);
    let log = client.diagnostics();
    assert!(log.contains("audio  output_stalled_at_ms  4000"), "{log}");
    assert!(!log.contains("stream_failed"), "{log}");
    assert!(!log.contains("rendered_at_ms"), "{log}");
    client.send(Command::Transport(Transport::Play));
    client.send(Command::Device(DeviceEvent::OutputReady));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 88);
    assert_eq!(client.position_ms(), 4_100);
    assert!(client.snapshot().error.is_none());
}

#[tokio::test]
async fn playback_notifies_discontinuities_but_never_publishes_clock_ticks() {
    let (_root, _server, client, mut out) = tones().await;
    let first = wait(&client, |s| s.playing && !s.buffering).await;
    let before = client.position_ms();
    for _ in 0..5 {
        listen(&client, &mut out, 480).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(client.position_ms(), before + 50);
    assert_eq!(first.timeline_revision, client.snapshot().timeline_revision);
    client.send(Command::Device(DeviceEvent::OutputUnderruns(23)));
    client.checkpoint().await;
    assert!(client.snapshot().playing);
    assert_eq!(client.snapshot().output_stops, 0);
    assert!(client.diagnostics().contains("audio  output_underruns  23"));
    client.send(Command::Device(DeviceEvent::Interrupted));
    client.send(Command::Device(DeviceEvent::HeadphonesDisconnected));
    client.send(Command::Device(DeviceEvent::InterruptionEnded));
    client.send(Command::Device(DeviceEvent::RouteChanged));
    client.checkpoint().await;
    let paused = client.snapshot();
    assert_eq!(paused.output_stops, 2);
    assert!(!paused.playing && !paused.buffering);
    assert!(paused.timeline_revision > first.timeline_revision);
    client.send(Command::RemoteSeek(4000));
    let seek = wait(&client, |s| s.timeline_revision > paused.timeline_revision).await;
    assert_eq!(client.position_ms(), 4000);
    assert!(!seek.playing && !seek.buffering);
    client.send(Command::Transport(Transport::Play));
    let loading = wait(&client, |s| s.playing && s.buffering).await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    let playing = wait(&client, |s| s.playing && !s.buffering).await;
    assert!(playing.timeline_revision > loading.timeline_revision);
    assert_eq!(playing.output_stops, 2);
    assert_eq!(client.position_ms(), 4100);
    client.send(Command::SignOut);
    assert_eq!(wait(&client, |s| !s.connected).await.output_stops, 2);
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
        .respond_with(move |req: &wiremock::Request| range_response(req, &audio, "audio/wav"))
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
        client.send(client.snapshot().seek(target));
        client.checkpoint().await;
        assert_tone(&listen(&client, &mut out, 4800).await, cycles);
        assert_eq!(client.position_ms(), target + 100);
    }
    client.send(client.snapshot().seek(26_000));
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

pub(super) fn assert_tone(samples: &[f32], expected: usize) {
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
async fn full_original_can_seek_without_reopening_the_stream_but_cannot_follow_the_queue() {
    let server = fixture(6).await;
    let mut first = wave(440, 6);
    first[44 + 3 * 96_000..].copy_from_slice(&wave(880, 3)[44..]);
    for (id, bytes) in [("1", first), ("2", wave(550, 6))] {
        Mock::given(path("/rest/stream"))
            .and(query_param("id", id))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Accept-Ranges", "bytes")
                    .set_body_raw(bytes, "audio/wav"),
            )
            .with_priority(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    let (_root, server, client, mut out) = start_track(server).await;
    client.send(client.snapshot().seek(4_100));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 88);
    client.send(Command::Transport(Transport::Pause));
    client.send(Command::RemoteSeek(500));
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
    assert_eq!(client.position_ms(), 600);
    assert_eq!(
        client
            .diagnostics()
            .matches("audio.seek  buffered_opened_after_ms")
            .count(),
        2
    );
    client.send(Command::Transport(Transport::Next));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 55);
    server.verify().await;
}

#[tokio::test]
async fn seek_diagnostics_survive_a_busy_worker_until_after_the_first_render() {
    let (_root, _server, client, mut out) = sequential_tones(24).await;
    let (started, seeking) = tokio::sync::oneshot::channel();
    let (resume, blocked) = std::sync::mpsc::channel();
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(move |worker| {
                worker.seek(4_100, true);
                started.send(()).unwrap();
                // Let the decoder and device finish the jump while the
                // worker still has the stream-opening events in its inbox.
                blocked.recv_timeout(Duration::from_secs(15)).unwrap();
            }),
        ))
        .unwrap();
    seeking.await.unwrap();
    let samples = listen(&client, &mut out, 4_800).await;
    resume.send(()).unwrap();
    assert_tone(&samples, 88);
    client.checkpoint().await;
    let log = client.diagnostics();
    for event in [
        "audio.start  sequential_opened_after_ms",
        "audio.start  rendered_after_ms",
        "audio.seek  sequential_opened_after_ms",
        "audio.seek  rendered_at_ms",
    ] {
        assert_eq!(log.matches(event).count(), 1, "{event}\n{log}");
    }
}

#[tokio::test]
async fn a_short_rewind_and_remote_seek_reuse_the_end_of_a_large_original() {
    let server = fixture(30).await;
    let mut audio = wave(440, 30);
    audio[44 + 29 * 96_000..].copy_from_slice(&wave(880, 1)[44..]);
    let full = ResponseTemplate::new(200)
        .insert_header("Accept-Ranges", "bytes")
        .insert_header("ETag", "\"same\"")
        .set_body_raw(audio.clone(), "audio/wav");
    Mock::given(path("/rest/stream"))
        .and(header_exists("Range"))
        .respond_with(move |req: &wiremock::Request| {
            assert_eq!(req.headers["if-range"], "\"same\"");
            range_response(req, &audio, "audio/wav").insert_header("ETag", "\"same\"")
        })
        .expect(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .respond_with(full)
        .expect(1)
        .with_priority(2)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    client.send(client.snapshot().seek(28_000));
    client.checkpoint().await;
    let tail = listen(&client, &mut out, 81_600).await;
    assert_tone(&tail[..4_800], 44);
    assert_tone(&tail[76_800..], 88);
    client.send(client.snapshot().seek(28_300));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
    assert_eq!(client.position_ms(), 28_400);
    client.send(Command::RemoteSeek(29_200));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 88);
    assert_eq!(client.position_ms(), 29_300);
    let log = client.diagnostics();
    assert_eq!(log.matches("window_reused_bytes").count(), 2, "{log}");
    assert_eq!(
        log.matches("audio.seek  range_received_after_ms").count(),
        1,
        "{log}"
    );
    server.verify().await;
}

#[tokio::test]
async fn a_shuffle_rejects_old_queue_taps_but_keeps_seeks_on_the_current_song() {
    let (_root, _server, client, mut out) = tones().await;
    let before = client.snapshot();
    let old_queue = TrackRow::new(&before.queue, 1);
    client.send(Command::Transport(Transport::Shuffle));
    client.send(Command::PlayQueue(old_queue));
    client.send(before.seek(4_000));
    client.checkpoint().await;
    let shuffled = client.snapshot();
    assert!(shuffled.shuffled);
    assert_eq!(shuffled.track_revision, before.track_revision);
    assert_eq!(shuffled.current, Some(0));
    assert_tone(&listen(&client, &mut out, 4_800).await, 88);
    assert_eq!(client.position_ms(), 4_100);

    client.send(Command::PlayQueue(TrackRow::new(&shuffled.queue, 1)));
    client.checkpoint().await;
    let next = client.snapshot();
    assert_ne!(next.track_revision, before.track_revision);
    assert_eq!(next.current, Some(1));
    assert_eq!(client.position_ms(), 0);
    client.send(Command::CloseAlbum);
    client.send(Command::PlayTrack(TrackRow::new(&before.tracks, 0)));
    client.send(Command::Enqueue(TrackRow::new(&before.tracks, 0)));
    client.checkpoint().await;
    assert_eq!(client.snapshot().track_revision, next.track_revision);
    assert!(Arc::ptr_eq(&client.snapshot().queue, &next.queue));
}

async fn render_queue_end(client: &Client, out: &mut Output, latency: Duration) -> Instant {
    client.send(Command::Transport(Transport::Next));
    let last = wait(client, |s| s.current == Some(1)).await;
    client.send(last.seek(990));
    client.checkpoint().await;
    let start = Instant::now();
    loop {
        let before = Instant::now();
        let n = out.render_with_latency(1_024, latency, |_, _, _| {});
        if n != 0 {
            assert_eq!(n, 480);
            return before;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(3)).await;
    }
}

#[tokio::test]
async fn the_last_song_keeps_output_alive_until_its_final_period_can_play() {
    let (_root, _server, client, mut out) = start_track(fixture(1).await).await;
    let latency = Duration::from_millis(190);
    let last_block = render_queue_end(&client, &mut out, latency).await;
    // No further callback is required to reach the paused state.
    let stopped = wait(&client, |s| !s.playing).await;
    assert!(last_block.elapsed() >= latency + Duration::from_millis(10));
    assert_eq!(stopped.current, Some(1));
    assert_eq!(client.position_ms(), 0);
    client.send(Command::Transport(Transport::Play));
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
}

#[tokio::test]
async fn a_wireless_route_can_report_latency_outside_the_render_callback() {
    let (_root, _server, client, mut out) = start_track(fixture(1).await).await;
    client.send(Command::Device(DeviceEvent::OutputLatency(210)));
    let end = render_queue_end(&client, &mut out, Duration::ZERO).await;
    wait(&client, |s| !s.playing).await;
    assert!(end.elapsed() >= Duration::from_millis(230));
    assert!(
        client
            .diagnostics()
            .contains("audio  output_latency_ms  210")
    );
    assert_eq!(client.position_ms(), 0);
}

#[tokio::test]
async fn sign_out_at_the_last_sample_never_restores_a_seek_past_the_end() {
    restore_at_the_last_sample(false).await;
}

#[tokio::test]
async fn pausing_on_the_last_rendered_block_retires_the_seek_before_saving() {
    restore_at_the_last_sample(true).await;
}

async fn restore_at_the_last_sample(pause: bool) {
    let (_root, server, client, mut out) = start_track(fixture(1).await).await;
    render_queue_end(&client, &mut out, Duration::from_millis(150)).await;
    if pause {
        // The Pause command can run before the next clock observation.
        client.send(Command::Transport(Transport::Pause));
    }
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-seek-key".into()),
    }));
    let restored = wait(&client, |s| s.current == Some(1)).await;
    assert!(!restored.playing);
    assert_eq!(client.position_ms(), 0);
    assert!(
        client
            .diagnostics()
            .contains("audio.seek  rendered_at_ms  1000")
    );
    client.send(Command::Transport(Transport::Play));
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
}

#[tokio::test]
async fn a_seek_supersedes_the_final_output_deadline() {
    let (_root, _server, client, mut out) = start_track(fixture(1).await).await;
    let end = render_queue_end(&client, &mut out, Duration::from_millis(200)).await;
    // Process the end marker before jumping back into the last track.
    client.checkpoint().await;
    client.send(client.snapshot().seek(350));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
    assert_eq!(client.position_ms(), 450);
    tokio::time::sleep(Duration::from_millis(300).saturating_sub(end.elapsed())).await;
    client.checkpoint().await;
    assert!(client.snapshot().playing);
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
    assert_eq!(client.position_ms(), 550);
}

#[tokio::test]
async fn repeat_one_reuses_the_complete_song_but_retires_previous_seek_targets() {
    let server = fixture(1).await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(440, 1), "audio/wav"))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    client.send(Command::Transport(Transport::Repeat));
    client.send(Command::Transport(Transport::Repeat));
    client.checkpoint().await;
    let old = client.snapshot();
    assert_eq!(old.repeat, Repeat::One);
    client.send(old.seek(950));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 2_400).await, 22);
    let new = wait(&client, |s| s.track_revision > old.track_revision).await;
    assert_eq!(new.current, old.current);
    client.send(old.seek(720));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
    assert_eq!(client.position_ms(), 100);
    server.verify().await;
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
    let (_root, server, client, mut out) = start_track(server).await;

    let first = client.snapshot();
    assert!(first.can_skip_next && !first.can_skip_back);
    client.send(Command::Transport(Transport::Next));
    client.send(first.seek(3500));
    client.checkpoint().await;
    let second = client.snapshot();
    assert_ne!(second.track_revision, first.track_revision);
    assert!(!second.can_skip_next && second.can_skip_back);
    assert_eq!(client.position_ms(), 0);
    assert!(client.diagnostics().contains("track_changed_ms  3500"));
    client.send(second.seek(4000));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    assert_eq!(client.position_ms(), 4100);

    // The button and remote still restart the current song after three seconds.
    let before = server.received_requests().await.unwrap().len();
    client.send(Command::Transport(Transport::Previous));
    client.checkpoint().await;
    assert_eq!(client.snapshot().current, Some(1));
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    assert_eq!(client.position_ms(), 100);
    assert_eq!(server.received_requests().await.unwrap().len(), before);

    client.send(client.snapshot().seek(4000));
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
    client.send(Command::Transport(Transport::Repeat));
    let wrapping = wait(&client, |s| s.repeat == Repeat::All).await;
    assert!(wrapping.can_skip_back && wrapping.can_skip_next);
    client.send(Command::Transport(Transport::Repeat));
    let single = wait(&client, |s| s.repeat == Repeat::One).await;
    assert!(!single.can_skip_back && single.can_skip_next);
}

#[tokio::test]
async fn a_backward_seek_moves_the_sound_and_the_clock_together() {
    let (_root, server, client, mut out) = tones().await;
    for (rate, target, cycles) in [(150, 4250, 132), (75, 750, 33), (100, 0, 44)] {
        client.send(Command::Speed(rate));
        client.send(client.snapshot().seek(target));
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
    // A complete original is independent of proxy support for Range.
    assert_eq!(
        log.matches("audio.seek  buffered_opened_after_ms").count(),
        3,
        "{log}"
    );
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
}

#[tokio::test]
async fn paused_scrubbing_opens_only_the_last_position_on_play() {
    let (_root, server, client, mut out) = sequential_tones(24).await;
    client.send(Command::Transport(Transport::Pause));
    for target in [4700, 250, 3400] {
        client.send(client.snapshot().seek(target));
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
    let (_root, server, client, mut out) = sequential_tones(24).await;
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
    client.send(client.snapshot().seek(4200));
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
    let (_root, server, client, _out) = sequential_tones(24).await;
    let heard = client.position_ms();
    server.reset().await;
    Mock::given(path("/rest/stream"))
        .and(query_param("format", "raw"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(440, 2), "audio/wav"))
        .expect(1)
        .mount(&server)
        .await;
    client.send(client.snapshot().seek(25_500));
    wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(client.position_ms(), heard);
    let log = client.diagnostics();
    assert!(log.contains("audio.seek  clamped_ms  23999"), "{log}");
    assert!(log.contains("audio.seek  failed_at_ms  23999"), "{log}");
    assert!(
        log.contains(&format!("audio.seek  restored_ms  {heard}")),
        "{log}"
    );
    assert!(log.contains("audio  position_unavailable"), "{log}");
    assert!(!log.contains("rendered_at_ms"), "{log}");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

async fn seek_on_unindexed_mp3(
    accept_ranges: bool,
) -> (tempfile::TempDir, MockServer, Client, Output) {
    // The server reports 60 seconds for this two-minute song. It cannot
    // fit in the 2 MiB window. The player must discover the longer timeline
    // before the listener has to play through those first 60 seconds.
    let server = fixture(1).await;
    let mut audio = Vec::new();
    for frame in 0..5_000 {
        let (index, size) = if frame == 0 { (14, 960) } else { (10, 480) };
        audio.extend_from_slice(&[0xff, 0xfb, index << 4 | 4, 0]);
        audio.resize(audio.len() + size - 4, 0);
    }
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{"song":[
                {"id":"1","title":"Check","suffix":"mp3","duration":60},
                {"id":"2","title":"Next","suffix":"wav","duration":1}
            ]}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "1"))
        .respond_with(move |req: &wiremock::Request| {
            if req.headers.contains_key("Range") {
                assert!(accept_ranges);
                assert_eq!(req.headers["if-range"], "\"same\"");
                range_response(req, &audio, "audio/mpeg").insert_header("ETag", "\"same\"")
            } else if !accept_ranges {
                ResponseTemplate::new(200).set_body_raw(audio.clone(), "audio/mpeg")
            } else {
                ResponseTemplate::new(200)
                    .insert_header("Accept-Ranges", "bytes")
                    .insert_header("ETag", "\"same\"")
                    .set_body_raw(audio.clone(), "audio/mpeg")
            }
        })
        .with_priority(1)
        .mount(&server)
        .await;
    let root = tempfile::tempdir().unwrap();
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
    let snapshot = wait(&client, |s| s.duration() == 120).await;
    assert_eq!(snapshot.tracks[0].duration, 60);
    assert!(client.diagnostics().contains("estimated_seconds  120"));
    assert_eq!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|req| req.url.path() == "/rest/stream")
            .count(),
        1
    );
    client.send(Command::RemoteSeek(119_500));
    client.checkpoint().await;
    listen(&client, &mut out, 4_800).await;
    assert_eq!(client.position_ms(), 119_600);
    let log = client.diagnostics();
    assert!(!log.contains("clamped_ms"), "{log}");
    (root, server, client, out)
}

#[tokio::test]
async fn a_sequential_mp3_can_correct_a_short_timeline_without_advertising_byte_seeks() {
    let (_root, server, client, _out) = seek_on_unindexed_mp3(false).await;
    let log = client.diagnostics();
    assert!(!log.contains("indexed_from_ms"), "{log}");
    assert!(
        log.contains("audio.seek  sequential_opened_after_ms"),
        "{log}"
    );
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|req| !req.headers.contains_key("Range"))
    );
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path() == "/rest/stream")
            .count(),
        2
    );
}

#[tokio::test]
async fn a_large_unindexed_mp3_can_seek_beyond_the_servers_first_frame_guess() {
    let (_root, server, client, _out) = seek_on_unindexed_mp3(true).await;
    let log = client.diagnostics();
    assert!(log.contains("indexed_from_ms"), "{log}");
    assert!(!log.contains("same"));
    let requests = server.received_requests().await.unwrap();
    let header = requests
        .iter()
        .find_map(|r| r.headers.get("Range"))
        .unwrap();
    let offset: u64 = header
        .to_str()
        .unwrap()
        .trim_start_matches("bytes=")
        .trim_end_matches('-')
        .parse()
        .unwrap();
    assert!(offset > 30_000);
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("local-fixture".into()),
    }));
    let restored = wait(&client, |s| s.current == Some(0)).await;
    assert_eq!(restored.duration(), 120);
    assert_eq!(client.position_ms(), 119_600);
    client.send(Command::Transport(Transport::Next));
    let next = wait(&client, |s| s.current == Some(1)).await;
    assert_eq!(next.duration(), 1);
    assert_eq!(next.duration_hint, None);
}

#[tokio::test]
async fn a_paused_seek_survives_relaunch_and_can_still_restore_the_last_heard_frame() {
    let (root, server, original, old_output) = tones().await;
    let heard = original.position_ms();
    original.send(Command::Transport(Transport::Pause));
    original.send(Command::RemoteSeek(2_300));
    original.send(original.snapshot().seek(5_800));
    original.checkpoint().await;
    assert_eq!(original.position_ms(), 5_800);
    drop(original);
    drop(old_output);

    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-seek-key".into()),
    }));
    let restored = wait(&client, |s| s.current == Some(0)).await;
    assert!(!restored.playing);
    assert_eq!(client.position_ms(), 5_800);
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

    // The server can only serve the opening part when the app resumes.
    server.reset().await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(440, 3), "audio/wav"))
        .expect(2)
        .mount(&server)
        .await;
    client.send(Command::Transport(Transport::Play));
    wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(client.position_ms(), heard);
    assert!(client.diagnostics().contains("failed_at_ms  5800"));
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);
    assert_eq!(client.position_ms(), heard + 100);
    server.verify().await;
}
