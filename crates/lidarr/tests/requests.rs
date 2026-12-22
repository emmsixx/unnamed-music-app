use music_lidarr::{Candidate, Error, Lidarr, Stage};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};

const GROUP: &str = "1f67ff20-09a2-44ea-93dc-3908f184b349";
const ARTIST: &str = "9262c39a-d339-4389-ad46-7ea3617aa3bf";

async fn mock(server: &MockServer, resource: &str, body: Value) {
    Mock::given(path(format!("/music/api/v1/{resource}")))
        .and(method("GET"))
        .and(header("X-Api-Key", "secret"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}
async fn setup(existing: Value) -> (MockServer, Lidarr, Candidate) {
    let server = MockServer::start().await;
    mock(
        &server,
        "rootfolder",
        json!([{"path":"/music","defaultQualityProfileId":4,"defaultMetadataProfileId":7}]),
    )
    .await;
    mock(&server,"album/lookup",json!([{
        "foreignAlbumId":GROUP,"title":"Title","artist":{"artistName":"Artist","foreignArtistId":ARTIST},
        "releases":[{"foreignReleaseId":"edition-id"}]
    }])).await;
    mock(&server, "album", existing).await;
    let lid = Lidarr::connect(&format!("{}/music", server.uri()), "secret", "")
        .await
        .unwrap();
    let item = lid.lookup("Title").await.unwrap().pop().unwrap();
    (server, lid, item)
}

async fn before_add(after: Value) -> (MockServer, Lidarr, Candidate) {
    let (server, lid, item) = setup(after).await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("GET"))
        .and(query_param("foreignAlbumId", GROUP))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    (server, lid, item)
}

fn added_album() -> Value {
    json!([{"id":42,"foreignAlbumId":GROUP,"artist":{"foreignArtistId":ARTIST},"monitored":true}])
}

// Two reads straddle the single monitor PUT.
async fn before_monitor(id: u64) -> (MockServer, Lidarr, Candidate) {
    let mut saved = added_album();
    saved[0]["id"] = json!(id);
    let state = setup(saved.clone()).await;
    saved[0]["monitored"] = json!(false);
    Mock::given(path("/music/api/v1/album"))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(saved))
        .with_priority(2)
        .up_to_n_times(1)
        .expect(1)
        .mount(&state.0)
        .await;
    state
}

#[tokio::test]
async fn ambiguous_inventory_cannot_authorize_an_artist_or_album_write() {
    let exact = added_album()[0].clone();
    for (albums, artists) in [
        (json!([null]), json!([])),
        (json!([{"foreignAlbumId":"another"}]), json!([])),
        (json!([exact, exact]), json!([])),
        (json!([]), json!([{}])),
        (json!([]), json!([{"foreignArtistId":"another"}])),
        (json!([]), json!([{"foreignArtistId":ARTIST}])),
        (
            json!([]),
            json!([
                {"id":12,"foreignArtistId":ARTIST},{"id":19,"foreignArtistId":ARTIST}
            ]),
        ),
    ] {
        let (server, lid, item) = setup(albums).await;
        mock(&server, "artist", artists).await;
        mock(&server, "queue/details", json!([])).await;
        mock(&server, "command", json!([])).await;
        assert!(lid.request(&item).await.is_err());
        assert!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .all(|r| r.method == "GET")
        );
    }
}

#[tokio::test]
async fn incomplete_album_or_queue_cannot_authorize_a_search() {
    let mut no_artist = added_album();
    no_artist[0]["artist"] = Value::Null;
    let mut no_monitor = added_album();
    no_monitor[0]["monitored"] = Value::Null;
    let mut invalid_stats = added_album();
    invalid_stats[0]["statistics"] = json!({"trackFileCount":"unknown"});
    for (album, queue) in [
        (no_artist, json!([])),
        (no_monitor, json!([])),
        (invalid_stats, json!([])),
        (added_album(), json!([{}])),
        (added_album(), json!([{"albumId":15}])),
    ] {
        let (server, lid, item) = setup(album).await;
        mock(&server, "queue/details", queue).await;
        mock(&server, "command", json!([])).await;
        assert!(lid.request(&item).await.is_err());
        assert!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .all(|r| r.method == "GET")
        );
    }
}

