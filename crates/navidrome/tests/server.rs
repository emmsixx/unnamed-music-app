use music_navidrome::{Credentials, Navidrome};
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
    let mut reader = nav.stream("a:b", false, 0).await.unwrap();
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
