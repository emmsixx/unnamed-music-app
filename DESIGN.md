---
name: Unnamed Music App
description: A native music library that keeps the current song recognizable from its cover, title and waveform.
colors:
  primary: "#d12442"
  primary-hover: "#df2545"
  primary-active: "#b31c36"
  primary-foreground: "#ffffff"
  accent: "#ff717e"
  tint: "#39242c"
  tint-hover: "#492b34"
  ground: "#131316"
  rail: "#19191e"
  panel: "#1d1d23"
  hover: "#25252c"
  active: "#34343e"
  text: "#f7f7f9"
  muted: "#acaeb9"
  line: "#303036"
  field-border: "#393941"
  sleeve: "#28282f"
  slider-track: "#494952"
  notice: "#40252b"
  notice-text: "#ffced1"
typography:
  heading: { fontFamily: ".SystemUIFont", fontSize: "27px", fontWeight: 700, lineHeight: "36px" }
  section: { fontFamily: ".SystemUIFont", fontSize: "20px", fontWeight: 600 }
  artist: { fontFamily: ".SystemUIFont", fontSize: "16px", fontWeight: 400 }
  playing: { fontFamily: ".SystemUIFont", fontSize: "15px", fontWeight: 600, lineHeight: "20px" }
  title: { fontFamily: ".SystemUIFont", fontSize: "14px", fontWeight: 600, lineHeight: "20px" }
  body: { fontFamily: ".SystemUIFont", fontSize: "14px", fontWeight: 400 }
  supporting: { fontFamily: ".SystemUIFont", fontSize: "13px", fontWeight: 400, lineHeight: "19px" }
  rate: { fontFamily: ".SystemUIFont", fontSize: "13px", fontWeight: 600 }
  clock: { fontFamily: ".SystemUIFont", fontSize: "12px", fontWeight: 400 }
rounded:
  md: "6px"
  lg: "8px"
  row: "9px"
  selector: "11px"
  search: "12px"
  capsule: "20px"
spacing:
  tight: "4px"
  control: "8px"
  row: "12px"
  section: "16px"
  column-gap: "22px"
  row-gap: "24px"
  margin: "32px"
  compact-margin: "20px"
components:
  button-primary: { backgroundColor: "{colors.primary}", textColor: "{colors.primary-foreground}", rounded: "{rounded.lg}", height: "44px" }
  button-primary-hover: { backgroundColor: "{colors.primary-hover}" }
  button-primary-active: { backgroundColor: "{colors.primary-active}" }
  button-play-collection: { backgroundColor: "{colors.primary}", textColor: "{colors.primary-foreground}", rounded: "{rounded.capsule}", height: "38px", padding: "0 16px" }
  button-default: { backgroundColor: "{colors.hover}", textColor: "{colors.text}", rounded: "{rounded.lg}", height: "32px" }
  button-ghost: { textColor: "{colors.muted}", rounded: "{rounded.lg}", size: "32px" }
  button-transport: { backgroundColor: "{colors.text}", textColor: "{colors.ground}", size: "44px", rounded: "50%" }
  button-mode-selected: { backgroundColor: "{colors.accent}", textColor: "{colors.ground}", height: "24px", rounded: "{rounded.md}" }
  sign-in-method: { backgroundColor: "{colors.panel}", rounded: "{rounded.selector}", padding: "{spacing.tight}" }
  sign-in-method-selected: { backgroundColor: "{colors.active}", textColor: "{colors.text}", height: "34px" }
  search-field: { backgroundColor: "{colors.hover}", textColor: "{colors.text}", rounded: "{rounded.search}", height: "38px", width: "378px" }
  navigation-selected: { backgroundColor: "{colors.tint}", textColor: "{colors.accent}", height: "41px", rounded: "{rounded.row}", padding: "0 12px" }
  album-placeholder: { backgroundColor: "{colors.sleeve}" }
  track-current: { backgroundColor: "{colors.tint}", textColor: "{colors.accent}", rounded: "{rounded.row}", height: "62px" }
  track-current-album: { backgroundColor: "{colors.tint}", textColor: "{colors.accent}", rounded: "{rounded.row}", height: "50px" }
  player: { backgroundColor: "{colors.panel}", height: "108px", padding: "0 24px" }
  player-compact: { padding: "0 17px" }
  notice: { backgroundColor: "{colors.notice}", textColor: "{colors.notice-text}", rounded: "{rounded.md}", padding: "8px 12px" }
