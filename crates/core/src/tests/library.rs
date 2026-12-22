use super::*;
mod paging;

#[tokio::test]
async fn retrying_unverified_discovery_rows_only_rechecks_the_library_and_respects_clear() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("test".into()),
    }));
    wait(&client, |s| !s.albums.is_empty() && !s.busy).await;
    let started = Arc::new(tokio::sync::Notify::new());
    let signal = started.clone();
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Record"))
        .and(query_param("songCount", "0"))
        .respond_with(move |_: &wiremock::Request| {
            signal.notify_one();
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(180))
                .set_body_json(
                    json!({"subsonic-response":{"status":"ok","searchResult3":{"album":[
                        {"id":"added","name":"Record","artist":"Artist","musicBrainzId":"edition"}
                    ]}}}),
                )
        })
        .expect(2)
        .mount(&server)
        .await;
    for clear in [false, true] {
        client
            .tx
            .send(Event::Apply(
                1,
                Box::new(|worker| {
                    worker.snapshot.discovery_query = "Record".into();
                    worker.snapshot.discovery_error = Some("Couldn’t check the library.".into());
                    worker.snapshot.suggestions = [("group", "edition"), ("other", "different")]
                        .map(|(group, edition)| Suggestion {
                            album: None,
                            item: Candidate {
                                artist_id: "artist".into(),
                                artist: "Artist".into(),
                                title: "Record".into(),
                                group: group.into(),
                                editions: vec![edition.into()],
                                ..Default::default()
                            },
                        })
                        .into();
                }),
            ))
            .unwrap();
        let before = wait(&client, |s| s.discovery_error.is_some()).await;
        client.send(Command::RetryDiscovery);
        client.send(Command::RetryDiscovery);
        let checking = wait(&client, |s| s.discovering).await;
        assert!(Arc::ptr_eq(&before.suggestions, &checking.suggestions));
        tokio::time::timeout(Duration::from_secs(5), started.notified())
            .await
            .unwrap();
        if clear {
            client.send(Command::Discover {
                query: String::new(),
                by_artist: false,
            });
            client.checkpoint().await;
            tokio::time::sleep(Duration::from_millis(220)).await;
            let now = client.snapshot();
            assert!(
                now.suggestions.is_empty() && now.discovery_error.is_none() && !now.discovering
            );
        } else {
            let done = wait(&client, |s| !s.discovering).await;
            assert!(done.discovery_error.is_none());
            assert_eq!(done.suggestions[0].album.as_ref().unwrap().id, "added");
            assert!(done.suggestions[1].album.is_none());
        }
    }
}

async fn library_server() -> MockServer {
    let server = fixture(1).await;
    // An album arrives during browsing, so row 59 is repeated in page two.
    for (offset, range) in [(0, 0..60), (60, 59..119), (120, 119..123)] {
        let albums: Vec<_> = range.map(|i| json!({
            "id": format!("id{i}"), "name": format!("Release {i}"), "artist": format!("Artist {i}")
        })).collect();
        Mock::given(path("/rest/getAlbumList2"))
            .and(query_param("offset", offset.to_string()))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "subsonic-response": {"status":"ok", "albumList2":{"album":albums}}
            })))
            .with_priority(1)
            .mount(&server)
            .await;
    }
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response": {"status":"ok","searchResult3":{
                "album":[{"id":"hit", "name":"Match"}],
                "song":[{"id":"song", "title":"Match"}]
            }}
        })))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn returning_from_search_keeps_paging_and_uses_server_offsets() {
    let root = tempfile::tempdir().unwrap();
    let server = library_server().await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("test".into()),
    }));
    let first = wait(&client, |s| s.albums.len() == 60 && !s.busy).await;
    assert!(first.more);
    client.send(Command::More);
    let second = wait(&client, |s| s.albums.len() == 119 && !s.busy).await;
    assert!(second.more);
    assert!(Arc::ptr_eq(&first.artist_seeds, &second.artist_seeds));

    client.send(Command::Library("Match".into()));
    let search = wait(&client, |s| s.results.len() == 1).await;
    assert_eq!(search.albums[0].id, "hit");
    assert!(!search.more);
    client.send(Command::Library(String::new()));
    let back = wait(&client, |s| s.query.is_empty() && !s.busy).await;
    assert!(back.results.is_empty());
    assert!(Arc::ptr_eq(&second.albums, &back.albums));
    client.send(Command::More);
    let last = wait(&client, |s| s.albums.len() == 123 && !s.busy).await;
    assert!(!last.more);
    assert!(
        last.albums
            .iter()
            .enumerate()
            .all(|(i, a)| a.id == format!("id{i}"))
    );
}

#[tokio::test]
async fn changing_accounts_while_browsing_never_shows_the_previous_library() {
    let root = tempfile::tempdir().unwrap();
    let previous = library_server().await;
    let current = fixture(1).await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let connect = |server: &MockServer| {
        client.send(Command::Connect(Connection {
            server: server.uri(),
            credentials: Credentials::ApiKey("test".into()),
        }))
    };
    connect(&previous);
    wait(&client, |s| s.albums.len() == 60).await;
    client.send(Command::More);
    wait(&client, |s| s.albums.len() > 60).await;
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    connect(&current);
    let connected = wait(&client, |s| s.connected).await;
    assert!(connected.albums.len() <= 1);
    let loaded = wait(&client, |s| s.connected && !s.busy).await;
    assert_eq!(loaded.albums[0].id, "album");
    assert!(!loaded.more);
}

