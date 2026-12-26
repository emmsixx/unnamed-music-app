use super::*;

#[tokio::test]
async fn only_a_complete_original_from_byte_zero_can_be_reused() {
    let data = b"encoded private audio";
    let size = data.len() as u64;
    let (mut reader, mut writer) = window::channel(0, Some(size));
    writer.write(data).await.unwrap();
    let audio = writer.complete().unwrap();
    let mut read_back = [0; 7];
    assert_eq!(reader.read(2, &mut read_back).await, Some(7));
    assert_eq!(&read_back, &data[2..9]);
    drop(reader);
    assert_eq!(audio.as_ref(), data);
    assert!(!format!("{audio:?}").contains("private"));

    let (_reader, mut truncated) = window::channel(0, Some(size));
    truncated.write(&data[..5]).await.unwrap();
    assert!(truncated.complete().is_none());
    let (_reader, mut range) = window::channel(5, Some(size));
    range.write(&data[5..]).await.unwrap();
    assert!(range.complete().is_none());
    let (_reader, mut unknown) = window::channel(0, None);
    unknown.write(data).await.unwrap();
    assert!(unknown.complete().is_none());
}

#[tokio::test]
async fn a_proxy_without_ranges_must_finish_a_known_original_before_local_replay() {
    let full = reply("200 OK", 4, "", b"abcd");
    let missing_length = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabcd".to_vec();
    let broken = reply("200 OK", 5, "", b"abcd");
    let large = reply("200 OK", BUFFER_BYTES + 1, "", b"abcd");
    for (response, format, local_length, complete, replay) in [
        (full.clone(), Format::Original, Some(4), true, true),
        (full.clone(), Format::Mp3, None, true, false),
        (full, Format::Mp3UpTo(192), None, true, false),
        (missing_length, Format::Original, None, true, false),
        (broken, Format::Original, Some(5), false, false),
        (large, Format::Original, None, false, false),
    ] {
        let (nav, task) = server(vec![response]).await;
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let stream = nav
            .stream_with_events("a", format, 0, || 0, move |e| tx.send(e).unwrap())
            .await
            .unwrap();
        assert!(!stream.supports_ranges());
        assert_eq!(stream.byte_len(), local_length);
        assert!(stream.seek_source().is_none());
        let (body, result) = drain(stream).await;
        assert_eq!(body, b"abcd");
        assert_eq!(result.is_ok(), complete);
        if replay {
            let StreamEvent::Buffered(audio) = events.recv().await.unwrap() else {
                panic!("expected the original audio");
            };
            assert_eq!(audio.as_ref(), body);
        }
        assert_eq!(events.recv().await, None);
        assert_eq!(task.await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn seeking_in_a_small_sequential_original_never_opens_a_range_or_hides_a_cut() {
    for complete in [true, false] {
        let (nav, listener) = setup().await;
        let (probed, ready) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut first, _) = accept(&listener).await;
            drop(listener);
            first
                .write_all(&audio_reply("audio/mp4", "200 OK", 12, "", b"head"))
                .await
                .unwrap();
            ready.await.unwrap();
            if complete {
                first.write_all(b"datatail").await.unwrap();
            }
        });
        let mut stream = nav.stream("a", Format::Original, 0).await.unwrap();
        let guard = stream.guard();
        assert!(stream.seek_source().is_none());
        tokio::task::spawn_blocking(move || {
            let mut buf = [0; 4];
            stream.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, b"head");
            assert_eq!(stream.seek(SeekFrom::End(-4)).unwrap(), 8);
            probed.send(()).unwrap();
            if complete {
                stream.read_exact(&mut buf).unwrap();
                assert_eq!(&buf, b"tail");
                assert_eq!(stream.read(&mut buf).unwrap(), 0);
                stream.seek(SeekFrom::Start(4)).unwrap();
                stream.read_exact(&mut buf).unwrap();
                assert_eq!(&buf, b"data");
                assert_eq!(guard.failure(), None);
            } else {
                assert!(stream.read(&mut buf).is_err());
                assert_eq!(guard.failure(), Some(Error::Interrupted));
            }
        })
        .await
        .unwrap();
        server.await.unwrap();
    }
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
    let mut stream = nav.stream("a", Format::Original, 0).await.unwrap();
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
async fn reading_mp4_metadata_keeps_the_opening_response_for_the_first_audio_packets() {
    const TOTAL: usize = 4_000_000;
    const TAIL: usize = 96_000;
    for tag in ["same", "changed"] {
        let (nav, listener) = setup().await;
        let task = tokio::spawn(async move {
            let (mut first, _) = accept(&listener).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: {TOTAL}\r\nAccept-Ranges: bytes\r\nETag: \"same\"\r\n\r\n"
            );
            first.write_all(head.as_bytes()).await.unwrap();
            first.write_all(&vec![42; 150_000]).await.unwrap();
            let (mut trailer, headers) = accept(&listener).await;
            let start = TOTAL - TAIL;
            assert!(headers.contains(&format!("range: bytes={start}-")));
            assert!(headers.contains(&"if-range: \"same\"".to_owned()));
            let reply = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mp4\r\nContent-Length: {TAIL}\r\nContent-Range: bytes {start}-{}/{TOTAL}\r\nETag: \"{tag}\"\r\n\r\n",
                TOTAL - 1
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
            trailer.write_all(reply.as_bytes()).await.unwrap();
            let _ = trailer.write_all(&vec![99; TAIL]).await;
            // Hold the original socket open. No third GET can succeed.
            first
        });
        let (tx, received) = std::sync::mpsc::channel();
        let mut stream = nav
            .stream_with_events(
                "track",
                Format::Original,
                0,
                || 0,
                move |event| {
                    if let StreamEvent::TrailerReadMs(ms) = event {
                        tx.send(ms).unwrap();
                    }
                },
            )
            .await
            .unwrap();
        let guard = stream.guard();
        tokio::task::spawn_blocking(move || {
            let mut header = [0; 1024];
            stream.read_exact(&mut header).unwrap();
            assert_eq!(header, [42; 1024]);
            stream.seek(SeekFrom::End(-(TAIL as i64))).unwrap();
            let mut metadata = vec![0; TAIL];
            let result = stream.read_exact(&mut metadata);
            if tag == "changed" {
                assert!(result.is_err());
                assert_eq!(guard.failure(), Some(Error::Range));
                return;
            }
            result.unwrap();
            assert!(metadata.iter().all(|&b| b == 99));
            stream.seek(SeekFrom::Start(1024)).unwrap();
            let mut audio = vec![0; 100_000];
            stream.read_exact(&mut audio).unwrap();
            assert!(audio.iter().all(|&b| b == 42));
            assert_eq!(guard.failure(), None);
        })
        .await
        .unwrap();
        drop(task.await.unwrap());
        if tag != "changed" {
            assert!(received.try_recv().unwrap() >= 20);
        }
        assert!(received.try_recv().is_err());
    }
}

