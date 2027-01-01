# Testing

[Set up the toolchain](building.md) and run commands from the repository root. The default tests use local HTTP fixtures and synthetic audio. No Navidrome account is required.

## Everyday checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/test_package.py
```

[Pull request checks](../.github/workflows/verify.yml) build the desktop app on Linux, Windows and macOS. Linux also checks audio formats and packaging. macOS runs the Swift host tests.

## Focused Rust tests

| What to check | Command |
| --- | --- |
| Pitch, source time and stream continuity across all 151 speeds | `cargo test --locked -p music-core all_speed_steps` |
| Sign-in and queue restore with locked storage | `cargo test --locked -p music-core worker::restore` |
| Saving an album request before submitting it | `cargo test --locked -p music-core tests::requests` |
| System media commands, paused seeks, slow reads and rejected ranges | `cargo test --locked -p music-core tests::seeking` |
| Desktop layout, input and playback devices | `cargo test --locked -p music-desktop` |

With FFmpeg and the libmp3lame, libopus and libvorbis encoders installed, run `cargo test --locked -p music-core seek_formats -- --ignored`. The tests generate MP3, AAC, ALAC, Opus, Vorbis, FLAC and WAV tracks. They compare each seek with uninterrupted playback, including AAC trimming at 44.1 and 48 kHz.

On an otherwise idle machine, run `cargo test --release --locked -p music-core max_speed_stays_audible -- --ignored` to check 2× playback through two simulated network stalls.

For a disposable Navidrome library with audible tracks and artwork, set `MUSIC_TEST_URL` to its `http://127.0.0.1:PORT` base address. Supply `MUSIC_TEST_KEY` or both `MUSIC_TEST_USER` and `MUSIC_TEST_PASSWORD` through the environment. Run `cargo test --locked -p music-core local_navidrome_playback -- --ignored --nocapture`. Keep credentials out of the repository.

## Desktop UI

Check the native window at 1190 × 800 and 850 × 640, including 125% scaling. Try both appearances and reduced motion. On Windows, check the title bar too.

- Click Next, then press Space. Playback should pause. Reach Next with Tab and press Space again. This time it should skip. On X11, hold Space to check for unwanted repeats.
- Load another page with the keyboard. Check focus on the first new row and again after resizing. Try long titles and missing artwork.
- Right-click songs in search, albums, playlists and the queue. Open the same menu with Shift + F10 from a row button. Escape and an outside click should close it without playing a song or changing the queue. Hold Enter or Space on **Add to queue** and check that it adds one song. Try the second of two identical songs and check the position in the removal dialog. Confirm that read-only playlists omit removal.
- In a removal or queue replacement dialog, hold Escape. The dialog should close without leaving the collection. Hold Enter to confirm removal and check that playback stays put.
- On X11, hold Enter on **Play** with an edited queue and on **Remove from playlist**. Both dialogs should wait for a click on **Replace** or **Remove**, or Tab to focus the action and Enter or Space to confirm. Reopen **Add to playlist** with an unfinished name and hold Enter while pressing Shift. The draft should stay unsaved.
- Use the menus on an album card and a read-only playlist to play them. After adding a song to the queue, cancel replacement and check the queue. From Now Playing, open the playlist chooser and cancel with Escape. Check that focus returns to the player. On a disposable server, change a favorite from a song menu and check the player’s heart.
- Cancel a seek by switching windows. Change outputs during playback, then relaunch with the selected device unavailable.

## Swift and iPhone

With Swift and Python 3 on Linux or macOS, run `./scripts/test-swift.sh`. It generates temporary bindings and checks navigation, gestures, output changes, interruptions and playback against a local library. It also checks that changing favorites preserves the queue and audio timeline. It doesn't need a simulator, audio device or signing identity.

To prepare the offline simulator tests on either platform, run

```sh
./scripts/generate-swift.sh
python3 scripts/package-ui-checks.py
```

Open `apps/ios/Tests/Simulator/MusicChecks.xcodeproj` in Xcode. On another Mac, unpack `dist/UnnamedMusic-iPhone-UI-Checks.zip` and open `Tests/Simulator/MusicChecks.xcodeproj` inside it. Choose **MusicChecks** and one iPhone on the current stable iOS Simulator runtime. Check installed runtimes with `xcrun simctl list runtimes`. Skip preview, beta and release candidate runtimes.

Disable parallel testing and choose **Product → Test**. Inspect the screenshots in the report navigator using the [simulator checklist](../apps/ios/Tests/Simulator/README.md). The fixture uses sample data and artwork without network, Keychain or audio hardware access.

## Before a release

- Check each desktop with a real output device. Test the media panel and headset buttons while the app is hidden, a paused seek, a speed change and switching outputs.
- Install the re-signed IPA on an iPhone. Try both sign-in methods, both speed limits, seeking, screen lock, Bluetooth controls, headset disconnection and an interruption. Relaunch, check that pending requests refresh on resume and export a diagnostic log.
- Check the [release and build numbers](building.md#identify-a-build), commit and [third-party notices](../THIRD_PARTY.md) for the files you're distributing. Keep signing material and debug symbols out of the downloads.
- If you changed [the app icon](../assets/icon.svg), run `./scripts/render-icons.sh` with librsvg and icoutils installed and commit both the Windows and iPhone assets.
