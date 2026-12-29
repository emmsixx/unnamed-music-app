# Contributing to Unnamed Music

If a song won't play, a playlist changes under you or a control is hard to use, [open an issue](https://github.com/emmsixx/unnamed-music-app/issues). Include the app version and build from Settings, your operating system, what you did and what you expected to happen. For playback problems, the source format, streaming quality and output device help. [Check your log](docs/troubleshooting.md#read-a-diagnostic-log) before sharing an excerpt.

For a security concern, [contact us privately](SECURITY.md). Keep credentials, server addresses and private library details out of issues, screenshots and test fixtures.

## Before you start

Search the [existing issues](https://github.com/emmsixx/unnamed-music-app/issues) and check the [roadmap](ROADMAP.md). Small fixes and documentation corrections are welcome. For a new feature, describe the listening problem first and wait for a maintainer to agree on the scope. An issue in the backlog or Todo is an idea to discuss. Items marked **needs decision** still have an open question.

## Make a change

1. Fork the repository and create a branch from `main`. Follow the [build guide](docs/building.md).
2. Keep the change focused. Check [PRODUCT.md](PRODUCT.md) for listening behavior, [DESIGN.md](DESIGN.md) for UI conventions and [AGENTS.md](AGENTS.md) for the detailed engineering notes.
3. Run the [checks for the affected platforms](docs/testing.md). Use synthetic tracks and disposable local servers. Never send test writes to someone's library.
4. Open a pull request explaining what changed, how you checked it and anything you couldn't test. Include before and after screenshots for visible changes. If the PR completes an issue, add `Closes #123` with its number and update [ROADMAP.md](ROADMAP.md) in the same PR.

## Where the code lives

| Area | Start here |
| --- | --- |
| Playback, queue, playlists and account settings | [Shared Rust core](crates/core/src) |
| Decoding, resampling and the audio clock | [Audio](crates/audio/src) |
| Server connections | [HTTP](crates/http/src), [Navidrome](crates/navidrome/src), [Lidarr](crates/lidarr/src), [Discovery](crates/discovery/src) |
| Saved state and caches | [Storage](crates/storage/src) |
| Desktop UI and system controls | [GPUI app](apps/desktop/src) |
| iPhone UI, audio output and bindings | [SwiftUI app](apps/ios/Music), [Rust interface](crates/ffi/src) |

Commit changes to `Cargo.lock` with dependency updates. Leave generated bindings, local databases, credentials and build outputs out of Git. If you add third-party code or assets, include their origin and license in [the notices](THIRD_PARTY.md).

Contributions to the project are covered by the [Mozilla Public License 2.0](LICENSE). Only submit work you have the right to share.
