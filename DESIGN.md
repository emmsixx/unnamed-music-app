---
name: Unnamed Music App
description: Native music library and player for desktop and iPhone.
colors:
  primary: "#d32741"
  primary-hover: "#df3149"
  primary-active: "#b62238"
  primary-foreground: "#ffffff"
  mark: "#da3247"
  accent: "#ff6975"
  ground: "#151618"
  panel: "#1e1f22"
  active: "#333438"
  nav-hover: "#292a2e"
  text: "#f6f6f7"
  muted: "#b3b4bc"
  line: "#303137"
  sleeve: "#28292e"
  disc: "#777880"
  field: "#1d1d1f"
  field-border: "#2f2f2f"
  button-label: "#fafafa"
  selector: "#26272b"
  selector-active: "#212121"
  notice: "#40252b"
  notice-text: "#ffced1"
typography:
  heading: { fontFamily: ".SystemUIFont", fontSize: "1.5rem", fontWeight: 700 }
  section: { fontFamily: ".SystemUIFont", fontSize: "1.25rem", fontWeight: 600 }
  artist: { fontFamily: ".SystemUIFont", fontSize: "1.125rem", fontWeight: 400 }
  playing: { fontFamily: ".SystemUIFont", fontSize: "0.875rem", fontWeight: 600 }
  title: { fontFamily: ".SystemUIFont", fontSize: "0.875rem", fontWeight: 500 }
  body: { fontFamily: ".SystemUIFont", fontSize: "0.875rem", fontWeight: 400 }
  clock: { fontFamily: ".SystemUIFont", fontSize: "0.75rem", fontWeight: 400 }
rounded:
  md: "6px"
  lg: "8px"
spacing:
  tight: "4px"
  control: "8px"
  row: "12px"
  section: "16px"
  column-gap: "18px"
  row-gap: "20px"
  group: "24px"
  margin: "28px"
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.primary-foreground}"
    height: "32px"
    rounded: "{rounded.md}"
  button-primary-hover: { backgroundColor: "{colors.primary-hover}" }
  button-primary-active: { backgroundColor: "{colors.primary-active}" }
  button-default:
    backgroundColor: "{colors.field}"
    textColor: "{colors.button-label}"
    height: "32px"
    rounded: "{rounded.md}"
    padding: "0 10px"
  button-ghost: { textColor: "{colors.button-label}", rounded: "{rounded.md}" }
  button-mode-selected:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.ground}"
    height: "24px"
    rounded: "{rounded.md}"
  sign-in-method:
    backgroundColor: "{colors.selector}"
    rounded: "{rounded.lg}"
    padding: "{spacing.tight}"
  sign-in-method-selected: { backgroundColor: "{colors.selector-active}" }
  search-field:
    backgroundColor: "{colors.field}"
    textColor: "{colors.text}"
    height: "32px"
    rounded: "{rounded.md}"
  navigation-selected:
    backgroundColor: "{colors.active}"
    typography: "{typography.title}"
    height: "38px"
    rounded: "{rounded.md}"
    padding: "0 12px"
  album-placeholder: { backgroundColor: "{colors.sleeve}", textColor: "{colors.disc}" }
  track-current: { typography: "{typography.title}", textColor: "{colors.accent}", height: "56px" }
  player: { backgroundColor: "{colors.panel}", padding: "12px 20px" }
  notice:
    backgroundColor: "{colors.notice}"
    textColor: "{colors.notice-text}"
    rounded: "{rounded.md}"
    padding: "8px 12px"
---

# Design System: Unnamed Music App

## Overview

**Jewel case and red spine**

The listener’s album covers give the library its color. Search sits above Recently added. Each square cover has two short lines beneath it so the title and artist remain legible against any artwork.

Playback stays within reach while the listener browses. Desktop keeps a full player below the scrolling content. On iPhone, the mini player opens a sheet with transport, speed and queue.

**Key characteristics**

- Square Navidrome artwork with a disc placeholder.
- Equal space for Password and API key.
- Visible selection for the current track, playback modes and exact speed presets.

## Colors

The tokens above describe the GPUI dark theme. SwiftUI uses system red, semantic foregrounds and system fills that adapt to appearance.

### Primary

**Action red** carries white labels on Connect, Play album and the main play or pause button. The UM mark has its own red. **Coral** picks out the album artist, slider fill, current track, speed value and selected modes.

