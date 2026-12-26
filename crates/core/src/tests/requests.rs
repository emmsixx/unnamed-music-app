use super::*;
use std::sync::atomic::{AtomicU8, Ordering};

const PENDING: u8 = 0;
const OFFLINE: u8 = 1;
const IMPORTED: u8 = 2;
const IDLE: u8 = 3;
const SLOW: u8 = 4;

struct Servers {
    library: MockServer,
    lidarr: MockServer,
    phase: Arc<AtomicU8>,
}

impl Servers {
    async fn connect(client: &Client) -> Self {
        let library = fixture(2).await;
        let lidarr = MockServer::start().await;
        let phase = Arc::new(AtomicU8::new(PENDING));
        Mock::given(path("/api/v1/rootfolder"))
            .and(header("X-Api-Key", "local"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                "path":"/music","defaultQualityProfileId":1,"defaultMetadataProfileId":1
            }])))
            .mount(&lidarr)
            .await;
        let state = phase.clone();
        Mock::given(path("/api/v1/album"))
            .and(method("GET"))
            .respond_with(move |req: &wiremock::Request| {
                let group = req
                    .url
                    .query_pairs()
                    .find(|(k, _)| k == "foreignAlbumId")
                    .unwrap()
                    .1;
                let n: usize = group.parse().unwrap();
                let current = state.load(Ordering::SeqCst);
                if current == OFFLINE {
                    return ResponseTemplate::new(503).set_delay(Duration::from_millis(20));
                }
                // Long enough to outlast a Navidrome lookup on a busy machine.
                let delay = if current == SLOW { 2_000 } else { 20 };
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(delay))
                    .set_body_json(json!([{
                        "id":n+1,"foreignAlbumId":group,"monitored":true,
                        "statistics":{"trackFileCount":u8::from(current == IMPORTED)}
                    }]))
            })
            .mount(&lidarr)
            .await;
        let state = phase.clone();
        Mock::given(path("/api/v1/queue/details"))
            .respond_with(move |req: &wiremock::Request| {
                if state.load(Ordering::SeqCst) == IDLE {
                    return ResponseTemplate::new(200).set_body_json(json!([]));
                }
                let rows = req.url.query_pairs().filter(|(k,_)| k == "albumIds")
                    .map(|(_,v)| json!({"albumId":v.parse::<usize>().unwrap(),"status":"downloading"}))
                    .collect::<Vec<_>>();
                assert!((1..=music_lidarr::STATUS_BATCH).contains(&rows.len()));
                ResponseTemplate::new(200).set_body_json(rows)
            }).mount(&lidarr).await;
        Mock::given(path("/api/v1/command"))
            .and(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&lidarr)
            .await;
        Mock::given(path("/api/v1/history"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"records":[]})))
            .mount(&lidarr)
            .await;
        Mock::given(path("/rest/search3"))
            .and(query_param("songCount", "0"))
            .respond_with(|req: &wiremock::Request| {
                let title = req.url.query_pairs().find(|(k, _)| k == "query").unwrap().1;
                ResponseTemplate::new(200).set_body_json(json!({
                    "subsonic-response":{"status":"ok","searchResult3":{"album":[{
                        "id":format!("new-{title}"),"name":title,"artist":"Artist"
                    }]}}
                }))
            })
            .mount(&library)
            .await;
        client.send(Command::Connect(Connection {
            server: library.uri(),
            credentials: Credentials::ApiKey("fixture".into()),
        }));
        wait(client, |s| s.connected && !s.busy).await;
        client.send(Command::ConnectLidarr(LidarrConnection {
            server: lidarr.uri(),
            api_key: "local".into(),
            root: String::new(),
        }));
        wait(client, |s| s.lidarr_connected).await;
        Self {
            library,
            lidarr,
            phase,
        }
    }

    async fn calls(&self, endpoint: &str) -> usize {
        let server = if endpoint.starts_with("/rest") {
            &self.library
        } else {
            &self.lidarr
        };
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|req| req.url.path() == endpoint)
            .count()
    }
}

async fn seed(client: &Client, count: usize, stage: Stage) -> Arc<Snapshot> {
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(move |worker| {
                worker.snapshot.requests = (0..count)
                    .map(|i| Request {
                        item: Candidate {
                            group: i.to_string(),
                            artist_id: "artist".into(),
                            artist: "Artist".into(),
                            title: format!("Record {i}"),
                            ..Default::default()
                        },
                        stage,
                        album: None,
                        detail: None,
                        submission_revision: 0,
                    })
                    .collect();
            }),
        ))
        .unwrap();
    wait(client, |s| s.requests.len() == count).await
}

