use super::*;

fn page(albums: std::ops::Range<usize>, songs: std::ops::Range<usize>) -> ResponseTemplate {
    let albums = albums.map(|i| json!({
        "id":format!("album-{i}"),"name":format!("Release {i}"),"coverArt":format!("sleeve-{i}")
    })).collect::<Vec<_>>();
    let tracks = songs
        .map(|i| {
            json!({
                "id":format!("song-{i}"),"title":format!("Song {i}"),"albumId":format!("album-{i}"),
                "suffix":"wav","duration":3
            })
        })
        .collect::<Vec<_>>();
    ResponseTemplate::new(200).set_body_json(json!({
        "subsonic-response":{"status":"ok","searchResult3":{"album":albums,"song":tracks}}
    }))
}

async fn setup(client: &Client) -> (MockServer, Arc<Snapshot>) {
    let server = fixture(3).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Q"))
        .respond_with(page(0..0, 0..0))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "\"Q\""))
        .and(query_param("albumCount", "60"))
        .and(query_param("songCount", "60"))
        .respond_with(page(0..60, 0..60))
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("test".into()),
    }));
    wait(client, |s| !s.albums.is_empty() && !s.busy).await;
    client.send(Command::Library("Q".into()));
    let s = wait(client, |s| s.query == "Q" && !s.busy).await;
    assert!(s.more && s.more_songs);
    assert_eq!((s.albums.len(), s.results.len()), (60, 60));
    (server, s)
}

#[tokio::test]
async fn browsing_another_tab_keeps_the_album_and_allows_both_kinds_of_pages() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    let (server, _) = setup(&client).await;
    client.send(Command::Album("album-5".into()));
    let open = wait(&client, |s| s.tracks.len() == 2).await;

    // Clearing Discover while Library owns the detail must not pop it.
    client.send(Command::Discover {
        query: String::new(),
        by_artist: false,
    });
    client.checkpoint().await;
    assert_eq!(client.snapshot().detail, open.detail);

    for (offset, reply, command) in [
        ("songOffset", page(0..0, 60..62), Command::MoreSongs),
        ("albumOffset", page(60..62, 0..0), Command::More),
    ] {
        Mock::given(path("/rest/search3"))
            .and(query_param(offset, "60"))
            .respond_with(reply.set_delay(Duration::from_millis(120)))
            .expect(1)
            .mount(&server)
            .await;
        client.send(command);
        let loading = wait(&client, |s| s.library_busy).await;
        assert!(!loading.busy && Arc::ptr_eq(&loading.tracks, &open.tracks));
        let loaded = wait(&client, |s| {
            if offset == "songOffset" {
                s.results.len() == 62
            } else {
                s.albums.len() == 62
            }
        })
        .await;
        assert!(!loaded.library_busy);
        assert_eq!(loaded.detail, open.detail);
        assert!(Arc::ptr_eq(&loaded.tracks, &open.tracks));
    }
    client.send(Command::Library(String::new()));
    let recent = wait(&client, |s| s.query.is_empty() && !s.library_busy).await;
    assert_eq!(recent.detail, open.detail);
    assert!(Arc::ptr_eq(&recent.tracks, &open.tracks));
    client.send(Command::CloseAlbum);
    let back = wait(&client, |s| s.detail.is_none() && !s.busy).await;
    assert!(back.tracks.is_empty());
    assert_eq!(back.albums[0].id, "album");
}

#[tokio::test]
async fn playback_uses_the_tapped_list_when_search_and_album_are_both_open() {
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    let (_server, _) = setup(&client).await;
    client.send(Command::Album("album-5".into()));
    let open = wait(&client, |s| s.tracks.len() == 2).await;
    // The songs added below must not hold back the next choice.
    client.send(Command::AskReplace(false));
    // Both lists have an index 1. The album belongs to a different tab.
    let search = TrackRow::new(&open.results, 1);
    let album = TrackRow::new(&open.tracks, 1);
    client.send(Command::PlayTrack(search.clone()));
    client.send(Command::Enqueue(TrackRow::new(&open.results, 59)));
    client.send(Command::Enqueue(album.clone()));
    client.checkpoint().await;
    let playing = client.snapshot();
    assert_eq!(playing.current, Some(1));
    assert_eq!(playing.queue.len(), 62);
    assert_eq!(playing.queue[1].id, "song-1");
    assert_eq!(playing.queue[60].id, "song-59");
    assert_eq!(playing.queue[61].id, "2");
    assert_eq!(playing.detail, open.detail);
    listen(&client, &mut out, 480).await;

    // An old search result must not be redirected to the album or the
    // playback queue after its originating list has gone away.
    client.send(Command::Library(String::new()));
    wait(&client, |s| s.results.is_empty() && !s.library_busy).await;
    client.send(Command::PlayTrack(album.clone()));
    client.send(Command::PlayTrack(search.clone()));
    client.send(Command::Enqueue(search));
    client.checkpoint().await;
    let from_album = client.snapshot();
    assert_eq!(from_album.queue.len(), 2);
    assert_eq!(from_album.current, Some(1));
    assert_eq!(from_album.queue[1].id, "2");
    client.send(Command::CloseAlbum);
    client.send(Command::PlayTrack(album.clone()));
    client.send(Command::Enqueue(album));
    client.checkpoint().await;
    let closed = client.snapshot();
    assert_eq!(closed.track_revision, from_album.track_revision);
    assert!(Arc::ptr_eq(&closed.queue, &from_album.queue));
}

