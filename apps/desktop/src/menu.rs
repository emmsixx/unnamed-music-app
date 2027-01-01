//! One window-level menu for the item that was actually displayed. A virtual
//! row can be recycled while the menu is up, so never look it up by ID.
use super::*;
use gpui_base::{ElementExt, actions::Cancel};
use gpui_component::menu::ShowContextMenu;
use music_core::{Album, Favorite, Playlist, Track};
use std::{cell::Cell, rc::Rc};
use tracks::TrackSource;

pub(super) const CONTEXT: &str = "ItemMenu";

pub(super) fn init(cx: &mut App) {
    // GPUI Component already binds Shift+F10 to ShowContextMenu.
    cx.bind_keys([
        KeyBinding::new("menu", ShowContextMenu, None),
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("tab", Cancel, Some(CONTEXT)),
        KeyBinding::new("shift-tab", Cancel, Some(CONTEXT)),
    ]);
}

#[derive(Clone)]
pub(super) enum Target {
    Track(TrackSource, Arc<[Track]>, usize),
    Album(Arc<[Album]>, usize),
    Playlist(Arc<[Playlist]>, usize),
    NowPlaying(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Play,
    Enqueue,
    AddToPlaylist,
    Remove,
    GoToAlbum,
    Favorite(Favorite),
}

impl Action {
    fn enabled(self) -> bool {
        !matches!(
            self,
            Self::Favorite(Favorite::Loading | Favorite::Saving(_))
        )
    }

    fn presentation(self) -> (&'static str, Symbol) {
        match self {
            Self::Play => ("Play", Symbol::Play),
            Self::Enqueue => ("Add to queue", Symbol::PlaylistAdd),
            Self::AddToPlaylist => ("Add to playlist", Symbol::BookmarkAdd),
            Self::Remove => ("Remove from playlist", Symbol::Remove),
            Self::GoToAlbum => ("Go to album", Symbol::Album),
            Self::Favorite(status) => player::favorite_label(status),
        }
    }
}

// The chooser refreshes the index in the same request slot as playlist
// contents. Don't cancel a pending Play or erase an unloaded list's error.
pub(super) fn can_add_to_playlist(state: &Snapshot) -> bool {
    let lists = &state.playlists;
    let unavailable = lists.loading || (lists.error.is_some() && lists.tracks.is_empty());
    !lists.saving && (lists.selected.is_none() || !unavailable)
}

impl Target {
    fn check_favorite(&self, state: &Snapshot, previous: Option<&Snapshot>, client: &Client) {
        if let Self::Track(source, tracks, index) = self
            && *source != TrackSource::Queue
        {
            let row = TrackRow::new(tracks, *index);
            // Read once on a cache miss, including when a skip or completed
            // save evicts a formerly current song while its menu is open.
            if state.favorite(&row).is_none()
                && previous.is_none_or(|old| old.favorite(&row).is_some())
            {
                client.send(Command::CheckFavorite(row));
            }
        }
    }

    pub(super) fn can_remove(&self, state: &Snapshot) -> bool {
        // The chooser can refresh the index without reloading the open list.
        let lists = &state.playlists;
        matches!(self, Self::Track(TrackSource::Playlist, ..))
            && lists.selected.as_ref().is_some_and(|selected| {
                !selected.readonly
                    && lists
                        .items
                        .iter()
                        .any(|p| p.id == selected.id && !p.readonly)
            })
    }

