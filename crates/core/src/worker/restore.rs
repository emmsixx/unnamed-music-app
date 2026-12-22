use super::*;
use crate::{
    Client, Connection, Credentials, LidarrConnection,
    tests::{fixture, fixture_db, wait},
};
use music_storage::Store;
use serde_json::json;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};

// Exercise the same vault lookup as a new app process without touching the
// user's credential store, even on hosts with a working keychain.
fn start_saved(root: &std::path::Path, server: &MockServer) -> (Client, Output) {
    let vault = Vault::mock(root);
    assert!(vault.save(&Login {
        navidrome: Connection {
            server: server.uri(),
            credentials: Credentials::ApiKey("private-library-test".into()),
        },
        lidarr: Some(LidarrConnection {
            server: server.uri(),
            api_key: "private-requests-test".into(),
            root: "/private-library".into(),
        }),
    }));
    let (client, output) = Client::start(root.into(), 48_000, false);
    client
        .tx
        .send(Event::Apply(
            0,
            Box::new(move |worker| {
                worker.vault = Some(Arc::new(vault));
                worker.restore_login();
            }),
        ))
        .unwrap();
    (client, output)
}

async fn unavailable_once(server: &MockServer, endpoint: &str, status: u16) {
    Mock::given(path(endpoint))
        .respond_with(ResponseTemplate::new(status))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(server)
        .await;
}

async fn count(server: &MockServer, endpoint: &str) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == endpoint)
        .count()
}

#[tokio::test]
async fn saved_logins_recover_independently_only_on_an_explicit_retry() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    unavailable_once(&server, "/rest/ping", 503).await;
    unavailable_once(&server, "/api/v1/rootfolder", 502).await;
    Mock::given(path("/api/v1/rootfolder"))
        .and(header("X-Api-Key", "private-requests-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"path":"/other","defaultQualityProfileId":1,"defaultMetadataProfileId":1},
            {"path":"/private-library","defaultQualityProfileId":2,"defaultMetadataProfileId":2}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _output) = start_saved(dir.path(), &server);
    let failed = wait(&client, |s| s.can_retry_login && !s.connecting).await;
    assert!(!failed.connected && !failed.can_retry_lidarr);
    client.send(Command::DismissError);
    client.send(Command::Foreground(true));
    client.send(Command::RetryLidarr);
    client.checkpoint().await;
    assert!(client.snapshot().can_retry_login);
    assert_eq!(count(&server, "/rest/ping").await, 1);
    assert_eq!(count(&server, "/api/v1/rootfolder").await, 0);
    client.send(Command::RetryLogin);
    client.send(Command::RetryLogin);
    let failed = wait(&client, |s| s.can_retry_lidarr && !s.lidarr_connecting).await;
    assert!(failed.error.as_deref().unwrap().contains("Lidarr"));
    client.send(Command::DismissError);
    client.checkpoint().await;
    let online = wait(&client, |s| !s.busy).await;
    assert!(online.connected && !online.can_retry_login && !online.albums.is_empty());
    client.send(Command::RetryLogin);
    client.send(Command::RetryLidarr);
    client.send(Command::RetryLidarr);
    let ready = wait(&client, |s| s.lidarr_connected).await;
    assert!(!ready.can_retry_lidarr && ready.error.is_none());
    assert!(Arc::ptr_eq(&online.albums, &ready.albums));
    assert_eq!(count(&server, "/rest/ping").await, 2);
    assert_eq!(count(&server, "/api/v1/rootfolder").await, 2);
    let log = client.diagnostics();
    for needle in ["private-library", "private-requests", &server.uri()] {
        assert!(!log.contains(needle));
    }
}

#[tokio::test]
async fn forgetting_lidarr_after_a_failed_restore_removes_only_its_saved_connection() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    unavailable_once(&server, "/api/v1/rootfolder", 503).await;
    let (client, _output) = start_saved(dir.path(), &server);
    let state = wait(&client, |s| s.can_retry_lidarr).await;
    assert!(state.error.is_some());
    client.send(Command::DisconnectLidarr);
    client.send(Command::RetryLidarr);
    client.checkpoint().await;
    let state = client.snapshot();
    assert!(state.connected && state.error.is_none());
    assert!(!state.lidarr_connecting && !state.lidarr_connected && !state.can_retry_lidarr);
    assert_eq!(count(&server, "/api/v1/rootfolder").await, 1);
    let (tx, rx) = tokio::sync::oneshot::channel();
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(move |worker| {
                let saved = worker.vault.as_deref().and_then(Vault::load);
                let _ = tx.send(saved.is_some_and(|login| login.lidarr.is_none()));
            }),
        ))
        .unwrap();
    assert!(rx.await.unwrap());
}

