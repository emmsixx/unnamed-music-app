use super::*;
use serde_json::json;
use std::time::{Duration, Instant};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};

mod artwork;
mod favorites;
mod formats;
mod interruptions;
mod library;
mod playlists;
mod replacing;
mod requests;
mod seeking;
mod settings;
mod sleep;
mod transitions;
mod volume;

// A 1×1 PNG with a complete image header, compressed row and end marker.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x04\0\0\0\xb5\x1c\x0c\x02\
                    \0\0\0\x0bIDATx\xdacd\xf8\x0f\0\x01\x05\x01\x01'\x18\xe3f\0\0\0\0IEND\xaeB\x60\x82";

#[test]
fn diagnostics_identify_each_launch_and_the_current_build() {
    let root = tempfile::tempdir().unwrap();
    let journal = Journal::new(root.path());
    journal.app_started();
    let journal = Journal::new(root.path());
    journal.load();
    journal.app_started();
    let text = journal.view.snapshot().raw().to_owned();
    assert!(text.starts_with(&format!("Unnamed Music {} •", version())));
    assert_eq!(
        text.matches(&format!("app  started  {}", version()))
            .count(),
        2
    );
}

fn wave(hz: u32, seconds: u32) -> Vec<u8> {
    let len = 48000 * seconds * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((len + 36).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend([1, 0, 1, 0]);
    bytes.extend(48000u32.to_le_bytes());
    bytes.extend(96000u32.to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend(len.to_le_bytes());
    for index in 0..len / 2 {
        let amp = (std::f64::consts::TAU * f64::from(index) * f64::from(hz) / 48000.0).sin();
        bytes.extend(((amp * 10000.0) as i16).to_le_bytes());
    }
    bytes
}

/// Use a second connection solely to hold locks or inject I/O failures
/// into the single disposable account created by an integration fixture.
pub(crate) fn fixture_db(root: &tempfile::TempDir) -> rusqlite::Connection {
    let mut files = std::fs::read_dir(root.path())
        .unwrap()
        .map(|row| row.unwrap().path().join("library.sqlite"))
        .filter(|path| path.is_file());
    let db = rusqlite::Connection::open(files.next().unwrap()).unwrap();
    assert!(files.next().is_none(), "expected a single fixture account");
    db
}

pub(super) async fn wait(client: &Client, condition: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let state = client.snapshot();
        if condition(&state) {
            return state;
        }
        assert!(
            state.error.is_none(),
            "Unexpected error {:?}\n{}",
            state.error,
            client.diagnostics()
        );
        assert!(
            Instant::now() < until,
            "Timed out\n{}",
            client.diagnostics()
        );
        tokio::time::sleep(Duration::from_millis(8)).await;
    }
}

async fn listen(client: &Client, out: &mut Output, frames: usize) -> Vec<f32> {
    listen_with_period(client, out, frames, 480, Duration::from_millis(2)).await
}

async fn listen_with_period(
    client: &Client,
    out: &mut Output,
    frames: usize,
    period_frames: usize,
    period: Duration,
) -> Vec<f32> {
    let mut audio = Vec::new();
    let until = Instant::now() + Duration::from_secs(15);
    while audio.len() < frames {
        let before = audio.len();
        let n = out.render((frames - before).min(period_frames), |_, l, _| {
            audio.push(l)
        });
        audio.truncate(before + n);
        let state = client.snapshot();
        assert!(
            state.error.is_none(),
            "Audio error {:?}\n{}",
            state.error,
            client.diagnostics()
        );
        assert!(
            Instant::now() < until,
            "Timed out waiting for audio\n{}",
            client.diagnostics()
        );
        tokio::time::sleep(period).await;
    }
    audio
}

pub(super) async fn fixture(seconds: u32) -> MockServer {
    let server = MockServer::start().await;
    for (method, payload) in [
        ("ping", json!({})),
        (
            "getAlbumList2",
            json!({"albumList2":{"album":[{"id":"album","artist":"Björk","name":"Demo"}]}}),
        ),
        (
            "getAlbum",
            json!({"album":{"song":[
                {"id":"1","title":"One","suffix":"wav","duration":seconds},
                {"id":"2","title":"Two","suffix":"wav","duration":seconds}
            ]}}),
        ),
    ] {
        let mut envelope = payload;
        envelope["status"] = json!("ok");
        Mock::given(path(format!("/rest/{method}")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"subsonic-response":envelope})),
            )
            .mount(&server)
            .await;
    }
    for id in ["1", "2"] {
        Mock::given(path("/rest/getSong"))
            .and(query_param("id", id))
            .respond_with(favorites::song(id, false))
            .with_priority(255)
            .mount(&server)
            .await;
    }
    Mock::given(path("/rest/stream"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(wave(440, seconds), "audio/wav"))
        .mount(&server)
        .await;
    server
}

