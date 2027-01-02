# Build and install Unnamed Music

Find unsigned Windows and iPhone builds, SHA-256 checksums and third-party notices on the [Releases page](https://github.com/emmsixx/unnamed-music-app/releases). For macOS and Linux, [build from source](#desktop).

## Run on Windows

The Windows x64 `.exe` runs without an installer. SmartScreen may warn you because the app is unsigned.

1. Download the `.exe` and `SHA256SUMS.txt` from the same release.
2. Open PowerShell in the download folder and run `Get-FileHash -Algorithm SHA256 .\filename.exe`, replacing `filename.exe` with the actual filename.
3. Compare the hash with the entry for that file in `SHA256SUMS.txt`. If they differ, delete the download. If they match and you trust the source, double-click the `.exe` to start the player.

If Windows reports that `VCRUNTIME140.dll` is missing, install [Microsoft's latest x64 Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) and try again.

## Get the source

To build from source, install [stable Rust with rustup](https://rustup.rs/) and clone the repository.

```sh
git clone https://github.com/emmsixx/unnamed-music-app.git
cd unnamed-music-app
```

## Desktop

Once you have [the source](#get-the-source), install CMake and a C/C++ toolchain. If CMake 4 rejects the bundled Opus build, set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in your environment.

### Linux

Use a desktop session with Vulkan graphics drivers, ALSA and a Secret Service provider for saved logins. On Debian or Ubuntu, run the following command to install the development packages.

```sh
sudo apt-get install build-essential cmake pkg-config libasound2-dev libdbus-1-dev \
  libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev libx11-xcb-dev
```

### macOS

Install full Xcode and check `xcrun metal --version`. If the Metal compiler is missing, run `xcodebuild -downloadComponent MetalToolchain` and check again.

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

1. Download the file ending in `-unsigned.ipa` from [Releases](https://github.com/emmsixx/unnamed-music-app/releases) and save it to Files. You can also [build it on a Mac](#build-an-ipa-on-macos) or [use GitHub Actions](#build-with-github-actions).
2. Open the IPA in [Feather](https://github.com/claration/feather), sign it with your certificate and install it. Keep the same signing identity and bundle identifier across updates if you want to keep your app data and Keychain access.
3. If your server is on your local network, allow local network access. Use an address the phone can reach. On the phone, `localhost` means the phone itself.

### Build an IPA on macOS

[Get the source](#get-the-source) and install full Xcode with the iPhoneOS SDK and Python 3. From the repository root, install CMake and XcodeGen with Homebrew and build the app.

```sh
brew install cmake xcodegen
./scripts/build-ipa.sh
```

The script adds the arm64 iOS Rust target, generates Swift bindings and the Xcode project, then checks the unsigned bundle. You can set `MUSIC_BUNDLE_ID` before building. No signing account is needed for this step.

The versioned IPA in `dist/` contains one app under `Payload/`. Keep the matching symbols archive for debugging. The local shortcuts `dist/UnnamedMusic-unsigned.ipa` and `dist/UnnamedMusic.dSYM.zip` point to the latest outputs when present.

## Build with GitHub Actions

Distribution builds are manual. Use a repository where you have write access, such as your own fork. Enable Actions there if necessary. From that repository's **Actions** tab, select a workflow, choose **Run workflow** and pick the branch you pushed.

With the GitHub CLI, replace `main` with your branch in the commands below. To target your fork explicitly, add `-R OWNER/REPO` with your fork's owner and repository name.

| Output | Workflow | Command |
| --- | --- | --- |
| Windows x64 | Build Windows desktop | `gh workflow run windows.yml --ref main` |
| iPhone | Build unsigned IPA | `gh workflow run ipa.yml --ref main` |
| Both with the same build number | Build unsigned IPA with **Also build Windows x64** | `gh workflow run ipa.yml --ref main -f windows=true` |

Check the commit in the successful run before downloading from its summary. The Windows executable, IPA and symbols archive stay in **Artifacts** for up to 14 days. For iPhone, download the IPA directly and keep the symbols archive separate. Never upload signing credentials or server credentials to run a build.

### Identify a build

Settings and the diagnostics log show the release from [Cargo.toml](../Cargo.toml). Local desktop builds show `(development)` unless you set a numeric `MUSIC_BUILD_NUMBER` at compile time.

In GitHub Actions, build `8.1` is the first attempt at run 8. A rerun becomes `8.2`. Local IPA builds use a three-part UTC timestamp. The packaging script checks the release and build against the app's Info.plist.

### Prepare a release

Bump the workspace patch version for fixes (`0.5.0` → `0.5.1`) and the minor version for a batch of features (`0.5.1` → `0.6.0`). Update `Cargo.lock` in the same change. This applies during alpha testing too. A tag such as `v0.5.1-alpha.1` goes on a commit with app version `0.5.1`.

Keep the IPA unsigned for Feather and avoid dependencies on a specific signing team, bundle ID or restricted entitlements. Verify the commit, build number and artifact hashes. Review the [device checks](testing.md#before-a-release). Include `SHA256SUMS.txt` and the applicable [third-party notices](../THIRD_PARTY.md) with the downloads. Link to the exact source commit in the release notes.

### Refresh the Feather source

Attach the unsigned IPA before publishing the GitHub release. Publication triggers [Refresh Feather source](../.github/workflows/refresh-feather.yml), which asks [M6’s IPA source](https://github.com/emmsixx/ipa-source/actions/workflows/update.yml) to check for updates. **Unnamed Music (Preview)** lists prereleases only. If you add the IPA later, run **Refresh Feather source** manually or wait for the scheduled check every 30 minutes.

The workflow runs only in `emmsixx/unnamed-music-app`. To renew its `IPA_SOURCE_DISPATCH_TOKEN` Actions secret, use a fine-grained GitHub token limited to `emmsixx/ipa-source` with **Actions** set to **Read and write**.