    fn actions(&self, state: &Snapshot) -> Vec<Action> {
        if !state.connected || state.replacing.is_some() {
            return vec![];
        }
        match self {
            Self::Track(source, tracks, index) => {
                if !Arc::ptr_eq(tracks, source.tracks(state)) || *index >= tracks.len() {
                    return vec![];
                }
                let mut items = vec![Action::Play];
                if *source != TrackSource::Queue {
                    items.push(Action::Enqueue);
                }
                if can_add_to_playlist(state) {
                    items.push(Action::AddToPlaylist);
                }
                if *source != TrackSource::Queue {
                    let status = state.favorite(&TrackRow::new(tracks, *index));
                    items.push(Action::Favorite(status.unwrap_or(Favorite::Loading)));
                }
                if self.can_remove(state) && !state.playlists.loading && !state.playlists.saving {
                    items.push(Action::Remove);
                }
                items
            }
            Self::Album(albums, i) if Arc::ptr_eq(albums, &state.albums) && *i < albums.len() => {
                vec![Action::Play]
            }
            Self::Playlist(lists, i)
                if !state.playlists.saving
                    && Arc::ptr_eq(lists, &state.playlists.items)
                    && lists.get(*i).is_some_and(|p| p.song_count > 0) =>
            {
                vec![Action::Play]
            }
            Self::NowPlaying(revision)
                if *revision == state.track_revision && state.now_playing().is_some() =>
            {
                let mut items = vec![];
                if let Some(album) = &state.playing_album
                    && state.detail.as_ref().is_none_or(|open| open.id != album.id)
                {
                    items.push(Action::GoToAlbum);
                }
                if can_add_to_playlist(state) {
                    items.push(Action::AddToPlaylist);
                }
                if let Some(status) = state.current_favorite() {
                    items.push(Action::Favorite(status));
                }
                items
            }
            _ => vec![],
        }
    }

    // The inline buttons and the menu share both the checks and the commands.
    pub(super) fn click(
        &self,
        action: Action,
        cx: &Context<Shell>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let target = self.clone();
        cx.listener(move |shell, _, window, cx| {
            target.dispatch(action, shell, window, cx);
        })
    }

    fn dispatch(
        &self,
        action: Action,
        shell: &mut Shell,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        // A new snapshot may already have reached the worker but not GPUI.
        if !action.enabled()
            || window.has_active_dialog(cx)
            || !self.actions(&shell.state).contains(&action)
            || !self.actions(&shell.client.snapshot()).contains(&action)
        {
            return;
        }
        match (self, action) {
            (Self::Album(albums, i), Action::Play) => {
                shell.navigation.player_album_origin = None;
                shell
                    .client
                    .send(Command::OpenAndPlayAlbum(albums.clone(), *i));
            }
            (Self::Playlist(lists, i), Action::Play) => {
                shell.scroll.playlist = UniformListScrollHandle::new();
                shell
                    .client
                    .send(Command::OpenAndPlayPlaylist(lists.clone(), *i));
            }
            (Self::NowPlaying(revision), Action::GoToAlbum) => {
                if let Some(album) = &shell.state.playing_album {
                    shell
                        .navigation
                        .player_album_origin
                        .get_or_insert(shell.state.album_revision);
                    shell
                        .client
                        .send_for_track(*revision, Command::Album(album.id.clone()));
                }
            }
            (Self::NowPlaying(_), Action::AddToPlaylist) => shell.add_to_playlist(None, window, cx),
            (Self::NowPlaying(revision), Action::Favorite(status)) => {
                player::change_favorite(&shell.client, *revision, status);
            }
            (Self::Track(source, _, i), Action::AddToPlaylist) => {
                shell.add_to_playlist(Some((*source, *i)), window, cx);
            }
            (Self::Track(_, _, i), Action::Remove) => shell.confirm_removal(*i, window, cx),
            (Self::Track(source, tracks, i), action) => {
                let row = TrackRow::new(tracks, *i);
                shell.client.send(match action {
                    Action::Play => match source {
                        TrackSource::Queue => Command::PlayQueue(row),
                        TrackSource::Album | TrackSource::Library => Command::PlayTrack(row),
                        TrackSource::Playlist => Command::PlayPlaylist(row),
                    },
                    Action::Enqueue => Command::Enqueue(row),
                    Action::Favorite(Favorite::Ready(on)) => {
                        Command::SetRowFavorite { row, favorite: !on }
                    }
                    Action::Favorite(Favorite::Unavailable) => Command::CheckFavorite(row),
                    _ => return,
                });
            }
            _ => {}
        }
    }
}

/// Attach to the whole row so the keyboard shortcut also works on its buttons.
pub(super) fn attach<E: InteractiveElement + ParentElement>(
    item: E,
    target: Target,
    shell: WeakEntity<Shell>,
) -> E {
    let anchor = Rc::new(Cell::new(Point::default()));
    let place = anchor.clone();
    let open = move |position, window: &mut Window, cx: &mut App| {
        window.prevent_default();
        cx.stop_propagation();
        _ = shell.update(cx, |shell, cx| {
            shell.open_menu(target.clone(), position, window, cx);
        });
    };
    let pointer = open.clone();
    item.on_prepaint(move |bounds, _, _| place.set(bounds.bottom_left()))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            pointer(event.position, window, cx);
        })
        .on_action(move |_: &ShowContextMenu, window, cx| open(anchor.get(), window, cx))
}

