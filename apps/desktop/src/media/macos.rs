//! GPUI owns this registration on the main thread. The system can invoke
//! command blocks on other queues, so they only capture a weak remote.
use super::{Command, Transport, Update};
use block2::RcBlock;
use objc2::{AnyThread, rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSImage;
use objc2_foundation::{NSData, NSMutableDictionary, NSNumber, NSSize, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyDefaultPlaybackRate,
    MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate,
    MPNowPlayingPlaybackState, MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent,
    MPRemoteCommandHandlerStatus as Status,
};
use std::ptr::NonNull;

pub(super) struct Controls {
    handlers: Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
    image: Option<Retained<MPMediaItemArtwork>>,
    pub(super) current: Update,
}

impl Controls {
    pub(super) fn new(current: Update) -> Self {
        Self {
            handlers: Vec::new(),
            image: None,
            current,
        }
    }

    pub(super) fn update(&mut self, current: Update) {
        if !self.current.remote.ptr_eq(&current.remote) {
            // Keep Now Playing active between songs. Only the command
            // targets are tied to an individual queue occurrence.
            self.unregister(false);
        }
        self.current = current;
    }

    fn register(&mut self) {
        let current = &self.current;
        // SAFETY: each block has MediaPlayer's command signature. It is
        // copied by the center and we retain its command and removal token.
        unsafe {
            let center = MPRemoteCommandCenter::sharedCommandCenter();
            for (command, action) in [
                (center.playCommand(), Transport::Play),
                (center.pauseCommand(), Transport::Pause),
                (center.togglePlayPauseCommand(), Transport::Toggle),
                (center.stopCommand(), Transport::Stop),
                (center.previousTrackCommand(), Transport::Previous),
                (center.nextTrackCommand(), Transport::Next),
            ] {
                let target = current.remote.clone();
                let block = RcBlock::new(move |_: NonNull<MPRemoteCommandEvent>| {
                    let Some(remote) = target.upgrade() else {
                        return Status::NoSuchContent;
                    };
                    remote.transport(action);
                    Status::Success
                });
                command.setEnabled(!matches!(action, Transport::Next) || current.now.next);
                let token = command.addTargetWithHandler(&block);
                self.handlers.push((command, token));
            }
            let target = current.remote.clone();
            let seek = center.changePlaybackPositionCommand();
            let block = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
                let Some(remote) = target.upgrade() else {
                    return Status::NoSuchContent;
                };
                // Only registered for changePlaybackPositionCommand. Validate
                // the subclass before using its public positionTime accessor.
                let Some(position) = event
                    .as_ref()
                    .downcast_ref::<MPChangePlaybackPositionCommandEvent>()
                else {
                    return Status::CommandFailed;
                };
                let seconds = position.positionTime();
                if !(0.0..=f64::from(u32::MAX) / 1000.).contains(&seconds) {
                    return Status::CommandFailed;
                }
                remote.send(Command::RemoteSeek((seconds * 1000.).round() as u32));
                Status::Success
            });
            let token = seek.addTargetWithHandler(&block);
            self.handlers.push((seek.into_super(), token));
        }
    }

    fn unregister(&mut self, disable: bool) {
        // SAFETY: remove each token only from the command that issued it.
        unsafe {
            for (command, token) in self.handlers.drain(..) {
                command.removeTarget(Some(&token));
                if disable {
                    command.setEnabled(false);
                }
            }
        }
    }

    pub(super) fn artwork(&mut self, bytes: Option<&[u8]>) {
        self.image = bytes.and_then(|bytes| {
            let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
            let size = image.size();
            let block = RcBlock::new(move |_: NSSize| NonNull::from(&*image));
            // SAFETY: the copied block retains the immutable image for the
            // lifetime of the artwork, including asynchronous size requests.
            Some(unsafe {
                MPMediaItemArtwork::initWithBoundsSize_requestHandler(
                    MPMediaItemArtwork::alloc(),
                    size,
                    &block,
                )
            })
        });
    }

    pub(super) fn publish(&mut self) {
        let now = &self.current.now;
        let running = now.playing && !now.buffering;
        let info = NSMutableDictionary::<NSString, AnyObject>::new();
        // SAFETY: on the main thread, using the framework keys with their
        // corresponding NSString, NSNumber and MPMediaItemArtwork values.
        unsafe {
            let commands = MPRemoteCommandCenter::sharedCommandCenter();
            commands.nextTrackCommand().setEnabled(now.next);
            commands
                .changePlaybackPositionCommand()
                .setEnabled(now.duration > 0);
            info.insert(
                MPMediaItemPropertyTitle,
                &NSString::from_str(&now.song.title),
            );
            info.insert(
                MPMediaItemPropertyArtist,
                &NSString::from_str(&now.song.artist),
            );
            info.insert(
                MPMediaItemPropertyAlbumTitle,
                &NSString::from_str(&now.song.album),
            );
            if let Some(image) = &self.image {
                info.insert(MPMediaItemPropertyArtwork, image);
            }
            let number = |key: &NSString, value| info.insert(key, &NSNumber::new_f64(value));
            if now.duration > 0 {
                number(
                    MPMediaItemPropertyPlaybackDuration,
                    f64::from(now.duration) / 1000.,
                );
            }
            number(
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                f64::from(self.current.position()) / 1000.,
            );
            number(MPNowPlayingInfoPropertyDefaultPlaybackRate, now.rate());
            number(
                MPNowPlayingInfoPropertyPlaybackRate,
                if running { now.rate() } else { 0. },
            );
            let panel = MPNowPlayingInfoCenter::defaultCenter();
            panel.setNowPlayingInfo(Some(&info));
            panel.setPlaybackState(if running {
                MPNowPlayingPlaybackState::Playing
            } else {
                MPNowPlayingPlaybackState::Paused
            });
        }
        if self.handlers.is_empty() {
            self.register();
        }
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.unregister(true);
        // SAFETY: the main thread owns the panel until the window releases it.
        unsafe {
            let panel = MPNowPlayingInfoCenter::defaultCenter();
            panel.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            panel.setNowPlayingInfo(None);
        }
    }
}