async fn refresh(client: &Client) -> Arc<Snapshot> {
    client.send(Command::RefreshRequests);
    wait(client, |s| s.refreshing_requests).await;
    // Repeated taps and foreground notifications must join this pass.
    client.send(Command::RefreshRequests);
    client.send(Command::Foreground(true));
    wait(client, |s| !s.refreshing_requests && !s.busy).await
}

async fn show_catalog(client: &Client, items: Vec<Candidate>) -> DiscoveryRows {
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(move |worker| {
                worker.snapshot.suggestions = items
                    .into_iter()
                    .map(|item| Suggestion { item, album: None })
                    .collect();
            }),
        ))
        .unwrap();
    client.checkpoint().await;
    client.snapshot().suggestion_rows()
}

fn record() -> Candidate {
    Candidate {
        group: "0".into(),
        title: "Record 0".into(),
        artist: "Artist".into(),
        artist_id: "artist".into(),
        year: Some(2020),
        ..Default::default()
    }
}

#[tokio::test]
async fn request_checks_later_library_pages_before_contacting_lidarr() {
    for unavailable in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (client, _out) = Client::start(dir.path().into(), 48_000, false);
        let servers = Servers::connect(&client).await;
        Mock::given(path("/rest/search3"))
            .and(query_param("query", "Record 0"))
            .and(query_param("songCount", "0"))
            .respond_with(move |req: &wiremock::Request| {
                let number = |param: &str| {
                    req.url.query_pairs()
                        .find(|(k, _)| k == param)
                        .map_or(0, |(_, s)| s.parse::<usize>().unwrap())
                };
                let count = number("albumCount");
                let offset = number("albumOffset");
                let hits = if offset == 0 {
                    (0..count)
                        .map(|i| json!({"id":format!("other-{i}"),"artist":"Other","name":"Record 0"}))
                        .collect::<Vec<_>>()
                } else if unavailable || offset != count {
                    return ResponseTemplate::new(503);
                } else {
                    vec![json!({"id":"mine","artist":"Artist","name":"Record 0","year":2020})]
                };
                ResponseTemplate::new(200).set_body_json(json!({
                    "subsonic-response":{"status":"ok","searchResult3":{"album":hits}}
                }))
            })
            .with_priority(1)
            .mount(&servers.library)
            .await;
        let visible = show_catalog(&client, vec![record()]).await;
        client.send(Command::Request(visible.target(0)));
        let result = wait(&client, |s| {
            s.requests
                .first()
                .is_some_and(|r| r.stage != Stage::Requesting)
        })
        .await;
        assert_eq!(servers.calls("/api/v1/album").await, 0);
        assert_eq!(servers.calls("/rest/search3").await, 2);
        let row = &result.requests[0];
        if unavailable {
            assert_eq!(row.stage, Stage::Attention);
            assert!(row.detail.as_deref().unwrap().contains("503"));
            assert_eq!(servers.calls("/rest/getAlbum").await, 0);
        } else {
            assert_eq!(row.stage, Stage::Ready);
            assert_eq!(row.album.as_ref().unwrap().id, "mine");
            assert_eq!(servers.calls("/rest/getAlbum").await, 1);
        }
    }
}

#[tokio::test]
async fn confirming_a_replaced_catalog_row_or_another_server_cannot_submit() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let visible = show_catalog(&client, vec![record()]).await;
    for next in [
        vec![Candidate {
            artist_id: "different".into(),
            ..record()
        }],
        vec![Candidate {
            artist: "Different".into(),
            ..record()
        }],
        vec![Candidate {
            title: "Different".into(),
            ..record()
        }],
        vec![Candidate {
            year: Some(2018),
            ..record()
        }],
        vec![Candidate {
            group: "different".into(),
            ..record()
        }],
        vec![],
    ] {
        show_catalog(&client, next).await;
        client.send(Command::Request(visible.target(0)));
        client.checkpoint().await;
        let s = client.snapshot();
        assert!(s.requests.is_empty());
        assert!(
            s.error
                .as_deref()
                .is_some_and(|e| e.contains("album details changed"))
        );
        client.send(Command::DismissError);
    }

    // The same search and album can survive switching the Lidarr connection.
    show_catalog(&client, vec![record()]).await;
    client.send(Command::DisconnectLidarr);
    client.send(Command::ConnectLidarr(LidarrConnection {
        server: servers.lidarr.uri(),
        api_key: "local".into(),
        root: String::new(),
    }));
    client.checkpoint().await;
    wait(&client, |s| s.lidarr_connected).await;
    client.send(Command::Request(visible.target(0)));
    client.checkpoint().await;
    let s = client.snapshot();
    assert!(
        s.error
            .as_deref()
            .is_some_and(|e| e.contains("connection changed"))
    );
    assert!(s.requests.is_empty());
    assert_eq!(servers.calls("/rest/search3").await, 0);
    assert_eq!(servers.calls("/api/v1/album").await, 0);
    assert!(
        servers
            .lidarr
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method == "GET")
    );
    assert!(!client.diagnostics().contains("Record 0"));
}