#[tokio::test]
async fn an_mp4_trailer_arriving_after_a_cache_miss_needs_no_extra_get() {
    let (nav, listener) = setup().await;
    let (resume, ready) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut first, _) = accept(&listener).await;
        drop(listener);
        first
            .write_all(&audio_reply(
                "audio/mp4",
                "200 OK",
                12,
                "Accept-Ranges: bytes\r\nETag: \"song\"\r\n",
                b"head",
            ))
            .await
            .unwrap();
        ready.await.unwrap();
        first.write_all(b"datatail").await.unwrap();
    });
    let mut stream = nav.stream("a", Format::Original, 0).await.unwrap();
    let mut buf = [0; 4];
    let reader = stream.reader.as_mut().unwrap();
    assert_eq!(reader.input.read(0, &mut buf).await, Some(4));
    assert_eq!(&buf, b"head");
    // Split one decoder read at the point where the network worker can
    // finish the original. Avoid a race against a real clock in this test.
    assert_eq!(reader.input.read(8, &mut buf).await, None);
    resume.send(()).unwrap();
    (&mut reader.task).await.unwrap().unwrap();
    server.await.unwrap();
    tokio::task::spawn_blocking(move || {
        stream.seek(SeekFrom::End(-4)).unwrap();
        let cache = stream.source.media.cache.as_ref().unwrap();
        assert_eq!(cache.probe(&stream, &mut buf), Ok(Some(4)));
        assert_eq!(&buf, b"tail");
        stream.seek(SeekFrom::Start(4)).unwrap();
        stream.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"data");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_small_mp4_can_finish_the_original_while_the_decoder_reads_trailing_metadata() {
    // Both a stalled, nearly complete response and a more distant jump
    // can fetch a verified range while the original is still pending.
    for total in [128_000, BUFFER_BYTES - 48_000] {
        tokio::time::timeout(Duration::from_secs(3), check_pending_mp4(total))
            .await
            .unwrap();
    }
}

async fn check_pending_mp4(total: usize) {
    const TAIL: usize = 32_000;
    const HEAD: usize = 65_536;
    let (nav, listener) = setup().await;
    let (resume, ready) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let (mut first, _) = accept(&listener).await;
        first
            .write_all(&audio_reply(
                "audio/mp4",
                "200 OK",
                total,
                "Accept-Ranges: bytes\r\nETag: \"song\"\r\n",
                &vec![42; HEAD],
            ))
            .await
            .unwrap();
        let (mut trailer, headers) = accept(&listener).await;
        drop(listener);
        let start = total - TAIL;
        assert!(headers.contains(&format!("range: bytes={start}-")));
        assert!(headers.contains(&"if-range: \"song\"".to_owned()));
        let extra = format!(
            "ETag: \"song\"\r\nContent-Range: bytes {start}-{}/{total}\r\n",
            total - 1
        );
        trailer
            .write_all(&audio_reply(
                "audio/mp4",
                "206 Partial Content",
                TAIL,
                &extra,
                &vec![99; TAIL],
            ))
            .await
            .unwrap();
        ready.await.unwrap();
        first.write_all(&vec![42; start - HEAD]).await.unwrap();
        first.write_all(&vec![99; TAIL]).await.unwrap();
    });
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let mut stream = nav
        .stream_with_events("a", Format::Original, 0, || 0, move |e| tx.send(e).unwrap())
        .await
        .unwrap();
    assert!(stream.seek_source().is_none());
    tokio::task::spawn_blocking(move || {
        let mut buf = [0; 512];
        stream.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [42; 512]);
        stream.seek(SeekFrom::End(-(TAIL as i64))).unwrap();
        stream.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [99; 512]);
        stream.seek(SeekFrom::Start(512)).unwrap();
        stream.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [42; 512]);
        resume.send(()).unwrap();
        assert_eq!(
            io::copy(&mut stream, &mut io::sink()).unwrap(),
            (total - 1024) as u64
        );
    })
    .await
    .unwrap();
    task.await.unwrap();
    let mut complete = None;
    while let Some(event) = events.recv().await {
        if let StreamEvent::Buffered(audio) = event {
            complete = Some(audio);
        }
    }
    let audio = complete.unwrap();
    assert_eq!(audio.as_ref().len(), total);
    assert!(audio.as_ref()[..total - TAIL].iter().all(|&b| b == 42));
    assert!(audio.as_ref()[total - TAIL..].iter().all(|&b| b == 99));
}

