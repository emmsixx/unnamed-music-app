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

#[tokio::test]
async fn only_selected_album_is_requested_for_a_new_artist() {
    let (server, lid, item) = setup(json!([])).await;
    mock(&server, "artist", json!([])).await;
    Mock::given(path("/music/api/v1/album"))
        .and(method("POST"))
        .and(body_partial_json(json!({
            "foreignAlbumId": GROUP, "monitored": true,"addOptions":{"searchForNewAlbum":true},
            "artist":{"foreignArtistId":ARTIST,"qualityProfileId":4,"metadataProfileId":7,
            "monitorNewItems":"none","rootFolderPath":"/music",
            "addOptions":{"albumsToMonitor":[GROUP],"searchForMissingAlbums":false}}
        })))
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
        1
    );
    assert!(requests.iter().all(|r| !r.url.as_str().contains("secret")));
}

#[tokio::test]
async fn existing_album_is_monitored_and_searched_without_an_artist_write() {
    let (server, lid, item) =
        setup(json!([{"id":15,"foreignAlbumId":GROUP,"monitored":false}])).await;
    mock(&server, "queue/details", json!([])).await;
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
