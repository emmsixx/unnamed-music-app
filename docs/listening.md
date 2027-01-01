# Listening to your library

[Install the app](../README.md#installation) · [Settings](#settings) · [Desktop shortcuts](#desktop-shortcuts) · [Troubleshooting](troubleshooting.md)

## Connect to Navidrome

Enter the address you use to reach [Navidrome](https://www.navidrome.org/), including the path if it runs behind a reverse proxy. For example, use `https://music.example.com/navidrome`. Leave off `/rest`, query parameters and login details. Use the final HTTPS address. The app rejects redirects, and plain HTTP leaves traffic exposed.

Sign in with a regular listener account. Choose **Password** for a username and password, or **API key** if your server supports OpenSubsonic API keys. The app uses the operating system's credential store. If it can't save your login, you can still listen for this session.

## Find a song

**Library** opens on recently added albums. Search by artist, album or song. When both **Albums** and **Songs** have matches, switch between them above the results. Clear the search to return to recent albums.

A **+** after a count means there may be more matches. Choose **Load more albums** or **Load more songs** at the end of the list. If a page fails to load, choose **Retry** there.

Cached matches can appear while Navidrome responds. Loading more results leaves the queue alone. Look for the waveform to find what's playing.

### Desktop menus

Right-click an item or focus it and press **Shift + F10**. Opening the menu leaves playback and the queue alone.

- On an album cover or playlist, choose **Play** to open it and start the first song. You can play a read-only playlist.
- On a song, **Play** starts at that row, even if the song appears twice. You can add it to a playlist, add it to the queue from outside the queue, or remove it from an editable playlist. In search results, albums and playlists, you can also add or remove a favorite.
- On the current song’s cover or title in the player, you can change its favorite status, add it to a playlist or choose **Go to album** when the app has that album available.

## Control playback

- **Speed** ranges from 0.50× to 2.00× in steps of 0.01×. Pitch follows speed. The clock shows your position in the original song. Select the current speed to open the slider and presets. Both apps offer 0.75×, 1× and 1.5×. Desktop also offers 1.25×. Use the slider for other speeds, such as 0.9×.
- **Seek** by clicking or tapping the bar, or drag the playhead and release it. While paused, you can change your mind as often as you like. Only the last position loads when you press Play.
- **Volume** on desktop affects this app alone. Click the speaker to mute or restore the last level. The app remembers both per account. On iPhone use the device volume controls.
- **Sleep timer** is the moon in the player or in Now Playing on iPhone. Pick 15, 30, 45 or 60 minutes, or stop at the end of the song or album. At a song or album boundary the next song waits for Play. Quitting or signing out clears the timer.

### Favorite a song

Use the heart beside the song title to add the song to your Navidrome favorites. On iPhone, tap the artwork or title to open **Now Playing** first. A filled heart means the song is already a favorite. Choose it again to remove the song from favorites. This works while paused or playing. Every copy of the song shares the same status, and the queue stays in order.

If you see a refresh arrow in place of the heart, [check the song’s favorite status](troubleshooting.md#song-favorites).

### Add a song to the queue

In search results, an album or a playlist, choose **Add to queue** beside a song. On iPhone, tap **…**, touch and hold the song or swipe left to find that action. Open **Queue** in the desktop sidebar or in **Now Playing** on iPhone to see what's coming up.

Once you add songs, the app asks before replacing that queue. On Linux with X11, click **Replace** or press Tab to focus it, then press Enter or Space. You can turn the question off in Settings. When you reconnect to the same account on this device, your queue opens paused at the saved position, with your shuffle, repeat and speed settings.

### On iPhone

Swipe left on the mini-player for the next song or right for the previous one. A right swipe always goes back a song when one is available. The Previous button restarts the current song once you've heard three seconds. Only Repeat All wraps around the queue. VoiceOver offers the available skips as actions.

Tap the artwork or title to open **Now Playing**. Tap the speed to adjust it or open **Queue** to find the current song. You can switch tabs and return to the collection you left open.

### Desktop shortcuts

Use **Ctrl** on Windows and Linux and **Cmd** on macOS.

| Action | Keys |
| --- | --- |
| Play or pause | Space |
| Next song | Ctrl + Right |
| Restart, or go back during the first three seconds | Ctrl + Left |
| Raise or lower the volume by 5 percentage points | Ctrl + Up or Down |
| Mute or restore the volume | Ctrl + Shift + Down |
| Focus search or filter | Ctrl + F |
| Submit a search, open a collection or play a focused song | Enter |
| Move between controls, including song actions | Tab or Shift + Tab |
| Open the menu for a song, album, playlist, queue entry or Now Playing | Shift + F10 or the Menu key |
| Choose a menu action | Up or Down, then Enter or Space |
| Browse album covers | Arrow keys |
| Move through a list, including Discover and Requests | Up or Down |
| Jump to the first or last loaded item | Home or End |
| Adjust a slider | Arrow keys. On the seek bar, arrows move 1% and Page Up or Page Down move 10%. |
| Close a menu, clear a search, dismiss a dialog, go back or cancel a seek | Esc |

Space types a space in a text field. After keyboard navigation it activates the focused button. Raising the volume while muted brings the sound back. Switching away from the window cancels a seek in progress.

Media keys and headset buttons also work with the window hidden. To release those controls and hide the song from the system player, turn off **Settings → Playback → System media controls**. The in-app shortcuts still work.

## Edit a playlist

Playlists live on Navidrome. When you play one, the queue takes a copy of its song order. You can edit the playlist without interrupting playback.

1. Open **Playlists** to browse by name or choose **New playlist**. On iPhone you can also tap **+**.
2. Choose **Add to playlist** beside a song. On iPhone tap **…** or touch and hold the song.
3. To remove a song, choose **Remove from playlist** and check the position before confirming. If a song appears twice, only that occurrence is removed. On Linux with X11, click **Remove** or press Tab to focus it, then press Enter or Space.

You can play a read-only playlist. Edits need a connection and a complete song list. Refresh to see changes from other clients, or pull down on iPhone. You can browse during a refresh, but wait for it to finish before adding a song. [What to do if a save is uncertain](troubleshooting.md#playlist-changes).

## Request an album

You can use **Discover** without Lidarr. Searching there sends your submitted search or the artist you choose to MusicBrainz and, if connected, to Lidarr. Your listening history isn't sent to MusicBrainz. Choose an album you already own to open it in the app.

To request an album you don't have, connect [Lidarr](https://lidarr.audio/).

1. Configure indexers, a download client, a root folder and default quality and metadata profiles in Lidarr. Navidrome must scan the music Lidarr imports. The two servers can use different paths to the same storage.
2. In **Settings**, enter Lidarr's base address and API key. With multiple root folders, enter the exact path Lidarr uses. With one root, leave the field blank.
3. Find the release in **Discover**. Check the artist and album before confirming. The app checks your library first and requests just that album. Existing artist settings stay intact.
4. Follow the album in **Requests**. **Waiting for release** means Lidarr is monitoring it. **Waiting for Navidrome** means Lidarr reports an import. **Ready** means Navidrome has a matching album with playable tracks.

While the app is in the foreground, active jobs update about every 20 seconds. Monitored albums update about every two minutes. Refresh for an immediate check. [Troubleshoot a request](troubleshooting.md#discovery-and-requests).

## Settings

Streaming quality, leveling, queue confirmation, play counts and the cover cache limit are saved per account on this device.

| Setting | What changes |
| --- | --- |
| Streaming quality | Original by default. A 320, 192 or 128 kbps cap applies from the next song. The app requests MP3 if the bitrate exceeds the cap or is unknown. |
| Volume leveling | Off by default. Song balances individual tracks. Album preserves differences between tracks on an album. |
| Ask before replacing the queue | On by default for queues you've added songs to. |
| Count plays on Navidrome | Off by default. Reports a play after half the song or four minutes, whichever comes first. Navidrome may pass it to services you linked there. |
| Saved covers | Review disk usage, change the limit or clear saved covers. |

Leveling uses ReplayGain and takes effect mid-song. If there's only one gain tag, both modes use it. A boost needs a song peak below full scale. An album boost also needs an album peak below full scale. Untagged tracks keep their original level. For an older saved queue, replay the album or playlist to fetch tags.

Both apps follow the system appearance unless you choose light or dark. On desktop you can pick a theme color and match the player to the album cover. **Animations** follows the system by default. **Full** keeps motion on even when the system turns it off. **Reduced** keeps only fades.

Desktop also lets you choose an output device and keep the computer awake during playback. The screen can still turn off. If your chosen output is unavailable, playback falls back to the system default.
