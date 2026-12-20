use super::*;

fn reply(mut payload: serde_json::Value) -> ResponseTemplate {
    payload["status"] = json!("ok");
    ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":payload}))
}

async fn connect(client: &Client, server: &MockServer) {
    Mock::given(path("/rest/getPlaylists")).respond_with(reply(json!({
        "playlists":{"playlist":[{"id":"mix","name":"Playlist title","songCount":3},{"id":"other","name":"Other","readonly":true}]}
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
    client.send(Command::PlayPlaylist {
        id: "mix".into(),
        index: 2,
    });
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
        }));
    }
    let edited = wait(&client, |s| s.playlists.saved == 1).await;
    assert_eq!(edited.playlists.tracks.len(), 2);
    assert_eq!(edited.playlists.items[0].song_count, 2);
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
async fn empty_playlist_then_add_from_album_and_refresh() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    connect(&client, &server).await;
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
    assert_eq!(added.playlists.items.len(), 3);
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
    }));
    let state = wait(&client, |s| {
        s.playlists.error.is_some() && !s.playlists.loading
    })
    .await;
    assert_eq!(state.playlists.tracks[0].id, "2");
    assert_eq!(state.playlists.saved, 0);
    assert!(state.playlists.error.as_ref().unwrap().contains("changed"));
}