fn range_response(req: &wiremock::Request, audio: &[u8], mime: &str) -> ResponseTemplate {
    let offset: usize = req.headers["range"]
        .to_str()
        .unwrap()
        .strip_prefix("bytes=")
        .unwrap()
        .strip_suffix('-')
        .unwrap()
        .parse()
        .unwrap();
    let len = audio.len();
    ResponseTemplate::new(206)
        .insert_header("Content-Range", format!("bytes {offset}-{}/{len}", len - 1))
        .set_body_raw(audio[offset..].to_vec(), mime)
}

#[tokio::test]
async fn end_to_end_audio_seek_speed_next_and_session_restore() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(2).await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    let connection = Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("secret-should-not-appear".into()),
    };
    client.send(Command::Connect(connection.clone()));
    wait(&client, |s| s.albums.len() == 1).await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| s.tracks.len() == 2).await;
    client.send(Command::Speed(DOUBLE));
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    let tone = listen(&client, &mut out, 24000).await;
    let changes = tone
        .windows(2)
        .filter(|pair| pair[0] <= 0. && pair[1] > 0.)
        .count();
    assert!(
        changes.abs_diff(330) <= 2,
        "{changes} cycles in 0.5 seconds"
    );
    assert!((750..770).contains(&client.position_ms()));
    client.send(Command::Speed(HALF));
    wait(&client, |s| s.speed == HALF).await;
    // Drain the 160 ms buffer and any decoder block still at the old speed.
    listen(&client, &mut out, 9600).await;
    let tone = listen(&client, &mut out, 24000).await;
    let changes = tone
        .windows(2)
        .filter(|pair| pair[0] <= 0. && pair[1] > 0.)
        .count();
    assert!(
        changes.abs_diff(165) <= 2,
        "{changes} cycles in 0.5 seconds"
    );
    client.send(client.snapshot().seek(1900));
    wait(&client, |_| client.position_ms() >= 1900).await;
    listen(&client, &mut out, 8000).await;
    wait(&client, |s| s.current == Some(1)).await;
    client.send(Command::Transport(Transport::Pause));
    wait(&client, |s| !s.playing).await;
    let saved = client.position_ms();
    assert!(saved > 0);
    assert_eq!(out.render(1024, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    client.send(Command::Connect(connection));
    let restored = wait(&client, |s| s.current == Some(1)).await;
    assert_eq!(restored.speed, HALF);
    assert_eq!(client.position_ms(), saved);
    assert!(!restored.playing);
    client.send(Command::Device(DeviceEvent::OutputError));
    wait(&client, |s| s.error.is_some() && !s.playing).await;
    client.send(Command::Transport(Transport::Play));
    client.send(Command::Device(DeviceEvent::OutputReady));
    client.checkpoint().await;
    let recovered = client.snapshot();
    assert!(recovered.playing && recovered.error.is_none());
    listen(&client, &mut out, 480).await;
    client.send(Command::Device(DeviceEvent::HeadphonesDisconnected));
    wait(&client, |s| !s.playing).await;
    assert!(!client.diagnostics().contains("secret-should-not-appear"));
    assert!(!client.diagnostics().contains(&server.uri()));
}

#[tokio::test]
async fn all_speed_steps_change_pitch_and_source_time_on_one_stream() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(75).await;
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("fixture".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    wait(&client, |s| s.playing).await;

    for rate in MIN..=MAX {
        client.send(Command::Speed(rate));
        wait(&client, |s| s.speed == rate).await;
        // Drain frames queued under the previous rate, then measure 100 ms
        // of output. At that duration the rate in hundredths equals source ms.
        listen(&client, &mut out, 9600).await;
        let before = client.position_ms();
        let samples = listen(&client, &mut out, 4800).await;
        let elapsed = client.position_ms() - before;
        assert!(
            elapsed.abs_diff(u32::from(rate)) <= 1,
            "{rate}%: {elapsed} ms"
        );

        // Fractional zero crossings distinguish neighboring 0.01× steps even
        // in a short block that starts and ends partway through a cycle.
        let mut crossings = samples.windows(2).enumerate().filter_map(|(i, pair)| {
            let (a, b) = (f64::from(pair[0]), f64::from(pair[1]));
            (a < 0.0 && b >= 0.0).then_some(i as f64 - a / (b - a))
        });
        let first = crossings.next().expect("audible tone");
        let (i, last) = crossings.enumerate().last().expect("at least one cycle");
        let hz = (i + 1) as f64 * 48000.0 / (last - first);
        assert!(
            (hz - f64::from(rate) * 4.4).abs() < 0.25,
            "{rate}%: {hz} Hz"
        );
    }
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path() == "/rest/stream")
            .count(),
        1
    );
}