#[tokio::test]
async fn confirming_the_original_album_survives_reordering_and_enriched_editions() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let visible = show_catalog(&client, vec![record()]).await;
    show_catalog(
        &client,
        vec![
            Candidate {
                group: "1".into(),
                title: "Other".into(),
                ..record()
            },
            Candidate {
                editions: vec!["edition".into()],
                ..record()
            },
        ],
    )
    .await;
    client.send(Command::Request(visible.target(1)));
    client.send(Command::Request(visible.target(0)));
    let s = wait(&client, |s| {
        s.requests.first().is_some_and(|r| r.stage == Stage::Ready)
    })
    .await;
    assert_eq!(s.requests.len(), 1);
    assert_eq!(s.requests[0].item.group, "0");
    assert_eq!(s.requests[0].item.editions, ["edition"]);
    assert_eq!(servers.calls("/rest/search3").await, 1);
    assert_eq!(servers.calls("/api/v1/album").await, 0);
}

#[tokio::test]
async fn an_old_confirmation_cannot_retry_a_new_failure_or_target_a_conflicting_artist() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let visible = show_catalog(&client, vec![record()]).await;
    seed(&client, 1, Stage::Attention).await;
    client.send(Command::Request(visible.target(0)));
    client.checkpoint().await;
    assert_eq!(client.snapshot().requests[0].stage, Stage::Attention);
    let different = show_catalog(
        &client,
        vec![Candidate {
            artist_id: "other".into(),
            ..record()
        }],
    )
    .await;
    // A shared release-group ID does not give a conflicting artist access
    // to the original request, its artwork or its play target.
    assert!(different.at(0).unwrap().request.is_none());
    client.send(Command::Request(different.target(0)));
    client.checkpoint().await;
    assert!(client.snapshot().error.is_some());
    assert_eq!(servers.calls("/rest/search3").await, 0);
    assert_eq!(servers.calls("/api/v1/album").await, 0);
}

#[tokio::test]
async fn one_retry_confirmation_cannot_submit_again_after_another_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let failed = seed(&client, 1, Stage::Attention).await;
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    let retry = failed.request_rows().target(0);
    client.send(Command::Request(retry.clone()));
    let next = wait(&client, |s| s.requests[0].detail.is_some()).await;
    assert_eq!(next.requests[0].stage, Stage::Attention);
    client.send(Command::Request(retry));
    client.checkpoint().await;
    assert_eq!(client.diagnostics().matches("request_submitted").count(), 1);
    client.send(Command::Request(next.request_rows().target(0)));
    wait(&client, |s| s.requests[0].stage == Stage::Ready).await;
    assert_eq!(servers.calls("/rest/search3").await, 2);
    assert_eq!(servers.calls("/api/v1/album").await, 0);
}

#[tokio::test]
async fn a_reindexed_album_cannot_contradict_the_requested_edition() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Ready).await;
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(|worker| {
                let row = &mut Arc::make_mut(&mut worker.snapshot.requests)[0];
                row.item.editions = vec!["confirmed-edition".into()];
                row.album = Some(Arc::new(AlbumInfo {
                    id: "retired".into(),
                    name: row.item.title.clone(),
                    artist: row.item.artist.clone(),
                    ..Default::default()
                }));
            }),
        ))
        .unwrap();
    Mock::given(path("/rest/getAlbum"))
        .and(query_param("id", "retired"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"failed","error":{"code":70}}
        })))
        .with_priority(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","searchResult3":{"album":[
                {"id":"lookalike","name":"Record 0","artist":"Artist","musicBrainzId":"other-edition"}
            ]}}
        })))
        .with_priority(1)
        .expect(1)
        .mount(&servers.library).await;
    client.send(Command::Album("retired".into()));
    let opened = wait(&client, |s| s.detail.is_some() && !s.busy).await;
    assert!(opened.tracks.is_empty());
    assert!(opened.album_error.is_some());
    assert!(opened.requests[0].album.is_none());
    assert_eq!(opened.requests[0].stage, Stage::Indexing);
    assert_eq!(servers.calls("/rest/getAlbum").await, 1);
    assert_eq!(servers.calls("/api/v1/album").await, 0);
}

