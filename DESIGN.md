---
name: Unnamed Music App
description: Material 3 Expressive for the GPUI desktop player and native SwiftUI controls on iPhone.
colors:
  primary: "#6641b6"
  on-primary: "#ffffff"
  primary-container: "#eaddff"
  on-primary-container: "#4d289c"
  secondary-container: "#e4dbf6"
  on-secondary-container: "#443b58"
  surface: "#fffbff"
  container: "#f1edfa"
  high: "#eae5f3"
  on-surface: "#1d1a23"
  on-surface-variant: "#494551"
  outline: "#797481"
  outline-variant: "#cbc5d4"
  error-container: "#ffdad6"
  on-error-container: "#8c1d18"
  dark-primary: "#cfbaff"
  dark-on-primary: "#381182"
  dark-primary-container: "#502c9b"
  dark-on-primary-container: "#eaddff"
  dark-secondary-container: "#4b415f"
  dark-on-secondary-container: "#eadfff"
  dark-surface: "#1d1b23"
  dark-container: "#131119"
  dark-high: "#2c2934"
  dark-on-surface: "#e9e4ee"
  dark-on-surface-variant: "#ccc5d4"
  dark-outline: "#958e9f"
  dark-outline-variant: "#4b4654"
  dark-error-container: "#8c1d18"
  dark-on-error-container: "#ffdad6"
typography:
  heading: { fontFamily: "Google Sans Flex", fontSize: "32px", fontWeight: 600, lineHeight: "40px" }
  empty: { fontFamily: "Google Sans Flex", fontSize: "24px", fontWeight: 500, lineHeight: "32px" }
  section: { fontFamily: "Google Sans Flex", fontSize: "22px", fontWeight: 500, lineHeight: "28px" }
  brand: { fontFamily: "Google Sans Flex", fontSize: "18px", fontWeight: 500 }
  title: { fontFamily: "Google Sans Flex", fontSize: "16px", fontWeight: 500, lineHeight: "24px" }
  playing: { fontFamily: "Google Sans Flex", fontSize: "16px", fontWeight: 500, lineHeight: "20px" }
  artist: { fontFamily: "Google Sans Flex", fontSize: "16px", fontWeight: 400 }
  body: { fontFamily: "Google Sans Flex", fontSize: "14px", fontWeight: 400, lineHeight: "20px" }
  label: { fontFamily: "Google Sans Flex", fontSize: "14px", fontWeight: 500 }
  rail: { fontFamily: "Google Sans Flex", fontSize: "12px", fontWeight: 500, lineHeight: "16px" }
  clock: { fontFamily: "Google Sans Flex", fontSize: "12px", fontWeight: 400, fontFeature: "tnum" }
  badge: { fontFamily: "Google Sans Flex", fontSize: "11px", fontWeight: 500, lineHeight: "16px" }
rounded:
  joint: "6px"
  field: "8px"
  status: "12px"
  row: "16px"
  control: "20px"
  tile: "22px"
  action: "24px"
  pane: "28px"
  sign-in: "36px"
spacing:
  joint: "2px"
  tight: "4px"
  control: "8px"
  inset: "12px"
  section: "16px"
  column-gap: "20px"
  row-gap: "24px"
  margin: "32px"