#[tokio::test]
#[ignore = "requires a disposable loopback Navidrome library with non-silent audio"]
async fn local_navidrome_playback() {
    let root = tempfile::tempdir().unwrap();
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    let server = std::env::var("MUSIC_TEST_URL").unwrap();
    let base = music_http::base_url(&server).expect("test server address");
    assert_eq!(base.scheme(), "http");
    assert_eq!(base.host_str(), Some("127.0.0.1"));
    let credentials = if let Ok(key) = std::env::var("MUSIC_TEST_KEY") {
        Credentials::ApiKey(key)
    } else {
        Credentials::Password {
            username: std::env::var("MUSIC_TEST_USER").unwrap(),
            password: std::env::var("MUSIC_TEST_PASSWORD").unwrap(),
        }
    };
    client.send(Command::Connect(Connection {
        server,
        credentials,
    }));
    let library = wait(&client, |s| !s.busy && !s.albums.is_empty()).await;
    let mut checked = HashSet::new();
    for (index, album) in library.albums.iter().enumerate() {
        let _cover = client.request_album_artwork(&library.albums, index);
        client.send(Command::Album(album.id.clone()));
        let detail = wait(&client, |s| {
            s.detail.as_ref() == Some(album) && !s.tracks.is_empty()
        })
        .await;
        let track = &detail.tracks[0];
        if !checked.insert(track.suffix.clone()) {
            continue;
        }
        client.send(Command::Speed(DOUBLE));
        client.send(Command::PlayTrack(TrackRow::new(
            &client.snapshot().tracks,
            0,
        )));
        wait(&client, |s| s.playing && s.now_playing() == Some(track)).await;
        let audio = listen(&client, &mut out, 4800).await;
        assert!(
            audio.iter().any(|x| x.abs() > 0.001),
            "silent {}",
            track.suffix
        );
        let target = track.duration * 500;
        client.send(client.snapshot().seek(target));
        client.checkpoint().await;
        let after = listen(&client, &mut out, 4800).await;
        assert!(after.iter().any(|x| x.abs() > 0.001), "silent after seek");
        assert_eq!(client.position_ms(), target + 150);
        client.send(Command::Transport(Transport::Pause));
        wait(&client, |s| !s.playing).await;
        println!("{} played and sought", track.suffix);
    }
    assert!(library.albums.iter().any(|album| {
        client
            .snapshot()
            .artwork(album.cover_art.as_deref())
            .is_some()
    }));
    println!(
        "{} albums, {} distinct formats",
        library.albums.len(),
        checked.len()
    );
}

use std::collections::HashSet;

