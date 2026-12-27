# Unnamed Music App

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Stack

Rust with GPUI on Windows, macOS and Linux. Native SwiftUI on iOS. Shared Rust core with mobile bindings. Android is deferred.

## Users and purpose

A Navidrome listener wants to browse their self-hosted collection, stream at a chosen speed and bring missing music into that collection through Lidarr. The first screen after connecting prioritizes recently added albums and search. Username/password and API key are equally important.

## Operating context

Listening at a desktop and on a phone, including while the screen is locked and through Bluetooth controls. The iPhone build is re-signed in Feather and needs exportable diagnostics without an attached debugger.

On iPhone the five tabs are Library, Playlists, Discover, Requests and Settings. Keep the listener’s place when they switch tabs. Swipe the mini-player to change songs while browsing. Tap its artwork or title to open Now Playing. The speed control opens the presets and slider. Queue opens at the current song. On desktop Playlists follows Library in the navigation rail.

A song can go into the current queue or a saved playlist. Read-only playlists remain playable. A removal identifies the song and its position so the listener can distinguish repeated entries.

## Product principles

- Keep the first release small, original and responsive. Use the platform's familiar controls.
- Save playlists on Navidrome. Let people play, create and edit them without disrupting the current queue.
- Distinguish music available to play from requests awaiting import and indexing.
- Let pitch follow speed from 0.50× to 2.00×. Keep switching to normal speed easy.
- Speed changes rarely. On desktop keep it behind one button that stays quiet at 1× and stands out once the speed differs.
- Save light or dark appearance on each device. Desktop also remembers theme color, player color, animations, output device, system media controls and staying awake. Keep streaming quality, volume leveling, asking before the queue is replaced, counting plays and the space for covers with the account.
- Let a listener use media keys and headset buttons while another app has focus. By default, show the current song in the desktop system media panel. Switching off system media controls removes the song and releases those keys without affecting playback or in-app shortcuts.
- Say in Settings what a choice does now, in one line. Changing the listener's server, such as counting plays, starts off.
- Ask by default before throwing away a queue the listener added to. Playing an album or playlist over an untouched queue just plays.
- Let the sleep timer pause where the listener can carry on. It belongs to one sitting and is never saved.
- Leave volume leveling off until the listener chooses Song or Album. Use ReplayGain to even out songs or keep an album’s quieter songs quiet. Apply changes during playback without moving the volume slider.
- Keep desktop app volume beside the speed button. Restore volume and mute with the listening session. On iPhone, use system volume.
- Use the listener's own server metadata and artwork. A permanent product name is undecided.