components:
  button-primary: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", rounded: "{rounded.control}", height: "40px", padding: "0 16px" }
  button-connect: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", rounded: "{rounded.action}", height: "48px" }
  button-play-collection: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", rounded: "{rounded.action}", height: "48px", padding: "0 20px" }
  button-default: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.control}", height: "40px", padding: "0 16px" }
  button-danger: { backgroundColor: "{colors.error-container}", textColor: "{colors.on-error-container}" }
  button-ghost: { textColor: "{colors.on-surface-variant}", rounded: "{rounded.control}", size: "40px" }
  button-transport: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", width: "88px", height: "56px", rounded: "{rounded.pane}" }
  button-transport-playing: { rounded: "{rounded.row}" }
  button-transport-pressed: { rounded: "{rounded.status}" }
  button-speed: { textColor: "{colors.on-surface-variant}", rounded: "{rounded.control}", height: "36px", padding: "0 12px" }
  speed-popover: { backgroundColor: "{colors.high}", textColor: "{colors.on-surface}", rounded: "{rounded.action}", width: "360px", padding: "12px" }
  theme-selected: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.control}", height: "40px", padding: "0 12px" }
  sign-in-method: { backgroundColor: "{colors.high}", textColor: "{colors.on-surface-variant}", height: "40px" }
  sign-in-method-selected: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", rounded: "{rounded.control}", height: "40px" }
  field: { backgroundColor: "{colors.surface}", textColor: "{colors.on-surface}", rounded: "{rounded.field}", height: "48px" }
  search-field: { backgroundColor: "{colors.high}", textColor: "{colors.on-surface}", rounded: "{rounded.pane}", height: "56px", width: "480px" }
  navigation-selected: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.pane}", height: "56px", padding: "0 16px" }
  navigation-indicator: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.row}", width: "56px", height: "32px" }
  album-placeholder: { backgroundColor: "{colors.primary-container}", textColor: "{colors.on-primary-container}" }
  album-tile: { rounded: "{rounded.tile}", typography: "{typography.title}" }
  track-current: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.row}", height: "72px" }
  track-current-album: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.row}", height: "56px" }
  player: { backgroundColor: "{colors.container}", height: "120px", padding: "0 24px" }
  player-compact: { padding: "0 17px" }
  seek: { backgroundColor: "{colors.secondary-container}", height: "16px" }
  request-status: { backgroundColor: "{colors.high}", textColor: "{colors.on-surface}", rounded: "{rounded.status}", padding: "8px 12px" }
  notice: { backgroundColor: "{colors.error-container}", textColor: "{colors.on-error-container}", rounded: "{rounded.row}", padding: "8px 12px" }
  confirmation: { backgroundColor: "{colors.high}", textColor: "{colors.on-surface}", rounded: "{rounded.pane}", width: "464px", padding: "24px" }
---

# Design System: Unnamed Music App

## Overview

**One continuous listening space**

The desktop app uses Material 3 Expressive. A violet turntable welcomes the listener at sign-in. In the library, a rounded pane frames the listener’s own covers. The navigation rail and player share the surrounding surface in both system appearances.

The equalizer marks the current album and song. Play changes shape in place while the listener browses. On iPhone, the mini-player follows the system tab bar and opens Now Playing in a sheet.

**Key characteristics**

- Square artwork with a stable footprint while images load.
- A labeled rail, persistent search above the library and centered transport.
- Equal space for Password and API key.
- A compact speed readout above volume, with precise adjustments in a popover.
- Native iPhone forms, independent tab navigation and a player that follows the system tab bar.

## Colors

The desktop follows system appearance at launch and as it changes. The tokens above describe the default Violet palette. Blue, Teal, Amber and Rose supply the same roles in `apps/desktop/src/style/palettes.rs`. Use the matching light or dark scheme throughout, including text, icons, selection and focus indicators. Keep error colors consistent across palettes.

### Primary and secondary

- **Primary** fills the main action, active slider track and handle. Use the matching on-primary color for labels. The primary container holds artwork placeholders, empty states and focused album tiles.
- **Secondary container** marks the current song, active navigation, enabled shuffle and repeat, tonal actions, the selected theme and the remaining seek and volume tracks. Pair it with on-secondary-container text and symbols. In the speed popover, use outline-variant for the remaining track against the high surface.

**The Playback Selection Rule.** Keep the current song’s equalizer and row fill visible after the pointer leaves. Give keyboard focus its own outline so browsing keeps the playing song recognizable.

### Neutral and error

- **Surface** carries the main pane and outlined fields. **Container** backs the rail, player and Settings service rows. **High** fills search, inactive segments, status labels, popovers and confirmations.
- **On-surface** carries titles. **On-surface-variant** carries metadata, clocks and secondary symbols. Use outline for field edges and outline-variant for table rules.
- **Error container** pairs with on-error-container for notices and destructive confirmations. Use an icon and text to distinguish errors from selection.

### iPhone

On iPhone use the higher-contrast system red for text, icons and selection. For buttons with white labels keep the darker light-appearance red in both appearances.

On plain and grouped iPhone backgrounds, use the system label at 62% opacity for field prompts, supporting text and form hints. Raise it to 80% with Increase Contrast. Use the full label color for entered values. Check for at least 4.5:1 contrast in both appearances. Leave disabled states to the system.

## Typography

Desktop bundles three static Google Sans Flex faces at weight and optical size pairs of 400/14, 500/16 and 600/28. See [desktop assets](apps/desktop/assets/README.md) for the font sources and licenses.

### Hierarchy

