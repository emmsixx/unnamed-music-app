use super::*;

async fn library_with_covers(server: &MockServer) {
    let albums = (0..60)
        .map(|i| json!({"id": i.to_string(), "artist": format!("Artist {i}"), "coverArt": format!("a{i}")}))
        .collect::<Vec<_>>();
    let playlists = (0..82)
        .map(|i| json!({"id": i.to_string(), "name": format!("Mix {i}"), "coverArt": format!("p{i}")}))
        .collect::<Vec<_>>();
    for (method, payload) in [
        ("getAlbumList2", json!({"albumList2":{"album":albums}})),
        ("getPlaylists", json!({"playlists":{"playlist":playlists}})),
        ("search3", json!({"searchResult3":{}})),
    ] {
        let mut body = payload;
        body["status"] = json!("ok");
        Mock::given(path(format!("/rest/{method}")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":body})),
            )
            .with_priority(1)
            .mount(server)
            .await;
    }
}

fn login(server: &MockServer) -> Command {
    Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("fixture".into()),
    })
}

#[tokio::test]
async fn the_album_sleeve_follows_songs_without_artwork_into_the_queue() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(2).await;
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{
                "id":"album", "coverArt":"sleeve:1", "song":[
                    {"id":"1", "suffix":"wav", "duration":2},
                    {"id":"2", "albumId":"album", "coverArt":""},
                    {"id":"3", "albumId":"album", "coverArt":"alternate"}
                ]
            }}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getCoverArt"))
        .and(query_param("id", "sleeve:1"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    let album = wait(&client, |s| s.tracks.len() == 3).await;
    assert_eq!(
        album.detail.as_ref().unwrap().cover_art.as_deref(),
        Some("sleeve:1")
    );
    assert_eq!(album.tracks[0].cover_art.as_deref(), Some("sleeve:1"));
    assert_eq!(album.tracks[1].cover_art.as_deref(), Some("sleeve:1"));
    assert_eq!(album.tracks[2].cover_art.as_deref(), Some("alternate"));
    assert!(Arc::ptr_eq(
        album.tracks[0].cover_art.as_ref().unwrap(),
        album.tracks[1].cover_art.as_ref().unwrap(),
    ));
    client.send(Command::PlayTrack(TrackRow::new(&album.tracks, 0)));
    client.send(Command::CloseAlbum);
    let playing = wait(&client, |s| {
        s.playing && s.detail.is_none() && s.art.len() == 1
    })
    .await;
    assert_eq!(playing.albums[0].cover_art.as_deref(), Some("sleeve:1"));
    assert!(
        playing
            .artwork(playing.now_playing().unwrap().cover_art.as_deref())
            .is_some()
    );
    server.verify().await;
}

#[tokio::test]
async fn playlists_and_search_inherit_only_an_exact_album_match_without_extra_requests() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(2).await;
    let tracks = json!([
        {"id":"t", "albumId":"id/1"},
        {"id":"t", "albumId":"id/1", "coverArt":"single"},
        {"id":"u", "albumId":"id/2"},
        {"id":"v", "albumId":"ID/2", "album":"Same title"},
        {"id":"w", "album":"Same title"}
    ]);
    for (method, mut data) in [
        (
            "getAlbumList2",
            json!({"albumList2":{"album":[{"id":"id/1","name":"Same title","coverArt":"recent"}]}}),
        ),
        (
            "search3",
            json!({"searchResult3":{"album":[{"id":"id/2","name":"Same title","coverArt":"found"}],"song":tracks}}),
        ),
        (
            "getPlaylists",
            json!({"playlists":{"playlist":[{"id":"list","name":"Mix"}]}}),
        ),
        (
            "getPlaylist",
            json!({"playlist":{"id":"list","name":"Mix","entry":tracks}}),
        ),
    ] {
        data["status"] = json!("ok");
        Mock::given(path(format!("/rest/{method}")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":data})),
            )
            .with_priority(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Library("Same".into()));
    let hits = wait(&client, |s| s.results.len() == 5).await;
    client.send(Command::RefreshPlaylists);
    wait(&client, |s| !s.playlists.items.is_empty()).await;
    client.send(Command::OpenPlaylist("list".into()));
    let loaded = wait(&client, |s| s.playlists.tracks.len() == 5).await;
    for list in [&hits.results, &loaded.playlists.tracks] {
        let artworks = list
            .iter()
            .map(|song| song.cover_art.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(
            artworks,
            [Some("recent"), Some("single"), Some("found"), None, None]
        );
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| !matches!(r.url.path(), "/rest/getAlbum" | "/rest/getCoverArt"))
    );
    server.verify().await;
}

#[tokio::test]
async fn albums_and_playlist_covers_are_lazy_and_not_limited_to_the_first_page() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    library_with_covers(&server).await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .expect(3)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let library = wait(&client, |s| s.albums.len() == 60).await;
    client.send(Command::RefreshPlaylists);
    let list = wait(&client, |s| s.playlists.items.len() == 82).await;
    let row = list
        .playlists
        .items
        .iter()
        .position(|p| p.id == "74")
        .unwrap();
    assert!(row >= 60);
    assert!(list.art.is_empty());
    let mut visible = Vec::new();
    for _ in 0..5 {
        visible.push(client.request_album_artwork(&library.albums, 0));
        visible.push(client.request_album_artwork(&library.artist_seeds, 0));
        visible.push(client.request_album_artwork(&library.albums, 9));
        visible.push(client.request_album_artwork(&library.albums, usize::MAX));
        visible.push(client.request_playlist_artwork(&list.playlists.items, row));
        visible.push(client.request_playlist_artwork(&list.playlists.items, 82));
    }
    let loaded = wait(&client, |s| s.art.len() == 3).await;
    assert!(list.art.is_empty());
    for id in ["a0", "a9", "p74"] {
        assert!(loaded.artwork(Some(id)).is_some());
    }

    // References held by old native views cannot request images for a new account.
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    client.send(login(&server));
    let active = wait(&client, |s| s.albums.len() == 60 && !s.busy).await;
    let _old_album = client.request_album_artwork(&library.albums, 3);
    let _old_playlist = client.request_playlist_artwork(&list.playlists.items, 4);
    let _active_row = client.request_album_artwork(&active.albums, 9);
    let hit = wait(&client, |s| s.art.contains_key("a9")).await;
    assert_eq!(hit.art.len(), 1);
    server.verify().await;
}

async fn slow_covers(server: &MockServer) -> wiremock::MockGuard {
    let blockers = Mock::given(path("/rest/getCoverArt"))
        .and(|r: &wiremock::Request| {
            r.url.query_pairs().any(|(key, value)| {
                key == "id" && matches!(value.as_ref(), "a0" | "a1" | "a2" | "a3")
            })
        })
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
        .with_priority(1)
        .expect(4)
        .mount_as_scoped(server)
        .await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .expect(3)
        .mount(server)
        .await;
    blockers
}

#[tokio::test]
async fn settled_rows_displace_stalled_downloads_only_after_the_last_owner_leaves() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    library_with_covers(&server).await;
    let blockers = slow_covers(&server).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let library = wait(&client, |s| s.albums.len() == 60).await;
    let request = |i| client.request_album_artwork(&library.albums, i);
    let original = (0..4).map(request).collect::<Vec<_>>();
    tokio::time::timeout(Duration::from_secs(10), blockers.wait_until_satisfied())
        .await
        .unwrap();
    let _duplicate = request(3);
    let passed = (4..57).map(request).collect::<Vec<_>>();
    let _still_visible = (57..60).map(request).collect::<Vec<_>>();
    client.checkpoint().await;
    drop(passed);
    drop(original);
    wait(&client, |s| {
        ["a57", "a58", "a59"]
            .iter()
            .all(|id| s.art.contains_key(*id))
    })
    .await;
    assert!(client.snapshot().art.get("a3").is_none());
    server.verify().await;
}

