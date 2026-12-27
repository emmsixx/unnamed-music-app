use super::{
    seeking::{assert_tone, start_track},
    *,
};

/// Two songs of one album, then one of another. One second each.
async fn play_mix(first: usize) -> (tempfile::TempDir, MockServer, Client, Output) {
    let server = fixture(1).await;
    let song = |id: &str, album: &str| json!({"id":id,"albumId":album,"suffix":"wav","duration":1});
    Mock::given(path("/rest/getPlaylist"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","playlist":{"id":"mix","name":"Mix","songCount":3,
                "entry":[song("1", "x"), song("2", "x"), song("3", "y")]}}
        })))
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylists"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","playlists":{"playlist":[{"id":"mix","name":"Mix"}]}}
        })))
        .mount(&server)
        .await;
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("fixture".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::RefreshPlaylists);
    wait(&client, |s| !s.playlists.items.is_empty()).await;
    client.send(Command::OpenPlaylist("mix".into()));
    let list = wait(&client, |s| s.playlists.tracks.len() == 3).await;
    let row = TrackRow::new(&list.playlists.tracks, first);
    client.send(Command::PlayPlaylist(row));
    listen(&client, &mut out, 4_800).await;
    (root, server, client, out)
}

async fn opened(server: &MockServer) -> usize {
    let requests = server.received_requests().await.unwrap();
    requests
        .iter()
        .filter(|r| r.url.path() == "/rest/stream")
        .count()
}

async fn listen_to_end(client: &Client, out: &mut Output, frames: usize) {
    listen(client, out, frames).await;
    // The decoder can enqueue the end marker after the last sample fills a
    // callback. Keep the device running until it sees the marker or the
    // worker has already advanced to a new, unrendered song.
    let until = Instant::now() + Duration::from_secs(5);
    while !client.engine.finished() && client.engine.rendered_position_ms().is_some() {
        assert!(
            Instant::now() < until,
            "Missing end marker\n{}",
            client.diagnostics()
        );
        assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

#[tokio::test]
async fn the_deadline_pauses_once_and_leaves_the_position() {
    let (_root, _server, client, mut out) = start_track(fixture(3).await).await;
    client.send(Command::Sleep(Some(Sleep::after(15))));
    let set = wait(&client, |s| s.sleep.is_some()).await;
    let left = set.sleep.unwrap().remaining().unwrap();
    assert!((890..=900).contains(&left.as_secs()));
    let soon = std::time::SystemTime::now() + Duration::from_millis(120);
    client.send(Command::Sleep(Some(Sleep::At(soon))));
    let slept = wait(&client, |s| !s.playing).await;
    assert!(slept.sleep.is_none() && std::time::SystemTime::now() >= soon);
    assert_eq!((slept.current, client.position_ms()), (Some(0), 100));
    client.send(Command::Transport(Transport::Play));
    assert_tone(&listen(&client, &mut out, 4_800).await, 44);

    // Nothing to pause any more, so it only goes away.
    client.send(Command::Transport(Transport::Pause));
    client.send(Command::Sleep(Some(
        Sleep::At(std::time::SystemTime::now()),
    )));
    client.checkpoint().await;
    let idle = wait(&client, |s| s.sleep.is_none()).await;
    assert!(!idle.playing);
    client.send(Command::Sleep(Some(Sleep::EndOfAlbum)));
    client.send(Command::SignOut);
    assert!(wait(&client, |s| !s.connected).await.sleep.is_none());
}

#[tokio::test]
async fn the_end_of_a_song_waits_on_the_next_one_without_opening_it() {
    let (_root, server, client, mut out) = play_mix(0).await;
    client.send(Command::Sleep(Some(Sleep::EndOfSong)));
    // All of it is heard, including the last sample.
    listen_to_end(&client, &mut out, 43_200).await;
    let slept = wait(&client, |s| !s.playing).await;
    assert_eq!((slept.current, client.position_ms()), (Some(1), 0));
    assert!(slept.sleep.is_none());
    assert_eq!(opened(&server).await, 1);
    client.send(Command::Transport(Transport::Play));
    listen_to_end(&client, &mut out, 48_000).await;
    // It was only for one song.
    assert_eq!(wait(&client, |s| s.current == Some(2)).await.sleep, None);
    assert!(client.snapshot().playing);
}

#[tokio::test]
async fn an_album_ends_at_another_album_the_queue_or_a_repeat() {
    for (first, repeats, heard, stopped) in [(0, 0, 2, 2), (2, 0, 1, 2), (2, 1, 1, 0), (1, 2, 1, 1)]
    {
        let (_root, server, client, mut out) = play_mix(first).await;
        for _ in 0..repeats {
            client.send(Command::Transport(Transport::Repeat));
        }
        client.send(Command::Sleep(Some(Sleep::EndOfAlbum)));
        client.checkpoint().await;
        listen_to_end(&client, &mut out, heard * 48_000 - 4_800).await;
        let slept = wait(&client, |s| !s.playing).await;
        assert_eq!(slept.current, Some(stopped), "from {first}");
        assert_eq!(client.position_ms(), 0);
        assert!(slept.sleep.is_none());
        assert_eq!(opened(&server).await, heard);
    }
}

#[tokio::test]
async fn controls_still_work_while_the_last_buffer_plays() {
    let press = Command::Transport;
    // The command, whether it plays on and whether the timer stays.
    for (command, playing, stays) in [
        (press(Transport::Play), true, false),
        (press(Transport::Pause), false, false),
        // A skip is for the listener. The timer is for the next song.
        (press(Transport::Next), true, true),
        (
            Command::Device(DeviceEvent::HeadphonesDisconnected),
            false,
            false,
        ),
        (press(Transport::Stop), false, false),
    ] {
        let (_root, _server, client, mut out) = play_mix(0).await;
        client.send(Command::Device(DeviceEvent::OutputLatency(2_000)));
        client.send(Command::Sleep(Some(Sleep::EndOfSong)));
        let before = client.snapshot().track_revision;
        listen_to_end(&client, &mut out, 43_200).await;
        client.checkpoint().await;
        let tail = client.snapshot();
        assert!(tail.playing && tail.track_revision == before);
        client.send(command);
        let next = wait(&client, |s| s.current == Some(1)).await;
        assert_eq!(client.position_ms(), 0);
        assert_eq!((next.playing, next.sleep.is_some()), (playing, stays));
    }
}