#[tokio::test]
async fn single_request_survives_restart_and_only_opens_after_indexing() {
    use std::sync::atomic::{AtomicU8, Ordering};

    // 0 = absent, 1 = in the download queue, 2 = importing, 3 = files on
    // disk, 4 = indexed by Navidrome. Neither server depends on wall time.
    let phase = Arc::new(AtomicU8::new(0));
    let library = fixture(2).await;
    let lidarr = MockServer::start().await;
    let progress = phase.clone();
    Mock::given(path("/rest/search3"))
        .respond_with(move |_: &wiremock::Request| {
            let albums = if progress.load(Ordering::SeqCst) == 4 {
                json!([{"id":"new", "name":"Release", "artist":"Artist", "musicBrainzId":"edition"}])
            } else {
                json!([])
            };
            ResponseTemplate::new(200).set_body_json(json!({
                "subsonic-response":{"status":"ok","searchResult3":{"album":albums}}
            }))
        })
        .mount(&library)
        .await;
    Mock::given(path("/api/v1/rootfolder"))
        .and(header("X-Api-Key", "lidarr-only"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "path":"/music", "defaultQualityProfileId":2, "defaultMetadataProfileId":1
        }])))
        .mount(&lidarr)
        .await;
    let progress = phase.clone();
    Mock::given(path("/api/v1/album"))
        .and(method("GET"))
        .and(query_param("foreignAlbumId", "group"))
        .respond_with(move |_: &wiremock::Request| {
            let files = u8::from(progress.load(Ordering::SeqCst) >= 3);
            ResponseTemplate::new(200).set_body_json(json!([{
                "id":17,"foreignAlbumId":"group","monitored":true,
                "artist":{"foreignArtistId":"artist"},
                "statistics":{"trackFileCount":files},
                "releases":[{"foreignReleaseId":"edition"}]
            }]))
        })
        .mount(&lidarr)
        .await;
    let progress = phase.clone();
    Mock::given(path("/api/v1/queue/details"))
        .and(query_param("albumIds", "17"))
        .respond_with(move |_: &wiremock::Request| {
            let rows = match progress.load(Ordering::SeqCst) {
                1 => json!([{"albumId":17,"status":"downloading"}]),
                2 => json!([{"albumId":17,"trackedDownloadState":"importPending"}]),
                _ => json!([]),
            };
            ResponseTemplate::new(200).set_body_json(rows)
        })
        .mount(&lidarr)
        .await;
    Mock::given(path("/api/v1/command"))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&lidarr)
        .await;
    Mock::given(path("/api/v1/command"))
        .and(method("POST"))
        .and(body_json(json!({"name":"AlbumSearch","albumIds":[17]})))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&lidarr)
        .await;
    let root = tempfile::tempdir().unwrap();
    let connection = Connection {
        server: library.uri(),
        credentials: Credentials::ApiKey("navidrome-only".into()),
    };
    let config = LidarrConnection {
        server: lidarr.uri(),
        api_key: "lidarr-only".into(),
        root: String::new(),
    };
    let (client, _audio) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(connection.clone()));
    wait(&client, |s| s.connected).await;
    client.send(Command::ConnectLidarr(config.clone()));
    wait(&client, |s| s.lidarr_connected).await;
    // Inject the result of an explicit catalog search into the first login.
    // This keeps all external services out of the test.
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(|worker| {
                worker.snapshot.suggestions = vec![Suggestion {
                    item: Candidate {
                        group: "group".into(),
                        artist_id: "artist".into(),
                        artist: "Artist".into(),
                        title: "Release".into(),
                        ..Default::default()
                    },
                    album: None,
                }]
                .into();
            }),
        ))
        .unwrap();
    let rows = wait(&client, |s| !s.suggestions.is_empty())
        .await
        .suggestion_rows();
    for _ in 0..2 {
        client.send(Command::Request(rows.target(0)));
    }
    let stage = |s: &Snapshot| s.request_for("group").map(|r| r.stage);
    wait(&client, |s| stage(s) == Some(Stage::Searching)).await;
    for (value, expected) in [
        (1, Stage::Downloading),
        (2, Stage::Importing),
        (3, Stage::Indexing),
    ] {
        phase.store(value, Ordering::SeqCst);
        client.send(Command::RefreshRequests);
        let view = wait(&client, |s| stage(s) == Some(expected)).await;
        assert_eq!(view.requests.len(), 1);
        assert!(view.requests[0].album.is_none());
    }
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    drop(client);

    phase.store(4, Ordering::SeqCst);
    let (client, mut audio) = Client::start(root.path().into(), 48000, false);
    client.send(Command::Connect(connection));
    wait(&client, |s| s.connected).await;
    client.send(Command::ConnectLidarr(config));
    let ready = wait(&client, |s| stage(s) == Some(Stage::Ready)).await;
    let album = ready.requests[0].album.as_ref().unwrap();
    assert_eq!(album.id, "new");
    client.send(Command::Album(album.id.clone()));
    wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(
        &client.snapshot().tracks,
        0,
    )));
    let samples = listen(&client, &mut audio, 2400).await;
    assert!(samples.iter().any(|v| v.abs() > 0.1));
    let log = client.diagnostics();
    for secret in [
        "lidarr-only",
        "navidrome-only",
        &library.uri(),
        &lidarr.uri(),
    ] {
        assert!(!log.contains(secret));
    }
    let writes = lidarr
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() != "GET")
        .count();
    assert_eq!(writes, 1);
}
