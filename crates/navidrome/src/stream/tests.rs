use super::*;
use crate::{Capabilities, Credentials};
use std::sync::atomic::AtomicU32;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

async fn setup() -> (Navidrome, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let nav = Navidrome {
        base: format!("http://{}/rest/", listener.local_addr().unwrap())
            .parse()
            .unwrap(),
        credentials: Credentials::ApiKey("fixture".into()),
        client: http::client().unwrap(),
        capabilities: Capabilities::default(),
    };
    (nav, listener)
}

async fn accept(listener: &TcpListener) -> (TcpStream, Vec<String>) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut reader = BufReader::new(&mut socket).lines();
    let mut headers = vec![];
    while let Some(line) = reader.next_line().await.unwrap() {
        if line.is_empty() {
            break;
        }
        headers.push(line.to_lowercase());
    }
    (socket, headers)
}

// A real socket can disappear halfway through a declared Content-Length.
// Each entry is the exact HTTP/1.1 response, including any deliberate cut.
async fn server(replies: Vec<Vec<u8>>) -> (Navidrome, JoinHandle<Vec<Vec<String>>>) {
    let (nav, listener) = setup().await;
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut socket, headers) = accept(&listener).await;
            requests.push(headers);
            socket.write_all(&reply).await.unwrap();
            socket.shutdown().await.unwrap();
        }
        requests
    });
    (nav, task)
}

#[tokio::test]
async fn stalled_connection_resumes_without_waiting_for_the_socket_to_close() {
    let (nav, listener) = setup().await;
    let task = tokio::spawn(async move {
        let (mut stalled, _) = accept(&listener).await;
        stalled.write_all(&truncated()).await.unwrap();
        // The server remains connected but sends no further bytes.
        let (mut resumed, headers) = accept(&listener).await;
        assert!(headers.contains(&"range: bytes=7-".into()));
        resumed
            .write_all(&reply(
                "206 Partial Content",
                3,
                "Content-Range: bytes 7-9/10\r\nETag: \"one\"\r\n",
                b"789",
            ))
            .await
            .unwrap();
        drop(stalled);
    });
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let stream = nav
        .stream_with_events("a", false, 0, || 0, move |event| tx.send(event).unwrap())
        .await
        .unwrap();
    let guard = stream.guard();
    let (body, result) = tokio::time::timeout(Duration::from_secs(9), drain(stream))
        .await
        .unwrap();
    assert_eq!(result.unwrap(), 10);
    assert_eq!(body, b"0123456789");
    assert_eq!(events.try_recv(), Ok(StreamEvent::Retrying(Error::Timeout)));
    assert_eq!(events.try_recv(), Ok(StreamEvent::Resumed));
    assert_eq!(guard.failure(), None);
    task.await.unwrap();
}

fn reply(status: &str, len: usize, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: audio/flac\r\nContent-Length: {len}\r\n{headers}\r\n"
    ).into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn truncated() -> Vec<u8> {
    reply(
        "200 OK",
        10,
        "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
        b"0123456",
    )
}