#[tokio::test]
async fn a_failed_opening_and_trailer_share_one_retry_budget() {
    let (nav, listener) = setup().await;
    let task = tokio::spawn(async move {
        let (mut first, _) = accept(&listener).await;
        first.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/ogg\r\nContent-Length: 4000000\r\nAccept-Ranges: bytes\r\nETag: \"one\"\r\n\r\nhead").await.unwrap();
        let (mut tail, headers) = accept(&listener).await;
        assert!(headers.contains(&"range: bytes=3950000-".into()));
        let fail = reply("503 Unavailable", 0, "", b"");
        drop(first);
        tail.write_all(&fail).await.unwrap();
        let (mut a, ha) = accept(&listener).await;
        let (mut b, hb) = accept(&listener).await;
        for offset in [4, 3_950_000] {
            let range = format!("range: bytes={offset}-");
            assert!(ha.contains(&range) || hb.contains(&range));
        }
        a.write_all(&fail).await.unwrap();
        b.write_all(&fail).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(500), listener.accept())
                .await
                .is_err()
        );
    });
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let mut stream = nav
        .stream_with_events("a", Format::Original, 0, || 0, move |e| tx.send(e).unwrap())
        .await
        .unwrap();
    let guard = stream.guard();
    let decoder = tokio::task::spawn_blocking(move || {
        stream.read_exact(&mut [0; 4]).unwrap();
        stream.seek(SeekFrom::End(-50_000)).unwrap();
        assert!(stream.read_exact(&mut [0; 1]).is_err());
    });
    tokio::time::timeout(Duration::from_secs(4), task)
        .await
        .unwrap()
        .unwrap();
    decoder.await.unwrap();
    assert_eq!(guard.failure(), Some(Error::Status(503)));
    for _ in 0..2 {
        assert!(matches!(events.try_recv(), Ok(StreamEvent::Retrying(_))));
    }
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn reopening_large_originals_reuses_probes_but_rejects_unverified_audio() {
    for validator in [Some("\"one\""), Some("\"two\""), None] {
        let total = BUFFER_BYTES + 5_000;
        let end = total - 4;
        let (nav, listener) = setup().await;
        let task = tokio::spawn(async move {
            let (mut first, _) = accept(&listener).await;
            first
                .write_all(&reply(
                    "200 OK",
                    total,
                    "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
                    b"head",
                ))
                .await
                .unwrap();
            let (mut final_range, headers) = accept(&listener).await;
            assert!(headers.contains(&format!("range: bytes={end}-")));
            assert!(headers.contains(&"if-range: \"one\"".into()));
            let name = validator
                .map(|v| format!("ETag: {v}\r\n"))
                .unwrap_or_default();
            final_range
                .write_all(&reply(
                    "206 Partial Content",
                    4,
                    &format!("Content-Range: bytes {end}-{}/{total}\r\n{name}", total - 1),
                    b"tail",
                ))
                .await
                .unwrap();
        });
        let mut first = nav.stream("track", Format::Original, 0).await.unwrap();
        let original = first.seek_source().unwrap();
        tokio::task::spawn_blocking(move || {
            let mut head = [0; 4];
            first.read_exact(&mut head).unwrap();
            assert_eq!(&head, b"head");
        })
        .await
        .unwrap();
        let mut next = original.reopen(0, || true, || 0, |_| {}).unwrap();
        let guard = next.guard();
        let result = tokio::task::spawn_blocking(move || {
            let mut head = [0; 4];
            next.read_exact(&mut head).unwrap();
            assert_eq!(&head, b"head");
            next.seek(SeekFrom::End(-4)).unwrap();
            let mut tail = [0; 4];
            next.read_exact(&mut tail).map(|()| tail)
        })
        .await
        .unwrap();
        if validator == Some("\"one\"") {
            assert_eq!(&result.unwrap(), b"tail");
            assert_eq!(guard.failure(), None);
        } else {
            assert!(result.is_err());
            assert_eq!(guard.failure(), Some(Error::Range));
        }
        task.await.unwrap();
    }
}