#[tokio::test]
async fn retrying_lidarr_does_not_hide_an_audio_failure() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    unavailable_once(&server, "/api/v1/rootfolder", 503).await;
    Mock::given(path("/api/v1/rootfolder"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"path":"/private-library","defaultQualityProfileId":1,"defaultMetadataProfileId":1}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _output) = start_saved(dir.path(), &server);
    wait(&client, |s| s.can_retry_lidarr).await;
    client.send(Command::Device(DeviceEvent::OutputError));
    client.send(Command::RetryLidarr);
    let mut updates = client.view.subscribe();
    let state = tokio::time::timeout(
        Duration::from_secs(5),
        updates.wait_for(|s| s.lidarr_connected),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(state.error.as_deref(), Some(OUTPUT_ERROR));
}

#[tokio::test]
async fn losing_the_keychain_between_attempts_returns_to_fresh_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    unavailable_once(&server, "/rest/ping", 401).await;
    let (client, _output) = start_saved(dir.path(), &server);
    wait(&client, |s| s.can_retry_login).await;
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(|worker| {
                assert!(worker.login.is_none());
                worker.vault = None;
            }),
        ))
        .unwrap();
    client.send(Command::RetryLogin);
    client.send(Command::RetryLogin);
    client.checkpoint().await;
    let lost = client.snapshot();
    assert!(!lost.can_retry_login && !lost.connected && !lost.connecting);
    assert!(lost.error.as_deref().unwrap().contains("Sign in again"));
    assert_eq!(count(&server, "/rest/ping").await, 1);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("another-account".into()),
    }));
    client.checkpoint().await;
    let online = wait(&client, |s| s.connected && !s.busy).await;
    assert!(!online.lidarr_connecting && !online.can_retry_lidarr);
    assert_eq!(count(&server, "/api/v1/rootfolder").await, 0);
}

#[tokio::test]
async fn sign_out_during_retry_cannot_restore_the_previous_account() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    unavailable_once(&server, "/rest/ping", 504).await;
    let (client, _output) = start_saved(dir.path(), &server);
    wait(&client, |s| s.can_retry_login).await;
    let started = Arc::new(tokio::sync::Notify::new());
    let notify = started.clone();
    Mock::given(path("/rest/ping"))
        .and(query_param("apiKey", "private-library-test"))
        .respond_with(move |_: &wiremock::Request| {
            notify.notify_one();
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(200))
                .set_body_json(json!({"subsonic-response":{"status":"ok"}}))
        })
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    client.send(Command::RetryLogin);
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    client.send(Command::SignOut);
    client.send(Command::RetryLogin);
    client.checkpoint().await;
    let out = client.snapshot();
    assert!(!out.connected && !out.connecting && !out.can_retry_login);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("new-account".into()),
    }));
    wait(&client, |s| s.connected && !s.busy).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!client.snapshot().lidarr_connected);
    assert_eq!(count(&server, "/rest/ping").await, 3);
    assert_eq!(count(&server, "/api/v1/rootfolder").await, 0);
}

#[tokio::test]
async fn a_locked_library_cannot_block_sign_out_or_restore_a_cancelled_login() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    drop(Store::open(dir.path(), &server.uri(), "key:private-library-test").unwrap());
    let lock = fixture_db(&dir);
    // Hold the schema read until the worker has acknowledged Sign Out.
    lock.execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE;")
        .unwrap();
    let (client, _output) = start_saved(dir.path(), &server);
    wait(&client, |_| {
        client
            .diagnostics()
            .contains("navidrome  authenticated_after_ms")
    })
    .await;
    assert!(client.snapshot().connecting);
    client.send(Command::SignOut);
    let signed_out = tokio::time::timeout(Duration::from_secs(1), client.checkpoint()).await;
    lock.execute_batch("ROLLBACK;").unwrap();
    signed_out.expect("storage blocked the control worker");
    let out = client.snapshot();
    assert!(!out.connected && !out.connecting && !out.can_retry_login);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("new-account".into()),
    }));
    wait(&client, |s| s.connected && !s.busy).await;
    client.checkpoint().await;
    assert_eq!(count(&server, "/rest/getAlbumList2").await, 1);
    assert_eq!(count(&server, "/api/v1/rootfolder").await, 0);
    assert!(!client.diagnostics().contains("private-library-test"));
}

