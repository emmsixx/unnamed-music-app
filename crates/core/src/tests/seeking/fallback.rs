use super::*;

async fn unsupported_original(server: &MockServer) {
    Mock::given(path("/rest/stream"))
        .and(query_param("id", "1"))
        .and(query_param("format", "raw"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![0; 8192], "audio/unknown"))
        .with_priority(1)
        .mount(server)
        .await;
}

async fn formats(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path() == "/rest/stream")
        .map(|r| {
            let param = |key: &str| {
                r.url
                    .query_pairs()
                    .find(|(k, _)| k == key)
                    .unwrap()
                    .1
                    .into_owned()
            };
            format!("{}-{}", param("id"), param("format"))
        })
        .collect()
}

#[tokio::test]
async fn remember_only_the_fallback_format_for_one_queue_occurrence() {
    let server = fixture(6).await;
    unsupported_original(&server).await;
    // The fixture returns lossless tones for the fallback URL so this
    // request-order test can run without an external encoder.
    let mut audio = wave(440, 6);
    audio[44 + 3 * 96_000..].copy_from_slice(&wave(880, 3)[44..]);
    Mock::given(path("/rest/stream"))
        .and(query_param("format", "mp3"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(audio, "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, server, client, mut out) = start_track(server).await;
    client.send(client.snapshot().seek(4100));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    client.send(Command::Transport(Transport::Pause));
    client.send(Command::RemoteSeek(700));
    client.checkpoint().await;
    assert_eq!(formats(&server).await, ["1-raw", "1-mp3", "1-mp3"]);
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    assert_eq!(client.position_ms(), 800);
    for action in [Transport::Next, Transport::PreviousTrack] {
        client.send(Command::Transport(action));
        client.checkpoint().await;
        assert_tone(&listen(&client, &mut out, 4800).await, 44);
    }
    assert_eq!(
        formats(&server).await,
        [
            "1-raw", "1-mp3", "1-mp3", "1-mp3", "2-raw", "1-raw", "1-mp3"
        ]
    );
}

#[tokio::test]
async fn failed_fallback_returns_to_original_on_explicit_retry() {
    let server = fixture(6).await;
    unsupported_original(&server).await;
    let (_root, server, client, mut out) = start_track(server).await;
    Mock::given(path("/rest/stream"))
        .and(query_param("format", "mp3"))
        .respond_with(ResponseTemplate::new(403))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    client.send(client.snapshot().seek(1550));
    wait(&client, |s| !s.playing && s.error.is_some()).await;
    assert_eq!(client.position_ms(), 100);
    client.send(Command::Transport(Transport::Play));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 44);
    assert_eq!(client.position_ms(), 200);
    assert_eq!(
        formats(&server).await,
        ["1-raw", "1-mp3", "1-mp3", "1-raw", "1-mp3"]
    );
}

#[tokio::test]
async fn a_server_offset_must_preserve_the_fractional_second_and_detect_an_ignored_request() {
    for ambiguous in [false, true] {
        let server = fixture(6).await;
        unsupported_original(&server).await;
        Mock::given(path("/rest/getOpenSubsonicExtensions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "subsonic-response":{"status":"ok","openSubsonicExtensions":[{"name":"transcodeOffset"}]}
            })))
            .mount(&server).await;
        // From 3.5s onwards the pitch doubles. A 3.6s jump must skip
        // exactly 600 ms locally when the server starts on second 3.
        let mut whole = wave(440, 6);
        whole[44 + 336_000..].copy_from_slice(&wave(880, 3)[44..44 + 240_000]);
        let mut tail = wave(440, 3);
        tail[44..].copy_from_slice(&whole[44 + 288_000..]);
        Mock::given(path("/rest/stream"))
            .and(query_param("format", "mp3"))
            .respond_with(move |req: &wiremock::Request| {
                let offset = req.url.query_pairs().find(|(k, _)| k == "timeOffset");
                let response = ResponseTemplate::new(200);
                if let Some((_, seconds)) = offset {
                    assert_eq!(seconds, "3");
                    if ambiguous {
                        return response
                            .insert_header("Accept-Ranges", "bytes")
                            .set_body_raw(whole.clone(), "audio/wav");
                    }
                    return response.set_body_raw(tail.clone(), "audio/wav");
                }
                response.set_body_raw(whole.clone(), "audio/wav")
            })
            .with_priority(1)
            .mount(&server)
            .await;
        let (_root, server, client, mut out) = start_track(server).await;
        client.send(Command::RemoteSeek(3600));
        client.checkpoint().await;
        assert_tone(&listen(&client, &mut out, 4800).await, 88);
        assert_eq!(client.position_ms(), 3700);
        let requests = server.received_requests().await.unwrap();
        assert_eq!(
            requests
                .iter()
                .filter(|r| r.url.query_pairs().any(|(k, _)| k == "timeOffset"))
                .count(),
            1
        );
        assert_eq!(formats(&server).await.len(), if ambiguous { 4 } else { 3 });
        let log = client.diagnostics();
        assert_eq!(log.contains("server_offset_ms  3000"), !ambiguous, "{log}");
    }
}
