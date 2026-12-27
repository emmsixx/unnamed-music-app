---
name: Unnamed Music App
description: A Material 3 desktop player colored by the record it plays, and its native iPhone companion.
colors:
  primary: "#8f4a4d"
  on-primary: "#ffffff"
  primary-container: "#ffdada"
  on-primary-container: "#733337"
  secondary: "#765657"
  on-secondary: "#ffffff"
  secondary-container: "#ffdada"
  on-secondary-container: "#5d3f40"
  tertiary: "#76592f"
  error: "#ba1a1a"
  error-container: "#ffdad6"
  on-error-container: "#93000a"
  surface: "#fff8f7"
  surface-container-low: "#fff0f0"
  surface-container: "#fceae9"
  surface-container-high: "#f6e4e4"
  surface-container-highest: "#f0dede"
  on-surface: "#221919"
  on-surface-variant: "#524343"
  outline-variant: "#d7c1c1"
  inverse-surface: "#382e2e"
  inverse-on-surface: "#ffedec"
  primary-dark: "#ffb3b5"
  on-primary-dark: "#561d22"
  primary-container-dark: "#733337"
  on-primary-container-dark: "#ffdada"
  secondary-dark: "#e6bdbd"
  on-secondary-dark: "#44292a"
  secondary-container-dark: "#5d3f40"
  on-secondary-container-dark: "#ffdada"
  tertiary-dark: "#e6c18d"
  error-dark: "#ffb4ab"
  error-container-dark: "#93000a"
  on-error-container-dark: "#ffdad6"
  surface-dark: "#1a1111"
  surface-container-low-dark: "#221919"
  surface-container-dark: "#271d1d"
  surface-container-high-dark: "#322828"
  surface-container-highest-dark: "#3d3232"
  on-surface-dark: "#f0dede"
  on-surface-variant-dark: "#d7c1c1"
  outline-variant-dark: "#524343"
  inverse-surface-dark: "#f0dede"
  inverse-on-surface-dark: "#382e2e"
typography:
  display-small: { fontFamily: "Google Sans Flex 32pt", fontSize: "36px", fontWeight: 500, lineHeight: "44px" }
  headline-medium: { fontFamily: "Google Sans Flex 32pt", fontSize: "28px", fontWeight: 500, lineHeight: "36px" }
  headline-small: { fontFamily: "Google Sans Flex 32pt", fontSize: "24px", fontWeight: 500, lineHeight: "32px" }
  title-large: { fontFamily: "Google Sans Flex 32pt", fontSize: "22px", fontWeight: 500, lineHeight: "28px" }
  title-medium: { fontFamily: "Google Sans Flex", fontSize: "16px", fontWeight: 500, lineHeight: "24px" }
  title-small: { fontFamily: "Google Sans Flex", fontSize: "14px", fontWeight: 500, lineHeight: "20px" }
  body-large: { fontFamily: "Google Sans Flex", fontSize: "16px", fontWeight: 400, lineHeight: "24px" }
  body-medium: { fontFamily: "Google Sans Flex", fontSize: "14px", fontWeight: 400, lineHeight: "20px" }
  body-small: { fontFamily: "Google Sans Flex", fontSize: "12px", fontWeight: 400, lineHeight: "16px" }
  label-large: { fontFamily: "Google Sans Flex", fontSize: "14px", fontWeight: 500, lineHeight: "20px" }
  label-medium: { fontFamily: "Google Sans Flex", fontSize: "12px", fontWeight: 500, lineHeight: "16px" }
  label-small: { fontFamily: "Google Sans Flex", fontSize: "11px", fontWeight: 500, lineHeight: "16px" }
rounded:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "28px"
  full: "999px"
spacing:
  segment: "2px"
  xs: "4px"
  sm: "8px"
  edge: "12px"
  md: "16px"
  margin: "24px"