#[tokio::test]
async fn failed_search_and_album_reads_retry_independently_over_cached_results() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(2).await;
    for endpoint in ["search3", "getAlbum"] {
        Mock::given(path(format!("/rest/{endpoint}")))
            .respond_with(ResponseTemplate::new(503).set_body_string("private server body"))
            .with_priority(1)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"new-track"}]}}
        })))
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("local".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Library("Demo".into()));
    let cached = wait(&client, |s| s.library_error.is_some()).await;
    assert_eq!(cached.albums[0].id, "album");
    assert!(cached.library_error.as_ref().unwrap().contains("503"));
    assert!(cached.error.is_none());
    client.send(Command::Album("album".into()));
    let album = wait(&client, |s| s.album_error.is_some()).await;
    assert!(album.tracks.is_empty() && album.error.is_none());
    client.send(Command::Album("album".into()));
    let ready = wait(&client, |s| !s.tracks.is_empty()).await;
    assert!(ready.album_error.is_none());
    assert_eq!(ready.library_error, cached.library_error);
    client.send(Command::CloseAlbum);
    client.send(Command::Library("Other".into()));
    let fresh = wait(&client, |s| s.results.len() == 1).await;
    assert!(fresh.library_error.is_none() && fresh.error.is_none());
    assert!(fresh.album_error.is_none() && fresh.more_error.is_none());
    assert!(!client.diagnostics().contains("private server body"));
}

#[tokio::test]
async fn opening_a_cached_album_preserves_the_live_search_and_its_song_rows() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Demo"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(130))
                .set_body_json(json!({"subsonic-response":{"status":"ok","searchResult3":{
                "album":[{"id":"album","name":"Demo"}],
                "song":[{"id":"server-only","title":"Demo single"}]}}})),
        )
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("test".into()),
    }));
    wait(&client, |s| !s.albums.is_empty() && !s.busy).await;
    // Submit and a tap on the visible album can arrive back to back.
    client.send(Command::Library("Demo".into()));
    client.send(Command::Album("album".into()));
    let shown = wait(&client, |s| s.tracks.len() == 2 && !s.busy).await;
    assert_eq!(shown.detail.as_ref().unwrap().id, "album");
    client.send(Command::CloseAlbum);
    let results = wait(&client, |s| s.detail.is_none() && !s.busy).await;
    assert_eq!(results.results[0].id, "server-only");
    client.send(Command::Library(" Demo ".into()));
    let failed = wait(&client, |s| s.library_error.is_some()).await;
    assert!(Arc::ptr_eq(&results.results, &failed.results));
    assert!(Arc::ptr_eq(&results.albums, &failed.albums));
    assert!(failed.tracks.is_empty() && !failed.busy);
    server.verify().await;
}

#[tokio::test]
async fn library_completion_leaves_pending_album_details_alone() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    Mock::given(path("/rest/getAlbum"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(450))
                .set_body_json(json!({"subsonic-response":{"status":"ok","album":{
                "song":[{"id":"track","duration":10}]}}})),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"new"}]}}
        })))
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("test".into()),
    }));
    wait(&client, |s| !s.albums.is_empty() && !s.busy).await;
    client.send(Command::Library("Demo".into()));
    client.send(Command::Album("album".into()));
    let search = wait(&client, |s| !s.results.is_empty() && s.detail.is_some()).await;
    assert!(search.busy && search.tracks.is_empty());
    let loaded = wait(&client, |s| !s.busy).await;
    assert_eq!(loaded.tracks[0].id, "track");
    assert_eq!(loaded.results[0].id, "new");
}

#[tokio::test]
async fn interrupted_page_retries_the_same_offset_without_discarding_the_grid() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let page: Vec<_> = (0..60)
        .map(|i| json!({"id":format!("album-{i}")}))
        .collect();
    for (offset, albums) in [("0", json!(page)), ("60", json!([{"id":"last"}]))] {
        if offset == "60" {
            Mock::given(path("/rest/getAlbumList2"))
                .and(query_param("offset", offset))
                .respond_with(ResponseTemplate::new(504))
                .with_priority(1)
                .up_to_n_times(1)
                .expect(1)
                .mount(&server)
                .await;
        }
        Mock::given(path("/rest/getAlbumList2"))
            .and(query_param("offset", offset))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "subsonic-response":{"status":"ok","albumList2":{"album":albums}}
            })))
            .with_priority(2)
            .expect(1)
            .mount(&server)
            .await;
    }
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("local".into()),
    }));
    let first = wait(&client, |s| s.more).await;
    client.send(Command::More);
    let failed = wait(&client, |s| s.more_error.is_some()).await;
    assert!(failed.more && failed.library_error.is_none());
    assert!(Arc::ptr_eq(&first.albums, &failed.albums));
    client.send(Command::More);
    let ready = wait(&client, |s| s.albums.len() == 61).await;
    assert_eq!(ready.albums[60].id, "last");
    assert!(ready.more_error.is_none() && !ready.more);
}
