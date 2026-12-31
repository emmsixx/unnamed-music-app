# Unnamed Music

Finish the agreed MVP first. Get explicit approval for new features. An [open issue](https://github.com/emmsixx/unnamed-music-app/issues) alone doesn’t grant approval. Resolve `needs decision` before starting. Close issues from the PR and update the [roadmap](ROADMAP.md) in the same change.

## Before editing

- Check [product behavior](docs/PRODUCT.md) and [interface guidelines](docs/DESIGN.md) for UI work.
- Use the [workspace map](CONTRIBUTING.md#where-the-code-lives) to find the code. Follow the relevant [engineering notes](docs/engineering.md) when changing storage, library access, server writes or playback.
- Keep playback, queues, playlists, account settings and diagnostics in Rust. GPUI and SwiftUI own presentation and native integrations. Keep UniFFI platform-neutral. Android is deferred.

## Safety

- Store credentials only in the OS credential store. Keep secrets out of snapshots, navigation, errors and logs. Isolate saved state by account.
- Never send test writes to a user’s library. Use disposable local servers and synthetic audio. A missing or malformed response never authorizes a write. Resolve uncertain saves by reading server state.
- Keep real-time audio callbacks free of allocation, locks, blocking, logging, I/O and UniFFI calls.

## Before shipping

Run the [everyday checks](docs/testing.md#everyday-checks) and relevant platform tests. Verify native behavior on the target device. Report anything you couldn’t test.

Keep the [README](README.md) focused on installation and the project overview. Update the [listening](docs/listening.md) and [troubleshooting](docs/troubleshooting.md) guides when behavior changes. Keep these instructions, [build steps](docs/building.md) and tests current.

Commit `Cargo.lock`. Keep generated bindings, credentials, local databases and build outputs out of Git. Check [third-party notices](THIRD_PARTY.md) when dependencies or assets change. Keep [distribution builds](docs/building.md#build-with-github-actions) manual.