components:
  button-filled: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", typography: "{typography.label-large}", rounded: "{rounded.full}", height: "40px", padding: "0 16px" }
  button-filled-prominent: { backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", typography: "{typography.title-medium}", rounded: "{rounded.full}", height: "56px", padding: "0 24px" }
  button-tonal: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.full}", height: "40px" }
  button-outlined: { textColor: "{colors.on-surface-variant}", rounded: "{rounded.full}", height: "40px" }
  button-text: { textColor: "{colors.primary}", rounded: "{rounded.full}", height: "40px" }
  button-icon: { textColor: "{colors.on-surface-variant}", rounded: "{rounded.full}", size: "40px" }
  button-pressed: { rounded: "{rounded.sm}" }
  segment-selected: { backgroundColor: "{colors.secondary}", textColor: "{colors.on-secondary}", rounded: "{rounded.full}", height: "40px" }
  rail-item: { textColor: "{colors.on-surface-variant}", typography: "{typography.label-medium}", height: "64px", width: "96px" }
  rail-item-selected: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.full}", height: "32px", width: "56px" }
  rail-item-expanded: { typography: "{typography.label-large}", rounded: "{rounded.full}", height: "56px", width: "196px" }
  search-bar: { backgroundColor: "{colors.surface-container-high}", textColor: "{colors.on-surface}", typography: "{typography.body-large}", rounded: "{rounded.full}", height: "56px", width: "400px" }
  text-field: { backgroundColor: "{colors.surface-container-highest}", textColor: "{colors.on-surface}", typography: "{typography.body-large}", rounded: "{rounded.lg}", height: "56px", padding: "0 16px" }
  list-item: { backgroundColor: "{colors.surface-container-low}", textColor: "{colors.on-surface}", typography: "{typography.body-large}", rounded: "{rounded.xs}" }
  list-item-selected: { backgroundColor: "{colors.secondary-container}", textColor: "{colors.on-secondary-container}", rounded: "{rounded.lg}" }
  content-pane: { backgroundColor: "{colors.surface}", rounded: "{rounded.xl}", padding: "20px 24px" }
  player: { backgroundColor: "{colors.primary-container}", textColor: "{colors.on-primary-container}", rounded: "{rounded.xl}", height: "120px", padding: "0 24px" }
  popup: { backgroundColor: "{colors.surface-container-high}", textColor: "{colors.on-surface}", rounded: "{rounded.xl}", padding: "20px", width: "320px" }
  dialog: { backgroundColor: "{colors.surface-container-high}", textColor: "{colors.on-surface}", rounded: "{rounded.xl}", padding: "24px", width: "400px" }
  banner: { backgroundColor: "{colors.error-container}", textColor: "{colors.on-error-container}", rounded: "{rounded.lg}", height: "56px" }
  snackbar: { backgroundColor: "{colors.inverse-surface}", textColor: "{colors.inverse-on-surface}", rounded: "{rounded.xs}", height: "48px" }
  tooltip: { backgroundColor: "{colors.inverse-surface}", textColor: "{colors.inverse-on-surface}", typography: "{typography.body-small}", rounded: "{rounded.xs}" }
---

# Design System: Unnamed Music App