#[tokio::test]
async fn opening_a_reindexed_album_repairs_the_saved_request_with_reads_only() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Indexing).await;
    servers.phase.store(IMPORTED, Ordering::SeqCst);
    let ready = refresh(&client).await;
    let old = ready.requests[0].album.as_ref().unwrap().id.clone();
    let checks = servers.calls("/api/v1/album").await;
    Mock::given(path("/rest/getAlbum"))
        .and(query_param("id", old.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response": {"status":"failed","error":{"code":70,"message":"private-server-content"}}
        })))
        .with_priority(1)
        .expect(1)
        .mount(&servers.library).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Record 0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","searchResult3":{"album":[
                {"id":"other","name":"Record 0","artist":"Different"},
                {"id":"rescanned","name":"Record 0","artist":"Artist"}
            ]}}
        })))
        .with_priority(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    client.send(Command::Album(old));
    let opened = wait(&client, |s| s.detail.is_some() && !s.busy).await;
    assert_eq!(opened.album_error, None);
    assert_eq!(opened.detail.as_ref().unwrap().id, "rescanned");
    assert_eq!(opened.tracks.len(), 2);
    assert_eq!(opened.requests[0].album.as_ref().unwrap().id, "rescanned");
    assert_eq!(opened.requests[0].stage, Stage::Ready);
    assert!(!client.diagnostics().contains("private-server-content"));
    client.send(Command::DisconnectLidarr);
    client.send(Command::ConnectLidarr(LidarrConnection {
        server: servers.lidarr.uri(),
        api_key: "local".into(),
        root: String::new(),
    }));
    client.checkpoint().await;
    let again = wait(&client, |s| s.lidarr_connected).await;
    assert_eq!(again.requests[0].album.as_ref().unwrap().id, "rescanned");
    assert_eq!(servers.calls("/api/v1/album").await, checks);
}

