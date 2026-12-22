use music_navidrome::{Credentials, Navidrome, PlaylistEdit, PlaylistError, Track, TrackInfo};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers::*};

fn ok(mut data: Value) -> ResponseTemplate {
    data["status"] = json!("ok");
    ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":data}))
}

async fn connect(server: &MockServer) -> Navidrome {
    Mock::given(path("/prefix/rest/getOpenSubsonicExtensions"))
        .respond_with(ok(json!({"openSubsonicExtensions":[{"name":"formPost"}]})))
        .mount(server)
        .await;
    Mock::given(path("/prefix/rest/ping"))
        .respond_with(ok(json!({})))
        .mount(server)
        .await;
    Navidrome::connect(
        &format!("{}/prefix/", server.uri()),
        Credentials::ApiKey("key".into()),
    )
    .await
    .unwrap()
}

fn detail(ids: &[&str]) -> ResponseTemplate {
    let entries: Vec<_> = ids.iter().map(|id| json!({"id":id})).collect();
    ok(
        json!({"playlist":{"id":"p:a","name":"夕方 & rock","songCount":entries.len(),"entry":entries}}),
    )
}

async fn before_after(server: &MockServer, before: &[&str], after: &[&str]) {
    for (priority, ids) in [(1, before), (2, after)] {
        Mock::given(path("/prefix/rest/getPlaylist"))
            .and(body_string_contains("id=p%3Aa"))
            .respond_with(detail(ids))
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(server)
            .await;
    }
}

fn dropped(_: &Request) -> std::io::Error {
    std::io::ErrorKind::ConnectionReset.into()
}

#[tokio::test]
async fn lost_create_reply_reconciles_the_new_id_and_seed_song_once() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    for (priority, data) in [
        (1, json!({"playlists":{}})),
        (
            2,
            json!({"playlists":{"playlist":[{"id":"p:a","name":"夕方 & rock","songCount":1}]}}),
        ),
    ] {
        Mock::given(path("/prefix/rest/getPlaylists"))
            .respond_with(ok(data))
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/prefix/rest/createPlaylist"))
        .and(body_string_contains("name=%E5%A4%95%E6%96%B9+%26+rock"))
        .and(body_string_contains("songId=1%26a"))
        .respond_with_err(dropped)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/prefix/rest/getPlaylist"))
        .respond_with(detail(&["1&a"]))
        .expect(1)
        .mount(&server)
        .await;
    let created = nav
        .create_playlist(" 夕方 & rock ", Some("1&a"))
        .await
        .unwrap();
    assert_eq!(created.info.id, "p:a");
    assert_eq!(created.tracks[0].id, "1&a");
    for r in server.received_requests().await.unwrap() {
        assert!(!r.url.as_str().contains("apiKey"));
        assert!(!String::from_utf8_lossy(&r.body).contains("playlistId="));
    }
}

#[tokio::test]
async fn append_preserves_duplicates_and_reconciles_a_dropped_save_only_once() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    before_after(&server, &["ab", "c"], &["ab", "c", "ab"]).await;
    Mock::given(path("/prefix/rest/updatePlaylist"))
        .and(method("POST"))
        .and(body_string_contains("playlistId=p%3Aa"))
        .and(body_string_contains("songIdToAdd=ab"))
        .respond_with_err(dropped)
        .expect(1)
        .mount(&server)
        .await;
    let playlist = nav
        .edit_playlist("p:a", PlaylistEdit::Append("ab"))
        .await
        .unwrap();
    assert_eq!(playlist.tracks.len(), 3);
    assert_eq!(playlist.tracks[2].id, "ab");
}

#[tokio::test]
async fn an_unconfirmed_change_is_never_replayed() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    before_after(&server, &["ab"], &["ab"]).await;
    Mock::given(path("/prefix/rest/updatePlaylist"))
        .respond_with(ResponseTemplate::new(502))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(
        nav.edit_playlist("p:a", PlaylistEdit::Append("ab"))
            .await
            .unwrap_err(),
        PlaylistError::Unconfirmed(music_http::Error::Status(502))
    );
}

