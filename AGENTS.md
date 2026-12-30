# Working on Unnamed Music

Finish the agreed MVP first. Get explicit approval for new features, even if there’s already a [GitHub issue](https://github.com/emmsixx/unnamed-music-app/issues). Resolve `needs decision` before starting. Close issues from the PR and update [ROADMAP.md](ROADMAP.md) in the same change.

- Check [PRODUCT.md](PRODUCT.md) for listening behavior and [DESIGN.md](DESIGN.md) for layout and control states.
- Keep the [README](README.md) to an overview and installation. Update the [listening](docs/listening.md) and [troubleshooting](docs/troubleshooting.md) guides when behavior changes.
- Keep these notes, the [build instructions](docs/building.md) and [tests](docs/testing.md) in sync with the workspace and approved decisions.

## Where changes belong

See the [workspace map](CONTRIBUTING.md#where-the-code-lives). The Rust core owns playback, queues, playlists, account settings and diagnostics. Its worker serializes commands, publishes immutable snapshots and rejects stale results. Let it sleep when idle. Keep the playback clock separate from snapshots.

- Desktop uses pinned GPUI and a CPAL device worker. Share song rows in [tracks.rs](apps/desktop/src/tracks.rs). Keep device preferences separate from account settings.
- On iPhone, [MusicModel](apps/ios/Music/MusicModel.swift) owns navigation and the single snapshot observer. Keep it testable without SwiftUI or audio hardware. Serialize audio setup and teardown in [OutputController](apps/ios/Music/OutputController.swift).
- Keep [mobile bindings](crates/ffi) platform-neutral. Use typed UniFFI for controls and the C ABI for audio. Edit Rust and regenerate bindings. Keep `host-tests` and simulator fixtures out of device builds. Android is deferred.

## Accounts and storage

- Prefer HTTPS and always verify certificates. Reject redirects and never forward credentials across origins. Preserve proxy paths and opaque IDs. Limit response sizes and parse large replies off network workers.
- Save credentials only in the OS credential store. Keep secrets out of snapshots, navigation, errors and logs. Exclude headers, query strings, authenticated URLs, raw responses and library details from diagnostics. Register events in the [diagnostic schema](crates/core/src/diagnostics/schema.rs) and validate archived records before display or export.
- Keep credential calls and SQLite off the control and render threads. Serialize writes across sign-out and sign-in. Only the current login can restore state or enable automatic sign-in. Forgetting Lidarr must leave Navidrome connected.
- Isolate caches and saves by account. Keep older sessions readable. Tie position, speed, volume and repeat to the saved queue order. Merge only adjacent playback saves. A checkpoint waits for all prior writes, including credential changes.

## Library and artwork

Use the displayed list and index for row actions. Validate list identity in Rust even when song IDs match. Preserve duplicate occurrences through shuffle and restore. Bind queue replacement to the pending question ID and cancel it when the queue changes.

Page albums and songs independently. Live replies supersede cached results. Stop on repeated pages or invalid data. Only repair an album ID after Subsonic error 70 and an unambiguous match with playable songs. Leave the queue and playlists intact.

Load artwork for visible rows, the open collection and playback. Recheck visibility before I/O. Release shared requests when the last consumer leaves. Prioritize audio over downloads. Validate cached and downloaded images before decoding off the UI thread. Accept static JPEG, PNG and WebP up to 4 MiB and 4096 px per edge. Limit the decoded cache to 32 MiB and protect covers in use.

## Server writes

A missing or malformed reply never authorizes a write. After a lost reply, check server state by reading. Never queue offline edits or automatically resend a write.

- **Playlists.** Respect permissions. Create by name without a replacement ID. Serialize edits, recheck the full server order before removing a confirmed occurrence by zero-based position, then read back the result.
- **Discovery.** Send only submitted searches or selected artists to MusicBrainz. Serialize lookups and honor retry delays. Distinguish editions from release groups. Recheck library ownership before submission.
- **Lidarr.** Confirm one artist and album on every attempt. Save the request locally, then recheck the connection before submitting. Lock writes per artist, preserve existing settings and disable automatic searches. [Verify monitoring, files, queue and active commands](crates/lidarr/src/submission.rs) before one explicit album search. Refresh and resume are read-only. Preserve confirmed imports during outages. Recover [request history](crates/storage/src/history.rs) before accepting new requests.
- **Play counts.** Opt in per account. Count heard source time, excluding seeks. Report once at half the verified duration or four minutes, whichever comes first. With unknown duration use four minutes. Save the listen before reporting and skip the report if saving fails.

## Playback

- Keep decoding and resampling on the [decoder worker](crates/core/src/playback/decode.rs). No allocation, blocking, locks, logging, I/O or UniFFI in a real-time audio callback. An overlapping mobile callback returns silence.
- Bind seeks and remote commands to the displayed occurrence. Commit one seek in source milliseconds on release. Defer paused seeks until Play. On failure retire the generation and restore the last heard position. Use verified source timing for the player and lock screen.
- Preserve the [streaming and retry limits](docs/troubleshooting.md#how-streaming-works). Share one 2 MiB budget across reads, rewinds and probes. [Validate byte ranges and file identity](crates/navidrome/src/stream.rs) before resuming. Never reuse incomplete sequential responses or transcodes. Cancel superseded reads.
- Keep speed in integer hundredths. Pitch follows speed. Preserve resampler history and the source clock. Ramp gain after resampling. Clamp ReplayGain to −60 through +24 dB. Boost only with a valid song peak below full scale. Album boosts require both peaks and use the higher one. Mute silences buffered samples without stopping the clock.
- Publish output readiness only after startup. Discard stale starts and old audio after paused timeline changes. Reopen a stalled device on explicit Play. Drain the last hardware period at queue end. The next song may open early, but decoding waits for selection.
- Use a wall-clock deadline for timed pauses. When the sleep timer ends at a song or album boundary, drain the audio and leave the next song paused at zero. Clear the timer on sign-out. Background audio is for playback only.

## Verification and releases

Run the [everyday checks](docs/testing.md#everyday-checks) and relevant platform tests. Use synthetic audio and disposable local servers. Never send test writes to a user’s library. Verify native behavior on the target device and say what you couldn’t run.

Commit `Cargo.lock`. Keep generated bindings, build outputs, credentials and local databases out of Git. Review [third-party notices](THIRD_PARTY.md) when dependencies or assets change.

Set the workspace version in [Cargo.toml](Cargo.toml). Bump minor for features and patch for fixes. Keep [distribution builds](docs/building.md#build-with-github-actions) manual. Verify commit, build number and hashes before shipping. Keep the IPA unsigned for Feather, with no fixed signing team, bundle ID dependency or restricted entitlements. Keep signing material out of CI and ship symbols separately.
