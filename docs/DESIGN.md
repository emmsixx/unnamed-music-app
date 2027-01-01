# Interface guidelines

## Overview

Desktop uses Material 3 Expressive in GPUI. iPhone uses native SwiftUI controls. Both open on recently added albums and search. Keep playback available while browsing, editing playlists or checking requests.

## Colors

- **Desktop.** Follow the system appearance unless Settings overrides it. The theme defaults to the icon’s red (`#d12442`). Only the player and its popups can use cover colors. Fall back to the theme when art is missing or the listener turns cover colors off.
- Pair each [container with its foreground](../apps/desktop/src/material/color.rs). Maintain 4.5:1 text contrast across themes and covers. Separate surfaces by tone. Reserve shadows for popups and the snackbar.
- **iPhone.** Use high-contrast system red. Show field prompts at 62% label opacity, 80% with Increase Contrast. Use full strength for entered text.

## Typography

Desktop uses [Google Sans Flex](../apps/desktop/src/material/type_scale.rs), tabular digits for speed and time, and Material Symbols Rounded. [Rebuild the four faces](../scripts/cut-fonts.py) when changing fonts. Keep licenses with the assets.

Use Dynamic Type on iPhone. At accessibility sizes, let titles wrap, move duration below the artist and show both sign-in methods inline.

## Layout

### Desktop

Follow [layout.rs](../apps/desktop/src/layout.rs). Keep Library, Playlists, Queue, Discover, Requests, Settings and Diagnostics visible in the rail. Mark the current page with a filled icon and bold label. Cap the queue badge at 999+.

| Area | Size and placement |
| --- | --- |
| Window | Open at 1190 × 800 px, minimum 850 × 640 px. Leave 12 px around the pane and player. |
| Rail | 96 px collapsed, 220 px expanded. Expand by default at window widths of 1200 px or more. |
| Content | Pad the sides by 24 px and the top by 20 px. Keep title, Refresh and search in one 56 px row above the scrolling content. |
| Grid | Covers at least 160 px wide, 16 px apart. Five columns at launch, four at minimum width. |
| Album or playlist | When content is at least 860 px wide, reserve 30% (264–340 px) for the cover and actions. Otherwise place a 152 px cover above the songs. |
| Song rows | 54 px on albums, 62 px with a 44 px cover elsewhere. Leave 2 px between rows. Give album names a column when the list is at least 720 px wide. |
| Requests | 72 px rows with 56 px covers. Allow 122 px for rows with recovery advice. |
| Settings | One column up to 720 px. Move the control below its description when less than 260 px remains for text. |
| Player | 120 px high. Equal side columns each take 23% of the bar (220–300 px). |

Use 28 px corners on the pane, player and dialogs. Covers use 16 px in the grid, 28 px beside songs and 8 px in rows. Grouped rows use 4 px inside corners and 16 px outside. Round all four corners on selection.

### iPhone

Give Library, Playlists, Discover, Requests and Settings separate navigation stacks. Keep search in the navigation bar. Disable input on the departing collection but retain its rows and cover through dismissal.

Use an adaptive grid of 144–280 pt covers with 16 pt column gaps and 20 pt row gaps. Raise the minimum to 264 pt at accessibility sizes. Center the collection cover above Play, capped at 236 pt in portrait or 144 pt in compact height.

## Components

### Shared behavior

