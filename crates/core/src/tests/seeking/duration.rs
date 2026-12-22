use super::*;

fn fractional_wave(ms: u32) -> Vec<u8> {
    let mut data = wave(440, ms.div_ceil(1_000));
    let tail = ms / 1_000 * 96_000;
    let len = ms * 96;
    data.truncate(44 + len as usize);
    data[4..8].copy_from_slice(&(len + 36).to_le_bytes());
    data[40..44].copy_from_slice(&len.to_le_bytes());
    if tail > 0 {
        data[44 + tail as usize..].copy_from_slice(&wave(880, 1)[44..44 + (len - tail) as usize]);
    }
    data
}

#[tokio::test]
async fn the_fraction_after_the_last_library_second_is_seekable() {
    let server = fixture(2).await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fractional_wave(2_750), "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, _server, client, mut out) = start_track(server).await;
    let view = client.snapshot();
    assert_eq!(view.tracks[0].duration, 2);
    assert_eq!(view.duration_ms(), 2_750);
    client.send(view.seek(2_550));
    client.checkpoint().await;
    assert_tone(&listen(&client, &mut out, 4800).await, 88);
    assert_eq!(client.position_ms(), 2_650);
}

#[tokio::test]
async fn a_clip_without_library_seconds_gets_an_endpoint_and_a_paused_seek() {
    let server = fixture(0).await;
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fractional_wave(379), "audio/wav"))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_root, _server, client, _out) = start_track(server).await;
    let view = client.snapshot();
    assert_eq!(view.tracks[0].duration, 0);
    assert_eq!(view.duration_ms(), 379);
    assert_eq!(view.duration(), 1);
    client.send(Command::Transport(Transport::Pause));
    client.send(view.seek(379));
    client.checkpoint().await;
    assert_eq!(client.position_ms(), 378);
    assert!(!client.snapshot().playing);
    assert!(client.diagnostics().contains("audio.seek  clamped_ms  378"));
}