- **Headings** use semibold for the page and collection name. Clamp collection names to two lines and offer the full name on hover. Use medium for empty states, section titles and the app name.
- **Titles** use medium above regular metadata. Truncate each line separately. Use the tighter playing style beside the player cover, dropping to 14px below 1000px window width.
- **Numbers** use tabular digits for durations, player clocks, levels, UTC timestamps and diagnostic values. Keep clocks in 43px columns and levels in 51px columns.
- **iPhone** uses Dynamic Type. Pair a bold title2 with medium body and secondary subheadline in the library. Allow two lines for song titles and remove the limit at accessibility sizes. Move duration below the subtitle at those sizes. Use monospaced digits for time and speed.

## Layout

Desktop opens at 1190 × 800px with an 850 × 640px minimum. All desktop measurements use logical pixels. Inset the pane 12px at the top and right. Leave 24px above and below the library toolbar. Keep Recently added, Refresh and search on one line above the scrolling grid.

| Desktop window width | Below 1000px | 1000–1279px | 1280px and up |
| --- | ---: | ---: | ---: |
| Rail width | 96px | 96px | 232px |
| Pane margin per side | 24px | 24px | 32px |
| Grid column gap | 16px | 16px | 20px |
| Player cover slot | 64px | 80px | 80px |
| Player side padding / column gap | 17 / 16px | 24 / 28px | 24 / 28px |

**Album grid.** Subtract the rail, right inset and both pane margins from the window width. Fit as many 172px tiles as possible with the column gap and divide spare space evenly. Keep fractional widths. Inside each tile, reserve a 2px focus border on every side. At 850px the grid fits three columns, at 1190px five and at 1440px six. Each row advances by the tile width plus 52px for the caption and 24px between rows.

**Album and playlist detail.** With at least 912px of pane content and 784px of window height, place the artwork and metadata beside the songs. Allow 34% of content width for the left column, clamped to 328–400px and capped at window height minus 456px. Separate the columns by 32px and scroll them independently. In smaller spaces place the artwork beside the metadata above the list. Use a 160px cover with the compact rail and 192px with the wide rail.

On **iPhone**, order tabs Library, Playlists, Discover, Requests, Settings. Use a navigation stack per tab with a large title at the root and inline titles on details. Keep search in the navigation bar. Fit 144–280pt covers in an adaptive grid with 16pt column gaps and 20pt row gaps. Raise the minimum to 264pt at accessibility sizes. Show song results in a plain system list.

## Elevation & Depth

The desktop pane, album covers and lists use tonal separation without shadows. Keep the rail and player continuous around the lighter main pane. Draw a 1px divider under table headings and diagnostic rows. Center confirmations with the native dialog shadow over a 32% black scrim. Use a borderless high surface, plain title and description, a quiet Cancel and a clearly labeled action.

SwiftUI supplies the tab accessory background. Use system bar material for the fallback player and error notice. The iPhone Now Playing cover casts a black shadow 8pt down with a 14pt radius, at 20% opacity while playing and 10% while paused.

## Shapes

Crop artwork to fill a square. On desktop, round covers to 8px below 64px wide, 16px from 64px to under 120px and 20px thereafter. Center the Album symbol at half the cover width when artwork is missing or unreadable. Use continuous 8pt corners and the optical disc symbol on iPhone.

Use 36px corners on the desktop sign-in panel and 28px on the main pane. Keep joined controls 2px apart. Unselected segments have 6px inner corners and rounded outer ends. The selected segment becomes a full capsule.

### Illustrated assets

Desktop uses Material Symbols Rounded from `apps/desktop/assets/symbols`. Use filled symbols for Play, Pause, Previous, Next and selected destinations. The scalloped equalizer mark is 40px wide. Empty states center a 44px symbol inside a 96px scalloped shape. Keep the pink and peach accents in the turntable illustration.

The desktop icon comes from `apps/desktop/assets/icon.svg`. The iPhone icon keeps the ivory waveform, record and coral sleeve in `assets/icon.svg`. Run `scripts/render-icons.sh` to rebuild `assets/icon.ico` and the opaque 1024px iPhone image. Leave masking to iOS.

## Components

### Desktop controls

**Actions.** Use filled buttons for Connect, Create playlist and Play. Use tonal buttons for supporting actions and ghost buttons for Back and standalone icons. Give icon buttons tooltips and accessible names. Regular actions tighten to 8px corners when pressed. Use 8% state layers on hover and 12% on press. Blend on-primary over primary, on-error-container over destructive fills and on-surface over tonal actions. Preserve selection on hover. Disable unavailable actions.