The desktop app follows [Material 3](https://m3.material.io) with its expressive update. The iPhone app follows the platform and keeps its own rules. Every section says which one it describes. The tokens above are the desktop app's.

## Overview

**Creative North Star: "The record colors the room it plays in"**

On desktop, one surface belongs to the music. The player takes its colors from the cover that is playing and changes with it. Everything else stays in one quiet Material scheme that the listener picks, so playback is always the thing that stands out. Covers do the rest of the work.

Shape and motion carry the personality. Buttons are pills that square off under the pointer. Play turns into a rounded square while music plays. The played part of the seek bar is a wave that travels while music plays and settles flat on pause. A cover flies from the library into the page it opens. Missing covers, empty pages and waits use shapes from the Material library in place of illustrations.

On iPhone, follow a song from the library to a playlist and the player by its cover and waveform. The mini-player follows the system tab bar and opens Now Playing in a sheet.

**Key characteristics**

- One player colored by its cover, above a scheme from the listener’s theme color for light and dark.
- Google Sans Flex, with rounded terminals from 22px up.
- Tonal containers in place of lines and shadows.
- A waveform and a full container for the current song, so color is never the only cue.
- Equal room for Password and API key.
- Native iPhone forms, independent tab navigation and a player that follows the system tab bar.

## Colors

### Desktop

`apps/desktop/src/material/color.rs` builds every scheme from one source color with the TonalSpot variant. Use roles in views, never raw colors. Follow the system's light or dark appearance, and switch live when it changes, unless the listener picked one in Settings.

- **Theme scheme.** The source is the theme color from Settings. The default is the red of the app icon (`#d12442`), and the tokens above show it. The others are orange, yellow, green, teal, blue, purple, pink and gray. TonalSpot keeps the hue and sets the lightness, so every choice reads the same. Gray uses the Neutral variant. Primary marks the main action of a page, links and the current field. Secondary container marks selection in the rail, lists and groups.
- **Player scheme.** The source is the best-scoring color of the playing cover. A gray cover gets a monochrome scheme. A cover that is missing uses the theme scheme. With nothing playing the player rests on surface container highest. The listener can give it the theme scheme for every song instead.
- **Surfaces.** Surface container is the window ground, behind the rail. Surface is the content pane. Surface container low holds list items, high holds the search bar and dialogs, highest holds text fields and empty artwork.
- **Error.** Error container holds failures beside the content they belong to. Never use it for a destructive choice in a dialog.

**The Two Schemes Rule.** At most two schemes share the window, the theme's and the playing cover's. The cover's colors stay inside the player and the popups it opens.

**The Role Pair Rule.** Text and symbols use the "on" role of the container beneath them. Every pair keeps at least 4.5:1 in both appearances, for any cover and every theme color. A test holds this.

State layers put the content color over its container at 8% for hover and 10% for press. Hover fades in, and a press spreads from the pointer to the edges of the control. Disabled content sits at 38% on a 10% container.

### iPhone

Use the higher-contrast system red for text, icons and selection. For buttons with white labels keep the darker light-appearance red in both appearances.

On plain and grouped iPhone backgrounds, use the system label at 62% opacity for field prompts, supporting text and form hints. Raise it to 80% with Increase Contrast. Use the full label color for entered values. Check for at least 4.5:1 contrast in both appearances. Leave disabled states to the system.

## Typography

### Desktop

**Google Sans Flex** covers the whole Material type scale. GPUI matches separate faces by weight, so `scripts/cut-fonts.py` cuts the variable font into four static files, embedded in the binary. Text sizes use regular, medium and bold. Sizes from 22px use one medium face cut at the 32pt optical size with fully rounded terminals.

- **Display small** opens sign-in. **Headline medium** names a page. **Headline small** names a collection beside its songs and a dialog.
- **Title large** heads a section or an empty page. **Title medium** names the playing song, the album artist and a prominent button.
- **Body large** is for list titles and field text. **Body medium** is for supporting text. **Body small** is for field labels and tooltips.
- **Label large** is for buttons. **Label medium** is for the rail and the clocks. **Label small** is for badges.

Use the bold face for the selected rail label only. Give times, counts and speed tabular digits so they hold still. GPUI has no letter spacing, so leave the scale's tracking out.

### iPhone

Use Dynamic Type. Pair a bold title2 with medium body and secondary subheadline in the library. Allow two lines for song titles and remove the limit at accessibility sizes. Move duration below the subtitle at those sizes. Use monospaced digits for time and speed.

## Layout

### Desktop

Open at 1190 × 800px with a minimum of 850 × 640px. The rail stands on the window ground at the left. The content pane fills the rest and the player spans the bottom, with 12px around both. `apps/desktop/src/layout.rs` holds the measurements.

| Desktop measurement | Value |
| --- | ---: |
| Rail, collapsed / expanded | 96 / 220px |
| Rail opens expanded by default | from 1200px |
| Pane padding | 20px top, 24px sides |
| Player height / side columns | 120px / 23% of the bar, 220–300px |
| Gap between covers | 16px |
| Cover beside its songs | 30% of the pane, 264–340px |

The **album grid** fits as many covers of at least 160px as the pane allows and shares the rest equally. The opening window shows five columns and the minimum shows four. Tiles extend 8px past the cover for hover and focus.

An **album or playlist** splits into two panes from 860px of content width, with the cover, title and actions beside the songs. Below that the cover sits above the list at 152px. Where a list is 720px or wider, album names get a column of their own. Below 780px, split diagnostic dates and times onto two lines.

Keep the title, Refresh and search of a page on one 56px line above the scrolling content. Let lists run to the edge of the pane and leave blank space after the last row. The scrollbar takes the pane's margin.

### iPhone

Order tabs Library, Playlists, Discover, Requests, Settings. Use a navigation stack per tab with a large title at the root and inline titles on details. Keep search in the navigation bar. Fit 144–280pt covers in an adaptive grid with 16pt column gaps and 20pt row gaps. Raise the minimum to 264pt at accessibility sizes. Show song results in a plain system list.

## Elevation & Depth

Desktop is flat. Tone separates surfaces and nothing has a border except an outlined button. The snackbar and the player's popups carry a small shadow because they float over scrolling rows. Dialogs dim the window with a 32% scrim.

On iPhone, SwiftUI supplies the tab accessory background. Use system bar material for the fallback player and error notice.

## Shapes

### Desktop

Buttons, the search bar, the rail indicator and badges are fully round. The content pane, the player and dialogs use 28px corners. Text fields, banners and the outer corners of a list use 16px. Covers use 16px in the grid, 28px beside songs and 8px in rows.

**The Segment Rule.** Items that belong together sit 2px apart with 4px corners between them and 16px corners at the ends. The current item takes 16px all round.

**The Shape Change Rule.** A pressed button squares to 8px, or 12px at the 56px size. A selected segment turns fully round. Play is a pill at rest and a 16px square while playing.

`material/shapes.rs` draws the Material shapes. The nine-sided cookie stands in for missing artwork and backs the symbol on empty pages. Sign-in overlaps a cookie, a sun, a pill and a clover. The waiting indicator morphs through seven shapes.

Artists are round, so a suggestion in Discover never looks like one more album to play.

### iPhone

Crop artwork to fill its square. Use continuous 8pt corners and the optical disc symbol.

### Illustrated assets

The original app icon pairs an ivory waveform with a charcoal record in a coral sleeve. Edit the vector in `assets/icon.svg`. Run `scripts/render-icons.sh` to rasterize each Windows size directly into `assets/icon.ico` and the opaque 1024px square in the iOS AppIcon asset. Leave masking to iOS.

Desktop symbols are Material Symbols Rounded, stored in `apps/desktop/assets/symbols` under Apache 2.0. The font files carry the SIL Open Font License. Keep both license files beside them.

## Components

### Desktop controls

`apps/desktop/src/material` owns every component. GPUI keeps activation, focus and accessibility.

- **Buttons** come at 32, 40 and 56px. Use one filled button per page for its main action, tonal for the next one, outlined for a choice that ends something and text in dialogs. Each icon button names itself in a tooltip, which stays away once the button is pressed.
- **Connected groups** hold one choice among a few, such as the sign-in method and result type.
- **Transport** is a standard button group. The pressed button grows by 15% and its neighbors give up the room, so the group stays put. Shuffle and Repeat fill when on.
- **Sliders** split at a 4px handle with a 6px gap on both sides. The handle narrows to 2px while it is held or focused. Volume uses a 12px track and speed a 16px one. Volume shows its value in a bubble above the handle while it is held or focused. The seek bar uses a 4px track with a 3px wave on the played part, one crest every 40px.
- **Popups** sit 8px above the button that opened them, on surface container high with 28px corners. They grow out of the button and shrink back into it. The button squares off while its popup is open. Focus starts on the main control and returns to the button. Escape or a press anywhere outside closes the popup, and that press does nothing else.
- **Theme swatches** are 40px circles in each theme’s own primary. The chosen one turns into a cookie with a check, so color is never the only cue. Arrow keys move the choice.
- **Text fields** keep a small label above the value. A secret has a Show button. Search bars hold their submit button in front and Clear behind.
- **Focus** is a 3px secondary outline, 2px clear of the control. Rows draw it inside. Show it only after keyboard input.
- **Dialogs** state the action in the title, the consequence below it and name the confirming button after the action.
- **Tooltips and the snackbar** use the inverse surface. The snackbar confirms a finished playlist edit. Failures use a banner with their recovery action and stay until resolved.

### Motion

Whatever moves on desktop uses a Material spatial spring and may pass its target a little. Color and opacity ease and never overshoot.

- **Springs.** Corners, widths and handles use the fast one (damping 0.6, stiffness 800). Pages, rows, popups and the rail use the default one (0.8, 380). A cover crossing the window uses the slow one (0.8, 200).
- **Fades** take 130ms for hover and press and 220ms for everything else. A new theme color, or a switch between light and dark, crossfades the whole window over 320ms. The player takes 450ms to reach a new cover's colors.
- **Between destinations** the old page fades out first. The new one rises 20px as it fades in. The outgoing page takes no input.
- **Opening a collection** carries its cover from the tile or row to the page, and back again on return. Without a cover on screen to start from, the page slides 56px sideways.
- **Rows and tiles** follow each other in, 28ms apart, when their page opens or their results arrive. After the fifteenth they come together. Rows scrolled into view later are already at rest. A cover fades in once it is decoded.
- **Song changes** follow the direction through the queue. The old title is gone before the new one is legible. Within an album the cover stays still.
- **The wheel** glides a list to its next stop without passing it. Trackpads, the scrollbar and the keyboard move it directly.
- **The wave** advances one crest every 1.8 seconds at 20 frames a second, which is as smooth as its pace needs. It stands still in a window that is hidden or behind another one.
- **Waits** show the shape indicator at 30 frames a second.

**The Stillness Rule.** With reduced motion on, nothing slides, grows, flies or flows. The fades stay, so a change can still be seen happening. The system decides unless the listener picks Full or Reduced in Settings. Read the setting again when the listener returns to the window.

### Sign-in and navigation

**Desktop sign-in** gives the shapes 42% of the window on primary container, with the app's name above and Diagnostics below. The form sits beside it, up to 400px wide. Lead with Server address on first use. After a failed restore, put Retry saved sign-in and Sign out above the empty fields. Keep saved credentials out of the form. Mask the secret and clear it on method changes. Focus the first missing field on submit. While connecting, disable the form and show the waiting indicator in the button.

**Restoring a saved connection** keeps Diagnostics in reach. Center the connection status on desktop. On iPhone show the system progress indicator with the sleeve where it fits. Keep the sign-in form visible during a manual attempt.

**iPhone sign-in and Settings** use grouped forms and a segmented picker for the sign-in method. On first use, center the sleeve and app name above the Navidrome address. Leave the sleeve out in compact height. When a saved sign-in fails, move the title to the navigation bar and lead with the recovery actions so the fresh sign-in form stays in reach. Show both sign-in methods inline at accessibility sizes. Keep Diagnostics in the sign-in toolbar and Settings. Show server status before account actions. Settings, Discover and Requests push the same Lidarr form. Use the system back gesture to return to the starting screen.

**Desktop Settings** is one column, up to 720px wide. Title-large names each section: Appearance, Playback, Servers, Storage, Keyboard shortcuts and About. Rows are segments on surface container with 16px at the sides and 12px above and below. A row holds a plain 24px symbol, a title-medium name, one line that says what the current choice does, and its control at the right. When the text would get less than 260px, the control moves below it. Two to four choices use a connected group. Under Streaming quality, Volume leveling offers Off, Song and Album. Start on Off and keep the controls in place as the description changes. On or off uses a switch. Place System media controls above Keep the computer awake. It starts on and stays available while paused. A list that depends on the machine, such as output devices, opens in place as radio rows. Buttons never get a tonal circle around their row's symbol.

**The switch** is a 52 × 32px track. Its handle grows from 16 to 24px and gains a check when on. **Radio rows** are 48px high with a 20px ring, and the chosen row takes secondary container. Arrow keys move the choice. **Keycaps** in the shortcut list are 28px high on surface container highest.

**iPhone Settings** uses menu pickers for light or dark, streaming quality and volume leveling, and toggles for counting plays and asking before the queue is replaced. Put the consequence of the playback settings in the section footer. Navidrome and Saved Covers each push their own page. Sign out stays last. Section headers use the supporting text color, and destructive rows the higher-contrast red. At accessibility text sizes drop the row icons so each name has the full width.

**The desktop rail** lists Library, Playlists, Queue, Discover, Requests, Settings and Diagnostics. It never hides. The menu button expands it. The selected item has a filled symbol, a pill and a bold label. Queue carries its length in a badge, capped at 999+. Below 736px of window height each item gives up 8px so all seven still fit.

Space plays or pauses from anywhere except a text field, a dialog or a control the listener reached with the keyboard, which it presses. A control that was only clicked keeps its focus but not Space. Sliders, buttons that are turned off and rows that can’t be opened never take it. Ctrl or Cmd with the arrow keys skips songs and changes the volume, with Shift and Down to mute, and leaves text fields their own use of those keys. A held key repeats only the volume.

Ctrl+F or Cmd+F focuses the current search or filter. Submit search with Enter or Search. Clearing the query restores Recently added. Escape cancels a drag or closes the innermost active control before navigating back.

Use arrow keys to browse album covers, songs, playlists, Discover results and Requests. Home and End reach the first and last available items. Tab reaches each song action. From an action, list navigation moves focus to the destination song and Enter activates the button. Return focus to the originating row when leaving a collection or the playlist chooser. Keep the active entry visible on shuffle. During ordinary playback, let the listener scroll away without pulling the queue back.

**Discover** explains which searches and artist selections leave the device before the artist list. Keep that note in the scrolling content above the first suggestion. Name Lidarr only when connected.

**Request history** shows a Retry notice on both Discover and Requests when local records are unavailable. Keep the search results and links to albums in the library. Hide submission actions and the empty history message until the history loads.

**Saved connections** can be retried from the screen where the listener needs them. Show Retry Lidarr in Discover and Requests during a failed restore. Keep the library usable. Confirm credential removal.

**Diagnostics** keeps Refresh beside the heading, the filter at the right and the event count beside Copy log. Show the newest events first with a right-aligned value and its unit. At 780px of desktop content width, give the service its own column. Below that width, put it beneath the event name. On iPhone, keep the event name and value above the service and UTC timestamp. Stack each pair independently when space runs out. Filtering changes the visible rows. Copy and Share keep the complete log.

### Albums, songs and playlists

**Search results** keep separate album and song counts. A trailing + marks a full page that may have more results. Center Load more below the last row. Keep a failed page’s Retry control there. After keyboard activation, focus the first new row and leave the other list in place.

**Album tiles** hold a title and an artist in two lines below the cover. Truncate each line separately and offer the full text in a tooltip. Mark the current album with the waveform on a primary square at the lower left of its cover.

**Desktop songs** use 54px items on albums, with the waveform in place of the track number for the current song. Multi-disc albums show the disc and track (1–01). In search, playlists and the queue, use 62px items and overlay the waveform on a tinted 44px cover. Playlists, results and requests use 56px covers in 72px items. Allow 122px for a request with recovery advice. The gap between items adds 2px.

**iPhone collections** center the cover, title and metadata above a compact red Play capsule. Keep the symbol and label centered together. Limit collection art to 236pt in portrait and 144pt in compact height. Move the title into the navigation bar when it scrolls out of view. Show the playlist song count. Give song play targets at least 44pt of height. Keep album track numbers and use 48pt covers in search, playlists and the queue. Overlay the current waveform to preserve title alignment. On albums, size the waveform column to the track number at the current text size. Keep the outgoing rows and cover in place during Back and artist navigation. Reuse cached art on the first frame, including a smaller preview while a larger image loads. Show a disc for missing or unreadable art.

**Song actions** sit outside the play target, in a separate menu on iPhone. Offer the same menu on long press. Swipe actions reveal shortcuts and never execute on a full swipe. Omit Add to queue inside the queue. Keep read-only playlists playable. Confirm removal by position and title so repeated songs remain distinguishable. Keep New Playlist in the toolbar and name it in a focused form.

**Playlist refresh** keeps progress in the existing heading or toolbar. A cached playlist stays playable while the index refreshes. In Add to Playlist, enable editable rows in place after the response. Keep errors and Refresh above the player, including after scrolling to the last song.

### Playback

**The desktop player** is a docked toolbar with three columns. The cover, title and artist stand at the left and the title may take two lines. Transport sits above seek in the center. The speed button, the sleep timer and app volume share one line at the right. With no song, disable transport and seek and keep the other three available. Hover over the current song for its full title and artist.

**Transport** disables Next when the queue has no following song. Keep Previous available to restart the current song. Preserve the artist through short waits and show Buffering… only after 500ms on the same timeline. Clear it as soon as audio resumes.

**Volume** runs from 0 to 100% beside a speaker that changes to Unmute at zero.

**Desktop speed** sits behind one 32px button that names the current speed as briefly as it can (1×, 1.5×, 1.23×). At 1× it has no container. At any other speed it fills like Shuffle and Repeat, so a changed speed never goes unnoticed. The popup shows two decimals between Slower and Faster, which step to the next multiple of 0.05×. The slider sits below, then presets at 0.75×, 1×, 1.25× and 1.5×.

**Desktop sleep timer** is a 32px moon beside the speed. It is outlined while off. Once set it is solid on the same container as a changed speed, and its tooltip says when playback pauses. The popup names that under its title, with Turn off beside it so the choices below never move. It offers 15, 30, 45 and 60 min, then End of song and End of album. A time never stays selected, as the countdown already shows it. Keep the popup open after a choice.

**Replacing the queue** asks in a basic dialog on desktop and an alert on iPhone, with Cancel and Replace. Close it when the question no longer applies.

The **iPhone mini-player** uses the system tab accessory on iOS 26.1 and later. Center a 30pt cover in the 48pt accessory with a 16pt leading inset. Leave 8pt on either side of the text and 8pt after the two 44pt transport targets. Give the bold caption title the entire first line. Pair the artist at 88% of the primary foreground with a monospaced nonstandard speed on the second line. Let a long artist truncate first. Keep a single title at XXX Large and accessibility sizes. Inline, use 12pt and 6pt outer insets, a 28pt cover, title and transport. On older systems use a bar above the tabs with 16pt and 12pt outer insets.

Swipe left for the next track or right for the previous track, even midway through a song. Only the text follows the finger. Clip it between the fixed cover and transport. Follow the initial horizontal direction with gentle resistance. Use the shorter line to limit travel toward the cover, excluding the speed. Allow up to 64pt of travel for longer captions. Keep single letters visible. Recheck the angle on release. Settle back over 200ms on cancellation or at a queue boundary. Keep a single caption visible throughout the swipe and release. Limit dimming to 20% across both phases. Bring a different song’s text in from the opposite direction over 220ms. Keep the same caption on restart. Change the cover in place over 160ms. Change at most one track on release. Give Play or Pause and Next separate tap targets. Offer VoiceOver actions for the available track changes.

Tap the artwork or song text to open Now Playing. On iOS 18 and later use the system zoom transition from the tapped bar. Keep that origin through track changes and interactive dismissal. Share the decoded cover throughout the transition. Use the standard sheet on iOS 17 and with Reduce Motion. With Reduce Motion, hold the text and artwork still during swipes and change songs on release.

**iPhone player sheet** shows artwork up to 360pt wide, a leading title and artist, elapsed and remaining time and centered transport. At standard text sizes reserve two lines each for the title and artist. Center them vertically as one group without an empty line between them. Keep the seek bar and controls in place when either wraps. In landscape at 520pt wide or more, position the artwork beside the controls. Stack them at accessibility text sizes and in portrait. Give transport buttons at least 44 × 44pt and tint active modes. Open speed in an adjustable sheet. Put the sleep timer in a menu at the top right, a moon that fills and tints once set. Name the clock time it pauses at. Push the queue as a list positioned at the current occurrence, then let the listener scroll freely. Use system volume. On both platforms, preview elapsed time during a drag and commit one seek on release. Discard the preview if the track changes.

**Speed** ranges from 0.50× to 2.00× in 0.01× steps. Pitch follows speed. On iPhone, select HT at 0.75×, 1× at 1.00× and DT at 1.50× and show two decimals in the full player. The mini-player shows speed only away from 1.00×.

### Requests

**Requests** name one album and artist before confirmation. Distinguish Searching, Waiting for release, Downloading, Importing and Waiting for Navidrome. Use the clock for a monitored album awaiting a release. Offer Retry when attention is needed and Open album when Navidrome resolves the album.

On desktop, give each row one focus target. Focus Request album or Retry directly when it is available.

## Do's and Don'ts

### Do

- **Do** keep the cover's square footprint while artwork loads.
- **Do** use a Material role for every desktop color, with its "on" pair for content.
- **Do** expose the current selection and label icon buttons for assistive technology.
- **Do** preserve the queue and playback position during playlist edits.

### Don't

- **Don't** highlight a preset when speed falls between presets.
- **Don't** offer playback for music awaiting Navidrome indexing.
- **Don't** color anything but the player and its popup from a cover.
- **Don't** separate desktop surfaces with lines or shadows.
