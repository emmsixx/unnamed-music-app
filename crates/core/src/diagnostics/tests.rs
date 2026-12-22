use super::*;

#[test]
fn rotation_and_restart_keep_only_the_last_six_hundred_events() {
    let root = tempfile::tempdir().unwrap();
    let journal = Journal::new(root.path());
    journal.load();
    for n in 0..5_200 {
        journal.record("audio", "underruns", n);
    }
    let events = journal.view.snapshot().raw().to_owned();
    assert_eq!(events.lines().count(), LINES + 2);
    assert!(events.lines().nth(2).unwrap().ends_with("underruns  4600"));
    assert!(events.ends_with("underruns  5199\n"));
    drop(journal);
    for extension in ["log", "previous"] {
        let file = root.path().join(format!("diagnostics.{extension}"));
        assert!(file.metadata().unwrap().len() <= LIMIT + 256);
    }
    let restarted = Journal::new(root.path());
    restarted.load();
    assert_eq!(events, restarted.view.snapshot().raw().to_owned());
}

#[test]
fn damaged_lines_and_private_text_in_previous_files_are_not_exported() {
    let root = tempfile::tempdir().unwrap();
    let time = "2026-12-20T10:28:01.895Z";
    let previous = [
        format!("{time}  app  started  0"),
        format!("{time}  app  started  0.2.0 (build 7.1)"),
        format!("{time}  app  started  0.3.1 (development)"),
        format!("{time}  navidrome.stream.retry  timeout  0"),
        format!("{time}  navidrome.stream  resumed_at_ms  100571"),
        format!("{time}  navidrome  invalid_address  https://private.invalid/?apiKey=secret"),
        format!("{time}  app  started  0.3.1 (build private)"),
        format!("{time}  audio  secret?token  42"),
        format!("{time}  audio  private  42"),
        format!("{time}  private  timeout  0"),
        "private  audio  speed_percent  110".to_owned(),
        format!("{time}  audio  speed_percent  110  private"),
        format!("{time}  audio  speed_percent  "),
    ]
    .join("\n");
    fs::write(root.path().join("diagnostics.previous"), previous).unwrap();
    fs::write(
        root.path().join("diagnostics.log"),
        format!("private header\n{time}  audio  speed_percent  110\n"),
    )
    .unwrap();
    let journal = Journal::new(root.path());
    journal.load();
    let export = journal.view.snapshot().raw().to_owned();
    assert!(!export.contains("private") && !export.contains("secret"));
    assert_eq!(export.matches("app  started").count(), 3);
    assert!(export.contains("navidrome.stream.retry  timeout  0"));
    assert!(export.contains("resumed_at_ms  100571"));
    assert!(export.ends_with("audio  speed_percent  110\n"));
    assert_eq!(export.lines().count(), 8);
}

#[test]
fn the_screen_and_unfiltered_export_are_the_same_immutable_log() {
    let root = tempfile::tempdir().unwrap();
    let log = Journal::new(root.path());
    log.record("audio", "speed_percent", 150);
    log.record("audio.start", "rendered_after_ms", 109780);
    log.record("audio", "stream_failed_at_ms", 109780);
    log.record("navidrome.stream.retry", "timeout", 0);
    let page = log.view.snapshot();
    assert!(Arc::ptr_eq(&page, &log.view.snapshot()));
    assert_eq!(page.matching(""), [0, 1, 2, 3]);
    assert_eq!(page.matching("STREAM RETRY"), [0]);
    assert_eq!(page.matching(" timeout "), [0]);
    assert_eq!(page.matching("1:49.780"), [1]);
    assert_eq!(page.matching("109780"), [1, 2]);
    assert_eq!(page.matching("speed_percent"), [3]);
    assert_eq!(page.matching("1.50×"), [3]);
    assert_eq!(page.at(1).unwrap().value, "1:49.780");
    assert_eq!(page.at(2).unwrap().value, "109780 ms");
    assert!(page.at(0).unwrap().value.is_empty());
    assert!(page.at(4).is_none());
    assert!(page.raw().contains("audio  speed_percent  150"));
    log.record("library", "albums", 60);
    let next = log.view.snapshot();
    assert!(!Arc::ptr_eq(&page, &next));
    assert!(page.matching("albums").is_empty());
    assert_eq!(next.matching("albums"), [0]);
    assert_eq!(next.at(0).unwrap().value, "60");
}

#[test]
fn a_partial_tail_or_invalid_utf8_cannot_swallow_the_next_launch() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("diagnostics.log");
    fs::write(
        &path,
        b"invalid\xff\n2026-12-20T10:28:01.895Z  audio  speed_percent  109\r\npartial",
    )
    .unwrap();
    let journal = Journal::new(root.path());
    journal.load();
    journal.app_started();
    drop(journal);
    let restarted = Journal::new(root.path());
    restarted.load();
    let saved = restarted.view.snapshot();
    assert_eq!(saved.matching(""), [0, 1]);
    assert_eq!(saved.at(0).unwrap().value, crate::version());
    assert_eq!(saved.at(1).unwrap().value, "1.09×");
    assert!(!saved.raw().contains("partial") && !saved.raw().contains('\r'));
}
