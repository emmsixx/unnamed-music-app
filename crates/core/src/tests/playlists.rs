use super::*;

fn reply(mut payload: serde_json::Value) -> ResponseTemplate {
    payload["status"] = json!("ok");
    ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":payload}))
}

async fn connect(client: &Client, server: &MockServer) {
    Mock::given(path("/rest/getPlaylists")).respond_with(reply(json!({
        "playlists":{"playlist":[{"id":"mix","name":"Playlist title","songCount":3},{"id":"other","name":"Other","readonly":true,"songCount":3}]}
    }))).mount(server).await;
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("fixture".into()),
    }));
    wait(client, |s| !s.albums.is_empty()).await;
    client.send(Command::RefreshPlaylists);
    wait(client, |s| s.playlists.items.len() == 2).await;
}

fn songs(ids: &[&str]) -> ResponseTemplate {
    let entries: Vec<_> = ids
        .iter()
        .map(|id| json!({"id":id,"title":"Private title","duration":3,"suffix":"wav"}))
        .collect();
    reply(
        json!({"playlist":{"id":"mix","name":"Playlist title","songCount":entries.len(),"entry": entries}}),
    )
}

#[tokio::test]
async fn playing_a_collection_waits_for_its_own_read_and_respects_newer_queue_choices() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
    let index = client.snapshot();
    let album = || Command::OpenAndPlayAlbum(index.albums.clone(), 0);
    let playlist = || Command::OpenAndPlayPlaylist(client.snapshot().playlists.items.clone(), 0);
    // The same album ID in another list is not the card that was clicked.
    client.send(Command::OpenAndPlayAlbum(index.albums.to_vec().into(), 0));
    client.checkpoint().await;
    assert!(client.snapshot().detail.is_none());
    client.send(album());
    let playing = wait(&client, |s| s.playing && s.queue.len() == 2).await;
    assert_eq!(playing.current, Some(0));
    assert_eq!(playing.playing_album.as_ref(), index.albums.first());

    Mock::given(path("/rest/getPlaylist"))
        .and(query_param("id", "other"))
        .respond_with(
            reply(json!({"playlist":{
                "id":"other","name":"Other","readonly":true,
                "entry":[{"id":"2"},{"id":"2"},{"id":"1"}]
            }}))
            .set_delay(Duration::from_millis(100)),
        )
        .up_to_n_times(2)
        .with_priority(1)
        .mount(&server)
        .await;
    client.send(playlist());
    client.send(Command::Enqueue(TrackRow::new(&playing.tracks, 0)));
    let loaded = wait(&client, |s| s.playlists.tracks.len() == 3).await;
    assert_eq!(loaded.queue[0].id, "1");
    assert_eq!(loaded.playlists.current, None);
    assert_eq!(loaded.replacing, None);

    client.send(playlist());
    // A mode change, a skip past the start and a stale seek leave Play intact.
    client.send(Command::Transport(Transport::PreviousTrack));
    client.send(Command::Transport(Transport::Repeat));
    client.send(index.seek(50));
    let asked = wait(&client, |s| s.replacing.is_some()).await;
    assert!(Arc::ptr_eq(&asked.queue, &loaded.queue));
    client.send(Command::ReplaceQueue {
        question: asked.replacing.unwrap(),
        replace: true,
    });
    let accepted = wait(&client, |s| s.playlists.current == Some(0)).await;
    assert!(accepted.playing_album.is_none());
    assert_eq!(accepted.queue[0].id, "2");
    assert_eq!(accepted.queue[1].id, "2");

    // A failed refresh leaves the old tracks visible. Don't restart them.
    Mock::given(path("/rest/getPlaylist"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    client.send(playlist());
    let failed = wait(&client, |s| s.playlists.error.is_some()).await;
    assert!(!failed.playlists.tracks.is_empty());
    assert_eq!(failed.track_revision, accepted.track_revision);
}

#[tokio::test]
async fn visible_rows_share_artwork_and_ignore_stale_playlists() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
    let mut entries: Vec<_> = (0..170)
        .map(|i| json!({"id":i.to_string(), "coverArt":format!("cover:{i}")}))
        .collect();
    entries[0] = json!({"id":"0","duration":3,"suffix":"wav"});
    entries[1]["coverArt"] = json!("");
    entries[169]["coverArt"] = json!("cover:168");
    Mock::given(path("/rest/getPlaylist"))
        .and(query_param("id", "mix"))
        .respond_with(reply(json!({"playlist":{
            "id":"mix","name":"Playlist title","songCount":170,"entry":entries
        }})))
        .mount(&server)
        .await;
    Mock::given(path("/rest/getCoverArt"))
        .and(query_param("id", "cover:168"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getCoverArt"))
        .respond_with(ResponseTemplate::new(404))
        .expect(0)
        .mount(&server)
        .await;

    client.send(Command::OpenPlaylist("mix".into()));
    let list = wait(&client, |s| s.playlists.tracks.len() == 170).await;
    let rows = &list.playlists.tracks;
    let _visible = [0, 1, 170, 169, 168, 169].map(|i| client.request_track_artwork(rows, i));
    let ready = wait(&client, |s| s.artwork(Some("cover:168")).is_some()).await;
    assert!(Arc::ptr_eq(rows, &ready.playlists.tracks));
    assert!(list.art.is_empty());
    assert_eq!(ready.art.len(), 1);
    assert_eq!(std::fs::read(&ready.art["cover:168"]).unwrap(), PNG);
    let _hit = client.request_track_artwork(rows, 168);
    client.checkpoint().await;
    assert_eq!(client.snapshot().revision, ready.revision);

    // A pull-to-refresh returning the same 170 songs must not invalidate
    // taps in progress or make every visible row request its cover again.
    client.send(Command::OpenPlaylist("mix".into()));
    let refreshed = wait(&client, |s| {
        s.revision > ready.revision && !s.playlists.loading
    })
    .await;
    assert!(Arc::ptr_eq(rows, &refreshed.playlists.tracks));
    assert_eq!(refreshed.artwork_revision, ready.artwork_revision);

    // An already cached file makes a stale request observable synchronously.
    let store = music_storage::Store::open(root.path(), &server.uri(), "key:fixture").unwrap();
    let cached = store.covers().save("cover:2", PNG).unwrap();
    client.send(Command::PlayPlaylist(TrackRow::new(rows, 0)));
    client.send(Command::ClosePlaylist);
    let playing = wait(&client, |s| {
        s.playlists.selected.is_none() && s.queue.len() == 170
    })
    .await;
    let _stale = client.request_track_artwork(rows, 2);
    client.checkpoint().await;
    assert!(client.snapshot().artwork(Some("cover:2")).is_none());
    let _current = client.request_track_artwork(&playing.queue, 2);
    let from_disk = wait(&client, |s| s.artwork(Some("cover:2")).is_some()).await;
    assert_eq!(from_disk.art["cover:2"], cached.to_string_lossy());
    assert_eq!(from_disk.current, Some(0));
    assert!(from_disk.playing);

    Mock::given(path("/rest/search3"))
        .and(query_param("query", "song"))
        .respond_with(reply(
            json!({"searchResult3":{"song":[{"id":"3","coverArt":"cover:3"}]}}),
        ))
        .mount(&server)
        .await;
    let cached = store.covers().save("cover:3", PNG).unwrap();
    client.send(Command::Library("song".into()));
    let search = wait(&client, |s| s.results.len() == 1).await;
    assert!(!search.art.contains_key("cover:3"));
    let _search = client.request_track_artwork(&search.results, 0);
    let from_search = wait(&client, |s| s.art.contains_key("cover:3")).await;
    assert_eq!(from_search.art["cover:3"], cached.to_string_lossy());
}

#[tokio::test]
async fn cached_playlist_opens_during_index_refresh_without_accepting_an_edit() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
    client.send(Command::Album("album".into()));
    let cached = wait(&client, |s| s.tracks.len() == 2).await;
    let refresh = Mock::given(path("/rest/getPlaylists"))
        .respond_with(reply(json!({"playlists": {}})).set_delay(Duration::from_secs(15)))
        .with_priority(1)
        .expect(1)
        .mount_as_scoped(&server)
        .await;
    Mock::given(path("/rest/getPlaylist"))
        .and(query_param("id", "mix"))
        .respond_with(songs(&["1", "2", "1"]))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/updatePlaylist"))
        .respond_with(reply(json!({})))
        .expect(0)
        .mount(&server)
        .await;

    client.send(Command::RefreshPlaylists);
    tokio::time::timeout(Duration::from_secs(5), refresh.wait_until_satisfied())
        .await
        .expect("index refresh never reached the fixture");
    let loading = wait(&client, |s| s.playlists.loading).await;
    assert!(Arc::ptr_eq(
        &cached.playlists.items,
        &loading.playlists.items
    ));
    client.send(Command::EditPlaylist(PlaylistAction::Add {
        id: "mix".into(),
        track: "1".into(),
    }));
    client.send(Command::OpenPlaylist("mix".into()));
    let opened = wait(&client, |s| s.playlists.tracks.len() == 3).await;
    assert_eq!(opened.playlists.selected.as_ref().unwrap().id, "mix");
    assert!(!opened.playlists.loading && !opened.playlists.saving);
    assert_eq!(opened.playlists.saved, 0);
    assert!(opened.playlists.error.is_none());
    assert!(Arc::ptr_eq(&cached.tracks, &opened.tracks));
}

#[tokio::test]
async fn playlist_playback_uses_occurrences_and_an_independent_queue() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
    Mock::given(path("/rest/getPlaylist"))
        .and(query_param("id", "mix"))
        .respond_with(songs(&["1", "2", "1"]))
        .with_priority(1)
        .up_to_n_times(2)
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylist"))
        .and(query_param("id", "mix"))
        .respond_with(songs(&["1", "2"]))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/updatePlaylist"))
        .and(query_param("playlistId", "mix"))
        .and(query_param("songIndexToRemove", "2"))
        .respond_with(reply(json!({})).set_delay(Duration::from_millis(60)))
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::OpenPlaylist("mix".into()));
    wait(&client, |s| s.playlists.tracks.len() == 3).await;
    client.send(Command::PlayPlaylist(TrackRow::new(
        &client.snapshot().playlists.tracks,
        2,
    )));
    let playing = wait(&client, |s| s.playlists.current == Some(2)).await;
    assert_eq!(playing.current, Some(2));
    assert_eq!(playing.now_playing().unwrap().id, "1");
    listen(&client, &mut out, 4800).await;
    client.send(Command::Transport(Transport::Shuffle));
    let shuffled = wait(&client, |s| s.shuffled).await;
    assert_eq!(shuffled.playlists.current, Some(2));
    client.send(Command::Transport(Transport::Shuffle));
    for _ in 0..2 {
        client.send(Command::EditPlaylist(PlaylistAction::Remove {
            id: "mix".into(),
            index: 2,
            track: "1".into(),
            visible: playing.playlists.tracks.clone(),
        }));
    }
    let edited = wait(&client, |s| s.playlists.saved == 1).await;
    assert_eq!(edited.playlists.tracks.len(), 2);
    assert!(
        edited
            .playlists
            .items
            .iter()
            .any(|p| p.id == "mix" && p.song_count == 2)
    );
    assert_eq!(edited.queue.len(), 3);
    assert_eq!(edited.current, Some(2));
    assert_eq!(edited.playlists.current, None);
    assert!(edited.playing);
    listen(&client, &mut out, 4800).await;
    assert_eq!(client.position_ms(), 200);
    assert!(!client.diagnostics().contains("Playlist title"));
    assert!(!client.diagnostics().contains("Private title"));
    client.send(Command::ClosePlaylist);
    client.send(Command::SignOut);
    let signed_out = wait(&client, |s| !s.connected).await;
    assert!(signed_out.playlists.items.is_empty() && signed_out.playlists.tracks.is_empty());
}