pub(super) struct Menu {
    target: Target,
    position: Point<Pixels>,
    viewport: Size<Pixels>,
    items: Vec<Action>,
    selected: Action,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    _blur: Subscription,
    _activation: Subscription,
}

impl Shell {
    fn open_menu(
        &mut self,
        target: Target,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.is_some() || self.adding.is_some() || window.has_active_dialog(cx) {
            return;
        }
        let items = target.actions(&self.state);
        let Some(&selected) = items.iter().find(|action| action.enabled()) else {
            return;
        };
        target.check_favorite(&self.state, None, &self.client);
        let focus = cx.focus_handle();
        let previous = window.focused(cx);
        let blur = cx.on_blur(&focus, window, |shell, window, cx| {
            shell.dismiss_menu(window, cx);
        });
        let activation = cx.observe_window_activation(window, |shell, window, cx| {
            if !window.is_window_active() {
                shell.dismiss_menu(window, cx);
            }
        });
        focus.focus(window, cx);
        hide_tips_while_focused(&focus, cx);
        self.menu = Some(Menu {
            target,
            position,
            viewport: window.viewport_size(),
            items,
            selected,
            focus,
            previous,
            _blur: blur,
            _activation: activation,
        });
        cx.notify();
    }

    pub(super) fn refresh_menu(
        &mut self,
        previous: &Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved = self.route != self.route();
        let Some(menu) = &mut self.menu else { return };
        if matches!(menu.target, Target::Track(TrackSource::Library, ..))
            && !self.library_pane.shows_songs(&self.state)
        {
            // New album matches can replace the song pane without a route change.
            menu.items.clear();
        } else {
            menu.items = menu.target.actions(&self.state);
        }
        // Never reinterpret a pending Enter as another action.
        if moved || !menu.items.contains(&menu.selected) {
            self.dismiss_menu(window, cx);
        } else {
            menu.target
                .check_favorite(&self.state, Some(previous), &self.client);
        }
    }

    fn dismiss_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Target> {
        let menu = self.menu.take()?;
        if menu.focus.is_focused(window) {
            if self.route != self.route() {
                window.blur(cx);
            } else if menu.items.is_empty()
                && window.last_input_was_keyboard()
                && matches!(menu.target, Target::NowPlaying(_))
                && self.state.now_playing().is_some()
            {
                self.player.read(cx).song_focus.clone().focus(window, cx);
            } else if menu.items.is_empty()
                && window.last_input_was_keyboard()
                && matches!(self.route, Route::Collection(_))
            {
                self.navigation.back.focus(window, cx);
            } else if menu.items.is_empty() {
                window.blur(cx);
            } else if window.last_input_was_keyboard()
                && (menu.viewport != window.viewport_size()
                    || !menu
                        .previous
                        .as_ref()
                        .is_some_and(|f| f.is_rendered(window)))
            {
                // A row margin has no focus handle. Resizing or following
                // the queue can also recycle the original handle offscreen.
                match &menu.target {
                    Target::Album(_, index) => {
                        self.focus_row(keyboard::Collection::Albums, *index, window, cx)
                    }
                    Target::Playlist(_, index) => {
                        self.focus_row(keyboard::Collection::Playlists, *index, window, cx)
                    }
                    Target::NowPlaying(_) => {
                        self.player.read(cx).song_focus.clone().focus(window, cx)
                    }
                    Target::Track(source, _, index) => {
                        self.focus_row(keyboard::Collection::Tracks(*source), *index, window, cx);
                    }
                }
            } else if let Some(previous) = menu.previous {
                previous.focus(window, cx);
            } else {
                window.blur(cx);
            }
        }
        cx.notify();
        Some(menu.target)
    }
}