#[tokio::test]
async fn independent_pages_preserve_playback_retry_and_server_offsets() {
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    let (server, first) = setup(&client).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "\"Q\""))
        .and(query_param("albumCount", "0"))
        .and(query_param("songOffset", "60"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    for (kind, offset, reply) in [
        ("album", "60", page(59..63, 0..0)),
        // Slow enough that the second tap below still finds it loading.
        (
            "song",
            "60",
            page(0..0, 59..119).set_delay(Duration::from_millis(200)),
        ),
        ("song", "120", page(0..0, 119..124)),
    ] {
        let (other, offset_name) = if kind == "album" {
            ("songCount", "albumOffset")
        } else {
            ("albumCount", "songOffset")
        };
        Mock::given(path("/rest/search3"))
            .and(query_param("query", "\"Q\""))
            .and(query_param(other, "0"))
            .and(query_param(offset_name, offset))
            .respond_with(reply)
            .expect(1)
            .mount(&server)
            .await;
    }

    client.send(Command::PlayTrack(TrackRow::new(&first.results, 3)));
    listen(&client, &mut out, 2400).await;
    let playing = client.snapshot();
    assert_eq!(playing.queue.len(), 60);
    let position = client.position_ms();
    client.send(Command::MoreSongs);
    let failure = wait(&client, |s| s.more_songs_error.is_some()).await;
    assert!(failure.more_songs && failure.more_error.is_none());
    assert!(Arc::ptr_eq(&first.results, &failure.results));
    client.send(Command::More);
    let albums = wait(&client, |s| s.albums.len() == 63).await;
    assert!(!albums.more && albums.more_songs_error.is_some());
    assert!(Arc::ptr_eq(&first.results, &albums.results));
    client.send(Command::MoreSongs);
    client.send(Command::MoreSongs);
    let middle = wait(&client, |s| s.results.len() == 119).await;
    assert!(middle.more_songs && middle.more_songs_error.is_none());
    assert_eq!(middle.results[61].cover_art.as_deref(), Some("sleeve-61"));
    client.send(Command::MoreSongs);
    let last = wait(&client, |s| s.results.len() == 124).await;
    assert!(!last.more && !last.more_songs && !last.busy);
    assert!(Arc::ptr_eq(&albums.albums, &last.albums));
    assert!(
        last.results
            .iter()
            .enumerate()
            .all(|(i, t)| t.id == format!("song-{i}"))
    );
    assert!(last.playing && Arc::ptr_eq(&playing.queue, &last.queue));
    assert_eq!(playing.track_revision, last.track_revision);
    assert_eq!(position, client.position_ms());
    listen(&client, &mut out, 480).await;
    assert!(client.position_ms() > position);
}

#[tokio::test]
async fn repeated_pages_stop_and_a_late_reply_cannot_replace_recent_albums() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    let (server, first) = setup(&client).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("songOffset", "60"))
        .respond_with(page(0..0, 0..60))
        .expect(1)
        .mount(&server)
        .await;
    let called = Arc::new(tokio::sync::Notify::new());
    let started = called.clone();
    Mock::given(path("/rest/search3"))
        .and(query_param("albumOffset", "60"))
        .respond_with(move |_: &wiremock::Request| {
            started.notify_one();
            page(60..65, 0..0).set_delay(Duration::from_millis(120))
        })
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::MoreSongs);
    let stalled = wait(&client, |s| !s.more_songs).await;
    assert!(Arc::ptr_eq(&first.results, &stalled.results));
    client.send(Command::MoreSongs);
    client.send(Command::More);
    tokio::time::timeout(Duration::from_secs(3), called.notified())
        .await
        .unwrap();
    client.send(Command::Library(String::new()));
    wait(&client, |s| s.query.is_empty() && !s.busy).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let state = client.snapshot();
    assert!(state.results.is_empty() && !state.more_songs && !state.more);
    assert_eq!(state.albums.len(), 1);
    assert_eq!(state.albums[0].id, "album");
}

#[tokio::test]
async fn an_import_refresh_preserves_loaded_search_pages_when_the_head_still_matches() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    let (server, first) = setup(&client).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("songOffset", "60"))
        .respond_with(page(0..0, 60..120))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/search3"))
        .and(query_param("albumOffset", "60"))
        .respond_with(page(60..63, 0..0))
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::MoreSongs);
    wait(&client, |s| s.results.len() == 120 && !s.busy).await;
    client.send(Command::More);
    let before = wait(&client, |s| s.albums.len() == 63 && !s.busy).await;
    assert!(before.more_songs && !before.more);

    // The same first page now matches without quotes. Continue at the
    // previous raw offset, using the spelling that works after the scan.
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Q"))
        .and(query_param("songOffset", "0"))
        .respond_with(page(0..60, 0..60))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(|worker| worker.refresh_after_import()),
        ))
        .unwrap();
    client.checkpoint().await;
    let after = wait(&client, |s| s.revision > before.revision && !s.busy).await;
    assert_eq!(after.albums.len(), 63);
    assert_eq!(after.results.len(), 120);
    assert!(after.more_songs && !after.more);
    assert!(Arc::ptr_eq(&before.results, &after.results));
    assert!(Arc::ptr_eq(&before.albums, &after.albums));
    assert_eq!(first.query, after.query);
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Q"))
        .and(query_param("songOffset", "120"))
        .respond_with(page(0..0, 120..125))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::MoreSongs);
    let final_page = wait(&client, |s| s.results.len() == 125 && !s.busy).await;
    assert!(!final_page.more_songs);
}
