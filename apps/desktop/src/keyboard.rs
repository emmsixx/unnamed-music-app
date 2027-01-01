use super::*;
use discovery::Catalog;
use music_core::Transport;
use shortcuts::Shortcut;
use tracks::TrackSource;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Collection {
    Albums,
    Tracks(TrackSource),
    Playlists,
    Catalog(Catalog),
}

/// Keep just the requested focus handle. The destination might not have
/// an element until GPUI lays out the next viewport.
struct RowFocus {
    list: Collection,
    index: usize,
    handle: FocusHandle,
    viewport: Size<Pixels>,
}

pub(super) struct Navigation {
    row: Option<RowFocus>,
    pub catalog: Option<discovery::CatalogOrigin>,
    /// The view before Go to album. A rejected request leaves it unchanged.
    pub player_album_origin: Option<u64>,
    pub back: FocusHandle,
    pub more: FocusHandle,
}

impl Navigation {
    pub fn new(cx: &App) -> Self {
        Self {
            row: None,
            catalog: None,
            player_album_origin: None,
            back: cx.focus_handle().tab_stop(true),
            more: cx.focus_handle().tab_stop(true),
        }
    }
}

fn destination(
    key: &str,
    index: usize,
    count: usize,
    columns: usize,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    if index >= count || columns == 0 {
        return None;
    }
    let last = count - 1;
    let next = match key {
        "home" => (0..count).find(|&i| enabled(i))?,
        "end" => (0..count).rev().find(|&i| enabled(i))?,
        "up" if columns == 1 => (0..index).rev().find(|&i| enabled(i))?,
        "down" if columns == 1 => (index + 1..count).find(|&i| enabled(i))?,
        "up" => index.checked_sub(columns)?,
        "down" if index / columns < last / columns => (index + columns).min(last),
        "left" if columns > 1 => index.checked_sub(1)?,
        "right" if columns > 1 && index < last => index + 1,
        _ => return None,
    };
    (next != index).then_some(next)
}

impl Shell {
    pub(super) fn focus_row(
        &mut self,
        list: Collection,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_row(list, index);
        let handle = cx.focus_handle().tab_stop(true);
        handle.focus(window, cx);
        self.navigation.row = Some(RowFocus {
            list,
            index,
            handle,
            viewport: window.viewport_size(),
        });
        cx.notify();
    }

    // Check after laying out the new grid columns. Repeated draws and
    // pointer scrolling must not pull a viewport back to a previous row.
    pub(super) fn reveal_after_resize(&mut self, window: &Window) {
        let Some(row) = self.navigation.row.as_mut() else {
            return;
        };
        let viewport = window.viewport_size();
        if row.viewport != viewport {
            row.viewport = viewport;
            if row.handle.is_focused(window) && window.last_input_was_keyboard() {
                let (list, index) = (row.list, row.index);
                self.reveal_row(list, index);
            }
        }
    }

    fn reveal_row(&self, list: Collection, index: usize) {
        match list {
            Collection::Albums => {
                let (columns, scroll) = self.library_pane.album_scroll(self.state.query.is_empty());
                let row = index / columns;
                // Let Tab reach Load more after the last visible sleeve.
                let footer =
                    self.state.more && row + 1 == self.state.albums.len().div_ceil(columns);
                scroll.scroll_to_item(row + usize::from(footer), ScrollStrategy::Nearest);
            }
            Collection::Tracks(source) => {
                let (tracks, scroll, _) = self.track_list(source);
                // Bring in what follows the last song: Load more, or the
                // blank end of the list.
                let last = index + 1 == tracks.len();
                scroll.scroll_to_item(index + usize::from(last), ScrollStrategy::Nearest);
            }
            Collection::Catalog(source) => {
                source
                    .scroll(&self.scroll)
                    .scroll_to_item(index, ScrollStrategy::Nearest);
            }
            Collection::Playlists => {
                let scroll = if self.adding.is_some() {
                    &self.scroll.chooser
                } else {
                    &self.scroll.playlists
                };
                let last = index + 1 == self.state.playlists.items.len();
                scroll.scroll_to_item(index + usize::from(last), ScrollStrategy::Nearest);
            }
        }
    }

