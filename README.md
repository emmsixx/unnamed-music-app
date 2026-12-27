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

Open [Build Windows desktop](https://github.com/emmsixx/unnamed-music-app/actions/workflows/windows.yml) and choose **Run workflow** on `main`, or run `gh workflow run windows.yml --ref main`. After the playback and artwork tests and release build pass, download the unsigned x64 executable from the summary. For matching Windows and iPhone downloads, use `gh workflow run ipa.yml --ref main -f windows=true`.

## Connect and listen

1. Enter the Navidrome base address, including any reverse-proxy path, such as `https://music.example.com/navidrome`. Use the final address without `/rest`, a query, or embedded credentials. The client rejects redirects. Use trusted HTTPS because plain HTTP exposes traffic to the network.
2. Choose **Password** or **API key**. The latter requires a server that accepts OpenSubsonic API keys. A regular listener account is enough. If the OS credential store is unavailable, the connection lasts for this session.
3. Open a recently added album or search the library. Play an album, pick an individual track or add it to the queue. The app restores the queue, position, repeat, shuffle and speed paused on the next connection to that account.
4. Click the speed button in the player to open the slider, the − and + buttons and presets for 0.75×, 1×, 1.25× and 1.5×. On iPhone the presets are **HT** for 0.75×, **1×** and **DT** for 1.50×. The slider runs from 0.50× to 2.00× in 0.01× steps. Pitch follows speed. The seek bar stays in the track's original time.
5. Drag the seek bar and release to jump. On iPhone you can also tap the bar. While paused, only the last position you choose loads when you press **Play**. If the jump fails before audio starts, the player pauses at the last point you heard.
6. On desktop, the volume slider below speed changes only this app's volume. Click the speaker to mute or restore the last nonzero level. The app remembers the setting for each account. Use the device's own volume controls on iPhone.
7. Click the moon in the player to pause after 15, 30, 45 or 60 minutes, or at the end of the song or the album. On iPhone the moon is in **Now Playing**. After a song or an album, the next song waits for **Play**. The timer ends when you quit or sign out.

Once you add songs to the queue, playing something else asks before it replaces them. **Settings** can turn the question off.

If a saved connection fails when the app opens, choose **Retry saved sign-in** once Navidrome is reachable. For Lidarr, choose **Retry Lidarr** in Discover or Requests. You can keep listening while Lidarr is unavailable. **Settings** lets you retry or remove that connection separately. If the system credential store takes longer than five seconds to respond at startup, you can sign in again. You can pause or sign out while a credential save is pending. A late response cannot reopen a signed-out account.

On iPhone, **swipe left** on the mini-player above the tabs for the next song or **swipe right** for the previous one. A right swipe goes back one song even after three seconds, when the **Previous** button would restart the current song. Swipes wrap around the queue only with Repeat All.

The mini-player shows a changed speed next to the artist when space allows. Tap the artwork or title to open **Now Playing**. There, tap the speed value for the slider and HT, 1× and DT presets, or choose **Queue** to jump to the current song in the list. VoiceOver offers the available track changes on the mini-player. Switch tabs to check a request or change a setting without leaving the collection you were browsing.

**Next** dims at the end of the queue unless Repeat All is on. Brief waits during a skip or seek keep the artist visible. If playback has to wait for half a second, the player shows **Buffering…** until audio resumes.

Search the library by album, artist or song. When you find both **Albums** and **Songs**, switch between them above the results. A **+** after the count means there may be more. Use **Load more albums** or **Load more songs** at the end of each list. A failed page can be retried in place. Loading more leaves the playing queue alone. Cached matches can appear while Navidrome responds. Clear your search to return to **Recently added**. A waveform marks the current album and song. On desktop the player takes its colors from the playing cover, and the app follows the system's light or dark appearance. **Settings** can change both.

### Settings

| Setting | What it does | Where |
| --- | --- | --- |
| Light or dark | Follows the system, or stays light or dark | Both |
| Theme color, player color | Picks the app's color, and whether the player takes its color from the cover | Desktop |
| Animations | **Full** keeps them on even if the system turns them off. **Reduced** keeps only the fades. | Desktop |
| Output device | Plays through a chosen device, or the system default while it isn't connected | Desktop |
| Streaming quality | **Original**, or a limit of 320, 192 or 128 kbps from the next song. Navidrome converts larger files to MP3. | Both |
| Volume leveling | **Off** by default. **Song** evens out individual songs. **Album** keeps the loud and quiet parts of an album in proportion. | Both |
| Ask before replacing the queue | Asks when you play something else after adding songs. On by default. | Both |
| Count plays on Navidrome | Off by default. Counts a play after half a song or four minutes. Navidrome may pass it on to services you linked there. | Both |
| System media controls | On by default. Shows the song in the system media panel and lets you use media keys and headset buttons. | Desktop |
| Keep the computer awake | Off by default. Stops the system going to sleep while music plays. The screen can still turn off. Settings says so if the system refuses. | Desktop |
| Saved covers | Shows the space used, clears it and sets the limit | Both |

Volume leveling changes the current song without restarting it. It uses the ReplayGain tags Navidrome sends. If a song has only one gain, both modes use it. The player only turns a song up if its peak is below full scale. For an album boost, both the song and album peaks must be present and below full scale. Songs without tags play at their original level. To get tags for an older saved queue, play the album or playlist again.

Streaming quality, volume leveling, the question about the queue, counting plays and the space for covers belong to your account on that device. The rest belongs to the device.

### Desktop controls

With **System media controls** on, use the media panel in Windows, Control Center on Mac or an MPRIS player on Linux. The panel follows the current song even when the window is hidden. Switch it off under **Settings → Playback** to hide the song and release the media keys. The shortcuts below still work in the app.

| To | Use |
| --- | --- |
| Play or pause | **Space**. After moving with **Tab** or the arrow keys it presses the selected control instead, unless that is a slider or can’t be pressed. In a text field it types a space. |
| Play the next song | **Ctrl+Right**, or **Cmd+Right** on Mac |
| Restart the song, or play the previous one in its first three seconds | **Ctrl+Left**, or **Cmd+Left** on Mac |
| Change the volume by 5 points. While muted, up brings the sound back. | **Ctrl+Up** and **Ctrl+Down**, or **Cmd+Up** and **Cmd+Down** on Mac |
| Mute or restore the volume | **Ctrl+Shift+Down**, or **Cmd+Shift+Down** on Mac |
| Focus the search or filter on the current page | **Ctrl+F** on Windows and Linux, **Cmd+F** on Mac |
| Submit a library or discovery search | **Enter** or the magnifying glass |
| Move focus forward or back | **Tab** or **Shift+Tab** |
| Browse album covers | Arrow keys. **Home** and **End** jump to the first and last loaded albums. |
| Move through a song list or playlists | **Up** and **Down**, or **Home** and **End**. These work from a song’s action buttons too. |
| Use a song’s actions | **Tab** to the button, then press **Enter**. |
| Browse Discover results or Requests | **Up** and **Down**, or **Home** and **End**. **Enter** opens an available album or a request confirmation. **Esc** returns to the same entry. |
| Open a focused album or playlist, or play a focused song | **Enter** |
| Adjust a focused slider | Arrow keys. On the seek bar, arrows move 1% of the track and **Page Up** or **Page Down** move 10%. |
| Cancel a seek while dragging | **Esc** or switch away from the window |
| Clear a search, dismiss a dialog or go back from an album or playlist | **Esc** |

### Streaming and recovery

The player requests original audio. It asks Navidrome for MP3 when you set a lower streaming quality and the song is above it, or when it cannot decode the original format. After a fallback, seeks request fresh MP3 audio directly for the rest of that queue entry. A song change or an explicit retry after a failure starts with your chosen quality again.

The player buffers up to 2 MiB of encoded audio in memory. When the entire file fits and the received length matches, you can seek within it even if the proxy omits range support.

On a busy connection the player gives audio priority over cover downloads. Covers already on disk can still appear while new downloads wait. A high-bitrate song at Double Time may take a little longer to start so it can play through a gap between the first packets. Seeking skips this extra startup step.

To cover short delays, the player normally keeps about 160 ms of decoded music ready. It can start with about 40 ms or one device block, whichever is longer. While you adjust speed or volume, it keeps a shorter buffer so you hear changes sooner. Muting silences queued audio and the song keeps playing.

While the last decoded samples play, the app can open the next queued song’s connection. The queue, clock and audio switch at the track boundary. Pausing or seeking cancels the pending request. You may see a stream request slightly before a song starts in Navidrome’s logs.

If the server or proxy doesn't offer byte ranges, a jump can still require downloading the audio before the selected point. The player skips decoding earlier packets where the format allows. A known file size still helps it check MP3 duration. Small M4A files with the index at the end can take longer to start on these connections because the player waits for the original to finish downloading.

For larger files, the player can reuse recent audio when the server supports byte ranges and identifies the file consistently. If you jump into that part of the song, playback can start from memory. The next download begins where the buffer ends. The player checks that the file still matches before playing any new bytes.

Library listings show whole seconds. Where the audio provides a more precise length, the player and lock screen use it so you can seek through the final fraction of a second. Speed changes leave the song’s length and position in source time.

For variable bitrate MP3s the player builds a seek index and can correct a bad duration as it reads the song. For large FLAC and Ogg Opus files it can jump near the target and use timestamps in the audio to find the requested sample. For single-track AAC files in MP4, the player can skip encoder delay and padding when the timing metadata agrees with the sample count. Restarting the same queue entry or using Repeat One can reuse that song’s buffer. Changing songs or signing out releases it.

The app keeps metadata, thumbnails and player state in separate caches for each account. The app prioritizes the selected collection and playing track. It skips downloads for rows you scroll past and frees up space for visible covers if earlier downloads stall. When a song has no artwork of its own, it can use its album cover if Navidrome has already identified the album. A missing image leaves a placeholder and doesn't block playback.

If a stream stalls or drops, the client can reconnect at the first missing byte when Navidrome and any reverse proxy support byte ranges. It checks the returned range before continuing. The client can retry twice in a row. After a reconnect, playing through 15 seconds of the song and receiving another 64 KiB of audio restores both retries. Time spent paused or waiting for audio doesn't count.

When a range retry is available, the player can retry after five seconds waiting for a range response or the next audio chunk. The last attempt and sequential streams get the full 20-second read timeout. If recovery fails or the stream cannot resume safely, playback pauses. Press **Play** to reload at the last position you heard. A server without range support may need to stream the beginning again to reach that point.

## Playlists on Navidrome

Open **Playlists** beside **Library**. Playlists are listed alphabetically. Songs follow the order saved on Navidrome. Choose a playlist to play it from the beginning or select any song to start there. The player takes a copy of that order. Later playlist edits leave your current queue alone.

- Create an empty playlist from **Playlists**. On desktop, name it under **New playlist** and choose **Create**. On iPhone, use **New Playlist** or the **+** button. To start one with a song, choose **Add to playlist** beside the song on desktop. On iPhone, touch and hold the song or tap **…**, then choose **Add to Playlist**.
- To remove a song, choose **Remove from playlist** beside it on desktop or **Remove from Playlist** on iPhone, then confirm. Only the selected occurrence is removed. Read-only playlists can be played.
- Refresh the list or an open playlist to see changes from other clients. Pull down to refresh on iPhone. You can open a cached playlist while the list refreshes. Wait for the refresh to finish before adding a song. Edits require a connection to Navidrome. If another client changed the order, check the refreshed songs before removing one. If a save cannot be confirmed, refresh before trying again.

The app checks the song order before removal and reads the result back after an edit. If Navidrome returns fewer songs than it reports, you can still play the available songs. Editing waits for a complete list. Avoid simultaneous edits to the same playlist because a change can still land between the order check and the removal.

## Find and request an album

**Discover** searches MusicBrainz and, when linked, Lidarr. Choose an artist from recent additions to browse more releases, with missing albums first. If one service is slow, you can use the first results while more arrive. Albums already on screen keep their positions. Only submitted searches and selected artist names go to the external catalog. The app keeps listening history private.

If MusicBrainz is busy, cached searches and Lidarr results stay available. When neither has results, Discover shows how long to wait before another search. In exported logs, `retry_after_seconds` follows an HTTP error and `deferred_seconds` means the app skipped a request during that wait.

1. Configure Lidarr's indexers, download client, root folder and default quality and metadata profiles. Navidrome must scan the music that Lidarr imports. Each server can use a different path to the same storage.
2. In **Settings**, open **Lidarr** on iPhone or use the Lidarr fields on desktop. Enter the base address and API key. With more than one root, enter its exact path as Lidarr sees it. With one root, leave the field blank.
3. Search in **Discover**, request the album and confirm the artist and title. The app checks Navidrome and Lidarr first. For a new album it verifies the saved artist and album, then asks Lidarr to search for just that album. Existing artist settings stay intact.
4. Follow **Requests** through search, download, import and indexing. **Waiting for release** means Lidarr is monitoring the album with no active search or download. **Waiting for Navidrome** means Lidarr reports an import. **Ready** requires a matching album with tracks in Navidrome.
5. Active requests refresh about every 20 seconds while the app is in the foreground. Idle monitored albums refresh about every two minutes. Open **Requests** or refresh it for an immediate check.
6. If an import is incomplete or a save was interrupted, check Lidarr. Refresh **Requests** after fixing it. A refresh only reads status and can recover entries marked **Needs attention**. Confirm a retry only if the album still needs a search.

If the app can’t read saved requests, select **Retry** in Discover or Requests. Playback and catalog search stay available. Retry reads your history and checks existing requests without submitting an album. When some entries are damaged, the app keeps a local copy of the original history, restores the readable entries and tells you to check Lidarr for missing albums.

If Discover can reach the catalog but Navidrome is unavailable, the results stay visible. **Retry** checks your library again without sending another catalog search. Requests check later Navidrome pages for albums that share a title. If a page fails, repeats, or exceeds the lookup limit, the app stops before sending anything to Lidarr.

If the album details or Lidarr connection change while you’re confirming a request, the app asks you to check the selection again. If Navidrome later reports that a saved album ID is missing, opening it checks the library once for a unique replacement. This leaves your queue and saved playlists alone.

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

Open **Diagnostics** before sign-in or from **Settings** on iPhone. On desktop, use **Diagnostics** in the navigation rail. Refresh or filter events and use **Export log** on iPhone or **Copy log** on desktop. The list shows the newest events first. Search for a label like **Stream resumed** or an original event name like `resumed_at_ms`. A song position such as `1:40.571` is the same as `100571` in the text log. Processing times include the unit `ms`.

Copying or sharing always includes the full snapshot of up to 600 events in chronological order with UTC timestamps, even if a filter is active. Refresh before sharing to include events that occurred while you were reading. Each new startup records its release and build so sessions from different installs can be identified. Logs exclude server URLs, credentials, search text, track names and response bodies.

If signing in is slow, `navidrome  authenticated_after_ms` measures server verification. `storage  restored_after_ms` measures opening the local database and restoring the queue and album cache. A local `storage  open_failed` can leave playback available without saved progress.

For a slow start or a gap between songs, filter on `audio.start`. The `*_opened_after_ms` events measure when a stream or buffered file became available after the song was selected. `rendered_after_ms` measures when the player first observed samples leaving the audio buffer. The speaker or headphones can add their own delay. If startup takes two seconds, the player records one clue about the wait.

| Event | What the player saw |
| --- | --- |
| `waiting_for_stream_ms` | The stream hadn’t opened yet |
| `waiting_for_audio_ms` | The stream opened but audio was still being read, decoded or buffered |
| `waiting_for_device_ms` | The buffer was full or the whole song was queued, waiting for output |

If you see `navidrome.stream  trailer_read_ms`, the player made a separate request for metadata at the end of the file. The value measures that request alone. It can explain a delay even after the stream opened.

For stuttering, check which counter increased. `audio  underruns` counts times the player ran out of decoded audio. On desktop, `audio  output_underruns` counts interruptions reported by the audio driver. On iPhone, `audio  output_latency_ms` records the estimated delay to the speaker or headphones. The player uses it to let the last notes finish before stopping the output.

Playback logs `audio  output_opening` when the app asks the device to start and `audio  output_ready` when it succeeds. If decoded audio waits five seconds for the device to open, the log shows `audio  output_open_stalled_at_ms`. If the device started and then stopped consuming audio for five seconds, look for `audio  output_stalled_at_ms`. In either case the app pauses at the current position. Check your headphones or speakers and press **Play** to reopen the output. On desktop, `audio  output_rate_hz` records a change in the device sample rate. The song position and your chosen playback speed carry over.

`audio  incomplete_audio` means an MP3 stopped well before its own declared frame count. Playback pauses at your last position. Press **Play** to retry. If it always stops at the same point, check the original file. Some MP3s have no frame count, so a clean response alone can’t prove the file is complete.

A `navidrome.stream.retry` entry identifies the reason for reconnecting. A subsequent `resumed_at_ms` marks the first audio received after a retry. `retries_restored_at_ms` means sustained playback restored both retries. `stream_failed_at_ms` marks a stop. Positions are milliseconds into the original song. Check the nearby service name and error type to distinguish a timeout, HTTP status, dropped response or rejected range from a decoder or output failure. Lidarr and MusicBrainz have separate entries.

For jumps, filter on `audio.seek`. Positions refer to the source track. Timings ending in `after_ms` and the final `latency_ms` run from the request. If the jump is paused, the timer starts again when you press Play.

| Events | Meaning |
| --- | --- |
| `requested_ms`, `remote_requested_ms` | Target from the app or the iPhone's system controls |
| `paused_at_ms` | The jump will load on Play |
| `navidrome.stream  mp3_fallback` | The original could not be decoded and the app requested MP3 from Navidrome |
| `server_offset_ms` | How far into the song Navidrome was asked to start the MP3 stream |
| `buffered_opened_after_ms`, `source_reused_after_ms` | The player used a complete in-memory track or reopened a known source |
| `window_reused_bytes` | How many bytes were already available from the new read position on a large track |
| `indexed_from_ms`, `range_received_after_ms` | The starting MP3 checkpoint or the wait for a range response |
| `waiting_at_ms` | No audio has reached the device after two seconds |
| `rendered_at_ms`, `latency_ms` | The device rendered samples from the new position and the player recorded how long it took |
| `superseded_ms`, `track_changed_ms` | A later action replaced the jump or the song changed before the slider was released |
| `failed_at_ms`, `restored_ms` | The jump failed and the player returned to the last position heard. Check the nearby error. |

### Local checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/test_package.py
```

The default tests use synthetic audio and local HTTP fixtures. The speed test checks pitch and source time at all 151 rates while a single stream stays open. Run just that test with `cargo test --locked -p music-core all_speed_steps`.

Run `cargo test --locked -p music-core worker::restore` to check sign-in, sign-out and playback with a locked local database. The tests open a second SQLite connection to a disposable library and simulate a locked credential store in memory. `cargo test --locked -p music-core tests::requests` checks that an album request reaches the server only after its local record is saved.

Run `cargo test --locked -p music-core tests::seeking` to verify the pitches actually rendered at different positions, including backward seeks, repeated changes while paused, replacement of a stalled seek and a proxy ignoring a byte range.

With FFmpeg on your path and its libmp3lame, libopus and libvorbis encoders enabled, run `cargo test --locked -p music-core seek_formats -- --ignored`. These tests generate MP3, AAC, ALAC, Opus, Vorbis, FLAC and WAV tracks. They check pitch and compare decoded samples after each jump with uninterrupted playback through the end of the track. They also check the first audible samples and the exact output length for AAC at 44.1 and 48 kHz.

On an otherwise idle machine, run `cargo test --release --locked -p music-core max_speed_stays_audible -- --ignored` to check playback at 2× while a local server stalls.

With Swift and Python 3 installed on Linux or macOS, run `./scripts/test-swift.sh` to check navigation, layout, gestures and playback through the generated Swift bindings. The iPhone model switches tabs, refreshes a playlist, replaces an open album and signs out against a temporary loopback library. Playback checks play the last of 180 songs and measure rendered audio and the source clock after a remote seek and a paused backward seek. A test device simulates a delayed start, headphone disconnection, route changes and failed activation. The test needs no credentials, sound device, simulator or signing identity.

For iPhone UI checks, select the current stable iOS Simulator runtime in Xcode. Verify installed runtimes with `xcrun simctl list runtimes`. Skip betas, previews and release candidates. Keep the iOS 17 deployment target independent of the runtime used for testing.

Run `./scripts/generate-swift.sh` and `python3 scripts/package-ui-checks.py` from the repository root on Linux or macOS. Open `apps/ios/Tests/Simulator/MusicChecks.xcodeproj` in Xcode, choose **MusicChecks** and an iPhone simulator, then use **Product → Test**. The report navigator includes screenshots. To use a Mac with only Xcode installed, transfer and unpack `dist/UnnamedMusic-iPhone-UI-Checks.zip` and open `Tests/Simulator/MusicChecks.xcodeproj` inside it.

The UI tests compile the SwiftUI screens with a sample session and cover artwork. They run without a network, keychain access or audio hardware. They cannot change your server data. The test app checks light and dark appearances without changing the simulator’s settings. Check real audio, Bluetooth and lock-screen behavior separately on an iPhone.

The desktop and iPhone packages use checked-in icons. After editing `assets/icon.svg`, run `./scripts/render-icons.sh` with librsvg and icoutils installed, then include the updated Windows and iPhone assets with the source.

To exercise a disposable loopback Navidrome server, set `MUSIC_TEST_URL` to its `http://127.0.0.1:PORT` base address, then provide `MUSIC_TEST_KEY` or both `MUSIC_TEST_USER` and `MUSIC_TEST_PASSWORD` via the environment. Use a library with audible tracks and artwork. Run `cargo test --locked -p music-core local_navidrome_playback -- --ignored --nocapture`. Never put credentials in source control.

Before shipping, check each native desktop with real audio hardware. On an iPhone, install the re-signed archive, try both sign-in methods, play at both rate limits, seek, lock the screen, use Bluetooth play, pause and skip, disconnect the headset, interrupt playback, relaunch and export a log. Check that foregrounding refreshes pending requests. CI can verify the build and archive structure. These device checks require hardware.

See [ROADMAP.md](ROADMAP.md) for what is planned and [AGENTS.md](AGENTS.md) for project boundaries and ownership.
