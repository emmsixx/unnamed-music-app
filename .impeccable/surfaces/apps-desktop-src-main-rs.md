---
version: 1
slug: "apps-desktop-src-main-rs"
primary_target: "apps/desktop/src/main.rs"
related_targets: []
---

# Music library and player

Mode is Operate. A desktop listener browses a Navidrome collection, switches speed, and edits playlists while music continues. The desktop app follows Material 3 and its expressive update. The iPhone app keeps its native SwiftUI design and is outside this direction.

## Direction contract

**Thesis**. The playing record colors the one surface that controls it. Everything else stays in a calm static Material scheme, so the eye always knows where playback lives. Refuses the always-dark streaming client with one neon accent.

**Own-world**. Google Sans Flex, Material color roles from one theme color for light and dark, red until the listener picks another, and a second content scheme taken from the playing cover for the player alone. Tonal containers replace lines and shadows. Buttons are pills that square off when pressed or on. Segmented lists, rounded panes and shapes from the Material library carry the rest.

**Story**. Connect with either method, search or pick an album, play it, change speed, move through the queue or save a song, all without losing playback or place.

**First viewport**. A navigation rail stands on the window ground beside one rounded pane. Recently added and a 56px pill search share its top line above a wall of large covers. A docked player toolbar spans the window below, painted from the cover it is playing, with a wide Play button centred between equal sides and a quiet speed button and a sleep timer beside volume at the right. Both open in a popup above the player.

**Form**. Material 3 Expressive, seed: none (pinned), "completely redesign the desktop app to follow google's material 3", "I want you to follow it", "start fresh", "u should be using the Google Sans Flex font". Signature interaction: the played part of the seek bar is a wave while music plays and settles flat on pause or while scrubbing. Covers fly between the library and the page they open. Motion uses the Material spring tokens. With reduced motion only the fades stay.

**Finish**. "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"

## Desktop implementation

Theme roles, type, shape, motion and components live in `apps/desktop/src/material`. Pages use roles, never raw colors. Keep the responsive measurements in `apps/desktop/src/layout.rs` and the shared song rows in `apps/desktop/src/tracks.rs`.

Follow the system's light or dark appearance and reduced motion unless Settings overrides them. Settings lists each choice with one line about what it does now, and applies it at once. Album art comes from the listener's server. Missing art shows a Material shape. Keep the player visible when a listener opens a playlist or changes the queue, and use at most two color schemes on a screen.
