# Third-party notices

The [Mozilla Public License 2.0](LICENSE) covers Unnamed Music's own source code. The following assets and libraries keep their upstream licenses.

## Fonts and icons

| Component | How it's used | Notices |
| --- | --- | --- |
| [Google Sans Flex](https://github.com/googlefonts/googlesans-flex) | [Four static desktop faces](apps/desktop/assets/fonts) generated from the variable font by [cut-fonts.py](scripts/cut-fonts.py) | [SIL Open Font License 1.1](apps/desktop/assets/fonts/OFL.txt) and [trademark notice](apps/desktop/assets/fonts/TRADEMARKS.md) |
| [Material Symbols Rounded](https://github.com/google/material-design-icons) | [Desktop controls and navigation](apps/desktop/assets/symbols) | [Apache License 2.0](apps/desktop/assets/symbols/LICENSE) |
| [Lucide](https://lucide.dev/) and icons derived from Feather | Fallback icons bundled by [gpui-kit-assets](https://docs.rs/crate/gpui-kit-assets/1.0.0/source/) | [ISC and MIT notices](docs/licenses/lucide.txt) |

The README screenshots show a fictional library with artwork made for the demo.

## Libraries and source

[Cargo.lock](Cargo.lock) records the exact versions. For example, desktop uses [GPUI](https://github.com/zed-industries/gpui) under Apache 2.0. The audio engine uses [Symphonia](https://github.com/pdeljanov/Symphonia) under MPL 2.0 and [Opus](https://opus-codec.org/) through [opusic-sys](https://docs.rs/crate/opusic-sys/0.7.9/source/). The [Opus copyright and license](docs/licenses/opus.txt) cover the bundled codec. The iPhone app calls Rust through [UniFFI](https://github.com/mozilla/uniffi-rs), also under MPL 2.0.

To find the source for a particular build, check out its release tag or commit. Run `cargo fetch --locked` to download the dependencies, then `cargo metadata --locked --all-features --format-version 1` to list their licenses, repositories and local manifest paths. For a crate from crates.io, the source for a specific version is also available at `https://docs.rs/crate/NAME/VERSION/source/`.

## Distributing a build

The table above covers the bundled artwork. The library examples are a starting point for reviewing a binary. The workspace also includes test tools and platform-specific dependencies. Check the packages and native libraries included in the build you're distributing. Include their applicable notices and license texts alongside the download. Give recipients a link to the corresponding source for MPL-covered code, including changes you made.