---

# Design System: Unnamed Music App

## Overview

**Jewel case and red spine**

A red sleeve and a grooved record welcome the listener at sign-in. Inside the library, the listener’s own covers supply the color. Two short lines below each square keep the album and artist legible even against busy artwork.

Follow a song from the shelf to a playlist and the player by its cover and waveform. The desktop player stays below the scrolling library. On iPhone, the mini-player follows the system tab bar and opens Now Playing in a sheet.

**Key characteristics**

- A square space for every cover, including missing artwork.
- A waveform and a highlighted title for the current song.
- Equal room for Password and API key.
- A visible selection for each active mode and exact speed preset.
- Native iPhone forms, independent tab navigation and a player that follows the system tab bar.

## Colors

The tokens describe the dark GPUI desktop theme. On iPhone use system red with semantic foregrounds and fills that adapt to appearance.

### Primary

- **Action red** carries white labels on Connect, Create playlist and collection Play buttons. It brightens on hover and deepens on press.
- **Coral** marks the waveform, active navigation, album artist in detail, keyboard focus, speed and seek. Pair coral text with the dark rose tint on selected rows.

**The Playback Selection Rule.** Keep selected desktop modes coral with a charcoal label after the pointer leaves. Pair the current song’s highlighted title with a waveform so color is only one cue.

### Neutral

- **Charcoal** steps up from library to rail to player. Use a lighter fill for inputs and hovered rows.
- **Paper white** carries titles, the main Play circle and volume fill. **Cool gray** carries metadata, durations and secondary icons.
- **Pale pink on burgundy** keeps errors distinct from playback states. Let messages wrap and reserve space for Dismiss or Refresh.

## Typography

Use the GPUI system family with Inter preferred when installed on Linux. Keep the default 16px root and native tracking.

### Hierarchy

- **Headings** use 27px bold on 36px lines for pages and collections. Use 20px semibold for sections and 16px regular for the album artist.
- **Titles** use 14px semibold above 13px supporting text. The player title grows to 15px in wider windows. Body text is 14px regular.
- **Numbers** use 13px semibold for speed and 12px clocks in fixed 43px columns. Use the platform monospace face for diagnostic timestamps.
- **iPhone** uses Dynamic Type. Pair a bold title2 with medium body and secondary subheadline in the library. Allow two lines for song titles and remove the limit at accessibility sizes. Move duration below the subtitle at those sizes. Use monospaced digits for time and speed.

## Layout

Desktop opens at 1190 × 800px with an 850 × 640px minimum. Keep Recently added, Refresh and search on one line above the scrolling grid. Search can shrink to 270px. The player spans the whole window.

| Desktop measurement | 1000px wide and up | Below 1000px |
| --- | ---: | ---: |
| Rail / content inset per side | 214 / 32px | 190 / 20px |
| Gap between covers / rows | 22 / 24px | 16 / 24px |
| Album / playlist detail cover | 186 / 156px | 154 / 120px |
| Player cover / gap between columns | 64 / 28px | 54 / 16px |

The **album grid** fills the width left after the rail and both insets. Fit as many 172px squares as possible with the column gaps, then share spare width equally. Keep fractional widths. The opening window fits four 211.5px covers and the minimum fits three 196px covers.

Use **content width** for three other layout decisions. At 720px, the playlist creation form fits beside the heading. Keep it below when adding a song. At 760px, move album names from the artist line into a separate column. Below 780px, split diagnostic dates and times onto two lines.