#[tokio::test]
async fn reopened_seeks_can_replay_a_wrapped_tail_after_the_server_goes_away() {
    let audio: Vec<_> = (0..BUFFER_BYTES + 700_000)
        .map(|n| (n % 251) as u8)
        .collect();
    let (nav, server) = server(vec![reply(
        "200 OK",
        audio.len(),
        "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
        &audio,
    )])
    .await;
    let first = nav.stream("track", Format::Original, 0).await.unwrap();
    let original = first.seek_source().unwrap();
    let (body, result) = drain(first).await;
    assert_eq!(result.unwrap(), audio.len());
    assert_eq!(body, audio);
    assert_eq!(server.await.unwrap().len(), 1);
    for offset in [1_930_000, 1_030_000, 2_073_000] {
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let stream = original
            .reopen(offset, || true, || 0, move |e| tx.send(e).unwrap())
            .unwrap();
        assert!(matches!(
            original.reopen(0, || false, || 0, |_| {}),
            Err(Error::Interrupted)
        ));
        let (body, result) = drain(stream).await;
        assert_eq!(result.unwrap(), audio.len() - offset as usize);
        assert_eq!(body, audio[offset as usize..]);
        assert_eq!(
            events.recv().await,
            Some(StreamEvent::ReusedBytes(body.len() as u64))
        );
        assert_eq!(events.recv().await, None);
    }
}