async fn drain(mut stream: Stream) -> (Vec<u8>, io::Result<usize>) {
    tokio::task::spawn_blocking(move || {
        let mut out = vec![];
        let result = stream.read_to_end(&mut out);
        (out, result)
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn length_probes_and_buffered_frame_searches_share_one_response() {
    let (nav, task) = server(vec![reply(
        "200 OK",
        10,
        "Accept-Ranges: bytes\r\n",
        b"0123456789",
    )])
    .await;
    let mut stream = nav.stream("a", false, 0).await.unwrap();
    assert_eq!(task.await.unwrap().len(), 1);
    // The server is gone. Read through the end, then search the retained bytes.
    tokio::task::spawn_blocking(move || {
        let mut all = [0; 10];
        stream.read_exact(&mut all).unwrap();
        assert_eq!(&all, b"0123456789");
        assert_eq!(stream.seek(SeekFrom::End(0)).unwrap(), 10);
        let mut buf = [0; 2];
        for offset in [2, 7, 0, 4, 1] {
            stream.seek(SeekFrom::Start(offset as u64)).unwrap();
            stream.read_exact(&mut buf).unwrap();
            assert_eq!(buf, all[offset..offset + 2]);
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn read_ahead_evicts_only_consumed_bytes_and_wraps_without_gaps() {
    let base = 7_000_000_000;
    let (mut reader, mut writer) = window::channel(base);
    let data = vec![42; BUFFER_BYTES];
    writer.write(&data).await.unwrap();
    let mut buf = [0; 4];
    assert_eq!(reader.read(base + 10, &mut buf).await, Some(4));
    assert_eq!(reader.read(base, &mut buf).await, Some(4));
    writer.write(b"abcd").await.unwrap();
    assert_eq!(reader.read(base + 3, &mut buf).await, None);
    assert_eq!(reader.read(base + 4, &mut buf).await, Some(4));
    assert_eq!(buf, [42; 4]);
    let end = base + BUFFER_BYTES as u64;
    assert_eq!(reader.read(end + 4, &mut buf).await, None);
    assert_eq!(reader.read(end - 2, &mut buf).await, Some(2));
    assert_eq!(reader.read(end, &mut buf).await, Some(4));
    assert_eq!(&buf, b"abcd");
    drop(writer);
    assert_eq!(reader.read(end + 4, &mut buf).await, Some(0));
}

#[tokio::test]
async fn full_window_blocks_the_writer_until_the_decoder_advances_or_exits() {
    let (mut reader, mut writer) = window::channel(0);
    writer.write(&vec![0; BUFFER_BYTES]).await.unwrap();
    let mut task = tokio::spawn(async move { writer.write(b"xy").await });
    let mut buf = [0; 1];
    assert_eq!(reader.read(0, &mut buf).await, Some(1));
    assert!(
        tokio::time::timeout(Duration::from_millis(25), &mut task)
            .await
            .is_err()
    );
    drop(reader);
    assert_eq!(task.await.unwrap(), Err(Error::Interrupted));
}

#[tokio::test]
async fn broken_body_resumes_at_the_first_missing_byte() {
    let rest = reply(
        "206 Partial Content",
        3,
        "Content-Range: bytes 7-9/10\r\nETag: \"one\"\r\n",
        b"789",
    );
    let (nav, task) = server(vec![truncated(), rest]).await;
    let (body, result) = drain(nav.stream("a", false, 0).await.unwrap()).await;
    assert_eq!(result.unwrap(), 10);
    assert_eq!(body, b"0123456789");
    let requests = task.await.unwrap();
    assert!(requests[1].contains(&"range: bytes=7-".into()));
    assert!(requests[1].contains(&"if-range: \"one\"".into()));
}

#[tokio::test]
async fn retry_runs_ahead_of_the_decoder_even_when_nothing_is_read() {
    let data: Vec<u8> = (0..=255).cycle().take(512 * 1024).collect();
    let prefix = 256 * 1024 + 91;
    let first = reply(
        "200 OK",
        data.len(),
        "Accept-Ranges: Bytes\r\n",
        &data[..prefix],
    );
    let second = reply(
        "206 Partial Content",
        data.len() - prefix,
        &format!(
            "Content-Range: bytes {prefix}-{}/{}\r\n",
            data.len() - 1,
            data.len()
        ),
        &data[prefix..],
    );
    let (nav, task) = server(vec![first, second]).await;
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let stream = nav
        .stream_with_events(
            "a",
            false,
            0,
            || 0,
            move |event| {
                tx.send(event).unwrap();
            },
        )
        .await
        .unwrap();
    let guard = stream.guard();
    // Simulate a paused or busy decoder. The network recovers independently.
    tokio::time::timeout(Duration::from_secs(3), async {
        assert_eq!(
            events.recv().await,
            Some(StreamEvent::Retrying(Error::Interrupted))
        );
        assert_eq!(events.recv().await, Some(StreamEvent::Resumed));
    })
    .await
    .unwrap();
    let (body, result) = drain(stream).await;
    assert_eq!(result.unwrap(), data.len());
    assert_eq!(body, data);
    assert_eq!(task.await.unwrap().len(), 2);
    assert_eq!(guard.failure(), None);
}

#[tokio::test]
async fn never_splices_an_ignored_or_inconsistent_range() {
    for (response, expected) in [
        (reply("200 OK", 10, "", b"0123456789"), Error::Range),
        (
            reply(
                "206 Partial Content",
                3,
                "Content-Range: bytes 0-2/10\r\n",
                b"012",
            ),
            Error::Range,
        ),
        (
            reply(
                "206 Partial Content",
                3,
                "Content-Range: bytes 7-9/50\r\n",
                b"789",
            ),
            Error::Range,
        ),
        (
            reply(
                "206 Partial Content",
                3,
                "Content-Range: bytes 7-9/10\r\nETag: \"two\"\r\n",
                b"abc",
            ),
            Error::Range,
        ),
        (
            reply("401 Unauthorized", 6, "", b"secret"),
            Error::Unauthorized,
        ),
    ] {
        let (nav, task) = server(vec![truncated(), response]).await;
        let stream = nav.stream("a", false, 0).await.unwrap();
        let guard = stream.guard();
        let (body, result) = drain(stream).await;
        assert!(result.is_err());
        assert_eq!(body, b"0123456");
        assert_eq!(guard.failure(), Some(expected));
        assert_eq!(task.await.unwrap().len(), 2);
    }
}

#[tokio::test]
async fn opening_retries_a_transient_error_but_never_bad_credentials() {
    let (nav, task) = server(vec![
        reply("503 Unavailable", 0, "", b""),
        reply("200 OK", 3, "", b"abc"),
    ])
    .await;
    let (body, result) = drain(nav.stream("a", false, 0).await.unwrap()).await;
    assert_eq!(result.unwrap(), 3);
    assert_eq!(body, b"abc");
    assert_eq!(task.await.unwrap().len(), 2);
    let (nav, task) = server(vec![reply("401 Unauthorized", 0, "", b"")]).await;
    assert_eq!(
        nav.stream("a", false, 0).await.err(),
        Some(Error::Unauthorized)
    );
    assert_eq!(task.await.unwrap().len(), 1);
}

#[tokio::test]
async fn broken_non_seekable_response_does_not_restart_from_zero() {
    let (nav, task) = server(vec![reply("200 OK", 10, "", b"0123456")]).await;
    let stream = nav.stream("a", true, 0).await.unwrap();
    assert_eq!(stream.byte_len(), None);
    let guard = stream.guard();
    let (body, result) = drain(stream).await;
    assert!(result.is_err());
    assert_eq!(body, b"0123456");
    assert_eq!(guard.failure(), Some(Error::Interrupted));
    assert_eq!(task.await.unwrap().len(), 1);
}

#[tokio::test]
async fn consecutive_interruptions_stop_after_two_retries() {
    let (nav, task) = server(vec![
        truncated(),
        reply(
            "206 Partial Content",
            3,
            "Content-Range: bytes 7-9/10\r\n",
            b"7",
        ),
        reply(
            "206 Partial Content",
            2,
            "Content-Range: bytes 8-9/10\r\n",
            b"8",
        ),
    ])
    .await;
    let stream = nav.stream("a", false, 0).await.unwrap();
    let guard = stream.guard();
    let (body, result) = drain(stream).await;
    assert!(result.is_err());
    assert_eq!(body, b"012345678");
    assert_eq!(guard.failure(), Some(Error::Interrupted));
    assert_eq!(task.await.unwrap().len(), 3);
}

async fn partial(listener: &TcpListener, data: &[u8], offset: usize, end: usize) -> TcpStream {
    let (mut socket, headers) = accept(listener).await;
    assert!(headers.contains(&format!("range: bytes={offset}-")));
    assert!(headers.contains(&"if-range: \"one\"".into()));
    let total = data.len();
    let headers = format!(
        "Content-Range: bytes {offset}-{}/{total}\r\nETag: \"one\"\r\n",
        total - 1
    );
    socket
        .write_all(&reply(
            "206 Partial Content",
            total - offset,
            &headers,
            &data[offset..end],
        ))
        .await
        .unwrap();
    socket
}

#[tokio::test]
async fn restoring_both_retries_requires_fresh_bytes_and_rendered_audio() {
    let bytes = RECOVERY_BYTES as usize;
    for (elapsed, fresh, restore) in [
        (0, bytes * 2, false), // read ahead while paused
        (RECOVERY_MS - 1, bytes, false),
        (RECOVERY_MS, bytes - 1, false),
        (RECOVERY_MS, bytes, true),
        (49_018, bytes * 2, true),
    ] {
        let (nav, listener) = setup().await;
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let position = Arc::new(AtomicU32::new(51_553));
        let clock = position.clone();
        let cut = 9 + fresh;
        let data: Vec<u8> = (0..=255).cycle().take(cut + 2).collect();
        let serve = async {
            let (mut first, _) = accept(&listener).await;
            first
                .write_all(&reply(
                    "200 OK",
                    data.len(),
                    "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
                    &data[..7],
                ))
                .await
                .unwrap();
            drop(first);
            drop(partial(&listener, &data, 7, 8).await);
            let mut last = partial(&listener, &data, 8, 9).await;
            for _ in 0..2 {
                assert_eq!(
                    events.recv().await,
                    Some(StreamEvent::Retrying(Error::Interrupted))
                );
                assert_eq!(events.recv().await, Some(StreamEvent::Resumed));
            }
            // The resume notification proves that the first byte is queued.
            position.fetch_add(elapsed, Relaxed);
            last.write_all(&data[9..cut]).await.unwrap();
            drop(last);
            if restore {
                assert_eq!(events.recv().await, Some(StreamEvent::RetriesRestored));
                drop(partial(&listener, &data, cut, cut + 1).await);
                drop(partial(&listener, &data, cut + 1, data.len()).await);
            }
            drop(listener);
        };
        let read = async {
            let stream = nav
                .stream_with_events(
                    "a",
                    false,
                    0,
                    move || clock.load(Relaxed),
                    move |event| tx.send(event).unwrap(),
                )
                .await
                .unwrap();
            let guard = stream.guard();
            let (body, result) = drain(stream).await;
            if restore {
                assert_eq!(result.unwrap(), data.len());
                assert_eq!(body, data);
                assert_eq!(guard.failure(), None);
            } else {
                assert!(result.is_err());
                assert_eq!(body, data[..cut]);
                assert_eq!(guard.failure(), Some(Error::Interrupted));
            }
        };
        tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(serve, read) })
            .await
            .unwrap();
        if !restore {
            assert!(events.try_recv().is_err());
        }
    }
}

#[tokio::test]
async fn final_connection_can_recover_from_a_slow_read_without_another_request() {
    let (nav, listener) = setup().await;
    let task = tokio::spawn(async move {
        let (mut first, _) = accept(&listener).await;
        first.write_all(&truncated()).await.unwrap();
        drop(first);
        let data = b"0123456789";
        drop(partial(&listener, data, 7, 8).await);
        let mut last = partial(&listener, data, 8, 9).await;
        drop(listener);
        // This connection can still deliver data after the early retry threshold.
        tokio::time::sleep(Duration::from_secs(6)).await;
        last.write_all(b"9").await.unwrap();
    });
    let stream = nav.stream("a", false, 0).await.unwrap();
    let guard = stream.guard();
    let (body, result) = tokio::time::timeout(Duration::from_secs(10), drain(stream))
        .await
        .unwrap();
    assert_eq!(result.unwrap(), 10);
    assert_eq!(body, b"0123456789");
    assert_eq!(guard.failure(), None);
    task.await.unwrap();
}

#[tokio::test]
async fn cancelling_playback_wakes_a_blocked_decoder() {
    let (nav, listener) = setup().await;
    let task = tokio::spawn(async move {
        let (mut socket, _) = accept(&listener).await;
        socket
            .write_all(&reply("200 OK", 100, "", b""))
            .await
            .unwrap();
        let mut buf = [0];
        assert_eq!(socket.read(&mut buf).await.unwrap(), 0);
    });
    let stream = nav.stream("a", false, 0).await.unwrap();
    let guard = stream.guard();
    let read = tokio::spawn(drain(stream));
    drop(guard);
    let (body, result) = tokio::time::timeout(Duration::from_secs(2), read)
        .await
        .unwrap()
        .unwrap();
    assert!(body.is_empty() && result.is_err());
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
}