#[tokio::test]
async fn proxy_errors_never_expire_a_ready_album_but_a_missing_id_can_be_rechecked() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Indexing).await;
    servers.phase.store(IMPORTED, Ordering::SeqCst);
    let ready = refresh(&client).await;
    let old = ready.requests[0].album.as_ref().unwrap().id.clone();
    let lookups = servers.calls("/rest/search3").await;
    for status in [404, 503] {
        Mock::given(path("/rest/getAlbum"))
            .and(query_param("id", old.as_str()))
            .respond_with(ResponseTemplate::new(status))
            .with_priority(1)
            .up_to_n_times(1)
            .expect(1)
            .mount(&servers.library)
            .await;
        client.send(Command::Album(old.clone()));
        let failed = wait(&client, |s| {
            s.album_error
                .as_ref()
                .is_some_and(|e| e.contains(&status.to_string()))
        })
        .await;
        assert!(Arc::ptr_eq(&failed.requests, &ready.requests));
        assert_eq!(servers.calls("/rest/search3").await, lookups);
    }
    Mock::given(path("/rest/getAlbum"))
        .and(query_param("id", old.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"failed","error":{"code":70}}
        })))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Record 0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","searchResult3":{"album":[
                {"id":"copy-1","name":"Record 0","artist":"Artist"},
                {"id":"copy-2","name":"Record 0","artist":"Artist"}
            ]}}
        })))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    client.send(Command::Album(old));
    let missing = wait(&client, |s| s.requests[0].stage == Stage::Indexing).await;
    assert!(missing.requests[0].album.is_none());
    assert!(missing.tracks.is_empty());
    assert!(
        missing
            .album_error
            .as_ref()
            .unwrap()
            .contains("no longer available")
    );
    assert_eq!(servers.calls("/rest/search3").await, lookups + 1);
    let recovered = refresh(&client).await;
    assert_eq!(recovered.requests[0].stage, Stage::Ready);
    assert!(
        servers
            .lidarr
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn long_history_shares_queue_reads_unchanged_snapshots_and_library_refreshes() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let servers = Servers::connect(&client).await;
    let count = music_lidarr::STATUS_BATCH * 2 + 1;
    let before = seed(&client, count, Stage::Downloading).await;
    let stable = refresh(&client).await;
    assert!(Arc::ptr_eq(&before.requests, &stable.requests));
    assert_eq!(servers.calls("/api/v1/album").await, count);
    assert_eq!(servers.calls("/api/v1/queue/details").await, 3);
    assert_eq!(servers.calls("/rest/getAlbumList2").await, 1);
    servers.phase.store(IMPORTED, Ordering::SeqCst);
    let done = refresh(&client).await;
    assert!(
        done.requests
            .iter()
            .all(|row| row.stage == Stage::Ready && row.album.is_some())
    );
    assert_eq!(servers.calls("/rest/getAlbumList2").await, 2);
    assert_eq!(servers.calls("/api/v1/queue/details").await, 3);
    assert_eq!(servers.calls("/rest/search3").await, count);
    assert!(
        servers
            .lidarr
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn restored_request_reconciles_after_outage_without_a_second_submission() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Requesting).await;
    servers.phase.store(OFFLINE, Ordering::SeqCst);
    let offline = refresh(&client).await;
    assert_eq!(offline.requests[0].stage, Stage::Requesting);
    assert!(
        offline.requests[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("503")
    );
    servers.phase.store(PENDING, Ordering::SeqCst);
    client.send(Command::Request(client.snapshot().request_rows().target(0)));
    let back = refresh(&client).await;
    assert_eq!(back.requests[0].stage, Stage::Downloading);
    assert!(back.requests[0].detail.is_none());
    assert_eq!(servers.calls("/api/v1/album").await, 2);
    assert!(
        servers
            .lidarr
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn navidrome_outage_after_import_preserves_progress_until_the_album_is_playable() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Downloading).await;
    servers.phase.store(IMPORTED, Ordering::SeqCst);
    Mock::given(path("/rest/search3"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    let offline = refresh(&client).await;
    let row = &offline.requests[0];
    assert_eq!(row.stage, Stage::Indexing);
    assert!(
        row.detail
            .as_deref()
            .is_some_and(|detail| detail.contains("503"))
    );
    assert!(row.album.is_none());
    assert!(
        client
            .diagnostics()
            .contains("navidrome.index  http_status  503")
    );
    client.send(Command::Request(client.snapshot().request_rows().target(0)));
    let online = refresh(&client).await;
    assert_eq!(online.requests[0].stage, Stage::Ready);
    assert!(online.requests[0].detail.is_none());
    assert!(online.requests[0].album.is_some());
    assert_eq!(servers.calls("/api/v1/command").await, 0);
}

#[tokio::test]
async fn background_poll_prioritizes_active_downloads_and_an_explicit_refresh_includes_idle_rows() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 9, Stage::Searching).await;
    servers.phase.store(IDLE, Ordering::SeqCst);
    let idle = refresh(&client).await;
    assert!(idle.requests.iter().all(|r| r.stage == Stage::Monitoring));
    servers.phase.store(PENDING, Ordering::SeqCst);
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(|worker| {
                Arc::make_mut(&mut worker.snapshot.requests)[8].stage = Stage::Searching;
                worker.refresh_requests(false);
            }),
        ))
        .unwrap();
    let done = wait(&client, |s| {
        !s.refreshing_requests && s.requests[8].stage == Stage::Downloading
    })
    .await;
    assert!(
        done.requests[..8]
            .iter()
            .all(|r| r.stage == Stage::Monitoring)
    );
    assert_eq!(servers.calls("/api/v1/album").await, 10);
    assert_eq!(servers.calls("/api/v1/command").await, 1);
    let now = refresh(&client).await;
    assert!(now.requests.iter().all(|r| r.stage == Stage::Downloading));
    assert_eq!(servers.calls("/api/v1/album").await, 19);
    assert_eq!(servers.calls("/api/v1/command").await, 1);
}

#[tokio::test]
async fn a_long_idle_history_shares_one_command_read_per_refresh() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 13, Stage::Searching).await;
    servers.phase.store(IDLE, Ordering::SeqCst);
    for pass in 1..=2 {
        let view = refresh(&client).await;
        assert!(view.requests.iter().all(|r| r.stage == Stage::Monitoring));
        assert_eq!(servers.calls("/api/v1/command").await, pass);
    }
}