#[tokio::test]
async fn reopened_seeks_continue_at_the_first_uncached_byte_and_recheck_identity() {
    let split = 1_400_000;
    let start = 100_000;
    let audio: Arc<[u8]> = (0..BUFFER_BYTES + 1234).map(|n| (n % 251) as u8).collect();
    for matching in [true, false] {
        let (nav, listener) = setup().await;
        let song = audio.clone();
        let task = tokio::spawn(async move {
            let (mut first, _) = accept(&listener).await;
            let total = song.len();
            first
                .write_all(&reply(
                    "200 OK",
                    total,
                    "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
                    &song[..split],
                ))
                .await
                .unwrap();
            let (mut next, headers) = accept(&listener).await;
            let tag = if matching { "one" } else { "two" };
            let _ = next
                .write_all(&reply(
                    "206 Partial Content",
                    total - split,
                    &format!(
                        "Content-Range: bytes {split}-{}/{total}\r\nETag: \"{tag}\"\r\n",
                        total - 1
                    ),
                    &song[split..],
                ))
                .await;
            headers
        });
        let mut first = nav.stream("track", Format::Original, 0).await.unwrap();
        let original = first.seek_source().unwrap();
        tokio::task::spawn_blocking(move || first.read_exact(&mut vec![0; split]).unwrap())
            .await
            .unwrap();
        let mut stream = original
            .reopen(start as u64, || true, || 0, |_| {})
            .unwrap();
        let guard = stream.guard();
        let (_, mut inspector) = stream.timing_reader().unwrap();
        let observed = tokio::task::spawn_blocking(move || {
            let mut bytes = vec![];
            let result = inspector.read_to_end(&mut bytes);
            (bytes, result)
        });
        let (body, result) = drain(stream).await;
        let headers = task.await.unwrap();
        assert!(headers.contains(&format!("range: bytes={split}-")));
        assert!(headers.contains(&"if-range: \"one\"".to_owned()));
        assert_eq!(result.is_ok(), matching);
        assert_eq!(guard.failure(), (!matching).then_some(Error::Range));
        assert_eq!(
            body,
            audio[start..if matching { audio.len() } else { split }]
        );
        let (seen, result) = observed.await.unwrap();
        assert_eq!(result.is_ok(), matching);
        assert_eq!(seen, body);
    }
}

#[tokio::test]
async fn a_reopened_range_has_only_one_retry_before_receiving_audio() {
    let (nav, listener) = setup().await;
    let total = BUFFER_BYTES + 8;
    let task = tokio::spawn(async move {
        let (mut first, _) = accept(&listener).await;
        first
            .write_all(&reply(
                "200 OK",
                total,
                "Accept-Ranges: bytes\r\nETag: \"one\"\r\n",
                b"head",
            ))
            .await
            .unwrap();
        for _ in 0..2 {
            let (mut retry, headers) = accept(&listener).await;
            assert!(headers.contains(&"range: bytes=90000-".into()));
            retry
                .write_all(&reply("503 Unavailable", 0, "", b""))
                .await
                .unwrap();
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(650), listener.accept())
                .await
                .is_err()
        );
    });
    let first = nav.stream("track", Format::Original, 0).await.unwrap();
    let original = first.seek_source().unwrap();
    drop(first);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let stream = original
        .reopen(90_000, || true, || 0, move |e| tx.send(e).unwrap())
        .unwrap();
    let guard = stream.guard();
    let (_, result) = drain(stream).await;
    assert!(result.is_err());
    assert_eq!(guard.failure(), Some(Error::Status(503)));
    assert_eq!(rx.try_recv(), Ok(StreamEvent::Retrying(Error::Status(503))));
    assert!(rx.try_recv().is_err());
    task.await.unwrap();
}
