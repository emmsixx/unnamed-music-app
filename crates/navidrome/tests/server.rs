use music_navidrome::{Credentials, Format, Navidrome};
use serde_json::json;
use std::io::{Read, Seek, SeekFrom};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};

fn response(body: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":body}))
}

#[tokio::test]
async fn password_auth_uses_unique_salts_and_handles_legacy_servers() {
    let server = MockServer::start().await;
    for name in ["ping", "search3"] {
        Mock::given(path(format!("/nd/rest/{name}")))
            .and(query_param("u", "a&b"))
            .respond_with(response(
                json!({"status":"ok","searchResult3":{"album":[{"id":"01Z","name":"First"}]}}),
            ))
            .expect(1)
            .mount(&server)
            .await;
    }
    let nav = Navidrome::connect(
        &format!("{}/nd", server.uri()),
        Credentials::Password {
            username: "a&b".into(),
            password: "hello-private".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(nav.search("猫 + rock").await.unwrap().albums[0].id, "01Z");
    let requests = server.received_requests().await.unwrap();
    let mut prev = String::new();
    for req in &requests[1..] {
        assert!(!req.url.as_str().contains("hello-private"));
        let args: std::collections::HashMap<_, _> = req.url.query_pairs().collect();
        assert_ne!(args["s"], prev);
        assert_eq!(
            args["t"],
            format!(
                "{:x}",
                <md5::Md5 as md5::Digest>::digest(format!("hello-private{}", args["s"]))
            )
        );
        prev = args["s"].to_string();
    }
}

#[tokio::test]
async fn api_key_and_range_reader_keep_reverse_proxy_path() {
    let server = MockServer::start().await;
    Mock::given(path("/prefix/rest/getOpenSubsonicExtensions"))
        .respond_with(response(json!({"status":"ok","openSubsonicExtensions":[{"name":"formPost"},{"name":"apiKeyAuthentication"}]})))
        .mount(&server).await;
    Mock::given(path("/prefix/rest/ping"))
        .and(method("POST"))
        .and(body_string_contains("apiKey=k%26k"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    // Force a jump beyond the read-ahead window, even on a fast loopback link.
    const END: usize = 3 * 1024 * 1024;
    Mock::given(path("/prefix/rest/stream"))
        .and(header("Range", format!("bytes={}-", END - 3)))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header(
                    "Content-Range",
                    format!("bytes {}-{}/{END}", END - 3, END - 1),
                )
                .set_body_raw(b"789".to_vec(), "audio/flac"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let mut body = vec![0; END];
    body[..3].copy_from_slice(b"012");
    body[END - 3..].copy_from_slice(b"789");
    Mock::given(path("/prefix/rest/stream"))
        .and(query_param("id", "a:b"))
        .and(query_param("apiKey", "k&k"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Accept-Ranges", "bytes")
                .set_body_bytes(body),
        )
        .mount(&server)
        .await;
    let nav = Navidrome::connect(
        &format!("{}/prefix/", server.uri()),
        Credentials::ApiKey("k&k".into()),
    )
    .await
    .unwrap();
    assert!(nav.capabilities.api_key && nav.capabilities.form_post);
    let mut reader = nav.stream("a:b", Format::Original, 0).await.unwrap();
    tokio::task::spawn_blocking(move || {
        let mut buf = [0; 3];
        reader.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"012");
        reader.seek(SeekFrom::End(-3)).unwrap();
        reader.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"789");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn subsonic_failure_inside_http_success_is_safe() {
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(
            json!({"status":"failed","error":{"code":40,"message":"secret"}}),
        ))
        .mount(&server)
        .await;
    let err = Navidrome::connect(&server.uri(), Credentials::ApiKey("private".into()))
        .await
        .err()
        .unwrap();
    assert_eq!(err, music_http::Error::Unauthorized);
    assert!(!format!("{err:?}").contains("secret"));
}

#[tokio::test]
async fn discovery_search_omits_songs_and_rejects_unrelated_or_incomplete_responses() {
    use music_http::Error;
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    for (term, data) in [
        (
            "found",
            json!({"status":"ok","searchResult3":{"album":[{"id":"a"}],"song":[{}]}}),
        ),
        ("none", json!({"status":"ok","searchResult3":{}})),
        (
            "invalid",
            json!({"status":"ok","searchResult3":{"album":[{"name":"no ID"}]}}),
        ),
        ("wrong", json!({"status":"ok","albumList2":{}})),
        ("array", json!({"status":"ok","searchResult3":[]})),
        (
            "positional",
            json!({"status":"ok","searchResult3":{"album":[["album-id"]]}}),
        ),
        (
            "null",
            json!({"status":"ok","searchResult3":{"album":null}}),
        ),
    ] {
        Mock::given(path("/rest/search3"))
            .and(query_param("query", term))
            .and(query_param("songCount", "0"))
            .and(query_param("artistCount", "0"))
            .respond_with(response(data))
            .expect(1)
            .mount(&server)
            .await;
    }
    for (id, data) in [
        (
            "a",
            json!({"status":"ok","album":{"id":"b","song":[{"id":"track"}]}}),
        ),
        ("b", json!({"status":"ok","album":{"id":"b","song":[{}]}})),
        ("c", json!({"status":"ok"})),
        (
            "d",
            json!({"status":"ok","album":{"id":"d","song":[
                {"id":"1","albumId":"d"},{"id":"2","albumId":"other"}
            ]}}),
        ),
        (
            "legacy",
            json!({"status":"ok","album":{"song":[
                {"id":"1"},{"id":"2","albumId":""},{"id":"3","albumId":"legacy"}
            ]}}),
        ),
    ] {
        Mock::given(path("/rest/getAlbum"))
            .and(query_param("id", id))
            .respond_with(response(data))
            .expect(1)
            .mount(&server)
            .await;
    }
    let nav = Navidrome::connect(&server.uri(), Credentials::ApiKey("fixture".into()))
        .await
        .unwrap();
    assert_eq!(nav.search_albums("found").await.unwrap()[0].id, "a");
    assert!(nav.search_albums("none").await.unwrap().is_empty());
    for term in ["invalid", "wrong", "array", "positional", "null"] {
        assert_eq!(nav.search_albums(term).await, Err(Error::Response));
    }
    for id in ["a", "b", "c", "d"] {
        assert_eq!(nav.tracks(id).await, Err(Error::Response));
    }
    assert_eq!(nav.tracks("legacy").await.unwrap().len(), 3);
}

#[tokio::test]
async fn album_lookup_follows_full_pages_and_rejects_invalid_continuations() {
    use music_http::Error;
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    Mock::given(path("/rest/search3"))
        .and(query_param("songCount", "0"))
        .and(query_param("artistCount", "0"))
        .respond_with(|req: &wiremock::Request| {
            let value = |name: &str| {
                req.url
                    .query_pairs()
                    .find(|(k, _)| k == name)
                    .map(|(_, value)| value)
            };
            let term = value("query").unwrap();
            let count = value("albumCount").unwrap().parse::<usize>().unwrap();
            let offset = value("albumOffset").map_or(0, |v| v.parse::<usize>().unwrap());
            assert!((1..=500).contains(&count));
            assert_eq!(offset % count, 0);
            let mut rows = (offset..offset + count)
                .map(|i| json!({"id":format!("id-{i}")}))
                .collect::<Vec<_>>();
            match term.as_ref() {
                "overfull" => rows.push(json!({"id":"extra"})),
                "exact" if offset > 0 => rows.clear(),
                "partial" if offset == count => rows.truncate(1),
                "repeat" if offset > 0 => rows[0] = json!({"id":"id-0"}),
                "bad" if offset > 0 => {
                    return response(json!({"status":"ok","searchResult3":{"album":null}}));
                }
                "broken" if offset > 0 => return ResponseTemplate::new(503),
                _ => {}
            }
            response(json!({"status":"ok","searchResult3":{"album":rows}}))
        })
        .mount(&server)
        .await;

    let nav = Navidrome::connect(&server.uri(), Credentials::ApiKey("fixture".into()))
        .await
        .unwrap();
    let page = nav.search_albums("exact").await.unwrap();
    let both = nav.search_albums("partial").await.unwrap();
    assert_eq!(both.len(), page.len() + 1);
    assert!(both.starts_with(&page));
    assert_eq!(both.last().unwrap().id, format!("id-{}", page.len()));
    for term in ["repeat", "bad", "overfull"] {
        assert_eq!(nav.search_albums(term).await, Err(Error::Response));
    }
    assert_eq!(nav.search_albums("broken").await, Err(Error::Status(503)));
    assert_eq!(nav.search_albums("endless").await, Err(Error::TooLarge));
}

#[tokio::test]
async fn a_single_character_retries_quoted_only_after_a_valid_empty_search() {
    use music_http::Error;
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    for (term, data, calls) in [
        ("Q", json!({}), 2),
        (r#""Q""#, json!({"album":[{"id":"found"}]}), 2),
        ("黒", json!({"album":[{"id":"kanji"}]}), 1),
        ("+", json!({"song":[{"id":"song"}]}), 1),
        ("X", json!({"album":null}), 1),
        ("LP", json!({}), 1),
    ] {
        Mock::given(path("/rest/search3"))
            .and(query_param("query", term))
            .respond_with(response(json!({"status":"ok","searchResult3":data})))
            .expect(calls)
            .mount(&server)
            .await;
    }
    let nav = Navidrome::connect(&server.uri(), Credentials::ApiKey("fixture".into()))
        .await
        .unwrap();
    assert_eq!(nav.search("Q").await.unwrap().albums[0].id, "found");
    assert_eq!(nav.search_albums("Q").await.unwrap()[0].id, "found");
    assert_eq!(nav.search_albums("黒").await.unwrap()[0].id, "kanji");
    assert_eq!(nav.search("+").await.unwrap().tracks[0].id, "song");
    assert_eq!(nav.search_albums("X").await, Err(Error::Response));
    assert!(nav.search_albums("LP").await.unwrap().is_empty());
}

#[tokio::test]
async fn search_cursor_belongs_to_its_original_session_and_query() {
    use music_http::Error;
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    let rows = (0..60)
        .map(|i| json!({"id":i.to_string()}))
        .collect::<Vec<_>>();
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Recorded"))
        .and(query_param("albumOffset", "0"))
        .respond_with(response(
            json!({"status":"ok","searchResult3":{"album":rows}}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/rest/search3"))
        .and(query_param("query", "Recorded"))
        .and(query_param("albumOffset", "60"))
        .and(query_param("songCount", "0"))
        .respond_with(response(json!({"status":"ok","searchResult3":{}})))
        .expect(1)
        .mount(&server)
        .await;
    let credentials = Credentials::ApiKey("fixture".into());
    let first = Navidrome::connect(&server.uri(), credentials.clone())
        .await
        .unwrap();
    let second = Navidrome::connect(&server.uri(), credentials)
        .await
        .unwrap();
    let page = first.search("Recorded").await.unwrap();
    assert!(page.next_songs.is_none());
    let next = page.next_albums.unwrap();
    assert!(matches!(
        second.continue_search(&next).await,
        Err(Error::Interrupted)
    ));
    let end = first.clone().continue_search(&next).await.unwrap();
    assert!(end.albums.is_empty() && end.next_albums.is_none());
}

#[tokio::test]
async fn an_odd_server_version_does_not_block_sign_in() {
    for (version, shown) in [
        (json!(3), None),
        (json!(null), None),
        (json!(["0.58"]), None),
        (json!("x".repeat(80)), None),
        (json!(""), None),
        (json!("0.49.3"), Some("0.49.3")),
        (json!("0.58.0 (af2c8b1)"), Some("0.58.0")),
    ] {
        let server = MockServer::start().await;
        Mock::given(path("/music/rest/ping"))
            .respond_with(response(json!({"status":"ok","serverVersion":version})))
            .mount(&server)
            .await;
        let nav = Navidrome::connect(
            &format!("{}/music/", server.uri()),
            Credentials::ApiKey("fixture".into()),
        )
        .await
        .unwrap();
        assert_eq!(nav.version.as_deref(), shown);
        assert_eq!(nav.address(), format!("{}/music", server.uri()));
    }
}

#[tokio::test]
async fn a_failed_play_report_is_not_sent_again() {
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    Mock::given(path("/rest/scrobble"))
        .and(query_param("id", "a:b"))
        .and(query_param("time", "1790000000000"))
        .and(query_param("submission", "true"))
        .respond_with(ResponseTemplate::new(502))
        .expect(1)
        .mount(&server)
        .await;
    let nav = Navidrome::connect(&server.uri(), Credentials::ApiKey("fixture".into()))
        .await
        .unwrap();
    assert!(nav.report_play("a:b", 1_790_000_000_000).await.is_err());
}

#[tokio::test]
async fn favorite_requires_the_requested_song_and_a_valid_star_date() {
    let server = MockServer::start().await;
    Mock::given(path("/rest/ping"))
        .respond_with(response(json!({"status":"ok"})))
        .mount(&server)
        .await;
    let nav = Navidrome::connect(&server.uri(), Credentials::ApiKey("fixture".into()))
        .await
        .unwrap();
    for song in [
        json!(null),
        json!(["a:b", false, "Title"]),
        json!({"id":"other","title":"Title","isDir":false}),
        json!({"id":"a:b","title":"Title","isDir":true}),
        json!({"id":"a:b"}),
        json!({"id":"a:b","title":"Title","isDir":false,"starred":null}),
        json!({"id":"a:b","title":"Title","isDir":false,"starred":true}),
        json!({"id":"a:b","title":"Title","isDir":false,"starred":"not a date"}),
        json!({"id":"a:b","title":"Title","isDir":false,"starred":"2026-12-01X21:00:00Z"}),
    ] {
        let _read = Mock::given(path("/rest/getSong"))
            .and(query_param("id", "a:b"))
            .respond_with(response(json!({"status":"ok","song":song})))
            .expect(1)
            .mount_as_scoped(&server)
            .await;
        assert!(nav.favorite("a:b").await.is_err());
    }
    // An array containing a valid response cannot substitute for the envelope.
    Mock::given(path("/rest/getSong"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"status":"ok","song":{"id":"a:b","title":"Title","isDir":false}}
        ])))
        .mount(&server)
        .await;
    assert!(nav.favorite("a:b").await.is_err());
}
