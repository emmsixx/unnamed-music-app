//! Windows System Media Transport Controls, owned by the top-level GPUI window.
use super::{Command, Remote, Transport, Update, Weak};
use ::windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls as Panel, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Storage::{StorageFile, Streams::RandomAccessStreamReference},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize,
            RoUninitialize,
        },
    },
    core::{HSTRING, Result, factory},
};

pub(super) fn handle(window: &gpui::Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Keep WinRT initialized across panel detachments. The worker drops all
/// controls and interop references before it leaves the apartment.
pub(super) struct Apartment;

impl Apartment {
    pub(super) fn enter() -> Result<Self> {
        // SAFETY: the dedicated worker initializes WinRT once, on entry.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: created after a successful RoInitialize on this worker.
        unsafe { RoUninitialize() };
    }
}

pub(super) struct Controls {
    panel: Panel,
    buttons: Option<i64>,
    seek: Option<i64>,
    remote: Weak<Remote>,
    cover: Option<String>,
}

fn time(ms: u32) -> TimeSpan {
    TimeSpan {
        Duration: i64::from(ms) * 10_000,
    }
}

impl Controls {
    pub(super) fn open(handle: isize, update: Update) -> Result<Self> {
        let interop = factory::<Panel, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: the handle comes from the top-level GPUI window. WinRT
        // validates the handle and process before returning the panel.
        let panel = unsafe { interop.GetForWindow::<Panel>(HWND(handle as _))? };
        let mut controls = Self {
            panel,
            buttons: None,
            seek: None,
            remote: Weak::new(),
            cover: None,
        };
        controls.panel.SetIsPlayEnabled(true)?;
        controls.panel.SetIsPauseEnabled(true)?;
        controls.panel.SetIsStopEnabled(true)?;
        controls.panel.SetIsPreviousEnabled(true)?;
        controls.update(update)?;
        Ok(controls)
    }

    fn unregister(&mut self) {
        if let Some(token) = self.buttons.take() {
            let _ = self.panel.RemoveButtonPressed(token);
        }
        if let Some(token) = self.seek.take() {
            let _ = self.panel.RemovePlaybackPositionChangeRequested(token);
        }
    }

    fn register(&mut self, target: Weak<Remote>) -> Result<()> {
        self.remote = target.clone();
        let buttons = target.clone();
        let handler =
            TypedEventHandler::<Panel, SystemMediaTransportControlsButtonPressedEventArgs>::new(
                move |_, args| {
                    if let (Some(args), Some(remote)) = (args.as_ref(), buttons.upgrade()) {
                        remote.transport(match args.Button()? {
                            Button::Play => Transport::Play,
                            Button::Pause => Transport::Pause,
                            Button::Stop => Transport::Stop,
                            Button::Next => Transport::Next,
                            Button::Previous => Transport::Previous,
                            _ => return Ok(()),
                        });
                    }
                    Ok(())
                },
            );
        self.buttons = Some(self.panel.ButtonPressed(&handler)?);
        let seek = TypedEventHandler::<Panel, PlaybackPositionChangeRequestedEventArgs>::new(
            move |_, args| {
                if let (Some(args), Some(remote)) = (args.as_ref(), target.upgrade()) {
                    let ticks = args.RequestedPlaybackPosition()?.Duration;
                    if ticks >= 0
                        && let Ok(ms) = u32::try_from(ticks / 10_000)
                    {
                        remote.send(Command::RemoteSeek(ms));
                    }
                }
                Ok(())
            },
        );
        self.seek = Some(self.panel.PlaybackPositionChangeRequested(&seek)?);
        Ok(())
    }

    pub(super) fn update(&mut self, update: Update) -> Result<()> {
        let now = &update.now;
        let changed = !self.remote.ptr_eq(&update.remote);
        if changed {
            // Do not accept presses for the new song while the old one is
            // still visible, particularly during a slow cover lookup.
            self.unregister();
        }
        if changed || self.cover != now.cover {
            let display = self.panel.DisplayUpdater()?;
            display.ClearAll()?;
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(&now.song.title))?;
            music.SetArtist(&HSTRING::from(&now.song.artist))?;
            music.SetAlbumTitle(&HSTRING::from(&now.song.album))?;
            if let Some(path) = &now.cover
                && let Ok(file) =
                    StorageFile::GetFileFromPathAsync(&HSTRING::from(path)).and_then(|op| op.join())
                && let Ok(art) = RandomAccessStreamReference::CreateFromFile(&file)
            {
                let _ = display.SetThumbnail(&art);
            }
            if update.remote.strong_count() == 0 {
                return Ok(());
            }
            display.Update()?;
            self.cover.clone_from(&now.cover);
        }
        self.panel.SetIsNextEnabled(now.next)?;
        self.panel.SetPlaybackRate(now.rate())?;
        self.panel.SetPlaybackStatus(if !now.playing {
            MediaPlaybackStatus::Paused
        } else if now.buffering {
            MediaPlaybackStatus::Changing
        } else {
            MediaPlaybackStatus::Playing
        })?;
        let timeline = Timeline::new()?;
        timeline.SetStartTime(time(0))?;
        timeline.SetMinSeekTime(time(0))?;
        timeline.SetEndTime(time(now.duration))?;
        timeline.SetMaxSeekTime(time(now.duration))?;
        // An unknown length has a zero-width, non-seekable timeline.
        timeline.SetPosition(time(update.position().min(now.duration)))?;
        self.panel.UpdateTimelineProperties(&timeline)?;
        if changed && update.remote.strong_count() != 0 {
            self.register(update.remote)?;
            self.panel.SetIsEnabled(true)?;
        }
        Ok(())
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.unregister();
        let _ = self.panel.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        if let Ok(display) = self.panel.DisplayUpdater() {
            let _ = display.ClearAll();
            let _ = display.Update();
        }
        let _ = self.panel.SetIsEnabled(false);
    }
}
