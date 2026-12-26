use super::*;
use crate::Credentials;
use std::sync::atomic::AtomicU32;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

mod replay;
mod timing;

async fn setup() -> (Navidrome, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let nav = Navidrome::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        Credentials::ApiKey("fixture".into()),
    )
    .unwrap();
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
async fn stalled_range_headers_use_the_short_deadline_only_with_a_retry_left() {
    let (nav, listener) = setup().await;
    let task = tokio::spawn(async move {
        let (mut first, _) = accept(&listener).await;
        first.write_all(&truncated()).await.unwrap();
        drop(first);

        // A proxy may accept the range but stall before any headers arrive.
        let (stalled, retry) = accept(&listener).await;
        let (mut last, final_retry) =
            tokio::time::timeout(Duration::from_secs(8), accept(&listener))
                .await
                .expect("the second range should start after five seconds of silence");
        drop(stalled);
        for headers in [retry, final_retry] {
            assert!(headers.contains(&"range: bytes=7-".into()));
            assert!(headers.contains(&"if-range: \"one\"".into()));
        }
        // There is no retry left, so the transport's normal deadline applies.
        tokio::time::sleep(Duration::from_millis(5_250)).await;
        last.write_all(&reply(
            "206 Partial Content",
            3,
            "Content-Range: bytes 7-9/10\r\nETag: \"one\"\r\n",
            b"789",
        ))
        .await
        .unwrap();
    });
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let stream = nav
        .stream_with_events(
            "a",
            Format::Original,
            0,
            || 0,
            move |event| tx.send(event).unwrap(),
        )
        .await
        .unwrap();
    let (body, result) = tokio::time::timeout(Duration::from_secs(16), drain(stream))
        .await
        .unwrap();
    task.await.unwrap();
    assert_eq!(result.unwrap(), 10);
    assert_eq!(body, b"0123456789");
    assert_eq!(
        events.try_recv(),
        Ok(StreamEvent::Retrying(Error::Interrupted))
    );
    assert_eq!(events.try_recv(), Ok(StreamEvent::Retrying(Error::Timeout)));
    assert_eq!(events.try_recv(), Ok(StreamEvent::Resumed));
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
        .stream_with_events(
            "a",
            Format::Original,
            0,
            || 0,
            move |event| tx.send(event).unwrap(),
        )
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
    audio_reply("audio/flac", status, len, headers, body)
}

fn audio_reply(kind: &str, status: &str, len: usize, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\n{headers}\r\n"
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
async fn priming_is_bounded_and_never_consumes_the_opening_bytes() {
    let (nav, listener) = setup().await;
    let (release, ready) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = accept(&listener).await;
        socket
            .write_all(&reply("200 OK", 8, "", b"abcd"))
            .await
            .unwrap();
        ready.await.unwrap();
        socket.write_all(b"efgh").await.unwrap();
    });
    let mut stream = nav.stream("a", Format::Original, 0).await.unwrap();
    let buffer = stream.buffer();
    assert_eq!(stream.transfer_size(), Some(8));
    assert!(!stream.supports_ranges());
    let deadline = Duration::from_secs(2);
    tokio::time::timeout(deadline, stream.prime(4, Duration::from_secs(5)))
        .await
        .unwrap();
    assert_eq!(buffer.available(), Some(4));
    assert_eq!(stream.cursor, 0);
    tokio::time::timeout(deadline, stream.prime(8, Duration::from_millis(10)))
        .await
        .unwrap();
    assert_eq!(buffer.available(), Some(4));
    {
        let longer = stream.prime(12, Duration::from_secs(10));
        tokio::pin!(longer);
        tokio::select! {
            biased;
            _ = &mut longer => panic!("an incomplete prefix must wait for data or EOF"),
            _ = std::future::ready(()) => {}
        }
        release.send(()).unwrap();
        // The producer closed before the requested threshold. Release early.
        tokio::time::timeout(deadline, longer).await.unwrap();
    }
    assert_eq!(buffer.available(), None);
    assert_eq!(stream.cursor, 0);
    let (bytes, result) = drain(stream).await;
    assert_eq!(result.unwrap(), 8);
    assert_eq!(bytes, b"abcdefgh");
    server.await.unwrap();
}

#[tokio::test]
async fn read_ahead_progress_tracks_the_decoder_across_seeks_and_close() {
    let base = 7_000_000_000;
    let (mut reader, mut writer) = window::channel(base, None);
    let progress = writer.progress();
    assert_eq!(progress.remaining(), Some(0));
    writer.write(b"abcdefgh").await.unwrap();
    assert_eq!(progress.remaining(), Some(8));
    assert_eq!(reader.read(base + 4, &mut [0; 2]).await, Some(2));
    assert_eq!(progress.remaining(), Some(2));
    assert_eq!(reader.read(base, &mut [0; 2]).await, Some(2));
    assert_eq!(progress.remaining(), Some(6));
    writer.write(b"ij").await.unwrap();
    assert_eq!(progress.remaining(), Some(8));
    // A probe is independent of the decoder cursor.
    assert_eq!(reader.cached(base + 9, &mut [0]), Some(1));
    assert_eq!(progress.remaining(), Some(8));
    drop(writer);
    assert_eq!(progress.remaining(), None);
    assert_eq!(reader.read(base + 2, &mut [0; 8]).await, Some(8));
}

