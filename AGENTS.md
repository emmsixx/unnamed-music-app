# Unnamed Music App

Keep this file in sync with the workspace, build commands, tests and approved decisions.
Finish and polish the agreed MVP before expanding it. Get explicit approval for new features.
Use `PRODUCT.md` for the listening workflow and `DESIGN.md` for layout, colors and native control states.
Use `.impeccable/surfaces/apps-desktop-src-main-rs.md` for the desktop listening flow. Keep layout measurements and component states in `DESIGN.md` and its `.impeccable/design.json` companion.

## Product boundaries

- Build an original Navidrome client for Windows, macOS, Linux and iOS. Keep Android viable through platform-neutral Rust and UniFFI interfaces. No Android project yet.
- Offer username/password and API key equally. Open on recently added albums and search. Include album detail, streaming, seeking, queue, shuffle, repeat and session restoration.
- Put Playlists after Library in the desktop sidebar and iPhone tabs. Browse, play, create, add a song and remove a confirmed occurrence on Navidrome. Keep saved playlists separate from the queue. Editing a playlist must leave the active queue and playback position intact.
- Make discovery and single-album Lidarr requests available in the client. Confirm the artist and album before submitting. Distinguish acquisition, import and Navidrome indexing. Play only tracks resolved through Navidrome. Never silently monitor a whole discography or overwrite existing artist settings.
- HT spans 0.50–0.99× (default 0.75×), normal is 1.00×, DT spans 1.01–2.00× (default 1.50×). Use integer hundredths with 0.01× steps. Pitch always follows speed. No pitch lock, independent pitch, extra mods or time-stretch library.
- Desktop has a 0–100% app volume control below speed. Save mute and the last nonzero level per account. Default to 100% for existing sessions. Keep system volume and iPhone controls unchanged. Apply gain after resampling on the decoder worker. Muting must silence already buffered samples without pausing the source clock.
- On the iPhone mini-player, swipe left for `Next` and right for `PreviousTrack`. Send one command on release. Rust decides which queue entry plays and when to wrap. Keep the three-second restart behavior for the Previous button and remote command. Keep tap targets and VoiceOver actions available and honor Reduce Motion.
- Keep the MVP focused. No extra backend, offline download manager, lyrics, social service, CarPlay, cloud sync or push dependency.

## Workspace and ownership

- `crates/core` owns application commands, immutable snapshots, playback orchestration, playlist and queue semantics and diagnostics. Its worker serializes changes and discards stale results. Keep the playback clock out of full snapshot updates. Preserve distinct occurrences of repeated songs through shuffle and session restore.
- `crates/http` owns shared reqwest transport, rustls platform trust, response limits, server address validation and sanitized error mapping. Reject redirects and never expose a transport error containing a URL.
- `crates/navidrome` owns Subsonic/OpenSubsonic authentication, capability handling, library and playlist requests, artwork and streaming. Treat IDs as opaque strings and preserve reverse-proxy base paths.
- `crates/lidarr` owns API v1 lookup, profiles, single-album requests and status. Reconcile an uncertain write before retrying it.
- `crates/discovery` owns catalog lookup, identity matching and recommendations. Only send explicit searches or chosen artists to MusicBrainz. Rate-limit and cache queries, preserve usable Lidarr results during outages and distinguish release groups from editions.
- `crates/storage` owns SQLite migrations, local index, account-isolated caches and persistent state. Keep disk I/O off render threads.
- `crates/audio` owns Symphonia and libopus decoding, Rubato resampling, the bounded stereo ring buffer and the source-time clock. Keep decoding and DSP off device callbacks. No allocation, blocking, logging, locks, database, network or UniFFI calls in a real-time callback.
- `crates/ffi` exposes typed UniFFI bindings for mobile control and a small C ABI for audio. Use immutable indexed track lists for playlists, queues and song searches. Request artwork as rows appear using the list and index. Rust rejects stale lists and shares the account's artwork cache. No platform view types or PCM serialization in the control API.
- `apps/desktop` uses pinned GPUI and a dedicated CPAL device worker. `apps/ios` uses SwiftUI, AVAudioEngine, AVAudioSession, Now Playing and remote commands. UIs own presentation, local input and native adapters only.
- On desktop, keep search above the scrolling album grid and center transport between equal columns. Keep the theme, responsive measurements and embedded illustrations in `style.rs` and `apps/desktop/assets`. Use GPUI's slider primitives for pointer, keyboard and accessibility support.
- `apps/desktop/src/tracks.rs` shares song rows across search, album detail, playlists and the queue. Virtualize playlists and the queue. Request missing artwork only as rows enter the viewport, using the core's immutable list and index. Never fetch images on the render thread.
- `scripts` owns repeatable packaging. Commit Cargo.lock. Keep generated bindings, build intermediates, credentials and local databases out of Git.

## Safety and shipping