- **Sign-in.** Give Password and API key equal space. Mask secrets and clear them on method changes. Show progress during restore and keep Diagnostics available. On failure, offer retry and a fresh form. Keep manual entries visible while connecting.
- **Library.** Reserve a square for artwork as it loads. Mark the playing song with a waveform. Page album and song results separately. A trailing + means there may be more. Put Retry where Load more was.
- **Playlists.** Separate song actions from the play target. Confirm removal by title and position. Keep read-only playlists playable. During refresh, leave rows in place, show progress in the toolbar and wait for permissions before enabling edits. Keep failed edits and Refresh visible above the player.
- **Requests.** Explain external lookups before listing artists. Use one Lidarr editor from Settings, Discover and Requests. Confirm the album and artist. Distinguish waiting for release, downloading, importing and waiting for Navidrome. Offer playback only when Navidrome resolves the songs.
- **Player.** Keep Previous available to restart the song. Disable Next at the queue boundary. Preview seeks during a drag and discard the preview if the song changes. Show Buffering only after 500 ms on the same timeline. Clear it on pause or recovery.
- **Favorites.** Fill the heart for a confirmed favorite. Keep its place with a progress indicator during reads and saves. Show a refresh arrow when the status is unknown.
- **Speed.** Use a 0.50×–2.00× slider in 0.01× steps. Show two decimals in the editor. Select a preset only on an exact match. Both apps offer 0.75×, 1× and 1.5×. Desktop also offers 1.25×.
- **Feedback.** Label icon buttons for assistive technology. Show selection with a symbol or shape as well as color. Place failures beside the affected content with a recovery action. Filtering Diagnostics changes the list only. Copy and Share include the full log.

### Desktop controls

Put the title, artist and favorite button on the left, transport above seek in the center, and speed, sleep timer and app volume on the right. With an empty queue, hide the favorite button and disable transport and seek. Leave the other controls available.

- Use [Material buttons](../apps/desktop/src/material) at 32, 40 or 56 px. Pressed pills square off. Fill Shuffle, Repeat and the timer when active. Fill the speed button whenever speed differs from 1×. Show the timer’s stop time in its tooltip.
- Open speed and timer [popups](../apps/desktop/src/popup.rs) 8 px above their button. Focus the main control. Escape or an outside press closes the popup and restores focus. Consume that press. Slower and Faster step to the next multiple of 0.05×.
- Use GPUI sliders. Volume runs from 0 to 100% and shows its value on drag or focus. Flatten the seek wave while paused or scrubbing. Cancel a seek on Escape or focus loss.
- In Settings, describe the current choice in one line. Use switches for on/off, connected buttons for two to four choices and radio rows for devices. Mark the selected theme color with a check.
- Use [spatial springs](../apps/desktop/src/material/motion.rs) for movement and fades for color and opacity. Carry a cover between its tile and collection. Disable input on the departing page. Animate rows on arrival only. Reduced motion keeps fades. Stop the seek wave when the window is inactive or hidden.

Show a 3 px focus outline after keyboard input. Reveal a row before focusing it. Arrow keys, Home and End work from song actions too. Enter activates the focused target. Return focus to the source row after leaving a collection or playlist chooser.

Offer the same item menu on right-click and Shift + F10. Keep the existing buttons visible. Target the displayed occurrence and dismiss stale menus. Return focus to the player after leaving a chooser or album opened from Now Playing.

Space toggles playback after a click and activates a button reached by keyboard. Leave text fields and dialogs alone. Only volume keys repeat. See [desktop shortcuts](listening.md#desktop-shortcuts).

### iPhone controls

Use grouped forms. Keep status above account actions and Sign Out last. Give targets at least 44 pt of height. Use track numbers on albums and 48 pt covers elsewhere. Overlay the waveform without shifting titles. Menus, long presses and swipes share commands. Full swipes never commit edits.

Use the system tab accessory from iOS 26.1 and a safe-area bar on older versions. Keep a 30 pt cover (28 pt inline) and separate Play and Next targets. Give the title its own line. Show changed speed beside the artist and truncate the artist first.

- Swipe left for Next or right for the previous track. Move only the caption, up to 64 pt, keeping short text visible. Check the final angle, distance and track before sending one command on release. Expose available skips to VoiceOver. With Reduce Motion keep everything still.
- Tap the cover or title to open Now Playing. Share the decoded cover and return to the same bar across song changes. Use the system zoom from iOS 18 and a standard sheet on iOS 17 or with Reduce Motion.
- In [Now Playing](../apps/ios/Music/Player.swift), cap artwork at 360 pt. Place it beside the controls in landscape from 520 pt wide. Stack at accessibility sizes. Put the heart beside the song title. Reserve two lines each for title and artist at standard sizes so controls stay put.
- Open speed in a sheet and the timer in a menu. Open the queue at the current occurrence, then allow free scrolling. Use system volume.