#[tokio::test]
async fn remove_targets_the_chosen_occurrence_even_when_ids_repeat() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    before_after(&server, &["ab", "c", "ab"], &["ab", "c"]).await;
    Mock::given(path("/prefix/rest/updatePlaylist"))
        .and(body_string_contains("playlistId=p%3Aa"))
        .and(body_string_contains("songIndexToRemove=2"))
        .respond_with(ok(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    let visible = ["ab", "c", "ab"].map(|id| {
        Track::new(TrackInfo {
            id: id.into(),
            ..TrackInfo::default()
        })
    });
    let saved = nav
        .edit_playlist(
            "p:a",
            PlaylistEdit::Remove {
                index: 2,
                visible: &visible,
            },
        )
        .await
        .unwrap();
    assert_eq!(&saved.tracks, &visible[..2]);
}

#[tokio::test]
async fn no_write_on_stale_order_readonly_or_bad_entries() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    for (priority, response) in [
        (1, detail(&["b", "a", "a"])),
        (
            2,
            ok(json!({"playlist":{"id":"p:a","name":"Smart","readonly":true}})),
        ),
        (3, detail(&["", "b", "a"])),
    ] {
        Mock::given(path("/prefix/rest/getPlaylist"))
            .respond_with(response)
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(path("/prefix/rest/updatePlaylist"))
        .respond_with(ok(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    let visible = ["a", "b", "a"].map(|id| {
        Track::new(TrackInfo {
            id: id.into(),
            ..TrackInfo::default()
        })
    });
    for expected in [
        PlaylistError::Changed,
        PlaylistError::ReadOnly,
        PlaylistError::Http(music_http::Error::Response),
    ] {
        assert_eq!(
            nav.edit_playlist(
                "p:a",
                PlaylistEdit::Remove {
                    index: 2,
                    visible: &visible
                }
            )
            .await
            .unwrap_err(),
            expected
        );
    }
}

#[tokio::test]
async fn a_partial_playlist_remains_playable_but_cannot_be_edited_by_position() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    Mock::given(path("/prefix/rest/getPlaylist"))
        .respond_with(ok(json!({"playlist":{
            "id":"p:a", "name":"Missing song", "songCount":3,
            "entry":[{"id":"a"},{"id":"b"}]
        }})))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/prefix/rest/updatePlaylist"))
        .respond_with(ok(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    let visible = nav.playlist("p:a").await.unwrap().tracks;
    assert_eq!(visible[1].id, "b");
    assert_eq!(
        nav.edit_playlist(
            "p:a",
            PlaylistEdit::Remove {
                index: 1,
                visible: &visible
            }
        )
        .await
        .unwrap_err(),
        PlaylistError::Incomplete
    );
}

#[tokio::test]
async fn legacy_owner_checks_and_existing_names_prevent_unintended_writes() {
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(ok(json!({})))
        .mount(&server)
        .await;
    Mock::given(path("/rest/getPlaylists"))
        .and(query_param("u", "Listener"))
        .respond_with(ok(json!({"playlists":{"playlist":[
            {"id":"mine","name":"Night","owner":"listener"},
            {"id":"theirs","name":"Shared","owner":"guest"},
            {"id":"smart","name":"Recent","owner":"Listener","readOnly":true}
        ]}})))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/rest/createPlaylist"))
        .respond_with(ok(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    let nav = Navidrome::connect(
        &server.uri(),
        Credentials::Password {
            username: "Listener".into(),
            password: "fixture".into(),
        },
    )
    .await
    .unwrap();
    let items = nav.playlists().await.unwrap();
    assert!(!items[0].readonly && items[1].readonly && items[2].readonly);
    assert_eq!(
        nav.create_playlist("  ", None).await.unwrap_err(),
        PlaylistError::EmptyName
    );
    assert_eq!(
        nav.create_playlist(" Night ", Some("a")).await.unwrap_err(),
        PlaylistError::NameTaken
    );
}

#[tokio::test]
async fn malformed_counts_permissions_and_positional_rows_never_authorize_a_write() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    let invalid = [
        json!({"id":"p","name":"Not a list","entry":[["a"]]}),
        json!({"id":"p","name":"Uncertain count","songCount":null}),
        json!({"id":"p","name":"Uncertain permission","readonly":null}),
        json!({"id":"p","name":"Conflicting permission","readonly":false,"readOnly":true}),
        json!({"id":"p","name":"Wrong shape","entry":{}}),
    ];
    for (index, list) in invalid.iter().enumerate() {
        Mock::given(path("/prefix/rest/getPlaylist"))
            .respond_with(ok(json!({"playlist":list})))
            .with_priority(index as u8 + 1)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(path("/prefix/rest/updatePlaylist"))
        .respond_with(ok(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    for _ in invalid {
        assert_eq!(
            nav.edit_playlist("p", PlaylistEdit::Append("b"))
                .await
                .unwrap_err(),
            PlaylistError::Http(music_http::Error::Response)
        );
    }
}

#[tokio::test]
async fn direct_decode_keeps_occurrences_when_a_large_playlist_omits_its_count() {
    let server = MockServer::start().await;
    let nav = connect(&server).await;
    let entries: Vec<_> = (0..2_000)
        .map(|index| {
            json!({
                "id": format!("t{}", index % 29),
                "title": format!("楽曲 {index}"),
                "artist": "Pia",
                "contributors": [{"role":"performer", "artist": {"id":"unused"}}],
                "replayGain":{"trackGain": -8.0, "trackPeak": 0.94}
            })
        })
        .collect();
    Mock::given(path("/prefix/rest/getPlaylist"))
        .respond_with(ok(json!({"playlist":{
            "id":"p", "name":"Library", "readOnly":true, "entry":entries
        }})))
        .expect(1)
        .mount(&server)
        .await;
    let data = nav.playlist("p").await.unwrap();
    assert_eq!(data.tracks.len(), 2_000);
    assert_eq!(data.info.song_count, 2_000);
    assert!(data.info.readonly);
    assert_eq!(data.tracks[0].id, data.tracks[29].id);
    assert_eq!(data.tracks[29].title, "楽曲 29");
    assert_eq!(data.tracks.last().unwrap().title, "楽曲 1999");
}