- Treat Navidrome as the source of truth for playlists. Respect read-only access, create by name without a replacement ID and serialize writes. Recheck the full server order before a zero-based removal. Verify updates by reading back the songs. Reconcile uncertain saves by reading, never by automatically resending a mutation. Do not queue offline writes.
- Buffer up to 2 MiB of encoded audio before decoding. Allow two transient retries per interruption streak, including at most one opening retry. Restore both only after the first recovered chunk is followed by at least 15 seconds of rendered source progress and 64 KiB of new audio on that response. Use the 5-second idle deadline only when a verified range retry is available, otherwise keep the 20-second transport timeout.
- Continue a partial body only at a verified byte range and cancel superseded reads. On failure pause at the rendered source position for an explicit retry. Reserve MP3 fallback for unsupported audio.
- Keep frame searches inside the same 2 MiB encoded window whenever possible. A length probe must leave the buffer intact. Skip trailing metadata probes. If an indexed seek fails, restart from a known origin before discarding samples.
- Commit a seek once per completed gesture in source milliseconds. Clear cancelled previews. Defer paused seeks until Play. Log requests separately from the first rendered audio for that generation, including remote commands, long waits, superseded targets and failures. Restore the last heard position if a seek fails before output.
- Record failures by service, operation and sanitized error class. Keep retry, recovery, playback position, underrun counts and decoder failures distinct. Never log song or playlist details.
- Use OS credential stores. Allow a fresh sign-in if a credential is unavailable. Keep secrets, headers, query strings, authenticated URLs and raw server bodies out of logs, errors and exports.
- Prefer HTTPS. Never disable certificate checks. Do not forward server credentials across origins or require Navidrome admin access.
- Ship an unsigned device IPA with one app under Payload for Feather. No hard-coded signing team, Keychain access group, app group, iCloud, restricted entitlement or assumption that the original bundle ID survives signing.
- Keep the release in the workspace version in Cargo.toml and update Cargo.lock with it. Use major.minor.patch for releases, increasing the minor for features and the patch for fixes. Every IPA gets a separate numeric build. Use the GitHub run number and attempt in CI and UTC timestamps locally. Never hard-code a version in Xcode. Keep Settings, startup events, log headers, filenames and package metadata consistent across a paired build.
- Include on-device viewable, bounded, exportable diagnostics. Handle audio interruptions, headset disconnects and screen lock. Reconcile requests on resume. Background audio is for playback only.

## Build and verify

Use stable Rust with rustfmt and Clippy. Run from the repository root.

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --locked`
- `cargo test --locked -p music-desktop` for responsive album sizing, artwork request deduplication and device worker tests.
- `cargo test --locked -p music-core all_speed_steps` to check pitch, source time and stream continuity across all 151 rates.
- `cargo test --locked -p music-core tests::seeking` for audible backward jumps, paused and remote seeks, stalled reads and rejected ranges.
- `cargo test --locked -p music-core previous_track` for direct track changes, the restart threshold, repeated tracks, shuffle and queue boundaries. On the iPhone simulator, check swipes over the title and transport, taps, diagonal drags and short movements separately.
- `cargo test --locked -p music-core tests::volume` and `cargo test --locked -p music-audio volume` for gain transitions, mute, timekeeping and session migration.
- `cargo test --locked -p music-core tests::interruptions` and `cargo test --locked -p music-navidrome --lib stream::tests` for interrupted playback, retry limits, sustained recovery and byte continuity.
- `cargo test --locked -p music-core tests::playlists` and `cargo test --locked -p music-navidrome --test playlists` for playlist actions, permissions and interrupted saves.
- `cargo run --locked -p music-desktop`
- Inspect the native desktop window at 1190 × 800, 850 × 640 and 125% scaling. Check both sign-in methods, keyboard focus, search and clear, long titles, missing artwork, error dismissal, playlist edits, seeking, speed and mute with a local fixture.
- `cargo build --release --locked -p music-desktop` for an optimized native executable.
- `gh workflow run ipa.yml --ref main -f windows=true` for matching Windows x64 and iPhone downloads from one run. Use `gh workflow run windows.yml --ref main` for Windows alone. The Windows job runs seek and volume tests, stamps the file version and publishes the unsigned GUI executable directly. Verify the commit, build and artifact hashes before distribution.
- `python3 scripts/test_package.py` for portable tests of the Feather archive.
- `./scripts/generate-swift.sh` on macOS or Linux with Python 3 to refresh the ignored UniFFI output and Version.xcconfig in `apps/ios/Generated`. Edit the Rust interface, never the generated Swift or header.
- Use GitHub Actions for unsigned iPhone builds. Run `gh workflow run ipa.yml --ref main` or choose **Build unsigned IPA** → **Run workflow**. Keep dispatch manual to conserve Actions minutes. Verify the run's commit before distributing the IPA. Upload it directly without an outer ZIP and keep symbols separate. Never send signing credentials to CI.
- Use the linked Mac for simulator and UI checks as needed. It can be offline during CI builds. To reproduce a build locally, run `./scripts/build-ipa.sh` on macOS with full Xcode, XcodeGen, CMake, Python 3 and rustup. It generates bindings and the Xcode project from `apps/ios/project.yml` and writes `dist/UnnamedMusic-unsigned.ipa`. Target iOS 17 or later.

See `README.md` for platform dependencies and device checks. The workflow in `.github/workflows/verify.yml` runs the desktop and shared Rust checks on pull requests or manual dispatch. The separate `.github/workflows/ipa.yml` runs the same device build script used on a local Mac.

Use deterministic local fixtures for network tests. Never send test writes to a user's Navidrome or Lidarr instance. Test speed bounds, pitch, duration, seeking, queue transitions, duplicate playlist entries, stale removals, lost replies, duplicate requests, log redaction and API failures. Verify platform integrations on their actual targets and state what could not be run. A successful cross-build alone does not verify playback, Bluetooth or Feather installation.
