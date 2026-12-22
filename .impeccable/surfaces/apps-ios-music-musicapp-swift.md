---
version: 1
slug: "apps-ios-music-musicapp-swift"
primary_target: "apps/ios/Music/MusicApp.swift"
related_targets: ["apps/ios/Music/Connection.swift","apps/ios/Music/Library.swift","apps/ios/Music/Playlists.swift","apps/ios/Music/Discovery.swift","apps/ios/Music/Player.swift","apps/ios/Music/Diagnostics.swift"]
---

# iPhone listening

Mode is Operate. Listeners move between a personal Navidrome library, playlists and album requests while the current song keeps playing.

## Direction

Use familiar iPhone navigation, system colors and the listener’s own artwork. Carry the sleeve from the library to a collection and Now Playing. Keep the waveform and title aligned when playback changes.

## Listening flow

- Put the two Navidrome sign-in methods together. Keep diagnostics reachable before connecting.
- Open on Library with Recently Added and search. Preserve each tab’s place when moving through the app.
- Give an album or playlist one centered Play button. Keep the song menu separate from the play target. Confirm the exact occurrence before removing it.
- Keep playback within reach of the thumb. Let the system position the mini-player with the tab bar. Open Now Playing as a sheet with the queue and speed controls within reach.
- Show server status in Settings. Push the same Lidarr editor from the screen that needs it. A request confirmation names the album and artist.

## Verification

Use the current stable iPhone simulator. Check dark and light appearances, portrait and landscape, accessibility text sizes, VoiceOver actions, Reduce Motion, offline errors and missing covers. Verify swipes on both the song title and controls. Keep measurements and control states in DESIGN.md.