    pub(super) fn close_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(song) = self.adding.take() else {
            return;
        };
        cx.notify();
        if !window.last_input_was_keyboard() {
            return;
        }
        let Some((source, index)) = song.row else {
            self.player.read(cx).song_focus.clone().focus(window, cx);
            return;
        };
        // Shuffle can move the playing occurrence while the chooser is open.
        let index = if song.active == Some(self.state.track_revision) {
            self.state.current.unwrap_or(index)
        } else {
            index
        };
        if self
            .track_list(source)
            .0
            .get(index)
            .is_some_and(|row| row.id == song.track.id)
        {
            self.focus_row(Collection::Tracks(source), index, window, cx);
        }
    }

    pub(super) fn update_navigation(
        &mut self,
        previous: &Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let return_to_player = self.state.detail.is_none()
            && previous.detail.is_some()
            && self
                .navigation
                .player_album_origin
                .take()
                .is_some_and(|origin| previous.album_revision != origin);
        if !window.last_input_was_keyboard() || self.adding.is_some() || !self.state.connected {
            return;
        }
        // Go to album can replace another open album without visiting the grid.
        let opened_album =
            self.state.detail.is_some() && previous.album_revision != self.state.album_revision;
        if return_to_player {
            self.player.read(cx).song_focus.clone().focus(window, cx);
        } else if opened_album
            || self.page == Page::Playlists
                && previous.playlists.selected.is_none()
                && self.state.playlists.selected.is_some()
        {
            self.navigation.back.focus(window, cx);
        } else if self.page == Page::Library && self.state.detail.is_none() {
            if let Some(previous) = &previous.detail
                && let Some(index) = self.state.albums.iter().position(|a| a.id == previous.id)
            {
                self.focus_row(Collection::Albums, index, window, cx);
            } else if self.navigation.more.is_focused(window) {
                if self.state.results.len() > previous.results.len() {
                    self.focus_row(
                        Collection::Tracks(TrackSource::Library),
                        previous.results.len(),
                        window,
                        cx,
                    );
                } else if self.state.albums.len() > previous.albums.len() {
                    self.focus_row(Collection::Albums, previous.albums.len(), window, cx);
                }
            }
        } else if self.state.detail.is_none()
            && let Some(previous) = &previous.detail
            && let Some(source) = Catalog::for_page(self.page)
            && let Some(origin) = self.navigation.catalog.take()
            && let Some(index) = origin.locate(&source.rows(&self.state), &previous.id)
        {
            self.focus_row(Collection::Catalog(source), index, window, cx);
        } else if self.page == Page::Playlists
            && self.state.playlists.selected.is_none()
            && let Some(previous) = &previous.playlists.selected
            && let Some(index) = self
                .state
                .playlists
                .items
                .iter()
                .position(|p| p.id == previous.id)
        {
            self.focus_row(Collection::Playlists, index, window, cx);
        }
    }

    pub(super) fn list_item(
        &self,
        item: Stateful<Div>,
        list: Collection,
        index: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let item = self.list_target(item, list, index);
        self.list_keys(item, list, index, cx)
    }

    // Arrow keys land on the primary target. Secondary actions remain
    // separate Tab stops and handle their own activation keys.
    pub(super) fn list_target(
        &self,
        item: Stateful<Div>,
        list: Collection,
        index: usize,
    ) -> Stateful<Div> {
        item.focusable()
            .tab_stop(true)
            .when_some(self.row_focus(list, index), |item, focus| {
                item.track_focus(focus)
            })
    }

    pub(super) fn row_focus(&self, list: Collection, index: usize) -> Option<&FocusHandle> {
        self.navigation
            .row
            .as_ref()
            .filter(|f| f.list == list && f.index == index)
            .map(|f| &f.handle)
    }

    // A row with a separate action can delegate focus to that button and
    // still handle list navigation as those keys bubble up.
    pub(super) fn list_keys<E: InteractiveElement>(
        &self,
        item: E,
        list: Collection,
        index: usize,
        cx: &Context<Self>,
    ) -> E {
        item.on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            let key = &event.keystroke;
            if key.modifiers.modified() {
                return;
            }
            let key = key.key.as_str();
            let target = match list {
                Collection::Albums => {
                    let (columns, _) = this.library_pane.album_scroll(this.state.query.is_empty());
                    destination(key, index, this.state.albums.len(), columns, |_| true)
                }
                Collection::Tracks(source) => {
                    destination(key, index, this.track_list(source).0.len(), 1, |_| true)
                }
                Collection::Catalog(source) => {
                    destination(key, index, source.rows(&this.state).count(), 1, |_| true)
                }
                Collection::Playlists => {
                    let items = &this.state.playlists.items;
                    let adding = this.adding.is_some();
                    destination(key, index, items.len(), 1, |i| {
                        !adding || !items[i].readonly
                    })
                }
            };
            if let Some(next) = target {
                this.focus_row(list, next, window, cx);
                cx.stop_propagation();
            }
        }))
    }

    pub(super) fn bind_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for filter in [&self.query, &self.discovery, &self.log_filter] {
            filter.update(cx, |state, _| state.set_clean_on_escape(true));
        }
        let subscriptions = &mut self.subscriptions;
        // An input can outlive the page that showed it. GPUI's Tab fallback
        // only runs if there isn't a retained handle claiming focus.
        subscriptions.push(cx.on_focus_lost(window, |_, window, cx| {
            if window.focused(cx).is_some() {
                window.blur(cx);
            }
        }));
        subscriptions.push(cx.subscribe(&self.shortcuts, |this, _, shortcut, _| {
            this.perform(*shortcut);
        }));
        let owner = window.window_handle();
        subscriptions.push(
            cx.observe_keystrokes(move |this: &mut Self, event, window, cx| {
                let key = &event.keystroke;
                if window.window_handle() != owner {
                    return;
                }
                if key.key == "escape"
                    && !key.modifiers.modified()
                    && event.action.is_none()
                    && !window.has_active_dialog(cx)
                {
                    let cancelled = this
                        .player
                        .update(cx, |player, cx| player.cancel_seek(window, cx));
                    if !cancelled {
                        this.go_back(window, cx);
                    }
                } else if key.key == "f"
                    && key.modifiers.secondary(cx)
                    && key.modifiers.number_of_modifiers() == 1
                    && !window.has_active_dialog(cx)
                    && let Some(field) = this.visible_search()
                {
                    field.update(cx, |state, cx| {
                        state.focus(window, cx);
                        state.select_all(window, cx);
                    });
                }
            }),
        );
        for control in [&self.secret, &self.server, &self.username] {
            subscriptions.push(cx.subscribe_in(
                control,
                window,
                |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.login(window, cx);
                    }
                },
            ));
        }
        for control in [&self.lid_server, &self.lid_key, &self.root] {
            subscriptions.push(cx.subscribe_in(
                control,
                window,
                |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.connect_lidarr(window, cx);
                    }
                },
            ));
        }
        for (control, page) in [
            (&self.query, Page::Library),
            (&self.discovery, Page::Discover),
        ] {
            subscriptions.push(cx.subscribe(
                control,
                move |this: &mut Self, entity, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::PressEnter { .. })
                        || (matches!(event, InputEvent::Change)
                            && entity.read(cx).value().is_empty())
                    {
                        this.search(page, cx);
                    }
                },
            ));
        }
        subscriptions.push(cx.subscribe(
            &self.log_filter,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.scroll.diagnostics = UniformListScrollHandle::new();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &self.playlist_name,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.create_playlist(cx);
                }
                cx.notify();
            },
        ));
    }

    /// The same limits as the buttons in the player.
    fn perform(&self, shortcut: Shortcut) {
        const STEP: i8 = 5;
        let song = self.state.current.is_some();
        let command = match shortcut {
            Shortcut::PlayPause if song => Command::Transport(Transport::Toggle),
            Shortcut::Previous if song => Command::Transport(Transport::Previous),
            Shortcut::Next if self.state.can_skip_next => Command::Transport(Transport::Next),
            Shortcut::PlayPause | Shortcut::Previous | Shortcut::Next => return,
            Shortcut::Louder => Command::VolumeBy(STEP),
            Shortcut::Quieter => Command::VolumeBy(-STEP),
            Shortcut::Mute => Command::ToggleMute,
        };
        if matches!(command, Command::VolumeBy(_)) && self.state.playing {
            self.client.prepare_adjustment();
        }
        self.client.send(command);
    }

    // Only handle unclaimed Escape presses. Native dialogs and search
    // fields consume theirs first, without also popping the page beneath.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding.is_some() {
            if !self.state.playlists.saving {
                self.close_chooser(window, cx);
            }
        } else if self.state.detail.is_some() {
            self.client.send(Command::CloseAlbum);
        } else if self.page == Page::Settings && self.outputs.open {
            self.outputs.open = false;
            self.outputs.focus.focus(window, cx);
            cx.notify();
        } else if self.page == Page::Playlists && self.state.playlists.selected.is_some() {
            self.client.send(Command::ClosePlaylist);
        } else if self.page == Page::Diagnostics && !self.state.connected {
            self.navigate(Page::Library, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::destination;

    #[test]
    fn keyboard_reaches_offscreen_rows_and_skips_locked_destinations() {
        let pick = |key, i| destination(key, i, 500, 1, |row| !matches!(row, 0 | 2 | 3 | 499));
        assert_eq!(pick("down", 1), Some(4));
        assert_eq!(pick("up", 4), Some(1));
        assert_eq!(pick("end", 4), Some(498));
        assert_eq!(pick("home", 498), Some(1));
        assert_eq!(pick("down", 498), None);
        assert_eq!(pick("up", 1), None);
        assert_eq!(pick("tab", 4), None);
        assert_eq!(pick("right", 4), None);
        assert_eq!(pick("home", 500), None);
        assert_eq!(destination("end", 0, 0, 1, |_| true), None);
    }

    #[test]
    fn song_actions_keep_activation_and_tab_keys() {
        let navigate = |key| destination(key, 2, 4100, 1, |_| true);
        for key in ["tab", "enter", "space", "escape"] {
            assert_eq!(navigate(key), None);
        }
        assert_eq!(navigate("up"), Some(1));
        assert_eq!(navigate("down"), Some(3));
        assert_eq!(navigate("home"), Some(0));
        assert_eq!(navigate("end"), Some(4099));
    }

    #[test]
    fn album_navigation_handles_an_incomplete_last_row() {
        let pick = |key, i| destination(key, i, 61, 4, |_| true);
        assert_eq!(pick("right", 3), Some(4));
        assert_eq!(pick("left", 4), Some(3));
        assert_eq!(pick("down", 3), Some(7));
        assert_eq!(pick("down", 59), Some(60));
        assert_eq!(pick("up", 60), Some(56));
        assert_eq!(pick("down", 60), None);
        assert_eq!(pick("up", 1), None);
    }
}