#[tokio::test]
async fn quick_skips_replace_obsolete_selections_and_reclaim_one_invisible_download() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let songs = (0..20)
        .map(|i| json!({"id":i.to_string(), "coverArt":format!("a{i}"), "suffix":"wav", "duration":3}))
        .collect::<Vec<_>>();
    Mock::given(path("/rest/getAlbum"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","album":{"song":songs}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let blockers = slow_covers(&server).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    let album = wait(&client, |s| s.tracks.len() == 20).await;
    let mut visible = (0..4)
        .map(|i| client.request_track_artwork(&album.tracks, i))
        .collect::<Vec<_>>();
    tokio::time::timeout(Duration::from_secs(10), blockers.wait_until_satisfied())
        .await
        .unwrap();
    // The four slow replies are still needed. Keep a shared row visible
    // when its song is promoted to the player and then skipped again.
    let _shared = client.request_track_artwork(&album.tracks, 8);
    for i in 4..18 {
        client.send(Command::PlayTrack(TrackRow::new(&album.tracks, i)));
    }
    client.checkpoint().await;
    assert_eq!(client.snapshot().current, Some(17));
    visible.pop();
    client.send(Command::Transport(Transport::Next));
    let _last = client.request_track_artwork(&album.tracks, 19);
    let loaded = wait(&client, |s| {
        s.art.contains_key("a19") && s.art.contains_key("a8")
    })
    .await;
    assert_eq!(loaded.current, Some(18));
    assert!(loaded.art.contains_key("a18"));
    assert_eq!(loaded.art.len(), 3);
    server.verify().await;
}

#[tokio::test]
async fn a_superseded_page_cannot_start_a_backlog_of_downloads() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    library_with_covers(&server).await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(120))
                .set_body_bytes(PNG.to_vec()),
        )
        .expect(4)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let library = wait(&client, |s| s.albums.len() == 60).await;
    let _visible = (0..60)
        .map(|i| client.request_album_artwork(&library.albums, i))
        .collect::<Vec<_>>();
    client.send(Command::Library("new query".into()));
    wait(&client, |s| {
        s.albums.is_empty() && !s.busy && s.art.len() == 4
    })
    .await;
    client.checkpoint().await;
    server.verify().await;
}