On **iPhone**, order tabs Library, Playlists, Discover, Requests, Settings. Use a navigation stack per tab with a large title at the root and inline titles on details. Keep search in the navigation bar. Fit 144–280pt covers in an adaptive grid with 16pt column gaps and 20pt row gaps. Raise the minimum to 264pt at accessibility sizes. Show song results in a plain system list.

## Elevation & Depth

Grid covers and song rows sit directly on the desktop surface. In album detail, a soft shadow separates the sleeve from the record behind it. Show 39% of the sleeve width as exposed vinyl. Hold the sleeve and record in place while the image loads. A 1px line marks the player’s top edge. Leave dialogs and popovers to platform controls. SwiftUI supplies the tab accessory background. Use system bar material for the fallback player and error notice.

## Shapes

Crop artwork to fill its square. Clamp desktop corner radii to 5–12px at 6.5% of cover width. Center the grooved record at 76% of the square when artwork is missing or fails to load. Use continuous 8pt corners and the optical disc symbol on iPhone.

Desktop controls start at 8px corners. Use 9px for rows and sign-in fields, 12px for search and a capsule for collection Play. Keep the main Play control circular.

### Illustrated assets

The original app icon pairs an ivory waveform with a charcoal record in a coral sleeve. Edit the vector in `assets/icon.svg`. Run `scripts/render-icons.sh` to rasterize each Windows size directly into `assets/icon.ico` and the opaque 1024px square in the iOS AppIcon asset. Leave masking to iOS. The desktop illustrations in `apps/desktop/assets` are local vectors. A 112px record with a 40px coral symbol at its center accompanies empty lists.

## Components

### Sign-in and navigation

**Sign-in** gives the red sleeve 46% of the window and centers a scrollable form up to 384px wide in the rest. Lead with Server address on first use. After a failed restore, put Retry saved sign-in and Sign out above the empty fields. Keep saved credentials out of the form. Check the selected desktop method and use a segmented picker on iPhone. Mask the secret and clear it on method changes. Focus the first missing field on submit. Disable Connect while connecting. Disabled desktop primary actions use muted text, a line border and the hover surface.

**iPhone sign-in and Settings** use grouped forms. Center the sleeve and app name above the Navidrome address. Leave the sleeve out in compact height. Show both sign-in methods inline at accessibility sizes. Keep Diagnostics in the sign-in toolbar and Settings. Show server status before account actions. Settings, Discover and Requests push the same Lidarr form. Use the system back gesture to return to the starting screen.

**Request history** shows a Retry notice on both Discover and Requests when local records are unavailable. Keep the search results and links to albums in the library. Hide submission actions and the empty history message until the history loads.

**Saved connections** can be retried from the screen where the listener needs them. Show Retry Lidarr in Discover and Requests during a failed restore. Keep the library usable. Confirm credential removal, using pale pink on burgundy for the destructive desktop action.

**Navigation** puts Playlists and Queue directly after Library on desktop, with Settings and Diagnostics at the bottom. Use a coral outline for keyboard focus. Ctrl+F or Cmd+F focuses the current search or filter. Submit search with Enter or Search. Clearing the query restores Recently added. Escape cancels a drag or closes the innermost active control before navigating back.

Use arrow keys to browse album covers, songs, playlists, Discover results and Requests. Home and End reach the first and last available items. Tab still reaches each song action. Return focus to the originating row when leaving a collection or the playlist chooser. Keep the active entry visible on shuffle. During ordinary playback, let the listener scroll away without pulling the queue back.

**Diagnostics** keeps refresh beside the heading, search at the right and the event count beside Copy log. Show the newest events first. Use a right-aligned value with units and a muted monospaced UTC timestamp. At 780px of desktop content width, give the service its own column. Below that width, put it beneath the event name. On iPhone, keep the event name and value above the service and UTC timestamp. Stack each pair independently when space runs out. Filtering changes the visible rows. Copy and Share keep the complete log.

### Albums, songs and playlists

**Search results** keep separate album and song counts. A trailing + marks a full page that may have more results. Center Load more below the last row. Keep a failed page’s Retry control there. After keyboard activation, focus the first new row and leave the other list in place.

