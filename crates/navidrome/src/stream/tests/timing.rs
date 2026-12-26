use super::*;

#[tokio::test]
async fn timing_reader_does_not_advance_the_decoder_or_require_extra_http_requests() {
    let (mut reader, mut writer) = window::channel(0, Some(6));
    let mut observer = reader.observer(Handle::current(), 6, 0);
    let timing = tokio::task::spawn_blocking(move || {
        let mut seen = Vec::new();
        observer.read_to_end(&mut seen).unwrap();
        seen
    });
    writer.write(b"abc").await.unwrap();
    writer.write(b"def").await.unwrap();
    assert_eq!(timing.await.unwrap(), b"abcdef");
    let mut buf = [0; 6];
    assert_eq!(reader.read(0, &mut buf).await, Some(6));
    assert_eq!(&buf, b"abcdef");
    assert_eq!(writer.complete().unwrap().as_ref(), b"abcdef");
}

#[tokio::test]
async fn a_timing_worker_can_start_after_the_decoder_reads_the_opening_packets() {
    let total = BUFFER_BYTES + 1;
    let (nav, task) = server(vec![reply(
        "200 OK",
        total,
        "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
        &vec![85; total],
    )])
    .await;
    let mut stream = nav.stream("a", Format::Original, 0).await.unwrap();
    let (_, mut observer) = stream.timing_reader().unwrap();
    let mut stream = tokio::task::spawn_blocking(move || {
        stream.read_exact(&mut vec![0; 64 * 1024]).unwrap();
        stream
    })
    .await
    .unwrap();
    task.await.unwrap();
    // Delay the observer until the producer has had time to fill its
    // whole window and try to evict the first byte.
    let fill = &mut stream.reader.as_mut().unwrap().task;
    let _ = tokio::time::timeout(Duration::from_millis(80), fill).await;
    tokio::task::spawn_blocking(move || {
        let mut header = [0; 8];
        observer.read_exact(&mut header).unwrap();
        assert_eq!(header, [85; 8]);
        drop(observer);
        // Timing must never control backpressure or prevent completion.
        assert_eq!(
            io::copy(&mut stream, &mut io::sink()).unwrap() as usize,
            total - 64 * 1024
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn lost_or_evicted_bytes_do_not_look_like_the_end_of_a_track_to_timing() {
    let length = BUFFER_BYTES as u64 + 1;
    let (mut reader, mut writer) = window::channel(0, Some(length));
    let mut slow = reader.observer(Handle::current(), length, 0);
    let mut early = reader.observer(Handle::current(), length + 1, 0);
    let pending = tokio::task::spawn_blocking(move || early.read_to_end(&mut Vec::new()));
    writer.write(&vec![0; BUFFER_BYTES]).await.unwrap();
    let advance = window::HISTORY_BYTES + 1;
    assert_eq!(reader.read(0, &mut vec![0; advance]).await, Some(advance));
    writer.write(&[1]).await.unwrap();
    drop(writer);
    let lagged = tokio::task::spawn_blocking(move || slow.read(&mut [0]))
        .await
        .unwrap();
    assert_eq!(lagged.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    assert_eq!(
        pending.await.unwrap().unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
}

#[tokio::test]
async fn closing_a_stalled_body_releases_a_timing_worker() {
    let (reader, mut writer) = window::channel(0, Some(20));
    let mut observer = reader.observer(Handle::current(), 20, 0);
    writer.write(b"first").await.unwrap();
    let (seen, wait) = tokio::sync::oneshot::channel();
    let handle = tokio::task::spawn_blocking(move || {
        let mut part = [0; 5];
        observer.read_exact(&mut part).unwrap();
        seen.send(part).unwrap();
        observer.read(&mut part)
    });
    assert_eq!(&wait.await.unwrap(), b"first");
    drop(writer);
    let read = tokio::time::timeout(Duration::from_secs(1), handle)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(read.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
}