#[tokio::test]
async fn truncated_cached_image_is_replaced_and_an_oversized_image_is_never_published() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    library_with_covers(&server).await;
    let store = music_storage::Store::open(root.path(), &server.uri(), "key:fixture").unwrap();
    let path_on_disk = store.covers().save("a0", &PNG[..50]).unwrap();
    assert!(store.covers().lookup("a0").is_none());
    let mut too_wide = PNG.to_vec();
    too_wide[16..20].copy_from_slice(&60000u32.to_be_bytes());
    for (id, bytes) in [("a0", PNG.to_vec()), ("a1", too_wide)] {
        Mock::given(path("/rest/getCoverArt"))
            .and(query_param("id", id))
            .and(query_param("size", "420"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
            .expect(1)
            .mount(&server)
            .await;
    }
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let library = wait(&client, |s| s.albums.len() == 60).await;
    let _large = client.request_album_artwork(&library.albums, 1);
    let _truncated = client.request_album_artwork(&library.albums, 0);
    let ready = wait(&client, |s| s.art.contains_key("a0")).await;
    assert_eq!(std::fs::read(&path_on_disk).unwrap(), PNG);
    assert_eq!(store.covers().lookup("a0"), Some(path_on_disk));
    assert!(ready.artwork(Some("a1")).is_none());
    assert!(!store.covers().path("a1").exists());
    server.verify().await;
}

#[tokio::test]
async fn a_stable_id_with_a_new_artwork_handle_restarts_only_the_row_request() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let mut db = music_storage::Store::open(root.path(), &server.uri(), "key:fixture").unwrap();
    db.index(
        &[Album::new(crate::AlbumInfo {
            id: "same".into(),
            cover_art: Some("old".into()),
            ..Default::default()
        })],
        Some(0),
    )
    .unwrap();
    drop(db);
    Mock::given(path("/rest/getAlbumList2"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(180))
            .set_body_json(json!({"subsonic-response":{"status":"ok","albumList2":{"album":[{"id":"same","coverArt":"new"}]}}})))
        .with_priority(1).mount(&server).await;
    Mock::given(path("/rest/getCoverArt"))
        .and(query_param("id", "new"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let cached = wait(&client, |s| !s.albums.is_empty() && s.busy).await;
    let fresh = wait(&client, |s| !s.busy && !s.albums.is_empty()).await;
    assert_eq!(cached.albums[0].id, fresh.albums[0].id);
    assert_ne!(cached.artwork_revision, fresh.artwork_revision);
    let _cached = client.request_album_artwork(&cached.albums, 0);
    let _fresh = client.request_album_artwork(&fresh.albums, 0);
    let loaded = wait(&client, |s| s.art.contains_key("new")).await;
    assert!(!loaded.art.contains_key("old"));
    assert_eq!(fresh.artwork_revision, loaded.artwork_revision);
    client.send(Command::Speed(DOUBLE));
    let adjusted = wait(&client, |s| s.speed == DOUBLE).await;
    assert_eq!(fresh.artwork_revision, adjusted.artwork_revision);
    assert_eq!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/rest/getCoverArt")
            .count(),
        1
    );
}

#[tokio::test]
async fn scrolling_away_retains_only_visible_or_shared_pending_covers() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    library_with_covers(&server).await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(100))
                .set_body_bytes(PNG.to_vec()),
        )
        .expect(7)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let library = wait(&client, |s| s.albums.len() == 60).await;
    let _playing = (0..4)
        .map(|i| client.request_album_artwork(&library.albums, i))
        .collect::<Vec<_>>();
    // Another row still shows a18 when the transient requests disappear.
    let _visible = client.request_album_artwork(&library.albums, 18);
    let passed = (4..50)
        .map(|i| client.request_album_artwork(&library.albums, i))
        .collect::<Vec<_>>();
    let _last = client.request_album_artwork(&library.albums, 59);
    let _next = client.request_album_artwork(&library.albums, 58);
    client.checkpoint().await;
    drop(passed);
    let state = wait(&client, |s| {
        s.art.contains_key("a18") && s.art.contains_key("a59") && s.art.contains_key("a58")
    })
    .await;
    assert_eq!(state.art.len(), 7);
    server.verify().await;
}

