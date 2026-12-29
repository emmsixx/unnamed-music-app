# <img src="assets/icon.svg" width="40" alt=""> Unnamed Music

A native [Navidrome](https://www.navidrome.org/) player for Windows, macOS, Linux and iPhone.

[Downloads](https://github.com/emmsixx/unnamed-music-app/releases) · [Build from source](docs/building.md) · [Listening guide](docs/listening.md) · [Roadmap](ROADMAP.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/library-dark.png">
  <img src="docs/images/library-light.png" alt="Recently added albums on desktop, with First Light by June Arcade playing at 1.25×">
</picture>

## Get started

You'll need a Navidrome server and a listener account. The downloads below are prereleases.

| Platform | How to install |
| --- | --- |
| Windows x64 | Download the unsigned `.exe` from [Releases](https://github.com/emmsixx/unnamed-music-app/releases) and [run it directly](docs/building.md#run-on-windows). |
| macOS and Linux | [Build the desktop app](docs/building.md#desktop) with Rust. |
| iPhone · iOS 17 or later | Download the unsigned `.ipa` from [Releases](https://github.com/emmsixx/unnamed-music-app/releases), then [sign and install it](docs/building.md#install-on-iphone) with your own certificate. |

Enter your server address, including any path like `/navidrome`. Sign in with your username and password or an API key. Pick an album from **Recently added** or search for a song.

## While you listen

- **Change the speed** from 0.50× to 2.00×. Pitch rises and falls with the speed, like a turntable.
- **Edit a playlist** on Navidrome without changing the queue you're listening to.
- **Set the sleep timer** for 15, 30, 45 or 60 minutes, or let the current song or album finish.
- **Find a missing album** in Discover. If you use Lidarr, [request just that album](docs/listening.md#request-an-album) and track its progress in Requests.

[Keyboard shortcuts](docs/listening.md#desktop-shortcuts) · [Troubleshooting](docs/troubleshooting.md) · [Contributing](CONTRIBUTING.md) · [Report a security issue](SECURITY.md)

## License

Unnamed Music is licensed under the [Mozilla Public License 2.0](LICENSE). [Third-party software and artwork](THIRD_PARTY.md) have their own licenses.