impl Menu {
    pub(super) fn render(&self, window: &Window, cx: &Context<Shell>) -> impl IntoElement + use<> {
        let s = cx.scheme();
        let outside = backdrop(window)
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_any_mouse_down(cx.listener(|shell, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                shell.dismiss_menu(window, cx);
            }));
        let body = col()
            .id("item-menu")
            .role(Role::Menu)
            .aria_label("Actions")
            .key_context(CONTEXT)
            .on_action(cx.listener(|shell, _: &Cancel, window, cx| {
                shell.dismiss_menu(window, cx);
            }))
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, _, cx| {
                cx.stop_propagation();
                if !event.keystroke.modifiers.modified()
                    && let Some(menu) = &mut shell.menu
                    && let Some(next) =
                        destination(&menu.items, menu.selected, &event.keystroke.key)
                {
                    menu.selected = next;
                    cx.notify();
                }
            }))
            .occlude()
            .w(px(
                if matches!(self.target, Target::Album(..) | Target::Playlist(..)) {
                    152.
                } else {
                    260.
                },
            ))
            .p_1()
            .gap(px(2.))
            .rounded(px(16.))
            .shadow_lg()
            .bg(s.surface_container_high)
            .text_color(s.on_surface)
            .type_style(Type::BodyLarge)
            .children(self.items.iter().map(|&action| {
                let (label, symbol) = action.presentation();
                row()
                    .id(label)
                    .role(if action.enabled() {
                        Role::MenuItem
                    } else {
                        Role::Status
                    })
                    .aria_label(label)
                    .when(action == self.selected, |item| {
                        item.track_focus(&self.focus)
                    })
                    .border_3()
                    .border_color(s.secondary.opacity(0.))
                    .rounded(px(12.))
                    .focus_visible(|item| item.border_color(s.secondary))
                    .relative()
                    .h(px(44.))
                    .px_3()
                    .gap_3()
                    .when(!action.enabled(), |item| {
                        item.text_color(s.on_surface_variant)
                    })
                    .when(action.enabled(), |item| {
                        item.cursor_pointer()
                            .child(state_layer(s.on_surface, px(12.)).outset(3.))
                            .on_mouse_move(cx.listener(move |shell, _, _, cx| {
                                if let Some(menu) = &mut shell.menu
                                    && menu.selected != action
                                {
                                    menu.selected = action;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                if let Some(target) = shell.dismiss_menu(window, cx) {
                                    target.dispatch(action, shell, window, cx);
                                }
                            }))
                    })
                    .child(symbol.el(20.).text_color(s.on_surface_variant))
                    .child(label)
            }));
        // Keep the current title and heart visible above the bottom edge.
        let popup = if matches!(self.target, Target::NowPlaying(_)) {
            let top = window.viewport_size().height - px(PLAYER_HEIGHT + EDGE + 8.);
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(point(self.position.x, top))
        } else {
            anchored().position(self.position)
        };
        deferred(
            popup
                .snap_to_window_with_margin(px(8.))
                .child(div().relative().child(outside).child(body)),
        )
        .with_priority(gpui_base::POPUP_PRIORITY)
    }
}

