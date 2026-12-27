//! MPRIS on the desktop session bus. Position reads the rendered clock on
//! demand. The shell extrapolates between changes using Rate and Seeked.
use super::{Command, Now, Transport, Update};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock, RwLockReadGuard},
};
use zbus::{
    blocking::{Connection, connection::Builder},
    interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

struct Root;

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "Unnamed Music"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

type Metadata = HashMap<&'static str, Value<'static>>;

fn path(now: &Now) -> OwnedObjectPath {
    // MPRIS reserves /org/mpris for its own objects and special track IDs.
    format!("/app/UnnamedMusic/Track/{}", now.revision)
        .try_into()
        .unwrap()
}

fn metadata(now: &Now) -> Metadata {
    let mut fields = HashMap::from([
        ("mpris:trackid", Value::from(ObjectPath::from(path(now)))),
        ("xesam:title", Value::from(now.song.title.clone())),
        ("xesam:album", Value::from(now.song.album.clone())),
        ("xesam:artist", Value::from(vec![now.song.artist.clone()])),
    ]);
    if now.duration > 0 {
        fields.insert("mpris:length", Value::from(i64::from(now.duration) * 1000));
    }
    if let Some(url) = now
        .cover
        .as_ref()
        .and_then(|p| url::Url::from_file_path(p).ok())
    {
        fields.insert("mpris:artUrl", Value::from(url.to_string()));
    }
    fields
}

#[derive(Clone)]
struct Player(Arc<RwLock<Update>>);

impl Player {
    fn read(&self) -> RwLockReadGuard<'_, Update> {
        self.0.read().unwrap()
    }

    fn send(&self, command: Command) {
        if let Some(remote) = self.read().remote.upgrade() {
            remote.send(command);
        }
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player", spawn = false)]
impl Player {
    fn play(&self) {
        self.send(Command::Transport(Transport::Play));
    }
    fn pause(&self) {
        self.send(Command::Transport(Transport::Pause));
    }
    fn play_pause(&self) {
        self.send(Command::Transport(Transport::Toggle));
    }
    fn stop(&self) {
        self.send(Command::Transport(Transport::Stop));
    }
    fn previous(&self) {
        self.send(Command::Transport(Transport::Previous));
    }
    fn next(&self) {
        self.send(Command::Transport(Transport::Next));
    }
    fn open_uri(&self, _uri: &str) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::NotSupported(
            "Play songs from the library".into(),
        ))
    }

    fn seek(&self, offset: i64) {
        let view = self.read();
        let Some(remote) = view.remote.upgrade() else {
            return;
        };
        if view.now.duration == 0 {
            return;
        }
        let target = (i64::from(view.position()) * 1000)
            .saturating_add(offset)
            .max(0);
        if target > i64::from(view.now.duration) * 1000 {
            remote.transport(Transport::Next);
        } else {
            remote.send(Command::RemoteSeek((target / 1000) as u32));
        }
    }

    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let view = self.read();
        if view.now.duration > 0
            && track_id == *path(&view.now)
            && (0..=i64::from(view.now.duration) * 1000).contains(&position)
            && let Some(remote) = view.remote.upgrade()
        {
            remote.send(Command::RemoteSeek((position / 1000) as u32));
        }
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        let view = self.read();
        if view.now.playing && !view.now.buffering {
            "Playing"
        } else {
            "Paused"
        }
    }
    #[zbus(property)]
    fn metadata(&self) -> Metadata {
        metadata(&self.read().now)
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        i64::from(self.read().position()) * 1000
    }
    // The setters only queue a command. Suppress zbus's immediate echo of
    // the old values. Controls::update publishes the worker's actual values.
    #[zbus(property(emits_changed_signal = "false"))]
    fn volume(&self) -> f64 {
        f64::from(self.read().now.volume) / 100.
    }
    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        if volume.is_finite() {
            self.send(Command::Volume((volume.clamp(0., 1.) * 100.).round() as u8));
        }
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn rate(&self) -> f64 {
        self.read().now.rate()
    }
    #[zbus(property)]
    fn set_rate(&self, rate: f64) {
        if rate == 0. {
            self.pause();
        } else if (self.minimum_rate()..=self.maximum_rate()).contains(&rate) {
            self.send(Command::Speed((rate * 100.).round() as u16));
        }
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        f64::from(music_core::MIN) / 100.
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        f64::from(music_core::MAX) / 100.
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.read().now.next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.read().now.duration > 0
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

pub(super) struct Controls {
    bus: Connection,
    player: Player,
}

impl Controls {
    pub(super) fn open(_: (), update: Update) -> zbus::Result<Self> {
        let player = Player(Arc::new(RwLock::new(update)));
        let bus = Builder::session()?
            .serve_at(PATH, Root)?
            .serve_at(PATH, player.clone())?
            .name(format!(
                "org.mpris.MediaPlayer2.UnnamedMusic.instance{}",
                std::process::id()
            ))?
            .build()?;
        Ok(Self { bus, player })
    }

    pub(super) fn update(&self, update: Update) -> zbus::Result<()> {
        let next = &update.now;
        let old = std::mem::replace(&mut *self.player.0.write().unwrap(), update.clone()).now;
        let mut changed = HashMap::<&str, Value>::new();
        if old.revision != next.revision || old.cover != next.cover || old.duration != next.duration
        {
            changed.insert("Metadata", self.player.metadata().into());
        }
        if old.playing != next.playing || old.buffering != next.buffering {
            changed.insert("PlaybackStatus", self.player.playback_status().into());
        }
        if old.next != next.next {
            changed.insert("CanGoNext", next.next.into());
        }
        if (old.duration == 0) != (next.duration == 0) {
            changed.insert("CanSeek", self.player.can_seek().into());
        }
        if old.volume != next.volume {
            changed.insert("Volume", self.player.volume().into());
        }
        if old.speed != next.speed {
            changed.insert("Rate", next.rate().into());
        }
        if !changed.is_empty() {
            self.bus.emit_signal(
                None::<&str>,
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(PLAYER, changed, Vec::<&str>::new()),
            )?;
        }
        if old.timeline != next.timeline || old.revision != next.revision || old.speed != next.speed
        {
            self.bus.emit_signal(
                None::<&str>,
                PATH,
                PLAYER,
                "Seeked",
                &(self.player.position(),),
            )?;
        }
        Ok(())
    }
}
