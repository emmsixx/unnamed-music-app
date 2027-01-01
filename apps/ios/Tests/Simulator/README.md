# Unnamed Music iPhone checks

This project runs the actual SwiftUI screens with an in-memory music library. It never contacts a server, reads saved credentials or changes real playlists. It requires only Xcode and an iPhone simulator.

1. Finish first-launch setup in the current stable Xcode. In **Settings → Components**, install the current stable iOS Simulator runtime. Skip betas, previews and release candidates.
2. From the unpacked folder open `Tests/Simulator/MusicChecks.xcodeproj`. Choose the **MusicChecks** scheme and an iPhone running that stable runtime.
3. Choose **Product → Test**. Open the report navigator to view the screenshots attached to the test results.

The checks exercise both sign-in methods, sign-out, saved account recovery, Settings, diagnostics, search, discovery, requests, playlists, Now Playing, speed controls, seeking and queue selection. They cover swipes over text and controls, short and diagonal movements, taps, scrolling, tab changes, large text and landscape.

The test app switches only its own windows between dark and light appearances. The tests sample the rendered background of forms and lists to verify the expected appearance. They also check that the Navidrome and Lidarr address prompts reach 4.5:1 contrast in both appearances. Screenshots stay in the local test report.

Use `testPlayerTransitionAndReturn` to inspect the mini-player in motion. Check the long title with speed on the artist line, a swipe back at the queue boundary, opening the sheet, changing tracks and dragging the sheet back to its source. During horizontal swipes only the text moves. Check that the two lines stay visible through the track change.

Use `testFastSwipes` for quick releases over the text and artwork. In `testShortCaptionSwipe` check that the one-letter title and artist stay visible during the held drag and on return. Inspect the last frames before the song changes. The text should stay at the held position without jumping farther right. Repeat with Reduce Motion to check that changing songs still works while the text stays still.

Use `testPlayerHeadingSizes` to compare a two-line title and artist with a one-line pair. The seek bar, Next and speed controls should stay within one point of their starting positions.

In `testFavoriteSong`, check that the retry arrow beside the title becomes a filled heart. Removing the song from favorites should leave an outline. Add it again and check that the next song shows its own status.

Use `testMiniPlayerRateAndMissingArtwork` to compare a long artist at 1.10× and normal speed. The artist should truncate before the speed, and the title and transport should keep the same space. Check that the disc placeholder on Nights gives way to the correct cover on Radio.

Use `testQueueBoundary` to check Next on the last song, then swipe back one song and try Next again. In `testBufferingNotice`, the player should keep the new song and artist above the seek bar while a delayed status appears between the time labels. The Rust test `cargo test --locked -p music-core buffering_notice` checks the actual delay.

In `testRestoring`, check that Diagnostics is reachable before the saved connection fails and that both sign-in methods return afterward. Use `testCachedPlaylistWhileRefreshing`, `testPlaylistChooserRefresh` and `testScrolledPlaylistError` to check that cached playlists remain browsable, selections stay in the same place and a failed edit stays visible above the player.

Inspect a recording of `testCollectionReturn` and `testAlbumAndReturn`. Watch the outgoing playlist on Back, the outgoing album when its artist is tapped in Discover and the album during an interactive edge swipe. Check that the rows and cover remain visible and that returning to a tab reuses its cached art immediately.

The repository's Swift host tests exercise the Rust session, source clock and audio render interface separately. Test Bluetooth, lock-screen controls and Feather signing on an actual iPhone.