#[tokio::test]
async fn read_ahead_evicts_only_consumed_bytes_and_wraps_without_gaps() {
    let base = 7_000_000_000;
    let (mut reader, mut writer) = window::channel(base, None);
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
async fn a_retained_window_retires_the_old_writer_and_wakes_on_a_jump_near_its_end() {
    let total = 5_000_000;
    let (old, mut producer) = window::channel(0, Some(total));
    producer.write(&vec![42; 1_400_000]).await.unwrap();
    let mut old_observer = old.observer(Handle::current(), total, 0);
    let previous = producer.progress();
    let (mut current, mut refill) = producer
        .retain()
        .resume(200_000, total, BUFFER_BYTES)
        .unwrap();
    assert_eq!(previous.remaining(), None);
    assert_eq!(refill.progress().remaining(), Some(1_200_000));
    assert_eq!(producer.write(b"wrong").await, Err(Error::Interrupted));
    assert_eq!(
        old_observer.read(&mut [0]).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    drop(producer);
    let end = refill.end();
    assert_eq!(end, 1_400_000);
    {
        let ready = refill.wait_for_refill(end);
        tokio::pin!(ready);
        tokio::select! {
            biased;
            _ = &mut ready => panic!("unexpected immediate refill with over 1 MiB ready"),
            _ = std::future::ready(()) => {}
        }
        let mut byte = [0];
        assert_eq!(current.read(end - 1, &mut byte).await, Some(1));
        assert_eq!(byte, [42]);
        tokio::select! {
            biased;
            result = &mut ready => result.unwrap(),
            _ = std::future::ready(()) => panic!("refill must begin before the deadline")
        }
    }
    refill.write(b"more").await.unwrap();
    let mut read_back = [0; 4];
    assert_eq!(current.read(end, &mut read_back).await, Some(4));
    assert_eq!(&read_back, b"more");
}

#[tokio::test]
async fn full_window_blocks_the_writer_until_the_decoder_advances_or_exits() {
    let (mut reader, mut writer) = window::channel(0, None);
    let view = writer.progress();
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
    assert_eq!(view.remaining(), None);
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
    let (body, result) = drain(nav.stream("a", Format::Original, 0).await.unwrap()).await;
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
            Format::Original,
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
async fn ranges_require_one_consistent_response() {
    // Each reply has a plausible byte count. Reject its contents before
    // passing them to the decoder, even if the first header looks right.
    for (mime, extra) in [
        ("audio/flac", ""),
        ("audio/flac", "ETag: \"one\"\r\nETag: \"two\"\r\n"),
        (
            "audio/flac",
            "ETag: \"one\"\r\nContent-Range: bytes 1-3/10\r\n",
        ),
        ("audio/flac", "ETag: \"one\"\r\nContent-Encoding: gzip\r\n"),
        ("multipart/byteranges", "ETag: \"one\"\r\n"),
        ("audio/mpeg", "ETag: \"one\"\r\n"),
    ] {
        let resp = format!(
            "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: 3\r\nContent-Range: bytes 7-9/10\r\n{extra}\r\nabc"
        );
        let (nav, task) = server(vec![truncated(), resp.into_bytes()]).await;
        let stream = nav.stream("a", Format::Original, 0).await.unwrap();
        let guard = stream.guard();
        let (body, result) = drain(stream).await;
        assert!(result.is_err(), "accepted {mime}, {extra:?}");
        assert_eq!(body, b"0123456");
        assert_eq!(guard.failure(), Some(Error::Range));
        assert_eq!(task.await.unwrap().len(), 2);
    }
}

#[tokio::test]
async fn conditional_ranges_require_a_strong_validator() {
    const MODIFIED: &str = "Mon, 25 May 2026 10:12:00 GMT";
    const DATE: &str = "Mon, 25 May 2026 10:14:00 GMT";
    for (tag, modified, date, expected) in [
        ("", MODIFIED, DATE, Some(MODIFIED)),
        ("", MODIFIED, MODIFIED, None),
        ("", MODIFIED, "Mon, 25 May 2026 09:05:00 GMT", None),
        ("", "not a date", DATE, None),
        ("ETag: W/\"weak\"\r\n", MODIFIED, DATE, None),
        ("ETag: \"one\", \"two\"\r\n", MODIFIED, DATE, None),
        ("ETag: \"one\"\r\n", MODIFIED, MODIFIED, Some("\"one\"")),
    ] {
        let headers = format!("{tag}Last-Modified: {modified}\r\nDate: {date}\r\n");
        let (nav, task) = server(vec![
            reply(
                "200 OK",
                10,
                &format!("Accept-Ranges: bytes\r\n{headers}"),
                b"0123456",
            ),
            reply(
                "206 Partial Content",
                3,
                &format!("Content-Range: bytes 7-9/10\r\n{headers}"),
                b"789",
            ),
        ])
        .await;
        let (body, result) = drain(nav.stream("a", Format::Original, 0).await.unwrap()).await;
        assert_eq!(result.unwrap(), 10);
        assert_eq!(body, b"0123456789");
        let requests = task.await.unwrap();
        for request in &requests {
            assert!(request.contains(&"accept-encoding: identity".into()));
        }
        let sent = requests[1]
            .iter()
            .find_map(|h| h.strip_prefix("if-range: "));
        assert_eq!(sent, expected.map(str::to_ascii_lowercase).as_deref());
    }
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
        let stream = nav.stream("a", Format::Original, 0).await.unwrap();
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
    let (body, result) = drain(nav.stream("a", Format::Original, 0).await.unwrap()).await;
    assert_eq!(result.unwrap(), 3);
    assert_eq!(body, b"abc");
    assert_eq!(task.await.unwrap().len(), 2);
    let (nav, task) = server(vec![reply("401 Unauthorized", 0, "", b"")]).await;
    assert_eq!(
        nav.stream("a", Format::Original, 0).await.err(),
        Some(Error::Unauthorized)
    );
    assert_eq!(task.await.unwrap().len(), 1);
}

#[tokio::test]
async fn empty_bodies_share_the_single_opening_retry_with_header_failures() {
    let empty = reply(
        "200 OK",
        10,
        "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
        b"",
    );
    let range = reply(
        "206 Partial Content",
        10,
        "Content-Range: bytes 0-9/10\r\nETag: \"one\"\r\n",
        b"",
    );
    for replies in [
        vec![empty.clone(), range],
        vec![reply("503 Unavailable", 0, "", b""), empty],
    ] {
        let (nav, task) = server(replies).await;
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let stream = nav
            .stream_with_events("a", Format::Original, 0, || 0, move |e| tx.send(e).unwrap())
            .await
            .unwrap();
        let guard = stream.guard();
        let (body, result) = drain(stream).await;
        assert!(body.is_empty());
        assert!(result.is_err());
        assert_eq!(guard.failure(), Some(Error::Interrupted));
        assert_eq!(task.await.unwrap().len(), 2);
        assert!(matches!(events.try_recv(), Ok(StreamEvent::Retrying(_))));
        assert!(events.try_recv().is_err());
    }
}

#[tokio::test]
async fn broken_non_seekable_response_does_not_restart_from_zero() {
    let (nav, task) = server(vec![reply("200 OK", 10, "", b"0123456")]).await;
    let stream = nav.stream("a", Format::Mp3, 0).await.unwrap();
    assert_eq!(stream.byte_len(), None);
    let guard = stream.guard();
    let (body, result) = drain(stream).await;
    assert!(result.is_err());
    assert_eq!(body, b"0123456");
    assert_eq!(guard.failure(), Some(Error::Interrupted));
    assert_eq!(task.await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_capped_stream_repeats_its_limit_when_it_resumes() {
    let (nav, task) = server(vec![
        truncated(),
        reply(
            "206 Partial Content",
            3,
            "Content-Range: bytes 7-9/10\r\nETag: \"one\"\r\n",
            b"789",
        ),
    ])
    .await;
    let stream = nav.stream("a", Format::Mp3UpTo(192), 0).await.unwrap();
    let (body, result) = drain(stream).await;
    result.unwrap();
    assert_eq!(body, b"0123456789");
    let requests = task.await.unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests {
        let line = &request[0];
        // The fixture reads requests in lower case.
        assert!(line.contains("format=mp3&maxbitrate=192"), "{line}");
    }
}

#[tokio::test]
async fn consecutive_interruptions_stop_after_two_retries() {
    let (nav, task) = server(vec![
        truncated(),
        reply(
            "206 Partial Content",
            3,
            "Content-Range: bytes 7-9/10\r\nETag: \"one\"\r\n",
            b"7",
        ),
        reply(
            "206 Partial Content",
            2,
            "Content-Range: bytes 8-9/10\r\nETag: \"one\"\r\n",
            b"8",
        ),
    ])
    .await;
    let stream = nav.stream("a", Format::Original, 0).await.unwrap();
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
                    Format::Original,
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
    let stream = nav.stream("a", Format::Original, 0).await.unwrap();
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
    let stream = nav.stream("a", Format::Original, 0).await.unwrap();
    let guard = stream.guard();
    let buffer = stream.buffer();
    assert_eq!(buffer.available(), Some(0));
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
    assert_eq!(buffer.available(), None);
}
