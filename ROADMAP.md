# Roadmap

This page shows where the app is heading. The details of each item are in its [issue](https://github.com/emmsixx/unnamed-music-app/issues). There are no dates, and an open issue is not a promise that we will build it.

## Next: 0.4.0

The [0.4.0 milestone](https://github.com/emmsixx/unnamed-music-app/milestone/1) adds controls people expect from a music player.

- Media keys and system media controls on desktop ([#4](https://github.com/emmsixx/unnamed-music-app/issues/4))
- Volume leveling with ReplayGain ([#5](https://github.com/emmsixx/unnamed-music-app/issues/5))
- Keep the computer awake while playing ([#6](https://github.com/emmsixx/unnamed-music-app/issues/6))
- Playback keyboard shortcuts ([#7](https://github.com/emmsixx/unnamed-music-app/issues/7))
- Sleep timer ([#8](https://github.com/emmsixx/unnamed-music-app/issues/8))
- Ask before replacing a queue you built ([#9](https://github.com/emmsixx/unnamed-music-app/issues/9))

## Later

**Playback**

- Skip back and forward by seconds ([#10](https://github.com/emmsixx/unnamed-music-app/issues/10))
- Opus as a streaming format ([#15](https://github.com/emmsixx/unnamed-music-app/issues/15))
- Gapless playback ([#27](https://github.com/emmsixx/unnamed-music-app/issues/27)), then crossfade ([#28](https://github.com/emmsixx/unnamed-music-app/issues/28))
- Equalizer ([#29](https://github.com/emmsixx/unnamed-music-app/issues/29))
- Play Next ([#31](https://github.com/emmsixx/unnamed-music-app/issues/31))
- Similar songs when the queue ends ([#32](https://github.com/emmsixx/unnamed-music-app/issues/32))

**Library**

- Filter and sort the playlist list ([#13](https://github.com/emmsixx/unnamed-music-app/issues/13))
- Choose which Navidrome libraries to show ([#20](https://github.com/emmsixx/unnamed-music-app/issues/20))
- Favorites and ratings ([#30](https://github.com/emmsixx/unnamed-music-app/issues/30))
- Artist pages ([#33](https://github.com/emmsixx/unnamed-music-app/issues/33))

**Apps**

- Album cover size and remembered desktop layout ([#11](https://github.com/emmsixx/unnamed-music-app/issues/11))
- iPhone player options ([#12](https://github.com/emmsixx/unnamed-music-app/issues/12))
- Interface size on desktop ([#14](https://github.com/emmsixx/unnamed-music-app/issues/14))
- Keep playing in the tray ([#24](https://github.com/emmsixx/unnamed-music-app/issues/24))
- More than one Navidrome account ([#34](https://github.com/emmsixx/unnamed-music-app/issues/34))
- Translations ([#36](https://github.com/emmsixx/unnamed-music-app/issues/36))

Smaller ideas are in the [open issues](https://github.com/emmsixx/unnamed-music-app/issues).

## Needs a decision

These conflict with how the app works today or raise a question we have not settled. See the [needs decision](https://github.com/emmsixx/unnamed-music-app/labels/needs%20decision) label.

- **Gapless playback ([#27](https://github.com/emmsixx/unnamed-music-app/issues/27))** means decoding the next song early. We currently wait until it is selected.
- **Second server address ([#21](https://github.com/emmsixx/unnamed-music-app/issues/21))** needs a safe way to tell that both addresses are the same server.
- **A first screen you can change ([#35](https://github.com/emmsixx/unnamed-music-app/issues/35))** would replace the fixed start on recent albums and search.
- **Custom request headers ([#38](https://github.com/emmsixx/unnamed-music-app/issues/38))** would help with protected servers, but the values are secrets.

## Not planned

- **Pitch that stays put when speed changes.** Pitch following speed is the point of the speed control.
- **Lyrics, social features and CarPlay.** They are outside what this app is for.
- **Offline downloads.** The app streams from your own server.
- **Cloud sync, push notifications and remote control.** Each needs a service besides your Navidrome server or another way into the app.
- **Sending plays again after a lost connection.** Navidrome may already have counted them.
- **Custom CSS, fonts and themes.** The app has one design, with a choice of colors on desktop.

## Suggesting something

Search the issues first, then open a new one that says what you want to do and what gets in the way today. When a pull request finishes an issue, put `Closes #` and its number in the description.