**The Playback Selection Rule.** A selected desktop mode keeps its coral fill and charcoal label when the pointer moves away. The current track pairs a waveform with a coral title.

### Neutral

Charcoal separates the library from the lighter rail and player. Paper white carries titles and cool gray carries artists, durations and supporting text. The field and default button tokens give their rendered colors over charcoal. A dismissible error uses pale pink on dark burgundy.

## Typography

GPUI resolves the platform font at a 16px root. Bold 24px headings identify pages and albums. The Lidarr settings heading uses 20px semibold and the album artist uses 18px regular. At 14px, use medium for titles, regular for metadata and semibold for the player title and rate. Each 12px clock has a fixed 38px column.

SwiftUI uses Dynamic Type. Pair a bold title2 with headline and subheadline in the library. Song titles use body and may wrap to two lines. Use monospaced digits for time and speed.

## Layout

- **Desktop** opens at 1190 × 800px with an 850 × 640px minimum. Center the 388px sign-in column. Once connected, reserve 188px for navigation and inset the scroll area by 28px. Search spans 316–530px.
- **Album grid** reserves 4px beyond the page insets. Fit as many 150px covers as possible with 18px horizontal gaps, then distribute spare width evenly and round down. Leave 20px between rows. That gives five 174px covers at the opening width and three 188px covers at the minimum.
- **iPhone** uses Library, Playlists, Discover, Requests and Settings tabs. The adaptive grid fits 144–280pt covers with 16pt column gaps and 20pt row gaps. Accessibility sizes raise the minimum to 264pt.

## Elevation & Depth

Album covers sit directly on charcoal without shadows. A 1px line separates track rows and marks the player’s top edge. Let platform controls and dialogs handle their own elevation. SwiftUI uses regular material behind the mini player and error notice.

## Shapes

Crop covers to fill a square. On desktop, use 5% of the width for the corner radius, clamped to 4–10px. On iPhone, clip to continuous 8pt corners. Desktop controls and focused rows use 6px corners. The sign-in selector uses 8px.

## Components

- **Sign-in** shows the server first and a check beside the selected desktop method. iPhone uses a segmented picker. Changing methods clears the secret. Mask credentials and disable Connect while connecting.
- **Navigation and search** keep the current desktop destination visible with a lighter row and coral icon. Keyboard focus adds coral text to the highlighted row. Submit search with Enter or Search. Clearing the query restores Recently added.
- **Album tiles** turn the title coral on desktop hover and add a filled background on keyboard focus. Album detail pairs a 178px cover with actions on desktop. iPhone stacks them below a cover up to 262pt wide.
- **iPhone playlists** center a square cover, title and song count over a compact red Play button. Center the play symbol and text together on both playlists and albums.
- **Track rows** are 56px tall on desktop. Separate Add to queue from the play target and omit it inside the queue. On iPhone, use a 44pt minimum height for the play target. Playlist, queue and search rows pair a 48pt cover with the title and artist. Overlay the current waveform on the cover to keep titles aligned. Album rows keep track numbers.
- **Desktop player** uses equal 220px side columns and 24px gaps to keep transport centered above seek. The left column includes a 52px cover. The right stacks speed presets, the rate slider and a separate volume row. With no track, disable transport and seek while keeping volume available.
- **Desktop volume** pairs a speaker button with a 0–100% slider and a fixed-width percentage. The speaker switches to a crossed icon at zero. Leave space between the thumb at full volume and the percentage.
- **iPhone player** shows a 44pt cover above the tabs when a track is current. Expand to a sheet with artwork up to 300pt wide. Give transport buttons at least 44 × 44pt and tint active modes.
- **Speed** runs from 0.50× to 2.00× in 0.01× steps. Pitch follows speed. Select HT at 0.75×, 1× at 1.00× and DT at 1.50×. Intermediate values leave every preset unselected. The full player always shows two decimals.
- **Requests** confirm one album and artist before sending to Lidarr. Show Searching, Downloading, Importing and Waiting for Navidrome as distinct states. Offer Retry when attention is needed and Open album when Navidrome resolves the album.

## Do's and Don'ts

### Do

- **Do** keep the selected mode visible without hover and expose its state to assistive technology.
- **Do** preserve the cover’s square footprint while artwork is unavailable.

### Don't

- **Don't** offer playback for an album that is still awaiting Navidrome indexing.
- **Don't** show a preset as selected when the slider is between presets.