#[tokio::test]
async fn a_busy_writer_cannot_delay_playback_commands_or_acknowledge_an_unsaved_checkpoint() {
    use crate::{TrackRow, Transport};
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(4).await;
    let login = Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-busy-writer-test".into()),
    };
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    client.send(Command::Connect(login.clone()));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    let album = wait(&client, |s| s.tracks.len() == 2).await;
    client.checkpoint().await;
    let lock = fixture_db(&dir);
    lock.execute_batch("BEGIN IMMEDIATE;").unwrap();
    client.send(Command::PlayTrack(TrackRow::new(&album.tracks, 0)));
    client.send(Command::Transport(Transport::Next));
    client.send(Command::Speed(150));
    client.send(Command::Transport(Transport::Pause));
    let responsive = tokio::time::timeout(
        Duration::from_secs(1),
        wait(&client, |s| {
            s.current == Some(1) && s.speed == 150 && !s.playing
        }),
    )
    .await;
    let checkpoint = client.checkpoint();
    tokio::pin!(checkpoint);
    let waiting = tokio::time::timeout(Duration::from_millis(50), &mut checkpoint)
        .await
        .is_err();
    lock.execute_batch("COMMIT;").unwrap();
    responsive.expect("a pending SQLite write blocked transport");
    assert!(waiting, "the checkpoint must wait for a committed session");
    tokio::time::timeout(Duration::from_secs(3), checkpoint)
        .await
        .unwrap();
    let (restored, _out) = Client::start(dir.path().into(), 48_000, false);
    restored.send(Command::Connect(login));
    let view = wait(&restored, |s| !s.albums.is_empty()).await;
    assert_eq!(view.current, Some(1));
    assert_eq!(view.speed, 150);
    assert!(!view.playing);
}

#[tokio::test]
async fn a_second_cancelled_login_cannot_hold_a_signed_out_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(2).await;
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let connection = Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("same-account".into()),
    };
    client.send(Command::Connect(connection.clone()));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Speed(130));
    client.send(Command::SignOut);
    client.checkpoint().await;
    let lock = fixture_db(&dir);
    lock.execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE;")
        .unwrap();
    client.send(Command::Connect(connection.clone()));
    wait(&client, |_| {
        client
            .diagnostics()
            .matches("navidrome  authenticated_after_ms")
            .count()
            == 2
    })
    .await;
    client.send(Command::SignOut);
    let result = tokio::time::timeout(Duration::from_secs(1), client.checkpoint()).await;
    lock.execute_batch("ROLLBACK;").unwrap();
    result.expect("no pending writes for the cancelled account");
    client.send(Command::Connect(connection));
    let again = wait(&client, |s| s.connected && !s.busy).await;
    assert_eq!(again.speed, 130);
    assert_eq!(count(&server, "/rest/getAlbumList2").await, 2);
}

// Hold only the in-memory credential backend. Production OS stores are
// never contacted, and dropping the sender unblocks the lock on failure.
fn hold_mock_keychain(vault: Arc<Vault>) -> mpsc::Sender<()> {
    let (held, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let _guard = vault.mock_entry().inner.lock().unwrap();
        let _ = held.send(());
        let _ = wait.recv_timeout(Duration::from_secs(10));
    });
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    release
}

#[tokio::test]
async fn a_locked_keychain_cannot_delay_pause_or_reactivate_a_login_after_sign_out() {
    use crate::{TrackRow, Transport};
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(4).await;
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("private-keychain-test".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    let album = wait(&client, |s| !s.tracks.is_empty()).await;
    client.send(Command::PlayTrack(TrackRow::new(&album.tracks, 0)));
    wait(&client, |s| s.playing).await;
    let vault = Arc::new(Vault::mock(dir.path()));
    let held = hold_mock_keychain(vault.clone());
    let saved = vault.clone();
    client
        .tx
        .send(Event::Apply(
            1,
            Box::new(move |worker| {
                worker.vault = Some(saved);
                worker.save_login();
            }),
        ))
        .unwrap();
    client.send(Command::Transport(Transport::Pause));
    tokio::time::timeout(Duration::from_secs(1), wait(&client, |s| !s.playing))
        .await
        .expect("a keychain prompt blocked Pause");
    client.send(Command::SignOut);
    tokio::time::timeout(Duration::from_secs(1), wait(&client, |s| !s.connected))
        .await
        .expect("a keychain prompt blocked Sign Out");
    assert!(dir.path().join("automatic-login-disabled").exists());
    let checkpoint = client.checkpoint();
    tokio::pin!(checkpoint);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut checkpoint)
            .await
            .is_err()
    );
    drop(held);
    tokio::time::timeout(Duration::from_secs(3), checkpoint)
        .await
        .unwrap();
    assert!(vault.load().is_none());
    assert!(
        vault
            .mock_entry()
            .inner
            .lock()
            .unwrap()
            .borrow()
            .secret
            .is_none()
    );
    assert!(!client.diagnostics().contains("private-keychain-test"));
}

