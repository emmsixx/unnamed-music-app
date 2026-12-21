---
version: 1
slug: "apps-desktop-src-main-rs"
primary_target: "apps/desktop/src/main.rs"
related_targets: ["apps/ios/Music"]
---

# Music library and player

Mode is Operate. A desktop listener browses a Navidrome collection, switches speed, and edits playlists while music continues. Use native controls on each platform.

## Direction contract

**Thesis**. Make the playing song easy to recognize everywhere. Carry artwork from shelf to playlist to the player, keeping the listener's place.

**Own-world**. Dark charcoal, a red sleeve, bright coral states and quieter secondary text. Use two short lines beneath each cover and a record with fine grooves when a cover is missing.

**Story**. Connect with either method, search or pick a sleeve, play a record, then jump through the queue or save a song without losing playback.

**First viewport**. A compact navigation rail sits beside a wide shelf. Search shares a line with Recently added. The full-width player centers Play between equal sides, with speed and volume on the right.

**Form**. Jewel case and red spine, fifth direction, seed:35d823f6316e27f6. Keep the desktop controls native to GPUI.

**Finish**. unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance

## Desktop implementation

Use the desktop defaults in `DESIGN.md` for measurements, colors and control states. Keep the responsive layout in `apps/desktop/src/style.rs` and the shared song rows in `apps/desktop/src/tracks.rs`.

Use `sleeve.svg` at sign-in and `record.svg` when artwork is unavailable. Album art comes from the listener’s server. Leave the full player visible when a listener opens a playlist or changes the queue.
