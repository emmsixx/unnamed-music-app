use crate::{Queue, Transport, worker::Worker};
use music_audio::{Error, Voice};
use music_navidrome::Navidrome;
use serde::Serialize;

#[derive(Serialize)]
struct Checkpoint<'a> {
    queue: &'a Queue,
    position: u32,
    speed: u16,
}

async fn decode(
    nav: Navidrome,
    voice: Voice,
    id: String,
    suffix: String,
    position: u32,
) -> Result<(), String> {
    // Retry once as MP3 only when probing the original format failed.
    let mut voice = voice;
    let mut transcode = false;
    loop {
        if !voice.active() {
            return Ok(());
        }
        let stream = nav
            .stream(&id, transcode, u64::from(position))
            .await
            .map_err(|e| e.to_string())?;
        let length = stream.byte_len();
        let skip = position.saturating_sub(stream.start_ms as u32);
        let ext = if transcode {
            "mp3".into()
        } else {
            suffix.clone()
        };
        let (result, handle) = tokio::task::spawn_blocking(move || {
            let result = voice.decode(stream, length, &ext, skip);
            (result, voice)
        })
        .await
        .map_err(|_| "The decoder stopped unexpectedly.")?;
        match result {
            Ok(()) | Err(Error::Cancelled) => return Ok(()),
            Err(Error::Unsupported) if !transcode => {
                voice = handle;
                transcode = true;
            }
            Err(err) => return Err(err.to_string()),
        }
    }
}

impl Worker {
    pub fn save_playback(&mut self) {
        if let Some(store) = &self.store {
            let saved = Checkpoint {
                queue: &self.queue,
                position: self.engine.position_ms(),
                speed: self.engine.speed(),
            };
            if let Err(err) = store.put("session", &saved) {
                self.error(err);
            }
        }
    }

    pub fn sync_queue(&mut self) {
        self.snapshot.queue = self.queue.ordered().into();
        self.snapshot.current = self.queue.current().map(|_| self.queue.cursor);
        self.snapshot.shuffled = self.queue.shuffled;
        self.snapshot.repeat = self.queue.repeat;
        if let Some(id) = self.queue.current().and_then(|t| t.cover_art.clone()) {
            self.artwork(id);
        }
    }

    pub fn play_track(&mut self, id: &str, enqueue: bool) {
        let tracks = if self.snapshot.detail.is_some() {
            &self.snapshot.tracks
        } else {
            &self.snapshot.results
        };
        let Some(index) = tracks.iter().position(|t| t.id == id) else {
            return;
        };
        if enqueue {
            self.queue.append(tracks[index].clone());
            self.sync_queue();
            self.save_playback();
        } else {
            self.queue.replace(tracks.to_vec(), index);
            self.sync_queue();
            self.play_from(0, true);
        }
    }

    pub fn play_from(&mut self, position: u32, playing: bool) {
        let Some(track) = self.queue.current() else {
            return;
        };
        let Some(nav) = self.nav.clone() else {
            return;
        };
        let (id, ext, art) = (
            track.id.clone(),
            track.suffix.clone(),
            track.cover_art.clone(),
        );
        self.playback_epoch += 1;
        let current = self.playback_epoch;
        if let Some(task) = self.play_task.take() {
            task.abort();
        }
        let voice = self.engine.begin(position, playing);
        self.snapshot.current = Some(self.queue.cursor);
        self.snapshot.playing = playing;
        self.ready = true;
        self.journal
            .record("audio", "load_position_ms", u64::from(position));
        self.play_task = Some(self.start(
            decode(nav, voice, id, ext, position),
            move |this, result| {
                if current != this.playback_epoch {
                    return;
                }
                if let Err(err) = result {
                    this.journal.record("audio", "stream_failed", 0);
                    this.pause();
                    this.ready = false;
                    this.error(err);
                }
            },
        ));
        if let Some(art) = art {
            self.artwork(art);
        }
        self.save_playback();
    }

    pub fn seek(&mut self, ms: u32) {
        let Some(track) = self.queue.current() else {
            return;
        };
        let limit = track.duration.saturating_mul(1000).saturating_sub(1);
        self.play_from(
            if limit > 0 { ms.min(limit) } else { ms },
            self.snapshot.playing,
        );
    }

    pub fn advance(&mut self, automatic: bool) {
        if self.queue.advance(automatic) {
            self.play_from(0, true);
        } else if automatic {
            self.engine.stop();
            self.ready = false;
            self.snapshot.playing = false;
            self.save_playback();
        }
    }

    pub fn pause(&mut self) {
        self.engine.set_playing(false);
        self.snapshot.playing = false;
        self.save_playback();
    }

    pub fn transport(&mut self, action: Transport) {
        match action {
            Transport::Pause => self.pause(),
            Transport::Toggle if self.snapshot.playing => self.pause(),
            Transport::Play | Transport::Toggle => {
                if self.ready {
                    self.engine.set_playing(true);
                    self.snapshot.playing = true;
                } else {
                    self.play_from(self.engine.position_ms(), true);
                }
            }
            Transport::Previous => {
                self.queue.previous(self.engine.position_ms());
                self.play_from(0, true);
            }
            Transport::Next => self.advance(false),
            Transport::Shuffle => {
                self.queue.toggle_shuffle();
                self.sync_queue();
                self.save_playback();
            }
            Transport::Repeat => {
                self.queue.cycle_repeat();
                self.snapshot.repeat = self.queue.repeat;
                self.save_playback();
            }
        }
    }
}