#[tokio::test]
async fn a_monitor_acknowledgment_requires_the_same_album_before_searching() {
    let mut before = added_album();
    before[0]["monitored"] = json!(false);
    let (server, lid, item) = setup(before).await;
    mock(&server, "queue/details", json!([])).await;
    mock(&server, "command", json!([])).await;
    Mock::given(path("/music/api/v1/album/monitor"))
        .and(method("PUT"))
        .respond_with(ResponseTemplate::new(202))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(lid.request(&item).await, Err(Error::Unconfirmed));
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method != "POST")
    );
}

#[tokio::test]
async fn work_started_during_monitoring_suppresses_a_second_search() {
    let (server, lid, item) = before_monitor(42).await;
    Mock::given(path("/music/api/v1/queue/details"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    mock(
        &server,
        "queue/details",
        json!([{"albumId":42,"status":"downloading"}]),
    )
    .await;
    mock(&server, "command", json!([])).await;
    Mock::given(path("/music/api/v1/album/monitor"))
        .and(method("PUT"))
        .respond_with(ResponseTemplate::new(202))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(lid.request(&item).await, Ok(Stage::Downloading));
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method != "POST")
    );
}

#[tokio::test]
async fn a_search_started_during_an_album_add_is_not_repeated() {
    let (server, lid, item) = before_add(added_album()).await;
    mock(&server, "artist", json!([])).await;
    mock(&server, "queue/details", json!([])).await;
    mock(
        &server,
        "command",
        json!([{"id":2,"name":"AlbumSearch","body":{"albumIds":[42]},"status":"queued"}]),
    )
    .await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("POST"))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(lid.request(&item).await, Ok(Stage::Searching));
    let calls = server.received_requests().await.unwrap();
    assert_eq!(calls.iter().filter(|r| r.method != "GET").count(), 1);
}

#[tokio::test]
async fn only_selected_album_is_requested_for_a_new_artist() {
    let (server, lid, item) = before_add(added_album()).await;
    mock(&server, "artist", json!([])).await;
    mock(&server, "queue/details", json!([])).await;
    mock(&server, "command", json!([])).await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("POST"))
        .and(body_partial_json(json!({
            "foreignAlbumId": GROUP, "monitored": true,"addOptions":{"searchForNewAlbum":false},
            "artist":{"foreignArtistId":ARTIST,"qualityProfileId":4,"metadataProfileId":7,
            "monitorNewItems":"none","rootFolderPath":"/music",
            "addOptions":{"albumsToMonitor":[GROUP],"searchForMissingAlbums":false}}
        })))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/music/api/v1/command"))
        .and(method("POST"))
        .and(body_json(json!({"name":"AlbumSearch","albumIds":[42]})))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(lid.request(&item).await, Ok(Stage::Searching));
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.method.as_str() != "GET")
            .count(),
        2
    );
    let calls: Vec<_> = requests
        .iter()
        .map(|r| (r.method.as_str(), r.url.path()))
        .collect();
    assert!(calls.ends_with(&[
        ("POST", "/music/api/v1/album"),
        ("GET", "/music/api/v1/album"),
        ("GET", "/music/api/v1/queue/details"),
        ("GET", "/music/api/v1/command"),
        ("POST", "/music/api/v1/command"),
    ]));
    assert!(requests.iter().all(|r| !r.url.as_str().contains("secret")));
}