#[tokio::test]
async fn a_slow_open_never_blocks_cached_rows_or_starts_obsolete_downloads() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(12).await;
    library_with_covers(&server).await;
    let store = music_storage::Store::open(root.path(), &server.uri(), "key:fixture").unwrap();
    store.covers().save("a8", PNG).unwrap();
    store.covers().save("a50", PNG).unwrap();
    Mock::given(path("/rest/stream"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_secs(10))
                .set_body_raw(wave(440, 12), "audio/wav"),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(login(&server));
    let library = wait(&client, |s| s.albums.len() == 60).await;
    client.send(Command::Album("50".into()));
    let detail = wait(&client, |s| {
        !s.tracks.is_empty() && s.art.contains_key("a50")
    })
    .await;
    client.send(Command::PlayTrack(TrackRow::new(&detail.tracks, 0)));
    wait(&client, |s| s.playing).await;
    let mut owners = (0..=8)
        .map(|i| client.request_album_artwork(&library.albums, i))
        .collect::<Vec<_>>();
    tokio::time::timeout(
        Duration::from_millis(1500),
        wait(&client, |s| s.art.contains_key("a8")),
    )
    .await
    .expect("cached rows must bypass waiting network misses");
    assert!(
        !server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.url.path() == "/rest/getCoverArt")
    );
    owners.truncate(1);
    client.send(Command::Transport(Transport::Pause));
    let paused = tokio::time::timeout(
        Duration::from_millis(1500),
        wait(&client, |s| !s.playing && s.art.contains_key("a0")),
    )
    .await
    .expect("pausing releases the remaining visible cover");
    assert_eq!(paused.art.len(), 3);
    client.send(Command::SignOut);
    client.checkpoint().await;
}
