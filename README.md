<img src="assets/icon.svg" width="64" height="64" alt="">

# Unnamed Music

A native Navidrome client with pitch-following speed controls and optional single-album requests through Lidarr. The desktop app uses Rust, GPUI and CPAL. The iPhone app uses SwiftUI and AVAudioEngine. Both use the same Rust library, queue, discovery and audio code.

## Run on desktop

Install stable Rust with rustup, a C/C++ toolchain and CMake. For CMake 4, set the environment variable `CMAKE_POLICY_VERSION_MINIMUM=3.5` if the bundled Opus build needs it.

- **Linux** needs a desktop session, Vulkan graphics drivers, ALSA and a Secret Service provider to remember logins. On Debian or Ubuntu install the following development packages.

  ```sh
  sudo apt-get install build-essential cmake pkg-config libasound2-dev libdbus-1-dev \
    libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev libx11-xcb-dev
  ```

- **macOS** needs full Xcode with the Metal toolchain. Check with `xcrun metal --version`.
- **Windows** uses the MSVC Rust toolchain, Visual Studio C++ build tools and the Windows SDK with `fxc.exe`. GPUI compiles the Direct3D shaders during the build.

From the repository root, run

```sh
cargo run --release --locked -p music-desktop
```

Omit `--release` for faster development builds. The first build compiles GPUI and the audio codecs.

### Windows download from GitHub Actions