#[tokio::test]
async fn adding_an_album_to_an_existing_artist_preserves_its_server_settings() {
    let (server, lid, item) = before_add(added_album()).await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .with_priority(2)
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let settings = json!({
        "id":15,"foreignArtistId":ARTIST,"artistName":"Artist",
        "monitored":false,"monitorNewItems":"all","tags":[4],
        "qualityProfileId":18,"metadataProfileId":21,"path":"/existing/folder"
    });
    mock(&server, "artist", json!([settings.clone()])).await;
    mock(
        &server,
        "queue/details",
        json!([{"albumId":42,"status":"downloading"}]),
    )
    .await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("POST"))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(lid.request(&item).await, Ok(Stage::Downloading));
    let calls = server.received_requests().await.unwrap();
    let writes = calls
        .iter()
        .filter(|r| r.method.as_str() != "GET")
        .collect::<Vec<_>>();
    assert_eq!(writes.len(), 1);
    let body = writes[0].body_json::<Value>().unwrap();
    assert_eq!(body["artist"], settings);
    assert_eq!(body["foreignAlbumId"], GROUP);
    assert_eq!(body["addOptions"]["searchForNewAlbum"], false);
}

#[tokio::test]
async fn a_second_album_waits_for_initial_artist_monitoring_and_rechecks_the_server_id() {
    let (server, lid, item) = before_monitor(48).await;
    let adding = json!({"foreignArtistId":ARTIST,"addOptions":{"albumsToMonitor":["another"]}});
    Mock::given(path("/music/api/v1/album"))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id":19,"foreignAlbumId":GROUP,"artist":adding,"monitored":true
        }])))
        .with_priority(1)
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/music/api/v1/artist"))
        .and(query_param("mbId", ARTIST))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([adding])))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    mock(&server, "artist", json!([{"foreignArtistId":ARTIST}])).await;
    mock(&server, "queue/details", json!([])).await;
    mock(&server, "command", json!([])).await;
    for (verb, path_end, body) in [
        (
            "PUT",
            "album/monitor",
            json!({"albumIds":[48],"monitored":true}),
        ),
        (
            "POST",
            "command",
            json!({"name":"AlbumSearch","albumIds":[48]}),
        ),
    ] {
        Mock::given(path(format!("/music/api/v1/{path_end}")))
            .and(method(verb))
            .and(body_json(body))
            .respond_with(ResponseTemplate::new(201))
            .expect(1)
            .mount(&server)
            .await;
    }
    assert_eq!(lid.request(&item).await, Ok(Stage::Searching));
    let calls = server.received_requests().await.unwrap();
    assert_eq!(
        calls.iter().filter(|r| r.method.as_str() != "GET").count(),
        2
    );
}

#[tokio::test]
async fn a_new_album_is_never_searched_without_confirming_its_artist_id_and_monitor_flag() {
    for after in [
        json!([]),
        json!([{"id":42,"foreignAlbumId":"different","artist":{"foreignArtistId":ARTIST},"monitored":true}]),
        json!([{"id":42,"foreignAlbumId":GROUP,"monitored":true}]),
        json!([{"id":42,"foreignAlbumId":GROUP,"artist":{"foreignArtistId":"wrong"},"monitored":true}]),
        json!([{"id":42,"foreignAlbumId":GROUP,"artist":{"foreignArtistId":ARTIST},"monitored":false}]),
    ] {
        let (server, lid, item) = before_add(after).await;
        mock(&server, "artist", json!([])).await;
        Mock::given(path("/music/api/v1/album"))
            .and(method("POST"))
            .respond_with(ResponseTemplate::new(201))
            .expect(1)
            .mount(&server)
            .await;
        assert!(matches!(
            lid.request(&item).await,
            Err(Error::Lookup | Error::Unconfirmed)
        ));
        let calls = server.received_requests().await.unwrap();
        assert_eq!(
            calls.iter().filter(|r| r.method.as_str() != "GET").count(),
            1
        );
    }
}

#[tokio::test]
async fn a_lost_album_reply_can_confirm_existing_work_but_never_triggers_a_second_write() {
    for (queue, expected) in [
        (json!([]), Err(Error::Unconfirmed)),
        (
            json!([{"albumId":42,"status":"downloading"}]),
            Ok(Stage::Downloading),
        ),
    ] {
        let (server, lid, item) = before_add(added_album()).await;
        mock(&server, "artist", json!([])).await;
        mock(&server, "queue/details", queue).await;
        Mock::given(path("/music/api/v1/album"))
            .and(method("POST"))
            .respond_with(ResponseTemplate::new(502))
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(lid.request(&item).await, expected);
        assert_eq!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .filter(|r| r.method.as_str() != "GET")
                .count(),
            1
        );
    }
}