**Album tiles** turn the title coral on hover and add a filled background on keyboard focus. Inset the caption by 6px on both sides and below the artist. Truncate each line separately and offer the full text in a tooltip. Mark the current album with a waveform at the lower left.

**Desktop songs** use 50px rows on albums, replacing the track number with a waveform for the current song. Reserve 52px for the disc and track on multi-disc albums (1–01). In search, playlists and the queue, use 62px rows and overlay the waveform on a darkened 42px cover. Give the duration 52px and each action 32px, separate from the title. Playlist summaries use 56px covers in 78px rows.

**iPhone collections** center the cover, title and metadata above a compact red Play capsule. Keep the symbol and label centered together. Limit collection art to 236pt in portrait and 144pt in compact height. Move the title into the navigation bar when it scrolls out of view. Show the playlist song count. Give song play targets at least 44pt of height. Keep album track numbers and use 48pt covers in search, playlists and the queue. Overlay the current waveform to preserve title alignment.

**Song actions** sit outside the play target, in a separate menu on iPhone. Offer the same menu on long press. Swipe actions reveal shortcuts and never execute on a full swipe. Omit Add to queue inside the queue. Keep read-only playlists playable. Confirm removal by position and title so repeated songs remain distinguishable. Keep New Playlist in the toolbar and name it in a focused form.

### Playback

**Desktop player** centers a 44px Play or Pause circle above seek. Each side takes 21.3% of the window, clamped to 200–274px. Cap the center at 700px. With no song, dim transport and disable seek while keeping speed and volume available.

**Sliders** use 4px rails inside 24px targets, with a 10px white thumb and a coral keyboard focus ring. Extend each hit target 6px beyond both ends of the rail so the full thumb accepts clicks at the limits. Stack presets, speed and app volume at right. Give each value 51px. Pair the 0–100% volume slider with a speaker that changes to Unmute at zero.

The **iPhone mini-player** uses the system tab accessory on iOS 26.1 and later. Use a 38pt cover when expanded and a 32pt cover inline. Show only the cover, title and transport inline. On older systems, inset the player above the tab bar. Over translucent material use a medium-weight artist line at 80% of the primary foreground and a bold speed value in the primary foreground.

Tap the artwork or song text to open the player. Swipe left for the next track or right for the previous track, even midway through a song. Change at most one track on release. Let the artwork and text follow the drag unless Reduce Motion is on. Keep Play or Pause and Next stationary and separately tappable. Offer Previous track and Next track as VoiceOver actions.

**iPhone player sheet** shows artwork up to 360pt wide, a leading title and artist, elapsed and remaining time and centered transport. In landscape at 520pt wide or more, position the artwork beside the controls. Stack them at accessibility text sizes and in portrait. Give transport buttons at least 44 × 44pt and tint active modes. Open speed in an adjustable sheet. Push the queue as a list positioned at the current occurrence, then let the listener scroll freely. Use system volume. On both platforms, preview elapsed time during a drag and commit one seek on release. Discard the preview if the track changes.

**Speed** ranges from 0.50× to 2.00× in 0.01× steps. Pitch follows speed. Select HT at 0.75×, 1× at 1.00× and DT at 1.50×. Show two decimals in the full player. The mini-player shows speed only away from 1.00×.

### Requests

**Requests** name one album and artist before confirmation. Distinguish Searching, Waiting for release, Downloading, Importing and Waiting for Navidrome. Use the clock for a monitored album awaiting a release. Offer Retry when attention is needed and Open album when Navidrome resolves the album.

Desktop results and requests use a 52px cover in a 78px row. Allow 122px for a row with recovery advice. Give each row one focus target. Highlight the title on slate when the row has focus. Focus the bordered Request album or Retry button directly when available.

## Do's and Don'ts

### Do

- **Do** keep the cover’s square footprint while artwork loads.
- **Do** expose the current selection and label icon buttons for assistive technology.
- **Do** preserve the queue and playback position during playlist edits.

### Don't

- **Don't** highlight a preset when speed falls between presets.
- **Don't** offer playback for music awaiting Navidrome indexing.