#[tokio::test]
async fn removing_an_earlier_duplicate_moves_the_marker_and_leaves_audio_and_queue_alone() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    connect(&client, &server).await;
    Mock::given(path("/rest/getPlaylist"))
        .respond_with(songs(&["1", "1", "1"]))
        .with_priority(1)
        .up_to_n_times(2)
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylist"))
        .respond_with(songs(&["1", "1"]))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/rest/updatePlaylist"))
        .and(query_param("songIndexToRemove", "0"))
        .respond_with(reply(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::OpenPlaylist("mix".into()));
    let before = wait(&client, |s| s.playlists.tracks.len() == 3).await;
    client.send(Command::PlayPlaylist(TrackRow::new(
        &client.snapshot().playlists.tracks,
        1,
    )));
    let playing = wait(&client, |s| s.playlists.current == Some(1)).await;
    listen(&client, &mut out, 4800).await;
    let remove = || {
        Command::EditPlaylist(PlaylistAction::Remove {
            id: "mix".into(),
            index: 0,
            track: "1".into(),
            visible: before.playlists.tracks.clone(),
        })
    };
    client.send(remove());
    let updated = wait(&client, |s| s.playlists.saved == 1).await;
    assert_eq!(updated.playlists.current, Some(0));
    assert_eq!(updated.current, Some(1));
    assert!(Arc::ptr_eq(&playing.queue, &updated.queue));
    assert_eq!(client.position_ms(), 100);
    // Play and Enqueue can also arrive just after an earlier copy vanished.
    let stale = TrackRow::new(&before.playlists.tracks, 1);
    client.send(Command::PlayPlaylist(stale.clone()));
    client.send(Command::Enqueue(stale));
    client.checkpoint().await;
    assert!(Arc::ptr_eq(&playing.queue, &client.snapshot().queue));
    assert_eq!(playing.track_revision, client.snapshot().track_revision);
    assert_eq!(client.position_ms(), 100);
    // A still-open menu can point at the same ID and position in a different list.
    client.send(remove());
    let rejected = wait(&client, |s| s.playlists.error.is_some()).await;
    assert!(
        rejected
            .playlists
            .error
            .as_ref()
            .unwrap()
            .contains("changed")
    );
    assert_eq!(rejected.playlists.saved, 1);
    listen(&client, &mut out, 4800).await;
    assert_eq!(client.position_ms(), 200);
    client.send(Command::ClosePlaylist);
    client.send(Command::OpenPlaylist("mix".into()));
    let reopened = wait(&client, |s| {
        s.playlists.error.is_none() && s.playlists.current == Some(0)
    })
    .await;
    assert!(Arc::ptr_eq(&updated.queue, &reopened.queue));
    server.verify().await;
}