#[tokio::test]
async fn refresh_and_resume_can_recover_failed_imports_without_writing_or_claiming_an_idle_search()
{
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Attention).await;
    servers.phase.store(IDLE, Ordering::SeqCst);
    let idle = refresh(&client).await;
    assert_eq!(idle.requests[0].stage, Stage::Attention);
    assert_eq!(servers.calls("/api/v1/history").await, 1);
    client.send(Command::Foreground(false));
    servers.phase.store(IMPORTED, Ordering::SeqCst);
    client.send(Command::Foreground(true));
    let ready = wait(&client, |s| s.requests[0].stage == Stage::Ready).await;
    assert!(ready.requests[0].album.is_some());
    assert_eq!(servers.calls("/api/v1/album").await, 2);
    assert!(
        servers
            .lidarr
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn timer_skips_attention_but_pull_to_refresh_joins_an_active_pass_once() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 2, Stage::Attention).await;
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(|worker| {
                worker.refresh_requests(false);
                assert!(!worker.snapshot.refreshing_requests);
                Arc::make_mut(&mut worker.snapshot.requests)[1].stage = Stage::Importing;
                worker.refresh_requests(false);
                assert!(worker.snapshot.refreshing_requests);
                worker.refresh_requests(true);
                worker.refresh_requests(true);
            }),
        ))
        .unwrap();
    let done = wait(&client, |s| {
        !s.refreshing_requests && s.requests.iter().all(|row| row.stage == Stage::Downloading)
    })
    .await;
    assert_eq!(done.requests.len(), 2);
    assert_eq!(servers.calls("/api/v1/album").await, 2);
    assert_eq!(servers.calls("/api/v1/queue/details").await, 2);
    assert_eq!(servers.calls("/api/v1/command").await, 0);
}

#[tokio::test]
async fn a_user_retry_that_finds_the_album_in_navidrome_beats_a_stale_lidarr_read() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Attention).await;
    servers.phase.store(SLOW, Ordering::SeqCst);
    client.send(Command::RefreshRequests);
    wait(&client, |s| s.refreshing_requests).await;
    client.send(Command::Request(client.snapshot().request_rows().target(0)));
    let ready = wait(&client, |s| s.requests[0].stage == Stage::Ready).await;
    assert!(ready.refreshing_requests);
    let after = wait(&client, |s| !s.refreshing_requests).await;
    assert_eq!(after.requests[0].stage, Stage::Ready);
    assert_eq!(after.requests[0].album, ready.requests[0].album);
    assert_eq!(servers.calls("/api/v1/album").await, 1);
}

#[tokio::test]
async fn an_import_rechecks_the_live_search_without_closing_an_album_or_resetting_playback() {
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 1, Stage::Searching).await;
    Mock::given(path("/rest/search3"))
        .and(query_param("songCount", "60"))
        .and(query_param("query", "Record"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(340))
                .set_body_json(json!({"subsonic-response":{"status":"ok","searchResult3":{}}})),
        )
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&servers.library)
        .await;
    Mock::given(path("/rest/search3"))
        .and(query_param("songCount", "60"))
        .and(query_param("query", "Record"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response":{"status":"ok","searchResult3":{
                "album":[{"id":"new-Record 0","name":"Record 0","artist":"Artist"}],
                "song":[{"id":"imported","title":"A new song"}]
            }}
        })))
        .expect(1)
        .mount(&servers.library)
        .await;
    client.send(Command::Library("Record".into()));
    client.send(Command::Album("album".into()));
    let open = wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(&open.tracks, 0)));
    let playing = wait(&client, |s| s.playing).await;
    let _ = listen(&client, &mut out, 1_920).await;
    servers.phase.store(IMPORTED, Ordering::SeqCst);
    let checked = refresh(&client).await;
    assert_eq!(checked.requests[0].stage, Stage::Ready);
    let updated = wait(&client, |s| !s.results.is_empty()).await;
    assert_eq!(updated.query, "Record");
    assert_eq!(updated.results[0].id, "imported");
    assert_eq!(updated.albums[0].id, "new-Record 0");
    assert_eq!(updated.detail, open.detail);
    assert!(Arc::ptr_eq(&open.tracks, &updated.tracks));
    assert!(Arc::ptr_eq(&playing.queue, &updated.queue));
    assert!(updated.playing && !updated.busy);
    assert_eq!(updated.track_revision, playing.track_revision);
    client.send(Command::CloseAlbum);
    let back = wait(&client, |s| s.detail.is_none() && !s.busy).await;
    assert!(Arc::ptr_eq(&updated.albums, &back.albums));
    servers.library.verify().await;
}