#[tokio::test]
async fn an_active_album_search_cannot_be_submitted_twice() {
    let (server, lid, item) = setup(added_album()).await;
    mock(&server, "queue/details", json!([])).await;
    mock(
        &server,
        "command",
        json!([
            {"id":11,"name":"AlbumSearch","body":{"albumIds":[7,42]},"status":"started"},
            {"id":8,"name":"AlbumSearch","body":{"albumIds":[42]},"status":"completed"},
            {"id":17,"name":"AlbumSearch","body":{"albumIds":[2]},"status":"failed"}
        ]),
    )
    .await;
    assert_eq!(lid.request(&item).await, Ok(Stage::Searching));
    let calls = server.received_requests().await.unwrap();
    assert!(calls.iter().all(|r| r.method.as_str() == "GET"));
}

#[tokio::test]
async fn idle_albums_distinguish_running_finished_failed_and_expired_commands() {
    let albums: Vec<_> = (1..=10)
        .map(|id| {
            json!({
                "id":id, "foreignAlbumId":id.to_string(), "monitored":id!=8,
                "artist":{"foreignArtistId":ARTIST,"monitored":id!=9}
            })
        })
        .collect();
    let (server, lid, item) = setup(json!(albums)).await;
    mock(&server, "queue/details", json!([])).await;
    mock(&server, "history", json!({"records":[]})).await;
    Mock::given(path("/music/api/v1/command"))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id":15,"name":"AlbumSearch","body":{"albumIds":[1]},"status":"queued"},
            {"id":17,"name":"AlbumSearch","body":{"albumIds":[2]},"status":"started"},
            {"id":18,"name":"AlbumSearch","body":{"albumIds":[3,10]},"status":"completed","result":"successful"},
            {"id":14,"name":"AlbumSearch","body":{"albumIds":[3,4]},"status":"failed"},
            {"id":20,"name":"AlbumSearch","body":{"albumIds":[5]},"status":"cancelled"},
            {"id":21,"name":"AlbumSearch","body":{"albumIds":[6]},"status":"completed","result":"unsuccessful"},
            {"id":25,"name":"ArtistSearch","body":{"artistId":7},"status":"started"},
            {"id":19,"name":"AlbumSearch","body":{"albumIds":[10]},"status":"aborted"}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    let mut items: Vec<_> = (1..=10)
        .map(|id| Candidate {
            group: id.to_string(),
            ..item.clone()
        })
        .collect();
    use Stage::*;
    assert_eq!(
        lid.statuses(&mut items).await,
        [
            Searching, Searching, Monitoring, Attention, Attention, Attention, Monitoring,
            Attention, Attention, Attention
        ]
        .map(Ok)
    );
}

#[tokio::test]
async fn an_invalid_command_list_cannot_authorize_a_second_search() {
    let (server, lid, item) = setup(added_album()).await;
    mock(&server, "queue/details", json!([])).await;
    mock(
        &server,
        "command",
        json!([{"id":3,"name":"AlbumSearch","status":"started"}]),
    )
    .await;
    assert_eq!(
        lid.request(&item).await,
        Err(Error::Http(music_http::Error::Response))
    );
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn existing_album_is_monitored_and_searched_without_an_artist_write() {
    let (server, lid, item) = before_monitor(15).await;
    mock(&server, "queue/details", json!([])).await;
    mock(&server, "command", json!([])).await;
    for (verb, route, body) in [
        (
            "PUT",
            "album/monitor",
            json!({"albumIds":[15],"monitored":true}),
        ),
        (
            "POST",
            "command",
            json!({"name":"AlbumSearch","albumIds":[15]}),
        ),
    ] {
        Mock::given(path(format!("/music/api/v1/{route}")))
            .and(method(verb))
            .and(body_json(body))
            .respond_with(ResponseTemplate::new(202))
            .expect(1)
            .mount(&server)
            .await;
    }
    assert_eq!(lid.request(&item).await, Ok(Stage::Searching));
}

#[tokio::test]
async fn queued_or_imported_album_is_not_added_twice() {
    for (files, want) in [(0, Stage::Downloading), (9, Stage::Indexing)] {
        let (server, lid, mut item) =
            setup(json!([{"id":77,"foreignAlbumId":GROUP,"statistics":{"trackFileCount":files}}]))
                .await;
        mock(
            &server,
            "queue/details",
            json!([{"albumId":77,"status":"downloading"}]),
        )
        .await;
        assert_eq!(lid.request(&item).await.unwrap(), want);
        assert_eq!(lid.status(&mut item).await.unwrap(), want);
        assert!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .all(|r| r.method.as_str() == "GET")
        );
    }
}