#[tokio::test]
async fn empty_playlist_then_add_from_album_and_refresh() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
    let ids = |s: &Snapshot| {
        s.playlists
            .items
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&client.snapshot()), ["other", "mix"]);
    let empty = json!({"id":"new","name":"New playlist","songCount":0});
    Mock::given(path("/rest/createPlaylist"))
        .and(query_param("name", "New playlist"))
        .respond_with(reply(json!({"playlist":empty})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylist"))
        .and(query_param("id", "new"))
        .respond_with(reply(json!({"playlist":empty})))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylist")).and(query_param("id","new"))
        .respond_with(reply(json!({"playlist":{"id":"new","name":"New playlist","songCount":1,"entry":[{"id":"2"}]}})))
        .expect(2).mount(&server).await;
    Mock::given(path("/rest/updatePlaylist"))
        .and(query_param("playlistId", "new"))
        .and(query_param("songIdToAdd", "2"))
        .respond_with(reply(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::EditPlaylist(PlaylistAction::Create {
        name: "   New playlist  ".into(),
        track: None,
    }));
    let added = wait(&client, |s| s.playlists.saved == 1).await;
    assert_eq!(ids(&added), ["new", "other", "mix"]);
    // Navidrome is free to return playlists in creation order.
    Mock::given(path("/rest/getPlaylists"))
        .respond_with(reply(json!({"playlists":{"playlist":[
            {"id":"mix","name":"Playlist title","songCount":3},
            {"id":"other","name":"Other","readonly":true,"songCount":3},empty
        ]}})))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::RefreshPlaylists);
    client.checkpoint().await;
    let refreshed = wait(&client, |s| !s.playlists.loading).await;
    assert_eq!(ids(&refreshed), ids(&added));
    assert!(Arc::ptr_eq(
        &added.playlists.items,
        &refreshed.playlists.items
    ));
    client.send(Command::Album("album".into()));
    wait(&client, |s| s.tracks.len() == 2).await;
    client.send(Command::EditPlaylist(PlaylistAction::Add {
        id: "new".into(),
        track: "2".into(),
    }));
    let saved = wait(&client, |s| s.playlists.saved == 2).await;
    assert!(saved.detail.is_some() && saved.playlists.selected.is_none());
    assert!(
        saved
            .playlists
            .items
            .iter()
            .any(|p| p.id == "new" && p.song_count == 1)
    );
    client.send(Command::CloseAlbum);
    client.send(Command::OpenPlaylist("new".into()));
    let opened = wait(&client, |s| !s.playlists.tracks.is_empty()).await;
    assert_eq!(opened.playlists.tracks[0].id, "2");
}

#[tokio::test]
async fn stale_removal_refreshes_the_visible_songs_without_writing() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
    Mock::given(path("/rest/getPlaylist"))
        .respond_with(songs(&["1", "2", "1"]))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylist"))
        .respond_with(songs(&["2", "1", "1"]))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/rest/updatePlaylist"))
        .respond_with(reply(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    client.send(Command::OpenPlaylist("mix".into()));
    wait(&client, |s| s.playlists.tracks.len() == 3).await;
    client.send(Command::EditPlaylist(PlaylistAction::Remove {
        id: "mix".into(),
        index: 0,
        track: "1".into(),
        visible: client.snapshot().playlists.tracks.clone(),
    }));
    let state = wait(&client, |s| {
        s.playlists.error.is_some() && !s.playlists.loading
    })
    .await;
    assert_eq!(state.playlists.tracks[0].id, "2");
    assert_eq!(state.playlists.saved, 0);
    assert!(state.playlists.error.as_ref().unwrap().contains("changed"));
}