#[tokio::test]
async fn disconnect_stops_remaining_batches_and_drops_late_results() {
    let root = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let servers = Servers::connect(&client).await;
    seed(&client, 16, Stage::Searching).await;
    client.send(Command::RefreshRequests);
    wait(&client, |s| s.refreshing_requests).await;
    client.send(Command::DisconnectLidarr);
    wait(&client, |s| !s.lidarr_connected).await;
    tokio::time::sleep(Duration::from_millis(160)).await;
    let done = client.snapshot();
    assert!(!done.refreshing_requests && done.requests.is_empty());
    assert!(servers.calls("/api/v1/album").await <= music_lidarr::STATUS_BATCH);
    assert!(done.connected);
}

#[tokio::test]
async fn a_lidarr_request_waits_for_its_save_and_can_be_cancelled_while_waiting() {
    for disconnect in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (client, _out) = Client::start(dir.path().into(), 48_000, false);
        let servers = Servers::connect(&client).await;
        let visible = show_catalog(&client, vec![record()]).await;
        let db = fixture_db(&dir);
        db.execute_batch("BEGIN IMMEDIATE;").unwrap();
        client.send(Command::Request(visible.target(0)));
        client.send(Command::Request(visible.target(0)));
        let pending = wait(&client, |s| !s.requests.is_empty()).await;
        assert_eq!(pending.requests[0].stage, Stage::Requesting);
        client.send(Command::RefreshRequests);
        if disconnect {
            client.send(Command::DisconnectLidarr);
            wait(&client, |s| !s.lidarr_connected).await;
        }
        assert!(!client.diagnostics().contains("request_submitted"));
        assert_eq!(servers.calls("/rest/search3").await, 0);
        db.execute_batch("COMMIT;").unwrap();
        client.checkpoint().await;
        if disconnect {
            assert!(client.snapshot().requests.is_empty());
            assert!(!client.diagnostics().contains("request_submitted"));
            assert_eq!(servers.calls("/rest/search3").await, 0);
        } else {
            wait(&client, |s| s.requests[0].stage == Stage::Ready).await;
            assert_eq!(client.diagnostics().matches("request_submitted").count(), 1);
            assert_eq!(servers.calls("/rest/search3").await, 1);
        }
    }
}

#[tokio::test]
async fn a_failed_intent_write_prevents_submission_until_explicit_retry() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let visible = show_catalog(&client, vec![record()]).await;
    let db = fixture_db(&dir);
    db.execute_batch(
        "CREATE TRIGGER unable_to_save BEFORE INSERT ON state
        WHEN NEW.key LIKE 'requests:%'
        BEGIN SELECT RAISE(ABORT, 'private-sqlite-body'); END;",
    )
    .unwrap();
    client.send(Command::Request(visible.target(0)));
    let failed = wait(&client, |s| s.error.is_some()).await;
    assert_eq!(failed.requests[0].stage, Stage::Attention);
    assert!(
        !failed
            .error
            .as_deref()
            .unwrap()
            .contains("private-sqlite-body")
    );
    assert!(!client.diagnostics().contains("private-sqlite-body"));
    assert!(client.diagnostics().contains("request_save_failed"));
    assert_eq!(servers.calls("/rest/search3").await, 0);
    db.execute_batch("DROP TRIGGER unable_to_save;").unwrap();
    client.send(Command::DismissError);
    client.send(Command::Request(failed.request_rows().target(0)));
    client.checkpoint().await;
    wait(&client, |s| s.requests[0].stage == Stage::Ready).await;
    assert_eq!(servers.calls("/rest/search3").await, 1);
}

