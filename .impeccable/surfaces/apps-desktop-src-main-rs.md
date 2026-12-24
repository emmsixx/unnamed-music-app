---
version: 1
slug: "apps-desktop-src-main-rs"
primary_target: "apps/desktop/src/main.rs"
related_targets: []
---

# Desktop listening

Mode is Operate. A listener searches a self-hosted library, plays an album and manages a queue while browsing. Keep the GPUI input, audio and accessibility behavior across Windows, macOS and Linux.

## Direction contract

**Thesis**. One continuous listening space. A sculpted play control and a shared equalizer motif follow the current song through the library and queue.

**Own-world**. Google Sans Flex and rounded Material Symbols. Violet is the default theme color. Settings also offers Blue, Teal, Amber and Rose. All five palettes follow system appearance. Pink and peach shapes accompany the first connection.

**Story**. Connect with either method. Find a cover, open the track list, play and adjust speed. Queue a song or save it to a playlist while listening.

**Motion**. Follow the chosen cover from its tile into the album and back. Let the play symbol and the played part of the seek track show when music is moving. Keep transport targets still and accept input throughout. Preserve each state and the playback position with system motion reduced.

**First viewport**. A labeled navigation rail anchors a rounded library pane. Recently added and a wide search bar sit above the artwork. The player centers Play between the song and volume controls. The speed value above volume opens the adjustment popover.

**Form**. seed: none (pinned). The listener requested “completely redesign the desktop app to follow google's material 3” and “Google Sans Flex”. The desktop instructions in `AGENTS.md` specify “Open on recently added albums and search” and “keep search above the scrolling album grid and center transport between equal columns”.

**Finish**. Check both appearances and both rail widths in the native app. Record the finish review verdict, document the desktop system in `DESIGN.md` and keep the source of each shipped image with the asset.