fn destination(items: &[Action], selected: Action, key: &str) -> Option<Action> {
    let i = items.iter().position(|&item| item == selected)?;
    let split = match key {
        "home" | "end" => 0,
        "up" => i,
        "down" => i + 1,
        _ => return None,
    };
    let (before, after) = items.split_at(split);
    let mut enabled = after
        .iter()
        .chain(before)
        .copied()
        .filter(|item| item.enabled());
    if matches!(key, "end" | "up") {
        enabled.next_back()
    } else {
        enabled.next()
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Arc, Snapshot, Target, Track, TrackSource, destination};
    use music_core::Playlist;

    #[test]
    fn duplicate_songs_do_not_authorize_a_recycled_queue_row() {
        let mut state = Snapshot {
            connected: true,
            queue: vec![Track::default(); 2].into(),
            ..Default::default()
        };
        let row = Target::Track(TrackSource::Queue, state.queue.clone(), 1);
        assert_eq!(row.actions(&state), [Play, AddToPlaylist]);
        let past_end = Target::Track(TrackSource::Queue, state.queue.clone(), 2);
        assert!(past_end.actions(&state).is_empty());
        state.queue = Arc::from(state.queue.as_ref());
        assert!(row.actions(&state).is_empty());
    }

    #[test]
    fn now_playing_follows_the_selection_through_shuffle_but_not_a_repeated_song() {
        let mut state = Snapshot {
            connected: true,
            queue: vec![Track::default(); 2].into(),
            current: Some(0),
            ..Default::default()
        };
        let song = Target::NowPlaying(state.track_revision);
        assert_eq!(song.actions(&state), [AddToPlaylist]);
        state.playing_album = Some(music_core::Album::default());
        state.current = Some(1);
        state.queue = Arc::from(state.queue.as_ref());
        assert_eq!(song.actions(&state), [GoToAlbum, AddToPlaylist]);
        state.playlists.saving = true;
        assert_eq!(song.actions(&state), [GoToAlbum]);
        state.track_revision += 1;
        assert!(song.actions(&state).is_empty());
    }

    #[test]
    fn playlist_permissions_are_checked_again_while_the_menu_is_open() {
        let mut state = Snapshot {
            connected: true,
            ..Default::default()
        };
        state.playlists.tracks = vec![Track::default(); 2].into();
        let list = Playlist {
            id: "list".into(),
            name: "List".into(),
            owner: None,
            cover_art: None,
            song_count: 2,
            duration: 0,
            readonly: false,
        };
        state.playlists.selected = Some(list.clone());
        state.playlists.items = vec![list.clone()].into();
        let checking = Favorite(music_core::Favorite::Loading);
        let row = Target::Track(TrackSource::Playlist, state.playlists.tracks.clone(), 1);
        assert_eq!(
            row.actions(&state),
            [Play, Enqueue, AddToPlaylist, checking, Remove]
        );
        state.playlists.loading = true;
        assert_eq!(row.actions(&state), [Play, Enqueue, checking]);
        state.playlists.loading = false;
        Arc::make_mut(&mut state.playlists.items)[0].readonly = true;
        assert_eq!(
            row.actions(&state),
            [Play, Enqueue, AddToPlaylist, checking]
        );
        let read_only = Target::Playlist(state.playlists.items.clone(), 0);
        assert_eq!(read_only.actions(&state), [Play]);
        state.playlists.items = vec![list].into();
        state.playlists.selected.as_mut().unwrap().readonly = true;
        assert_eq!(
            row.actions(&state),
            [Play, Enqueue, AddToPlaylist, checking]
        );
        let list = Target::Playlist(state.playlists.items.clone(), 0);
        state.playlists.saving = true;
        assert_eq!(row.actions(&state), [Play, Enqueue, checking]);
        assert!(list.actions(&state).is_empty());
        state.connected = false;
        assert!(row.actions(&state).is_empty());
        state.connected = true;
        state.playlists.saving = false;
        state.playlists.tracks = Arc::default();
        state.queue = vec![Track::default()].into();
        state.current = Some(0);
        let current = Target::NowPlaying(state.track_revision);
        state.playlists.loading = true;
        assert!(current.actions(&state).is_empty());
        state.playlists.loading = false;
        state.playlists.error = Some("Load failed".into());
        assert!(current.actions(&state).is_empty());
    }

    #[test]
    fn keyboard_navigation_wraps_only_among_available_actions() {
        let items = [
            Play,
            Enqueue,
            AddToPlaylist,
            Favorite(music_core::Favorite::Loading),
        ];
        assert_eq!(destination(&items, Play, "up"), Some(AddToPlaylist));
        assert_eq!(destination(&items, AddToPlaylist, "down"), Some(Play));
        assert_eq!(destination(&items, Enqueue, "home"), Some(Play));
        assert_eq!(destination(&items, Enqueue, "end"), Some(AddToPlaylist));
        assert_eq!(destination(&items, Remove, "up"), None);
        assert_eq!(destination(&items, Play, "enter"), None);
    }
}