#[tokio::test]
async fn a_failed_history_read_cannot_overwrite_earlier_requests() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let visible = show_catalog(&client, vec![record()]).await;
    client.send(Command::Request(visible.target(0)));
    wait(&client, |s| {
        s.requests
            .first()
            .is_some_and(|row| row.stage == Stage::Ready)
    })
    .await;
    client.send(Command::DisconnectLidarr);
    client.checkpoint().await;
    let db = fixture_db(&dir);
    let saved = || {
        db.query_row(
            "SELECT data FROM state WHERE key LIKE 'requests:%'",
            [],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .unwrap()
    };
    let original = saved();
    db.execute_batch("ALTER TABLE state RENAME TO temporarily_unavailable;")
        .unwrap();
    client.send(Command::ConnectLidarr(LidarrConnection {
        server: servers.lidarr.uri(),
        api_key: "local".into(),
        root: String::new(),
    }));
    wait(&client, |s| s.lidarr_connected).await;
    assert!(client.diagnostics().contains("requests_unreadable"));
    assert!(client.snapshot().requests_unavailable);
    db.execute_batch("ALTER TABLE temporarily_unavailable RENAME TO state;")
        .unwrap();
    let visible = show_catalog(
        &client,
        vec![Candidate {
            group: "1".into(),
            title: "Record 1".into(),
            ..record()
        }],
    )
    .await;
    client.send(Command::Request(visible.target(0)));
    client.checkpoint().await;
    assert!(saved() == original, "New request replaced unread history");
    assert_eq!(servers.calls("/rest/search3").await, 1);
    assert!(
        client
            .snapshot()
            .error
            .as_deref()
            .unwrap()
            .contains("saved requests")
    );
    client.send(Command::DismissError);
    client.checkpoint().await;
    client.send(Command::RefreshRequests);
    let restored = wait(&client, |s| {
        !s.requests.is_empty() && !s.refreshing_requests
    })
    .await;
    assert!(!restored.requests_unavailable);
    assert_eq!(restored.requests.len(), 1);
    assert_eq!(restored.requests[0].item.group, "0");
    assert_eq!(restored.requests[0].stage, Stage::Ready);
    assert!(saved() == original);
    assert_eq!(servers.calls("/rest/search3").await, 1);
    client.send(Command::Request(restored.suggestion_rows().target(0)));
    let latest = wait(&client, |s| {
        s.requests.len() == 2 && s.requests[0].stage == Stage::Ready
    })
    .await;
    assert_eq!(latest.requests[0].item.group, "1");
    assert_eq!(latest.requests[1].item.group, "0");
    assert_eq!(servers.calls("/rest/search3").await, 2);
}

#[tokio::test]
async fn history_preserves_recognizable_rows_and_archives_the_entire_original() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let servers = Servers::connect(&client).await;
    let known = seed(&client, 2, Stage::Ready).await.requests.clone();
    client.send(Command::DisconnectLidarr);
    client.checkpoint().await;
    let raw =
        serde_json::to_vec(&json!([known[0], {"unknown": "private-request-fragment"}, known[1]]))
            .unwrap();
    let key = format!(
        "requests:{:x}",
        <sha2::Sha256 as sha2::Digest>::digest(servers.lidarr.uri().as_bytes())
    );
    let db = fixture_db(&dir);
    db.execute(
        "INSERT INTO state (key, data) VALUES (?1, ?2)",
        rusqlite::params![&key, &raw],
    )
    .unwrap();
    let login = || {
        Command::ConnectLidarr(LidarrConnection {
            server: servers.lidarr.uri(),
            api_key: "local".into(),
            root: String::new(),
        })
    };
    Mock::given(path("/api/v1/rootfolder"))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&servers.lidarr)
        .await;
    client.send(login());
    wait(&client, |s| s.error.is_some() && !s.lidarr_connecting).await;
    client.checkpoint().await;
    let after_failure = db
        .query_row("SELECT data FROM state WHERE key=?1", [&key], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .unwrap();
    assert!(after_failure == raw);
    client.send(Command::DismissError);
    client.checkpoint().await;
    client.send(login());
    let restored = wait(&client, |s| s.lidarr_connected).await;
    assert_eq!(restored.requests.len(), 2);
    assert_eq!(restored.requests, known);
    assert!(!restored.requests_unavailable);
    assert_eq!(servers.calls("/api/v1/album").await, 0);
    assert_eq!(servers.calls("/rest/search3").await, 0);
    let original = db
        .query_row(
            "SELECT data FROM state WHERE key != ?1 AND data = ?2",
            rusqlite::params![&key, &raw],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .unwrap();
    assert!(original == raw);
    assert!(client.diagnostics().contains("requests_partial"));
    assert!(!client.diagnostics().contains("private-request-fragment"));
    assert!(
        !restored
            .error
            .as_deref()
            .unwrap()
            .contains("private-request-fragment")
    );
}