#[tokio::test]
async fn a_late_keychain_read_cannot_sign_back_in_after_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let vault = Arc::new(Vault::mock(dir.path()));
    assert!(vault.save(&Login {
        navidrome: Connection {
            server: server.uri(),
            credentials: Credentials::ApiKey("cancelled-login".into()),
        },
        lidarr: None,
    }));
    let held = hold_mock_keychain(vault.clone());
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    client
        .tx
        .send(Event::Apply(
            0,
            Box::new(move |worker| {
                worker.vault = Some(vault);
                worker.restore_login();
            }),
        ))
        .unwrap();
    wait(&client, |s| s.connecting).await;
    client.send(Command::SignOut);
    tokio::time::timeout(Duration::from_secs(1), wait(&client, |s| !s.connecting))
        .await
        .expect("credential lookup blocked Sign Out");
    drop(held);
    client.checkpoint().await;
    assert!(!client.snapshot().connected);
    assert_eq!(count(&server, "/rest/ping").await, 0);
}

#[tokio::test]
async fn a_locked_keychain_can_be_replaced_by_a_new_account_after_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let old = fixture(1).await;
    let new = fixture(1).await;
    let vault = Arc::new(Vault::mock(dir.path()));
    assert!(vault.save(&Login {
        navidrome: Connection {
            server: old.uri(),
            credentials: Credentials::ApiKey("stale-login".into()),
        },
        lidarr: None,
    }));
    let held = hold_mock_keychain(vault.clone());
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    let stale = vault.clone();
    client
        .tx
        .send(Event::Apply(
            0,
            Box::new(move |worker| {
                worker.vault = Some(stale);
                worker.restore_login();
            }),
        ))
        .unwrap();
    let unavailable = wait(&client, |s| s.error.is_some()).await;
    assert!(!unavailable.connected && !unavailable.connecting);
    assert!(client.diagnostics().contains("keychain_timeout"));
    client.send(Command::DismissError);
    client.checkpoint().await;
    client.send(Command::Connect(Connection {
        server: new.uri(),
        credentials: Credentials::ApiKey("fresh-login".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    drop(held);
    client.checkpoint().await;
    assert_eq!(count(&old, "/rest/ping").await, 0);
    assert_eq!(count(&new, "/rest/ping").await, 1);
    assert_eq!(vault.load().unwrap().navidrome.server, new.uri());
    assert!(!client.diagnostics().contains("fresh-login"));
}

#[tokio::test]
async fn a_late_credential_failure_must_leave_the_current_audio_error_visible() {
    let dir = tempfile::tempdir().unwrap();
    let server = fixture(1).await;
    let vault = Arc::new(Vault::mock(dir.path()));
    vault
        .mock_entry()
        .set_error(keyring::Error::Invalid("private".into(), "locked".into()));
    let held = hold_mock_keychain(vault.clone());
    let (client, _out) = Client::start(dir.path().into(), 48_000, false);
    client
        .tx
        .send(Event::Apply(
            0,
            Box::new(move |worker| worker.vault = Some(vault)),
        ))
        .unwrap();
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("blocked-login".into()),
    }));
    wait(&client, |s| !s.albums.is_empty()).await;
    client.send(Command::Device(DeviceEvent::OutputError));
    wait(&client, |s| s.error.as_deref() == Some(OUTPUT_ERROR)).await;
    drop(held);
    client.checkpoint().await;
    assert!(client.diagnostics().contains("keychain_unavailable"));
    assert_eq!(client.snapshot().error.as_deref(), Some(OUTPUT_ERROR));
    assert!(!client.diagnostics().contains("private"));
}
