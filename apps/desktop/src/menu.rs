//! One window-level menu for the item that was actually displayed. A virtual
//! row can be recycled while the menu is up, so never look it up by ID.
use super::*;
use gpui_base::{ElementExt, actions::Cancel};
use gpui_component::menu::ShowContextMenu;
use music_core::Track;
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Play,
    Enqueue,
    AddToPlaylist,
    Remove,
}

impl Action {
    fn presentation(self) -> (&'static str, Symbol) {
        match self {
            Self::Play => ("Play", Symbol::Play),
            Self::Enqueue => ("Add to queue", Symbol::PlaylistAdd),
            Self::AddToPlaylist => ("Add to playlist", Symbol::BookmarkAdd),
            Self::Remove => ("Remove from playlist", Symbol::Remove),
        }
    }
}

impl Target {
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
                if !state.playlists.saving {
                    items.push(Action::AddToPlaylist);
                    if self.can_remove(state) && !state.playlists.loading {
                        items.push(Action::Remove);
                    }
                }
                items
            }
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
        if window.has_active_dialog(cx)
            || !self.actions(&shell.state).contains(&action)
            || !self.actions(&shell.client.snapshot()).contains(&action)
        {
            return;
        }
        match self {
            Self::Track(source, tracks, index) => {
                let row = || TrackRow::new(tracks, *index);
                match action {
                    Action::Play => shell.client.send(match source {
                        TrackSource::Queue => Command::PlayQueue(row()),
                        TrackSource::Album | TrackSource::Library => Command::PlayTrack(row()),
                        TrackSource::Playlist => Command::PlayPlaylist(row()),
                    }),
                    Action::Enqueue => shell.client.send(Command::Enqueue(row())),
                    Action::AddToPlaylist => shell.add_to_playlist(*source, *index, window, cx),
                    Action::Remove => shell.confirm_removal(*index, window, cx),
                }
            }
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
        if self.menu.is_some() || window.has_active_dialog(cx) {
            return;
        }
        let items = target.actions(&self.state);
        let Some(&selected) = items.first() else {
            return;
        };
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

    pub(super) fn refresh_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        }
    }

    fn dismiss_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Target> {
        let menu = self.menu.take()?;
        if menu.focus.is_focused(window) {
            if self.route != self.route() {
                window.blur(cx);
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
            .w(px(240.))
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
                    .role(Role::MenuItem)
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
                    .cursor_pointer()
                    .child(state_layer(s.on_surface, px(12.)).outset(3.))
                    .child(symbol.el(20.).text_color(s.on_surface_variant))
                    .child(label)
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
            }));
        deferred(
            anchored()
                .position(self.position)
                .snap_to_window_with_margin(px(8.))
                .child(div().relative().child(outside).child(body)),
        )
        .with_priority(gpui_base::POPUP_PRIORITY)
    }
}

fn destination(items: &[Action], selected: Action, key: &str) -> Option<Action> {
    let i = items.iter().position(|&item| item == selected)?;
    match key {
        "home" => items.first().copied(),
        "end" => items.last().copied(),
        "up" => Some(items[(i + items.len() - 1) % items.len()]),
        "down" => Some(items[(i + 1) % items.len()]),
        _ => None,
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
        let row = Target::Track(TrackSource::Playlist, state.playlists.tracks.clone(), 1);
        assert_eq!(row.actions(&state), [Play, Enqueue, AddToPlaylist, Remove]);
        state.playlists.loading = true;
        assert_eq!(row.actions(&state), [Play, Enqueue, AddToPlaylist]);
        state.playlists.loading = false;
        Arc::make_mut(&mut state.playlists.items)[0].readonly = true;
        assert_eq!(row.actions(&state), [Play, Enqueue, AddToPlaylist]);
        state.playlists.items = vec![list].into();
        state.playlists.selected.as_mut().unwrap().readonly = true;
        assert_eq!(row.actions(&state), [Play, Enqueue, AddToPlaylist]);
        state.playlists.saving = true;
        assert_eq!(row.actions(&state), [Play, Enqueue]);
        state.connected = false;
        assert!(row.actions(&state).is_empty());
    }

    #[test]
    fn keyboard_navigation_wraps_only_among_available_actions() {
        let items = [Play, Enqueue, AddToPlaylist];
        assert_eq!(destination(&items, Play, "up"), Some(AddToPlaylist));
        assert_eq!(destination(&items, AddToPlaylist, "down"), Some(Play));
        assert_eq!(destination(&items, Enqueue, "home"), Some(Play));
        assert_eq!(destination(&items, Enqueue, "end"), Some(AddToPlaylist));
        assert_eq!(destination(&items, Remove, "up"), None);
        assert_eq!(destination(&items, Play, "enter"), None);
    }
}
