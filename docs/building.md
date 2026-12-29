# Build and install Unnamed Music

For prebuilt Windows and iPhone downloads, see [Releases](https://github.com/emmsixx/unnamed-music-app/releases). The first two 0.4.0 alphas still show 0.3.3 in their filenames and in Settings. Use the build number to tell them apart.

To build from source, install [stable Rust with rustup](https://rustup.rs/) and clone the repository.

```sh
git clone https://github.com/emmsixx/unnamed-music-app.git
cd unnamed-music-app
```

## Desktop

Install CMake and a C/C++ toolchain. If CMake 4 rejects the bundled Opus build, set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in your environment.

### Linux

Use a desktop session with Vulkan graphics drivers, ALSA and a Secret Service provider for saved logins. On Debian or Ubuntu, run the following command to install the development packages.

```sh
sudo apt-get install build-essential cmake pkg-config libasound2-dev libdbus-1-dev \
  libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev libx11-xcb-dev
```

### macOS

Install full Xcode with the Metal toolchain. Check that `xcrun metal --version` works.

### Windows

Use the MSVC Rust toolchain, Visual Studio C++ build tools and the Windows SDK with `fxc.exe`. GPUI compiles Direct3D shaders during the build.

### Run the player

From the repository root on any desktop platform, run

```sh
cargo run --release --locked -p music-desktop
```

The first build compiles GPUI and the audio codecs. Omit `--release` for faster development builds. [Connect to Navidrome](listening.md#connect-to-navidrome) once the window opens.

## Install on iPhone

You need iOS 17 or later and your own signing certificate.

1. Download the file ending in `-unsigned.ipa` from [Releases](https://github.com/emmsixx/unnamed-music-app/releases) and save it to Files. You can also [build it on a Mac](#build-an-ipa-on-macos).
2. Open the IPA in [Feather](https://github.com/claration/feather), sign it with your certificate and install it. Keep the same signing identity and bundle identifier across updates if you want to keep your app data and Keychain access.
3. If your server is on your local network, allow local network access. Use an address the phone can reach. On the phone, `localhost` means the phone itself.

### Build an IPA on macOS

Install full Xcode with the iPhoneOS SDK, Python 3, CMake and XcodeGen. With Rust installed, the following commands install the Homebrew tools and build the app.

```sh
brew install cmake xcodegen
./scripts/build-ipa.sh
```

The script adds the arm64 iOS Rust target, generates Swift bindings and the Xcode project, then checks the unsigned bundle. You can set `MUSIC_BUNDLE_ID` before building. No signing account is needed for this step.

The versioned IPA in `dist/` contains one app under `Payload/`. Keep the matching symbols archive for debugging. The local shortcuts `dist/UnnamedMusic-unsigned.ipa` and `dist/UnnamedMusic.dSYM.zip` point to the latest outputs when present.

## Build with GitHub Actions

Distribution builds are manual. Use a repository where you have write access, such as your own fork. Enable Actions there if necessary. From that repository's **Actions** tab, select a workflow, choose **Run workflow** and pick the branch you pushed. With the GitHub CLI, run one of these commands from your clone.

| Output | Workflow | Command |
| --- | --- | --- |
| Windows x64 | Build Windows desktop | `gh workflow run windows.yml --ref main` |
| iPhone | Build unsigned IPA | `gh workflow run ipa.yml --ref main` |
| Both with the same build number | Build unsigned IPA with **Also build Windows x64** | `gh workflow run ipa.yml --ref main -f windows=true` |

Check the commit in the successful run before downloading from its summary. The IPA stays in Artifacts for 14 days. Download the IPA directly and keep the symbols archive separate. Never upload signing credentials or server credentials to run a build.

### Identify a build

Settings and the diagnostics log show the release from [Cargo.toml](../Cargo.toml) and a build number. For example, `8.1` is the first attempt at run 8. A rerun becomes `8.2`. Local IPA builds use a three-part UTC timestamp. The packaging script checks the release and build against the app's Info.plist.

Before distributing binaries, review the [third-party notices](../THIRD_PARTY.md) and [device checks](testing.md#before-a-release).
