# Engineering notes

The Rust worker serializes commands, publishes immutable snapshots and rejects stale results. Keep the playback clock separate so a ticking clock never rebuilds the library. Let the worker sleep when idle.

## Native apps

- Desktop uses pinned GPUI and a CPAL device worker. Reuse [song rows](../apps/desktop/src/tracks.rs) across lists. Store device preferences separately from account settings.
- On iPhone, [MusicModel](../apps/ios/Music/MusicModel.swift) owns navigation and observes snapshots without depending on SwiftUI or audio hardware. [OutputController](../apps/ios/Music/OutputController.swift) serializes audio setup and teardown.
- Edit the [Rust interface](../crates/ffi) and regenerate bindings. Use UniFFI for controls and the C ABI for audio. Exclude simulator fixtures and `host-tests` from device builds.

## Accounts and storage

Prefer HTTPS. Verify certificates, reject redirects and never forward credentials across origins. Preserve proxy paths and opaque IDs. Limit response sizes and parse large replies off network workers.

Register events in the [diagnostic schema](../crates/core/src/diagnostics/schema.rs). Validate archived records before display or export. Exclude headers, query strings, authenticated URLs, raw responses and library details.

Keep SQLite and credential calls off control and render threads. Serialize writes across logins. Only the current login can restore state or enable automatic sign-in. Forgetting Lidarr leaves Navidrome connected.

Keep older sessions readable. Save position, speed, volume and repeat against the exact queue order. Merge only adjacent playback saves. Checkpoints wait for all prior writes, including credential changes.

## Library and artwork

Validate list identity and index in Rust even when song IDs match. Preserve duplicate occurrences through shuffle and restore. Cancel pending replacement confirmations when the queue changes.

Page songs and albums independently. Live results supersede cached ones. Stop on repeated or invalid pages. [Repair an album ID](../crates/core/src/library/reindex.rs) only after Subsonic error 70 and one unambiguous playable match. Leave queues and playlists intact.

Prioritize audio over covers. Recheck visibility before loading and release requests when the last consumer leaves. Validate cached and downloaded images before decoding off the UI thread. Accept static JPEG, PNG and WebP up to 4 MiB and 4096 px per edge. Protect visible covers within the 32 MiB decoded cache.

## Server writes

Never queue offline edits or automatically resend writes.

- **Song favorites.** Read `getSong` for the selected song, including a paused restore. Require a matching file and a valid or omitted `starred` timestamp. Bind the action to the displayed selection or row. Share status by song ID within the login. Send one `star` or `unstar`, then read the song again even if the reply was lost.
- **Playlists.** Check permissions. Create by name without a replacement ID. Serialize edits. Verify the full server order before removing a confirmed occurrence by zero-based position. Read back the result.
- **Discovery.** Send only explicit searches and selected artists to MusicBrainz. Serialize lookups and respect retry delays. Distinguish editions from release groups. Recheck ownership before submitting.
- **Lidarr.** Recover [request history](../crates/storage/src/history.rs) first. Confirm one artist and album per attempt. Save locally and recheck the connection. Lock writes per artist, preserve settings and disable automatic searches. [Check monitoring, files, queue and commands](../crates/lidarr/src/submission.rs) before one explicit search. Refresh and resume only read status. Preserve confirmed imports during outages.
- **Play counts.** Require account opt-in. Count heard source time, excluding seeks. Report once at half the verified duration or four minutes, whichever comes first. Use four minutes for unknown lengths. Save before reporting and skip the report if saving fails.

## Playback

- Bind seeks and remote commands to the displayed queue entry. Commit one seek in source milliseconds on release. Defer paused seeks until Play. On failure retire the generation and restore the last heard position. Use verified timing on the player and lock screen.
- Preserve [retry limits](troubleshooting.md#reconnecting). Share 2 MiB across reads, rewinds and probes. [Verify ranges and file identity](../crates/navidrome/src/stream.rs) before resuming. Cancel superseded reads. Never reuse incomplete sequential responses or transcodes.
- Decode and resample on the [decoder worker](../crates/core/src/playback/decode.rs). Keep speed in integer hundredths, preserving filter history and source time. Ramp gain after resampling. Clamp ReplayGain to −60 through +24 dB. Boost only below full scale with a valid song peak. Album boosts require both peaks and use the higher one. Mute silences buffered audio while the clock runs.
- Publish readiness after startup. Discard stale starts and buffered audio from superseded paused timelines. An overlapping mobile callback returns silence. Reopen stalled devices on explicit Play. Drain the final device period at queue end. The next song can open early but decoding waits for selection.
- Use wall-clock time for timed pauses. If the timer stops playback at the end of a song or album, drain the final buffer and leave the next song paused at zero. Clear the timer on sign-out. Reserve background audio for playback.
