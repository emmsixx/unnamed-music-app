//! System transport controls follow the selected queue occurrence, even
//! while the window is hidden. Never give the OS a server URL or song ID.
use crate::{Shell, appearance::Choices};
#[cfg(target_os = "macos")]
use gpui::AppContext;
use gpui::{Context, Window};
use music_core::{Client, Command, Snapshot, Track, Transport};
use std::sync::{Arc, Weak};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Clone, PartialEq, Eq)]
struct Now {
    song: Track,
    cover: Option<String>,
    revision: u64,
    timeline: u64,
    duration: u32,
    speed: u16,
    playing: bool,
    buffering: bool,
    next: bool,
    #[cfg(target_os = "linux")]
    volume: u8,
}

impl Now {
    fn from_view(view: &Snapshot) -> Option<Self> {
        let song = view.now_playing()?;
        Some(Self {
            song: song.clone(),
            cover: view.artwork(song.cover_art.as_deref()).map(str::to_owned),
            revision: view.track_revision,
            timeline: view.timeline_revision,
            duration: view.duration_ms(),
            speed: view.speed,
            playing: view.playing,
            buffering: view.buffering,
            next: view.can_skip_next,
            #[cfg(target_os = "linux")]
            volume: view.volume.percent(),
        })
    }

    fn rate(&self) -> f64 {
        f64::from(self.speed) / 100.
    }
}

/// The window owns the only strong reference. Disabling the setting retires
/// callbacks immediately, even if the system is still removing the old panel.
struct Remote {
    client: Arc<Client>,
    revision: u64,
}

impl Remote {
    fn send(&self, command: Command) {
        self.client.send_for_track(self.revision, command);
    }

    fn transport(&self, action: Transport) {
        self.send(Command::Transport(action));
    }
}

#[derive(Clone)]
struct Update {
    now: Now,
    remote: Weak<Remote>,
}

impl Update {
    fn position(&self) -> u32 {
        let ms = self.remote.upgrade().map_or(0, |r| r.client.position_ms());
        if self.now.duration == 0 {
            ms
        } else {
            ms.min(self.now.duration)
        }
    }
}

#[derive(Default)]
pub(super) struct Media {
    last: Option<Now>,
    remote: Option<Arc<Remote>>,
    #[cfg(any(windows, target_os = "linux"))]
    worker: Option<async_channel::Sender<Option<Update>>>,
    #[cfg(target_os = "macos")]
    controls: Option<macos::Controls>,
    #[cfg(target_os = "macos")]
    artwork: Option<gpui::Task<()>>,
}

impl Shell {
    pub(super) fn sync_media(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = if self.state.connected && !cx.global::<Choices>().media_keys_off {
            Now::from_view(&self.state)
        } else {
            None
        };
        if self.media.last == now {
            return;
        }
        let update = now.as_ref().map(|now| {
            if self
                .media
                .remote
                .as_ref()
                .is_none_or(|r| r.revision != now.revision)
            {
                self.media.remote = Some(Arc::new(Remote {
                    client: self.client.clone(),
                    revision: now.revision,
                }));
            }
            Update {
                now: now.clone(),
                remote: Arc::downgrade(self.media.remote.as_ref().unwrap()),
            }
        });
        if update.is_none() {
            self.media.remote = None;
        }
        self.media.publish(update, window, cx);
        self.media.last = now;
    }
}

#[cfg(any(windows, target_os = "linux"))]
impl Media {
    // D-Bus setup and Windows file access may block. One worker serializes
    // registration, changes and removal. Only keep the newest pending state.
    fn publish(&mut self, update: Option<Update>, _window: &Window, _: &mut Context<Shell>) {
        #[cfg(windows)]
        let Some(handle) = windows::handle(_window) else {
            return;
        };
        #[cfg(target_os = "linux")]
        let handle = ();
        #[cfg(target_os = "linux")]
        use linux::Controls;
        #[cfg(windows)]
        use windows::Controls;
        if self.worker.is_none() {
            let (tx, rx) = async_channel::bounded::<Option<Update>>(1);
            let started = std::thread::Builder::new()
                .name("media-controls".into())
                .spawn(move || {
                    #[cfg(windows)]
                    let Ok(_apartment) = windows::Apartment::enter() else {
                        return;
                    };
                    let mut controls: Option<Controls> = None;
                    while let Ok(message) = rx.recv_blocking() {
                        let Some(update) = message else {
                            controls = None;
                            continue;
                        };
                        // The next song can supersede an update after recv.
                        // Keep the panel until an explicit detach arrives.
                        if update.remote.strong_count() == 0 {
                            continue;
                        }
                        if let Some(active) = &mut controls
                            && active.update(update.clone()).is_ok()
                        {
                            continue;
                        }
                        drop(controls.take());
                        controls = Controls::open(handle, update).ok();
                    }
                });
            if started.is_err() {
                return;
            }
            self.worker = Some(tx);
        }
        let _ = self.worker.as_ref().unwrap().force_send(update);
    }
}

#[cfg(target_os = "macos")]
impl Media {
    fn publish(&mut self, update: Option<Update>, _: &Window, cx: &mut Context<Shell>) {
        let Some(update) = update else {
            self.artwork = None;
            self.controls = None;
            return;
        };
        let reload = self
            .last
            .as_ref()
            .is_none_or(|old| old.cover != update.now.cover);
        let controls = self
            .controls
            .get_or_insert_with(|| macos::Controls::new(update.clone()));
        controls.update(update);
        if reload {
            controls.artwork(None);
            self.artwork = controls.current.now.cover.as_deref().map(|path| {
                // Consecutive songs can share the same cached cover, even
                // when the first thumbnail is still being decoded.
                let cover = path.to_owned();
                let art = cx.background_spawn(crate::artwork::system_cover(
                    std::path::Path::new(path).into(),
                ));
                cx.spawn(async move |shell, cx| {
                    let Some(bytes) = art.await else { return };
                    let _ = shell.update(cx, |shell, _| {
                        if let Some(panel) = &mut shell.media.controls
                            && panel.current.now.cover.as_deref() == Some(cover.as_str())
                        {
                            panel.artwork(Some(&bytes));
                            panel.publish();
                        }
                    });
                })
            });
        }
        controls.publish();
    }
}
