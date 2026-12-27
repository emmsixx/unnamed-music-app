use super::*;

fn login(server: &MockServer) -> Command {
    Command::Connect(Connection {
        server: server.uri(),
        credentials: Credentials::ApiKey("fixture".into()),
    })
}

async fn open_album(client: &Client) -> Arc<[Track]> {
    wait(client, |s| !s.albums.is_empty()).await;
    client.send(Command::Album("album".into()));
    wait(client, |s| s.tracks.len() == 2).await.tracks.clone()
}

#[tokio::test]
async fn songs_added_by_hand_are_only_replaced_after_an_answer() {
    let root = tempfile::tempdir().unwrap();
    let server = fixture(3).await;
    let (client, _out) = Client::start(root.path().into(), 48_000, false);
    client.send(login(&server));
    let album = open_album(&client).await;
    let play = |index| client.send(Command::PlayTrack(TrackRow::new(&album, index)));
    let answer = |question, replace| client.send(Command::ReplaceQueue { question, replace });

    // An album alone can be played again, so nothing is lost.
    play(0);
    play(1);
    wait(&client, |s| s.current == Some(1)).await;
    client.send(Command::Enqueue(TrackRow::new(&album, 0)));
    let built = wait(&client, |s| s.queue.len() == 3).await;
    play(0);
    let asked = wait(&client, |s| s.replacing.is_some()).await;
    assert_eq!(asked.current, Some(1));
    assert_eq!(asked.track_revision, built.track_revision);
    assert!(asked.playing && Arc::ptr_eq(&asked.queue, &built.queue));
    let first = asked.replacing.unwrap();
    answer(first, false);
    wait(&client, |s| s.replacing.is_none()).await;

    // A late answer to the first question means nothing to the second.
    play(0);
    let second = wait(&client, |s| s.replacing.is_some()).await.replacing;
    answer(first, true);
    client.checkpoint().await;
    assert_eq!(client.snapshot().replacing, second);
    // Changing the queue takes the question back.
    client.send(Command::Enqueue(TrackRow::new(&album, 1)));
    wait(&client, |s| s.queue.len() == 4 && s.replacing.is_none()).await;
    answer(second.unwrap(), true);
    client.checkpoint().await;
    assert_eq!(client.snapshot().queue.len(), 4);

    // The queue still counts as built by hand after a restart.
    client.send(Command::SignOut);
    wait(&client, |s| !s.connected).await;
    client.send(login(&server));
    wait(&client, |s| s.queue.len() == 4).await;
    let album = open_album(&client).await;
    client.send(Command::PlayTrack(TrackRow::new(&album, 0)));
    let asked = wait(&client, |s| s.replacing.is_some()).await;
    assert!(!asked.playing);
    answer(asked.replacing.unwrap(), true);
    let replaced = wait(&client, |s| s.queue.len() == 2 && s.playing).await;
    assert_eq!((replaced.current, replaced.replacing), (Some(0), None));

    client.send(Command::Enqueue(TrackRow::new(&album, 0)));
    client.send(Command::AskReplace(false));
    client.send(Command::PlayTrack(TrackRow::new(&album, 1)));
    let silent = wait(&client, |s| s.queue.len() == 2 && s.current == Some(1)).await;
    assert!(silent.replacing.is_none() && !silent.preferences.ask_replace);
}
