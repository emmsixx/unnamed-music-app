use super::*;
use Favorite::{Ready, Saving, Unavailable};

fn song(id: &str, favorite: bool) -> ResponseTemplate {
    let mut song = json!({"id":id,"title":"Private title","isDir":false});
    if favorite {
        song["starred"] = json!("2026-12-01T21:00:00.751714757-05:00");
    }
    ResponseTemplate::new(200)
        .set_body_json(json!({"subsonic-response":{"status":"ok","song":song}}))
}

async fn album(client: &Client, server: &MockServer, key: &str) -> TrackRow {
    client.send(Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey(key.into()),
    }));
    wait(client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    let list = wait(client, |s| s.tracks.len() == 2).await;
    TrackRow::new(&list.tracks, 0)
}

#[tokio::test]
async fn lost_reply_updates_duplicates_once_without_replacing_the_queue_or_stream() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(4).await;
    for (priority, starred) in [(1, false), (2, true), (3, false)] {
        Mock::given(path("/rest/getSong"))
            .and(query_param("id", "1"))
            .respond_with(song("1", starred))
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    for method in ["star", "unstar"] {
        Mock::given(path(format!("/rest/{method}")))
            .and(query_param("id", "1"))
            .respond_with(ResponseTemplate::new(502).set_delay(Duration::from_millis(80)))
            .expect(1)
            .mount(&server)
            .await;
    }
    let (client, mut out) = Client::start(root.path().into(), 48000, false);
    let row = album(&client, &server, "fixture").await;
    client.send(Command::PlayTrack(row.clone()));
    client.send(Command::Enqueue(row.clone()));
    let before = wait(&client, |s| {
        s.current_favorite() == Some(Ready(false)) && s.queue.len() == 3
    })
    .await;
    let duplicate = TrackRow::new(&before.queue, 2);
    listen(&client, &mut out, 4800).await;
    let position = client.position_ms();
    let track_revision = before.track_revision;
    client.send(Command::SetFavorite {
        track_revision,
        favorite: true,
    });
    client.send(Command::SetRowFavorite {
        row: duplicate.clone(),
        favorite: true,
    });
    wait(&client, |s| s.favorite(&row) == Some(Saving(false))).await;
    let saved = wait(&client, |s| s.favorite(&duplicate) == Some(Ready(true))).await;
    assert_eq!(saved.current_favorite(), Some(Ready(true)));
    assert_eq!(saved.favorite(&row), Some(Ready(true)));
    assert_eq!(before.current_favorite(), Some(Ready(false)));
    client.send(Command::SetRowFavorite {
        row: duplicate,
        favorite: false,
    });
    let after = wait(&client, |s| s.current_favorite() == Some(Ready(false))).await;
    assert!(Arc::ptr_eq(&after.queue, &before.queue));
    assert_eq!(after.track_revision, track_revision);
    assert!(after.playing);
    listen(&client, &mut out, 4800).await;
    assert!(client.position_ms() > position);
    assert_eq!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/rest/stream")
            .count(),
        1
    );
}

#[tokio::test]
async fn an_unconfirmed_save_only_allows_a_read_until_the_song_is_verified() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    for (priority, reply) in [
        (1, song("1", true)),
        (2, song("2", false)),
        (3, song("1", false)),
    ] {
        Mock::given(path("/rest/getSong"))
            .and(query_param("id", "1"))
            .respond_with(reply)
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(path("/rest/unstar"))
        .and(query_param("id", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_string("invalid"))
        .expect(1)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let row = album(&client, &server, "fixture").await;
    client.send(Command::Enqueue(row));
    let track_revision = wait(&client, |s| s.current_favorite() == Some(Ready(true)))
        .await
        .track_revision;
    client.send(Command::SetFavorite {
        track_revision,
        favorite: false,
    });
    let failed = wait(&client, |s| s.error.is_some()).await;
    assert_eq!(failed.current_favorite(), Some(Unavailable));
    client.send(Command::SetFavorite {
        track_revision,
        favorite: false,
    });
    client.send(Command::RefreshFavorite { track_revision });
    let mut updates = client.subscribe();
    let ready = updates.wait_for(|s| s.current_favorite() == Some(Ready(false)));
    let refreshed = tokio::time::timeout(Duration::from_secs(5), ready)
        .await
        .unwrap()
        .unwrap();
    assert!(refreshed.error.is_none());
}

#[tokio::test]
async fn stale_player_and_row_actions_cannot_target_another_song_or_login() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    for id in ["1", "2"] {
        Mock::given(path("/rest/getSong"))
            .and(query_param("id", id))
            .respond_with(song(id, false))
            .mount(&server)
            .await;
    }
    Mock::given(path("/rest/star"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let (client, _out) = Client::start(root.path().into(), 48000, false);
    let row = album(&client, &server, "first").await;
    client.send(Command::PlayTrack(row.clone()));
    let first = wait(&client, |s| s.current_favorite() == Some(Ready(false))).await;
    client.send(Command::Transport(Transport::Next));
    wait(&client, |s| {
        s.current == Some(1) && s.current_favorite() == Some(Ready(false))
    })
    .await;
    client.send(Command::SetFavorite {
        track_revision: first.track_revision,
        favorite: true,
    });
    client.send(Command::CheckFavorite(row.clone()));
    wait(&client, |s| s.favorite(&row) == Some(Ready(false))).await;
    client.send(Command::SignOut);
    let signed_out = wait(&client, |s| !s.connected).await;
    assert_eq!(signed_out.current_favorite(), None);
    let next = album(&client, &server, "second").await;
    client.send(Command::Enqueue(next));
    let current = wait(&client, |s| s.current_favorite() == Some(Ready(false))).await;
    assert_eq!(current.favorite(&row), None);
    client.send(Command::SetRowFavorite {
        row,
        favorite: true,
    });
    client.send(Command::SetFavorite {
        track_revision: first.track_revision,
        favorite: true,
    });
    client.checkpoint().await;
    assert_eq!(client.snapshot().current_favorite(), Some(Ready(false)));
}