**Focus and inputs.** Reserve a 2px primary outline on navigation, tiles, list targets and slider handles. Use a primary caret and a 24% primary text selection. Keep labels above outlined fields. Library and Discover search use a clearable high surface with a leading Search button and shrink to 320px. Ctrl+F or Cmd+F focuses the current search or filter. Enter submits search. Clearing the library query restores Recently added.

### Desktop motion

An album cover connects its tile to its track list. When a fully visible tile opens, move the same artwork into the detail header. On Back, return it to its place in the grid. A quick reversal starts where the cover is on screen. Clip its travel to the browsing pane. Let the listener navigate or play immediately.

Use the [Material 3 Expressive springs](https://github.com/androidx/androidx/blob/androidx-main/compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/tokens/ExpressiveMotionTokens.kt) with unit mass.

| Spring | Stiffness | Damping ratio | Use |
| --- | ---: | ---: | --- |
| Fast spatial | 800 | 0.6 | Play shape, symbol and player cover |
| Default spatial | 380 | 0.8 | Rail indicator, pane, song caption and speed popover |
| Slow spatial | 200 | 0.8 | Album cover between grid and detail |
| Default effects | 1600 | 1 | Opacity, current song tint, theme color and popover dismissal |

Bring the new pane in by 16px vertically when switching rail destinations. Move 32px horizontally into a collection or playlist chooser and reverse direction on Back. Finish within 320ms. Keep scrolling, artwork loads, search results and ordinary list refreshes still. Blend palette changes from the visible colors and switch light and dark appearances immediately.

With system motion reduced, show each destination and state directly. Keep the player cover full size and the progress track straight. Preserve focus, pressed states, selection, position and the current song marker.

### Sign-in and navigation

**Restoring a saved connection** keeps Diagnostics in reach. Center the mark and connection status on desktop. On iPhone show the system progress indicator with the sleeve where it fits. Keep the sign-in form visible during a manual attempt.

**Desktop sign-in.** Center a panel up to 1080 × 680px. Reserve 46% for the mark, turntable and Diagnostics. Center a scrollable form up to 400px wide in the remaining space. Lead with Server address. After failed restoration show Retry saved sign-in and Sign out above empty fields. Check the selected method. Clear and mask the secret on method changes. Focus the first missing field on submit. Disable the controls during connection.

**Desktop navigation.** Put Library, Playlists, Queue, Discover and Requests at the top, Settings and Diagnostics at the bottom. Compact destinations stack a 24px symbol above the name in a 60px target. Cap the compact queue badge at 99+. Wide destinations place the icon beside the label and show the full count. Slide one indicator behind the fixed targets. It measures 56 × 32px in the compact rail and 208 × 56px in the wide rail.

Use arrow keys, Home and End to browse lists, including from a song’s action buttons. Tab reaches each song action. Enter activates the focused target. Restore focus to the originating row when leaving detail or the playlist chooser. Escape cancels a seek or closes the innermost active control before navigating back.

**Desktop Settings.** Center a scrolling column up to 760px wide. Put Theme color first. Give each named option a 24px swatch in a 40px button. Show a check on the selected swatch and a tonal fill around its label. Apply the choice immediately and remember it on this computer. If saving fails, show a retry instruction below the choices. Group server status and account actions in separate rows with 48px icon circles. Below 720px window height reduce vertical padding to 8px and spacing to 10px. Confirm credential removal.

**iPhone sign-in and Settings** use grouped forms. On first use, center the sleeve and app name above the Navidrome address. Leave the sleeve out in compact height. When a saved sign-in fails, move the title to the navigation bar and lead with the recovery actions so the fresh sign-in form stays in reach. Use a segmented picker for the two sign-in methods and show both inline at accessibility sizes. Keep saved credentials out of the form. Mask the secret and clear it on method changes. Focus the first missing field on submit. Disable Connect while connecting. Keep Diagnostics in the sign-in toolbar and Settings. Show server status before account actions. Settings, Discover and Requests push the same Lidarr form. Use the system back gesture to return to the starting screen.

### Albums, songs and playlists

**Search results.** When both sections have matches, show Albums and Songs as joined controls with separate counts. A trailing + indicates another page may be available. Center Load more below the final row. Show Retry there on failure. After keyboard activation focus the first new row and keep the other section in place.

**Desktop tiles.** Leave 8px above the title and 4px at each side of both lines. Show the full title and artist on hover. Tint the tile on hover and use the primary container on keyboard focus. Place a 36px equalizer badge 8px from the current cover’s lower left edges.

**Desktop songs.** Use 56px album rows. Replace the current track number with an 18px equalizer. Reserve 52px for multi-disc numbers such as 1–01. In search, playlists and the queue use 72px rows, 48px covers and a white 24px equalizer over dark violet on the current cover. At 760px of list width give Album its own column at 26% up to 370px. Otherwise put it beside the artist. Reserve 52px for time and 40px per action outside the play target.

**Desktop playlists.** Use 56px covers in 80px rows. Place the creation form beside the heading at 720px of content width, below it at smaller widths and always below when adding a song. Show a lock for read-only destinations in the chooser. After a successful edit show Playlist saved above the player for three seconds.

**iPhone collections** center the cover, title and metadata above a compact red Play capsule. Keep the symbol and label centered together. Limit collection art to 236pt in portrait and 144pt in compact height. Move the title into the navigation bar when it scrolls out of view. Show the playlist song count. Give song play targets at least 44pt of height. Keep album track numbers and use 48pt covers in search, playlists and the queue. Overlay the current waveform to preserve title alignment. On albums, size the waveform column to the track number at the current text size. Keep the outgoing rows and cover in place during Back and artist navigation. Reuse cached art on the first frame, including a smaller preview while a larger image loads. Show a disc for missing or unreadable art.

**Song actions** sit outside the play target, in a separate menu on iPhone. Offer the same menu on long press. Swipe actions reveal shortcuts and never execute on a full swipe. Omit Add to queue inside the queue. Keep read-only playlists playable. Confirm removal by position and title so repeated songs remain distinguishable. On iPhone keep New Playlist in the toolbar and name it in a focused form.

**Playlist refresh** keeps progress in the existing heading or toolbar. A cached playlist stays playable while the index refreshes. In Add to Playlist, enable editable rows in place after the response. Keep errors and Refresh above the player, including after scrolling to the last song.

### Playback

**Desktop player.** Keep the 120px player below the scrolling pane. Give the song and levels equal columns at 21.3% of window width, clamped to 200–274px. Center transport and seek in up to 700px between them. Show the full song and artist on hover. With no song disable transport and seek while keeping speed and volume available.

**Desktop transport.** Keep Play and Pause in the same 88 × 56px target. Split the Play triangle into two Pause bars as the corner radius changes from 28px to 16px. Use 12px while pressed. Scale the cover from 90% when paused to full size while playing. When the song changes, slide the caption in by 24px in the direction of the queue change. Keep the artwork slot and controls fixed. Space controls 8px apart. Use 48px Previous and Next buttons and 44px Shuffle and Repeat buttons. Keep enabled modes filled and use the Repeat One symbol for a single track.

**Queue boundaries.** Disable Next when the queue has no following song. Keep Previous available to restart the current song. Preserve the artist through short waits and show Buffering… only after 500ms on the same timeline. Clear it as soon as audio resumes.

**Desktop sliders.** Split the track at a 4px vertical handle in a 12px gap. Use a 16px rail, 44px handle and 48px target for seek. Use an 8px rail, 24px handle and 32px target for speed and volume. Extend the targets 12px past both ends. Show a 4px stop dot below 95%. Disable seek when the duration is unknown. Escape or loss of window focus cancels even the first press.

**Elapsed time.** While playing in the foreground, move a wave across the played portion of the seek bar. Advance one 32px wavelength every 1.2 seconds, capped at 30 frames per second. Return to a straight fill when paused, buffering, seeking or in the background. Only the playback clock and the listener move the handle.

**Desktop speed.** Show a gauge and the rate with two decimals in a 36px button above volume. Use on-surface-variant at normal speed and primary at other rates. Expand a 360px popover from its lower right corner, 8px above the button and aligned to the right edge. Give the surface 24px corners and a soft shadow. Keep the controls in place as they appear. Place Reset beside the title. Flank the 32px value with 40px buttons that change speed by 0.01×. Disable Reset at normal speed and the corresponding step button at either limit. Align seven numeric shortcuts under the slider at 0.25× intervals. Focus the slider on open. Escape restores keyboard focus and an outside click dismisses the popover.

**Desktop volume and queue.** Keep the 0–100% app volume directly accessible. Change the speaker at 50% and switch to Unmute at zero. Center the queue on the current occurrence on entry and after shuffle. During ordinary playback follow the song only while the previous occurrence was visible.

The **iPhone mini-player** uses the system tab accessory on iOS 26.1 and later. Center a 30pt cover in the 48pt accessory with a 16pt leading inset. Leave 8pt on either side of the text and 8pt after the two 44pt transport targets. Give the bold caption title the entire first line. Pair the artist at 88% of the primary foreground with a full-strength monospaced nonstandard speed on the second line. Let a long artist truncate first. Keep a single title at XXX Large and accessibility sizes. Inline, use 12pt and 6pt outer insets, a 28pt cover, title and transport. On older systems use a bar above the tabs with 16pt and 12pt outer insets.

Swipe left for the next track or right for the previous track, even midway through a song. Only the text follows the finger. Clip it between the fixed cover and transport. Follow the initial horizontal direction with gentle resistance. Use the shorter line to limit travel toward the cover, excluding the speed. Allow up to 64pt of travel for longer captions. Keep single letters visible. Recheck the angle on release. Settle back over 200ms on cancellation or at a queue boundary. Keep a single caption visible throughout the swipe and release. Discard the swipe if the displayed occurrence changes. Limit dimming to 20% across both phases. Bring a different song’s text in from the opposite direction over 220ms. Keep the same caption on restart. Change the cover in place over 160ms. Change at most one track on release. Give Play or Pause and Next separate tap targets. Offer VoiceOver actions for the available track changes.

Tap the artwork or song text to open Now Playing. On iOS 18 and later use the system zoom transition from the tapped bar. Keep that origin through track changes and interactive dismissal. Share the decoded cover throughout the transition. Use the standard sheet on iOS 17 and with Reduce Motion. With Reduce Motion, hold the text and artwork still during swipes and change songs on release.

**iPhone player sheet** shows artwork up to 360pt wide, a leading title and artist, elapsed and remaining time and centered transport. When paused, scale the cover to 90% over 350ms. Keep it full size with Reduce Motion. At standard text sizes reserve two lines each for the title and artist. Center them vertically as one group without an empty line between them. Keep the seek bar and controls in place when either wraps. In landscape at 520pt wide or more, position the artwork beside the controls. Stack them at accessibility text sizes and in portrait. Give transport buttons at least 44 × 44pt and tint active modes. Open speed in an adjustable sheet. Push the queue as a list positioned at the current occurrence, then let the listener scroll freely. Use system volume. On both platforms, preview elapsed time during a drag and commit one seek on release. Discard the preview if the track changes.

**Speed** ranges from 0.50× to 2.00× in 0.01× steps. Pitch follows speed. On iPhone select HT at 0.75×, 1× at 1.00× and DT at 1.50×. Show two decimals in the full player. The mini-player shows speed only away from 1.00×.

### Requests

**Discover** explains which searches and artist selections leave the device before the artist list. On iPhone keep that note in the scrolling content above the first suggestion and name Lidarr only when connected. Offer Retry Lidarr in Discover and Requests after a failed restore. Keep the library usable. Confirm credential removal on both platforms.

**Request history** shows a Retry notice on both Discover and Requests when local records are unavailable. Keep the search results and links to albums in the library. Hide submission actions and the empty history message until the history loads.

**Requests** name one album and artist before confirmation. Distinguish Searching, Waiting for release, Downloading, Importing and Waiting for Navidrome. Use the clock for a monitored album awaiting a release. Offer Retry when attention is needed and Open album when Navidrome resolves the album.

**Desktop results and requests.** Use 56px covers in 80px rows. Allow 136px for up to three lines of recovery advice. Pair each pending stage with a 20px primary symbol on a high surface. Give each row one focus target. Focus Request album or Retry directly when available.

### Diagnostics

Keep Refresh beside the desktop heading, the filter at the right and the event count beside Copy log. Use a 40px header and 48px event rows. Below 780px of available content width split the UTC date and time, stack the service under the event and use 56px rows. Show newest first and right-align values with units. Keep Copied visible for two seconds.

On iPhone, keep the event name and value above the service and monospaced UTC timestamp. Stack each pair independently when space runs out. Filtering changes the visible rows. Copy and Share keep the complete log.

## Do's and Don'ts

### Do

- **Do** keep the cover’s square footprint while artwork loads.
- **Do** expose the current selection and label icon buttons for assistive technology.
- **Do** preserve the queue and playback position during playlist edits.

### Don't

- **Don't** show speed adjustment controls in the desktop player while the popover is closed.
- **Don't** offer playback for music awaiting Navidrome indexing.