#[tokio::test]
async fn ambiguous_post_failure_rechecks_without_another_write() {
    let (server, lid, item) = setup(json!([])).await;
    mock(&server, "artist", json!([])).await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("POST"))
        .respond_with(ResponseTemplate::new(502))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(lid.request(&item).await, Err(Error::Unconfirmed));
    let checks = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() == "GET" && r.url.path().ends_with("/album"))
        .count();
    assert_eq!(checks, 2);
}

#[tokio::test]
async fn history_distinguishes_imports_incomplete_albums_and_failed_downloads() {
    use Stage::*;
    let events = [
        ("grabbed", Downloading),
        ("downloadFailed", Attention),
        ("albumImportIncomplete", Attention),
        ("trackFileImported", Importing),
        ("downloadImported", Indexing),
        ("downloadIgnored", Attention),
        ("trackFileDeleted", Attention),
        ("trackFileRenamed", Monitoring),
        ("downloadFolderImported", Indexing),
        ("futureEvent", Monitoring),
    ];
    let (server, lid, mut item) = setup(added_album()).await;
    mock(&server, "queue/details", json!([])).await;
    mock(&server, "command", json!([])).await;
    for (event, expected) in events {
        let _history = Mock::given(path("/music/api/v1/history"))
            .and(query_param("albumId", "42"))
            .and(query_param("pageSize", "1"))
            .and(query_param("sortKey", "date"))
            .and(query_param("sortDirection", "descending"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "records":[{"albumId":42,"eventType":event}]
            })))
            .expect(1)
            .mount_as_scoped(&server)
            .await;
        assert_eq!(lid.status(&mut item).await, Ok(expected), "{event}");
    }
}

#[tokio::test]
async fn queue_states_take_precedence_over_download_client_completion_and_old_history() {
    use Stage::*;
    let (server, lid, mut item) = setup(json!([{"id":42,"foreignAlbumId":GROUP}])).await;
    for (state, expected) in [
        ("downloadFailed", Attention),
        ("downloadFailedPending", Attention),
        ("importBlocked", Attention),
        ("importPending", Importing),
        ("importing", Importing),
        ("importFailed", Attention),
        ("imported", Indexing),
        ("ignored", Attention),
    ] {
        let _queue = Mock::given(path("/music/api/v1/queue/details"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                "albumId":42,"trackedDownloadState":state,"status":"completed"
            }])))
            .expect(2)
            .mount_as_scoped(&server)
            .await;
        assert_eq!(lid.status(&mut item).await, Ok(expected), "{state}");
        assert_eq!(lid.request(&item).await, Ok(expected), "{state}");
    }
    let reads = server.received_requests().await.unwrap();
    assert!(
        reads
            .iter()
            .all(|r| r.method.as_str() == "GET" && !r.url.path().ends_with("/history"))
    );
}