Open [Build Windows desktop](https://github.com/emmsixx/unnamed-music-app/actions/workflows/windows.yml) and choose **Run workflow** on `main`, or run `gh workflow run windows.yml --ref main`. After the volume and seek tests and release build pass, download the unsigned x64 executable from the summary. For matching Windows and iPhone downloads, use `gh workflow run ipa.yml --ref main -f windows=true`.

## Connect and listen

1. Enter the Navidrome base address, including any reverse-proxy path, such as `https://music.example.com/navidrome`. Use the final address without `/rest`, a query, or embedded credentials. The client rejects redirects. Use trusted HTTPS because plain HTTP exposes traffic to the network.
2. Choose **Password** or **API key**. The latter requires a server that accepts OpenSubsonic API keys. A regular listener account is enough. If the OS credential store is unavailable, the connection lasts for this session.
3. Open a recently added album or search the library. Play an album, pick an individual track or add it to the queue. The app restores the queue, position, repeat, shuffle and speed paused on the next connection to that account.
4. Use **HT** for 0.75×, **1×** to reset, or **DT** for 1.50×. Adjust from 0.50× to 2.00× in 0.01× steps. Pitch follows speed. The seek bar stays in the track's original time.
5. Drag the seek bar and release to jump. On iPhone you can also tap the bar. While paused, only the last position you choose loads when you press **Play**. If the jump fails before audio starts, the player pauses at the last point you heard.
6. On desktop, the speaker slider below speed changes only this app's volume. Click the speaker to mute or restore the last nonzero level. The app remembers the setting for each account. Use the device's own volume controls on iPhone.

On iPhone, **swipe left** on the mini-player above the tabs for the next song or **swipe right** for the previous one. A right swipe goes back one song even after three seconds, when the **Previous** button would restart the current song. Swipes wrap around the queue only with Repeat All.

Tap the artwork or title to open Now Playing. VoiceOver offers **Previous track** and **Next track** on the same control.

On desktop, type in the search field above the albums and press **Enter** or click the magnifying glass. Clear the field to return to **Recently added**. The waveform marks the current album and song. Use **Tab** to focus a player slider and the arrow keys to adjust it.

The core streams originals and can ask Navidrome for MP3 when it cannot decode a format. It buffers up to 2 MiB of encoded audio in memory ahead of decoding, so speed changes stay responsive. SQLite stores account-specific metadata and player state.

If a stream stalls or drops, the client can reconnect at the first missing byte when Navidrome and any reverse proxy support byte ranges. It checks the returned range before continuing. The client can retry twice in a row. After a reconnect, playing through 15 seconds of the song and receiving another 64 KiB of audio restores both retries. Time spent paused or waiting for audio doesn't count.

If the last connection stalls, it gets the full 20-second read timeout. If recovery fails or the stream cannot resume safely, playback pauses. Press **Play** to reload at the last position you heard. A server without range support may need to stream the beginning again to reach that point.

## Playlists on Navidrome

Open **Playlists** beside **Library**. Choose a playlist to play it from the beginning or select any song to start there. The player takes a copy of that order. Later playlist edits leave your current queue alone.

- Create an empty playlist from **Playlists**, or start one with a song from an album, search results, another playlist or the queue. Use the bookmark with a plus on desktop or the song’s **…** menu on iPhone and choose **Add to Playlist**.
- To remove a song, choose the minus button on desktop or **Remove from Playlist** on iPhone, then confirm. Only the selected occurrence is removed. Read-only playlists can be played.
- Refresh the list or an open playlist to see changes from other clients. Pull down to refresh on iPhone. Edits require a connection to Navidrome. If another client changed the order, check the refreshed songs before removing one. If a save cannot be confirmed, refresh before trying again.

The app checks the song order before removal and reads the result back after an edit. If Navidrome returns fewer songs than it reports, you can still play the available songs. Editing waits for a complete list. Avoid simultaneous edits to the same playlist because a change can still land between the order check and the removal.

## Find and request an album

**Discover** searches MusicBrainz and, when linked, Lidarr. Choose one of the artists from recent additions to browse more of their releases, with missing albums first. Only submitted searches and selected artist names go to the external catalog. The app keeps listening history private.

1. Configure Lidarr's indexers, download client, root folder and default quality and metadata profiles. Navidrome must scan the music that Lidarr imports. Each server can use a different path to the same storage.
2. In **Settings**, enter the Lidarr base address and API key. With more than one root, enter its exact path as Lidarr sees it. With one root, leave the field blank.
3. Search in **Discover**, request the album and confirm the artist and title. The app checks Navidrome and existing Lidarr records before adding or monitoring the selected release group. It preserves existing artist settings.
4. Follow **Requests** through search, download, import and indexing. **Waiting for Navidrome** means Lidarr has files. **Ready** requires an album with tracks in Navidrome. Refresh if the server has just scanned the files. If a write was interrupted, check Lidarr before retrying.

Server availability, metadata, releases, download configuration and scan schedules affect when an album becomes playable. A request alone does not guarantee an import.

## Build an unsigned IPA for Feather

### GitHub Actions (default)

The workflow builds the selected GitHub branch on a hosted Mac. Push the changes you want to test before starting a build. Your own Mac can stay offline.

1. Sign in to GitHub and open [Actions → Build unsigned IPA](https://github.com/emmsixx/unnamed-music-app/actions/workflows/ipa.yml).
2. Choose **Run workflow** and select `main`. Check **Also build Windows x64** to include a desktop executable with the same release and build. GitHub builds the iPhone app on a hosted Mac only when requested.
3. Open the successful run and tap the link ending in `-unsigned.ipa` in the summary. The IPA is also listed under **Artifacts** for 14 days. The separate symbols archive is for debugging.
4. Save the IPA to Files, open it in Feather, then sign and install it on your iPhone. The build requires no Apple ID, certificate, provisioning profile or server credentials on GitHub.

With GitHub CLI, the iPhone-only command is `gh workflow run ipa.yml --ref main` from this repository.

### Identifying a build

**Settings** and exported logs show the same release and build as the package. The release comes from the Cargo workspace. A CI build such as `0.2.0 (build 8.1)` is the first attempt at run 8. A rerun becomes `8.2`. Local IPAs use a UTC timestamp with three numeric components. The filename includes the release and build, and the packaging script checks both values in the app's Info.plist.

### Reproduce a build locally on a Mac (optional)

Use full Xcode, the iPhoneOS SDK, stable Rust via rustup, CMake, Python 3 and XcodeGen. Install missing Homebrew tools with `brew install cmake xcodegen`. From the repository root run

```sh
./scripts/build-ipa.sh
```

The script installs the arm64 iOS Rust target, generates UniFFI bindings and the Xcode project, builds for an iPhone running iOS 17 or later, and checks the unsigned bundle. Open the versioned IPA in `dist/` in Feather and sign with your own certificate. The archive contains one app under `Payload/`. Keep the matching symbols archive if generated. The local shortcuts `dist/UnnamedMusic-unsigned.ipa` and `dist/UnnamedMusic.dSYM.zip` point to the latest outputs.

### Signing and connecting

You can set `MUSIC_BUNDLE_ID` at build time or change the identifier when signing. Signing with a different identity can make the previous Keychain entry or app data inaccessible. Reconnect if prompted. The app requires no fixed team, shared Keychain group, app group, iCloud or CarPlay entitlement. Background mode is limited to audio playback.

On a phone, allow local network access for LAN servers. Use the server's reachable host address. Loopback on the phone points to the phone itself.

## Diagnostics and verification

Open **Diagnostics** before sign-in or from **Settings** on iPhone. On desktop, use **Diagnostics** in the sidebar. Refresh or filter events and use **Export log** on iPhone or **Copy log** on desktop. The export includes at most 600 events with UTC timestamps. Each new startup records its release and build so sessions from different installs can be identified. Logs exclude server URLs, credentials, search text, track names and response bodies.

For stuttering, look for `audio  underruns` (the cumulative count of times audio ran out). A `navidrome.stream.retry` entry identifies the reason for reconnecting. A subsequent `resumed_at_ms` marks the first audio received after a retry. `retries_restored_at_ms` means sustained playback restored both retries. `stream_failed_at_ms` marks a stop. Positions are milliseconds into the original song. Check the nearby service name and error type to distinguish a timeout, HTTP status, dropped response or rejected range from a decoder or output failure. Lidarr and MusicBrainz have separate entries.

For jumps, look for `audio.seek`. A slider sends `requested_ms` and the iPhone's system controls send `remote_requested_ms`. A stream can open before the device renders any samples. After two seconds without output, `waiting_at_ms` records the target. `rendered_at_ms` confirms where output reached on the new stream and `latency_ms` gives the approximate wait. `superseded_ms` means a newer action replaced the jump. On failure, check `failed_at_ms`, `restored_ms` and the adjacent error.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/test_package.py
```

The default tests use synthetic audio and local HTTP fixtures. The speed test checks pitch and source time at all 151 rates while a single stream stays open. Run just that test with `cargo test --locked -p music-core all_speed_steps`.

Run `cargo test --locked -p music-core tests::seeking` to verify the pitches actually rendered at different positions, including backward seeks, repeated changes while paused, replacement of a stalled seek and a proxy ignoring a byte range.

To exercise a disposable loopback Navidrome server, set `MUSIC_TEST_URL` to its `http://127.0.0.1:PORT` base address, then provide `MUSIC_TEST_KEY` or both `MUSIC_TEST_USER` and `MUSIC_TEST_PASSWORD` via the environment. Use a library with audible tracks and artwork. Run `cargo test --locked -p music-core local_navidrome_playback -- --ignored --nocapture`. Never put credentials in source control.

Before shipping, check each native desktop with real audio hardware. On an iPhone, install the re-signed archive, try both sign-in methods, play at both rate limits, seek, lock the screen, use Bluetooth play, pause and skip, disconnect the headset, interrupt playback, relaunch and export a log. Check that foregrounding refreshes pending requests. CI can verify the build and archive structure. These device checks require hardware.

See [AGENTS.md](AGENTS.md) for project boundaries and ownership.
