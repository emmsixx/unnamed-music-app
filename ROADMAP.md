# Roadmap

We track the backlog in [GitHub issues](https://github.com/emmsixx/unnamed-music-app/issues). There are no release dates here, and opening an issue doesn't commit us to building it.

## 0.4.0 release testing

The [0.4.0 milestone](https://github.com/emmsixx/unnamed-music-app/milestone/1) includes the sleep timer, queue replacement confirmation and volume leveling on both platforms. Desktop adds keyboard shortcuts, an option to keep the computer awake, media keys and system playback controls.

## Todo after 0.4.0

- Favorite the current song from the desktop or iPhone player ([#44](https://github.com/emmsixx/unnamed-music-app/issues/44))
- Desktop menus for albums, playlists and Now Playing ([#45](https://github.com/emmsixx/unnamed-music-app/issues/45)). Song and queue rows already support right-click and Shift + F10.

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
- Favorite albums, browse favorites and rate songs and albums ([#30](https://github.com/emmsixx/unnamed-music-app/issues/30))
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

## Ideas to revisit

These are open questions for after the MVP.

- **Speed presets.** Desktop and iPhone could share five buttons labeled **0.5×**, **0.75×**, **1.0×**, **1.25×** and **1.5×**. Screen readers would announce the same numeric speeds.
- **Editable presets.** If you often listen at **0.9×**, you could replace one of the default buttons with that speed instead of adjusting the slider each time.
- **Preserve pitch.** If you're learning a part by ear, you might want to slow it down without changing the key. An optional switch could do that. Pitch would still follow speed by default.
- **Lyrics.** The player could show [lyrics from Navidrome](https://www.navidrome.org/docs/developers/subsonic-api/#media-retrieval) and highlight the current line when timestamps are available.
- **Listen together.** Could two friends use [SharePlay](https://developer.apple.com/documentation/groupactivities) to listen in sync on their iPhones? The simplest case is when both can already play the same song on the same Navidrome server.
- **Remote control.** While music plays on your computer, you could use a paired phone on the same network to pause, skip or adjust the volume.
- **Continue on another device.** You could save your queue and position on desktop and pick up on your phone. [Navidrome has one shared queue per account](https://www.navidrome.org/docs/developers/subsonic-api/#bookmarks-and-play-queue), so the app should ask before replacing either the saved queue or the one on your device.
- **Themes and fonts.** Would a palette and a font picker be enough? Both apps could apply those choices to their own controls. Custom CSS would need a way to translate style rules into GPUI and SwiftUI.
- **CarPlay.** What would you want on the dashboard beyond play, pause and skip?

## Out of scope for now

- **Offline downloads.** The app streams from your own server.
- **A separate cloud sync service.** Navidrome already stores your library and playlists. For moving settings between devices, there's a proposal to [export and import a file](https://github.com/emmsixx/unnamed-music-app/issues/37).
- **Push notifications.** The app checks album requests while it's open and when you come back to it.
- **Sending plays again after a lost connection.** Navidrome may already have counted them.

## Suggesting something

Search the issues first, then open a new one that says what you want to do and what gets in the way today. When a pull request finishes an issue, put `Closes #` and its number in the description.