#[tokio::test]
async fn an_incomplete_import_is_never_treated_as_a_finished_album_or_submitted_again() {
    let (server, lid, mut item) = setup(json!([{
        "id":42,"foreignAlbumId":GROUP,
        "statistics":{"trackFileCount":1,"trackCount":1,"totalTrackCount":10}
    }]))
    .await;
    for (queue, expected) in [
        (
            json!([{"albumId":42,"trackedDownloadState":"importing"}]),
            Stage::Importing,
        ),
        (json!([]), Stage::Attention),
    ] {
        let _queue = Mock::given(path("/music/api/v1/queue/details"))
            .respond_with(ResponseTemplate::new(200).set_body_json(queue))
            .expect(2)
            .mount_as_scoped(&server)
            .await;
        assert_eq!(lid.status(&mut item).await, Ok(expected));
        assert_eq!(lid.request(&item).await, Ok(expected));
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn batch_checks_share_one_queue_read_and_keep_album_states_separate() {
    let (server, lid, first) = setup(json!([
        {"id":5, "foreignAlbumId":GROUP, "releases":[{"foreignReleaseId":"updated"}]},
        {"id":7, "foreignAlbumId":"b"},
        {"id":9, "foreignAlbumId":"c", "statistics":{"trackFileCount":1}},
        {"id":12, "foreignAlbumId":"d"}
    ]))
    .await;
    Mock::given(path("/music/api/v1/queue/details"))
        .and(query_param("includeAlbum", "false"))
        .and(query_param("albumIds", "5"))
        .and(query_param("albumIds", "7"))
        .and(query_param("albumIds", "12"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"albumId":888,"album":{"id":5},"trackedDownloadStatus":"error"},
            {"album":{"id":7},"trackedDownloadState":"importPending"},
            {"albumId":5,"status":"downloading"}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/music/api/v1/history"))
        .and(query_param("albumId", "12"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "records":[{"albumId":12,"eventType":"downloadFailed"}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let mut items = [GROUP, "b", "c", "d"].map(|group| Candidate {
        group: group.into(),
        ..first.clone()
    });
    assert_eq!(
        lid.statuses(&mut items).await,
        [
            Ok(Stage::Downloading),
            Ok(Stage::Importing),
            Ok(Stage::Indexing),
            Ok(Stage::Attention)
        ]
    );
    assert_eq!(items[0].editions, ["updated"]);
    let calls = server.received_requests().await.unwrap();
    assert!(calls.iter().all(|call| call.method.as_str() == "GET"));
    let queue = calls
        .iter()
        .find(|call| call.url.path().ends_with("/queue/details"))
        .unwrap();
    assert_eq!(
        queue
            .url
            .query_pairs()
            .filter(|(key, _)| key == "albumIds")
            .map(|(_, val)| val.into_owned())
            .collect::<Vec<_>>(),
        ["5", "7", "12"]
    );
}

#[tokio::test]
async fn one_failed_read_preserves_other_albums_and_never_writes() {
    let (server, lid, first) = setup(json!([
        {"id":5,"foreignAlbumId":GROUP},
        {"id":6,"foreignAlbumId":"imported","statistics":{"trackFileCount":7}},
        {"id":7,"foreignAlbumId":"wrong-artist","artist":{"foreignArtistId":"wrong"}}
    ]))
    .await;
    Mock::given(path("/music/api/v1/queue/details"))
        .and(query_param("albumIds", "5"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&server)
        .await;
    let mut items = [GROUP, "missing", "imported", "wrong-artist"].map(|group| Candidate {
        group: group.into(),
        ..first.clone()
    });
    assert_eq!(
        lid.statuses(&mut items).await,
        [
            Err(Error::Http(music_http::Error::Status(503))),
            Err(Error::Unconfirmed),
            Ok(Stage::Indexing),
            Err(Error::Lookup)
        ]
    );
    assert_eq!(lid.request(&items[3]).await, Err(Error::Lookup));
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|call| call.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn imported_albums_never_read_the_entire_queue() {
    let (server, lid, item) = setup(json!([
        {"id":3,"foreignAlbumId":GROUP,"statistics":{"trackFileCount":2}}
    ]))
    .await;
    let mut items = vec![item; music_lidarr::STATUS_BATCH + 1];
    assert!(
        lid.statuses(&mut items)
            .await
            .into_iter()
            .all(|state| state == Ok(Stage::Indexing))
    );
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(
                |call| !call.url.path().contains("/queue") && !call.url.path().contains("/history")
            )
    );
}
