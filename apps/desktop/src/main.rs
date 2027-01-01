#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
mod artwork;
mod browser;
mod diagnostics;
mod discovery;
mod flight;
mod keyboard;
mod layout;
mod library;
mod material;
mod media;
mod menu;
mod player;
mod playlists;
mod popup;
mod settings;
mod shortcuts;
mod sleep;
mod sound;
mod speed;
mod tracks;

use layout::*;
use material::*;
use popup::*;

use directories::ProjectDirs;
use gpui::{prelude::*, *};
use gpui_component::{
    Root, WindowExt,
    dialog::DialogId,
    input::{InputEvent, InputState},
};
use music_core::{Client, Command, Connection, Credentials, LidarrConnection, Snapshot, TrackRow};
use std::{path::PathBuf, sync::Arc, time::Duration};

fn collection_duration(seconds: u64) -> String {
    if seconds < 600 {
        return duration(seconds as u32);
    }
    let minutes = seconds / 60 + u64::from(seconds % 60 >= 30);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

fn duration(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Library,
    Playlists,
    Discover,
    Requests,
    Queue,
    Settings,
    Diagnostics,
}

/// How long the last page has the pane to itself while it fades out.
const FADE_THROUGH: f32 = 0.06;

/// Where the content pane is. Its depth decides which way a page enters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    SignIn,
    Page(Page),
    Collection(Page),
    Chooser(Page),
}

impl Route {
    fn place(self) -> (Option<Page>, usize) {
        match self {
            Self::SignIn => (None, 0),
            Self::Page(page) => (Some(page), 0),
            Self::Collection(page) => (Some(page), 1),
            Self::Chooser(page) => (Some(page), 2),
        }
    }

    fn travel(self, next: Self) -> Travel {
        let ((from, above), (to, below)) = (self.place(), next.place());
        if from != to || above == below {
            Travel::Across
        } else if below > above {
            Travel::Forward
        } else {
            Travel::Back
        }
    }
}

struct Shell {
    client: Arc<Client>,
    state: Arc<Snapshot>,
    sound: sound::Sound,
    player: Entity<player::Player>,
    page: Page,
    server: Entity<InputState>,
    username: Entity<InputState>,
    secret: Entity<InputState>,
    key_auth: bool,
    lid_server: Entity<InputState>,
    lid_key: Entity<InputState>,
    root: Entity<InputState>,
    query: Entity<InputState>,
    discovery: Entity<InputState>,
    log_filter: Entity<InputState>,
    logs: diagnostics::LogCache,
    playlist_name: Entity<InputState>,
    show_saved: bool,
    adding: Option<playlists::AddSong>,
    /// The open question about replacing the queue.
    replacing: Option<DialogId>,
    navigation: keyboard::Navigation,
    menu: Option<menu::Menu>,
    scroll: tracks::ListPositions,
    library_pane: library::LibraryPane,
    images: Entity<artwork::Covers>,
    row_art: tracks::RowArt<music_core::Track>,
    album_art: tracks::RowArt<music_core::Album>,
    playlist_art: tracks::RowArt<music_core::Playlist>,
    suggestion_art: tracks::RowArt<music_core::Suggestion>,
    import_art: tracks::RowArt<music_core::Request>,
    copied: bool,
    /// The listener's choice for this session.
    rail_expanded: Option<bool>,
    appearance: appearance::Appearance,
    outputs: settings::Outputs,
    shortcuts: Entity<shortcuts::Shortcuts>,
    media: media::Media,
    awake: settings::Awake,
    route: Route,
    travel: Travel,
    visits: usize,
    /// When the page, and then what its list shows, came into view.
    page_in: Moment,
    list_in: Moment,
    shelf: Option<(Route, String)>,
    /// When the rail and the player joined the window.
    signed_in: Moment,
    flights: flight::Flights,
    /// A cover is on its way into the page.
    carried: bool,
    /// The page that fades out behind this one.
    leaving: Option<Page>,
    /// The collection of the last frame.
    opened: Option<SharedString>,
    /// Still readable while the notice leaves.
    last_error: String,
    subscriptions: Vec<Subscription>,
}

impl Shell {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        client: Arc<Client>,
        sound: sound::Sound,
        appearance: appearance::Appearance,
    ) -> Self {
        let mut field = |name: &'static str, secure: bool| {
            cx.new(|cx| InputState::new(window, cx).placeholder(name).masked(secure))
        };
        let server = field("https://music.example.com", false);
        let username = field("", false);
        let secret = field("", true);
        let lid_server = field("https://lidarr.example.com", false);
        let lid_key = field("", true);
        let root = field("Optional for a single root folder", false);
        let query = field("Search albums, artists, songs", false);
        let discovery = field("Search for an album or artist", false);
        let log_filter = field("Filter events", false);
        let playlist_name = field("Name", false);
        let mut changes = client.subscribe();
        let state = changes.borrow_and_update().clone();
        let shell = cx.weak_entity();
        let player = cx.new(|cx| player::Player::new(client.clone(), shell, window, cx));
        cx.spawn_in(window, async move |this, cx| {
            while changes.changed().await.is_ok() {
                let view = changes.borrow_and_update().clone();
                if this
                    .update_in(cx, |this, window, cx| this.apply(view, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut shell = Self {
            client,
            state,
            sound,
            player,
            page: Page::Library,
            server,
            username,
            secret,
            key_auth: false,
            lid_server,
            lid_key,
            root,
            query,
            discovery,
            log_filter,
            logs: diagnostics::LogCache::default(),
            playlist_name,
            show_saved: false,
            adding: None,
            replacing: None,
            navigation: keyboard::Navigation::new(cx),
            menu: None,
            scroll: tracks::ListPositions::default(),
            library_pane: library::LibraryPane::default(),
            images: artwork::Covers::new(cx),
            row_art: tracks::RowArt::new(Client::request_track_artwork),
            album_art: tracks::RowArt::new(Client::request_album_artwork),
            playlist_art: tracks::RowArt::new(Client::request_playlist_artwork),
            suggestion_art: tracks::RowArt::new(Client::request_suggestion_artwork),
            import_art: tracks::RowArt::new(Client::request_import_artwork),
            copied: false,
            rail_expanded: None,
            appearance,
            outputs: settings::Outputs::new(cx),
            shortcuts: cx.new(|cx| shortcuts::Shortcuts::new(window, cx)),
            media: media::Media::default(),
            awake: settings::Awake::default(),
            route: Route::SignIn,
            travel: Travel::Across,
            visits: 0,
            page_in: Moment::default(),
            list_in: Moment::default(),
            shelf: None,
            signed_in: Moment::default(),
            flights: flight::Flights::default(),
            carried: false,
            leaving: None,
            opened: None,
            last_error: String::new(),
            subscriptions: Vec::new(),
        };
        shell.bind_inputs(window, cx);
        shell.sync_media(window, cx);
        shell
    }

    fn apply(&mut self, view: Arc<Snapshot>, window: &mut Window, cx: &mut Context<Self>) {
        self.sound.update(&view);
        if view.revision == self.state.revision {
            return;
        }
        if let Some(error) = &view.error {
            self.last_error = error.to_string();
        }
        if self.page == Page::Queue {
            self.scroll.follow_queue(&self.state, &view);
        }
        if view.detail.as_ref().map(|a| &a.id) != self.state.detail.as_ref().map(|a| &a.id) {
            self.scroll.album = UniformListScrollHandle::new();
        }
        self.scroll.catalog.update(&self.state, &view);
        if view.discovery_query != self.state.discovery_query {
            self.scroll.suggestions = gpui_base::VirtualListScrollHandle::new();
        }
        if view.query != self.state.query {
            self.library_pane.new_search();
        }
        if !self.state.connected && view.connected {
            // Retrying the saved account may leave an unsent password in the form.
            clear_secret(&self.secret, window, cx);
            if self.page == Page::Library && window.last_input_was_keyboard() {
                self.query.focus_handle(cx).focus(window, cx);
            }
        }
        if !self.state.lidarr_connected && view.lidarr_connected {
            clear_secret(&self.lid_key, window, cx);
            for input in [&self.lid_server, &self.root] {
                input.update(cx, |field, cx| field.set_value("", window, cx));
            }
        }
        if self.state.connected && !view.connected {
            self.page = Page::Library;
            self.library_pane = library::LibraryPane::default();
            self.flights = flight::Flights::default();
            self.scroll = tracks::ListPositions::default();
            self.navigation = keyboard::Navigation::new(cx);
            self.images = artwork::Covers::new(cx);
            self.logs = diagnostics::LogCache::default();
            self.adding = None;
            self.show_saved = false;
            for input in [
                &self.server,
                &self.username,
                &self.query,
                &self.discovery,
                &self.lid_server,
                &self.root,
                &self.playlist_name,
                &self.log_filter,
            ] {
                input.update(cx, |field, cx| field.set_value("", window, cx));
            }
            clear_secret(&self.lid_key, window, cx);
            clear_secret(&self.secret, window, cx);
            if window.last_input_was_keyboard() {
                self.server.focus_handle(cx).focus(window, cx);
            }
        }
        let previous = std::mem::replace(&mut self.state, view);
        self.refresh_menu(&previous, window, cx);
        self.shortcuts
            .update(cx, |keys, _| keys.enabled = self.state.connected);
        self.keep_awake(cx);
        self.sync_media(window, cx);
        self.update_navigation(&previous, window, cx);
        if self.state.replacing != previous.replacing {
            self.ask_replace(window, cx);
        }
        if self.state.playlists.saved > previous.playlists.saved {
            self.close_chooser(window, cx);
            self.playlist_name
                .update(cx, |field, cx| field.set_value("", window, cx));
            self.show_saved = true;
            let saved = self.state.playlists.saved;
            cx.spawn(async move |shell, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = shell.update(cx, |shell, cx| {
                    if shell.state.playlists.saved == saved {
                        shell.show_saved = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
        self.player.update(cx, |player, cx| {
            player.update(self.state.clone(), window, cx)
        });
    }

    /// The core drops a question that no longer applies, and the dialog
    /// goes with it.
    fn ask_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.replacing.take() {
            window.close_dialog_by_id(open, cx);
        }
        let Some(question) = self.state.replacing else {
            return;
        };
        let answer = |replace| {
            let client = self.client.clone();
            move |_: &mut Window, _: &mut App| {
                client.send(Command::ReplaceQueue { question, replace })
            }
        };
        self.replacing = Some(ask(
            Confirm {
                title: "Replace your queue?".into(),
                detail: "The songs you added to it will be removed.".into(),
                action: "Replace",
            },
            answer(true),
            answer(false),
            // A repeated X11 Enter from Play must not approve replacement.
            (cx.compositor_name() == "X11").then(|| cx.focus_handle().tab_stop(true)),
            window,
            cx,
        ));
    }

    fn login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.connecting
            || self.state.connected
            || focus_if_blank(&self.server, window, cx)
            || (!self.key_auth && focus_if_blank(&self.username, window, cx))
        {
            return;
        }
        let secret = self.secret.read(cx).value().to_string();
        // A password can contain only spaces. Keys are trimmed by the core.
        if secret.is_empty() || (self.key_auth && secret.trim().is_empty()) {
            self.secret.focus_handle(cx).focus(window, cx);
            return;
        }
        let credentials = if self.key_auth {
            Credentials::ApiKey(secret)
        } else {
            Credentials::Password {
                username: self.username.read(cx).value().into(),
                password: secret,
            }
        };
        clear_secret(&self.secret, window, cx);
        self.client.send(Command::Connect(Connection {
            server: self.server.read(cx).value().into(),
            credentials,
        }));
    }
    fn connect_lidarr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.lidarr_connecting
            || self.state.lidarr_connected
            || focus_if_blank(&self.lid_server, window, cx)
            || focus_if_blank(&self.lid_key, window, cx)
        {
            return;
        }
        self.client.send(Command::ConnectLidarr(LidarrConnection {
            server: self.lid_server.read(cx).value().into(),
            api_key: self.lid_key.read(cx).value().into(),
            root: self.root.read(cx).value().into(),
        }));
        clear_secret(&self.lid_key, window, cx);
    }
    fn visible_search(&self) -> Option<&Entity<InputState>> {
        if self.state.detail.is_some() || self.adding.is_some() {
            return None;
        }
        match self.page {
            Page::Library if self.state.connected => Some(&self.query),
            Page::Discover => Some(&self.discovery),
            Page::Diagnostics => Some(&self.log_filter),
            _ => None,
        }
    }
    fn search(&self, page: Page, cx: &App) {
        match page {
            Page::Library => self
                .client
                .send(Command::Library(self.query.read(cx).value().into())),
            Page::Discover => self.client.send(Command::Discover {
                query: self.discovery.read(cx).value().into(),
                by_artist: false,
            }),
            _ => {}
        }
    }
    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.adding = None;
        self.navigation.catalog = None;
        self.navigation.player_album_origin = None;
        if page == Page::Queue
            && let Some(index) = self.state.current
        {
            self.scroll
                .queue
                .scroll_to_item(index, ScrollStrategy::Center);
        }
        if self.page == Page::Playlists {
            self.client.send(Command::ClosePlaylist);
        }
        if page == Page::Playlists {
            self.client.send(Command::RefreshPlaylists);
        }
        if self.state.detail.is_some() {
            self.client.send(Command::CloseAlbum);
        }
        if page == Page::Requests {
            self.client.send(Command::RefreshRequests);
        }
        if page == Page::Settings {
            self.client.send(Command::MeasureCovers);
            self.outputs.open = false;
            self.list_outputs(cx);
        }
        self.page = page;
        self.copied = false;
        cx.notify();
    }

    fn route(&self) -> Route {
        if !self.state.connected && self.page != Page::Diagnostics {
            Route::SignIn
        } else if self.adding.is_some() {
            Route::Chooser(self.page)
        } else if self.state.detail.is_some()
            || (self.page == Page::Playlists && self.state.playlists.selected.is_some())
        {
            Route::Collection(self.page)
        } else {
            Route::Page(self.page)
        }
    }

    /// The collection on screen, by the name its cover flies under.
    fn collection(&self) -> Option<SharedString> {
        match self.route() {
            Route::Collection(_) => match (&self.state.detail, &self.state.playlists.selected) {
                (Some(album), _) => Some(flight::album(&album.id)),
                (None, Some(list)) => Some(flight::playlist(&list.id)),
                _ => None,
            },
            _ => None,
        }
    }

    /// When the rows of the page being built began to arrive.
    fn rows_in(&self) -> Moment {
        if self.flights.behind() {
            Moment::default()
        } else {
            self.list_in
        }
    }

    /// Names what the list on this page shows, once there is something to
    /// show. A different name means that new rows arrive.
    fn shelf(&self) -> Option<(Route, String)> {
        let state = &self.state;
        let lists = &state.playlists;
        let route = self.route();
        let (name, vacant) = match route {
            Route::SignIn => return None,
            Route::Collection(_) => {
                let vacant = if state.detail.is_some() {
                    state.tracks.is_empty()
                } else {
                    lists.tracks.is_empty()
                };
                (self.collection()?.to_string(), vacant)
            }
            Route::Chooser(_) | Route::Page(Page::Playlists) => {
                (String::new(), lists.items.is_empty())
            }
            Route::Page(Page::Library) => {
                let songs = self.library_pane.show_songs;
                let vacant = state.albums.is_empty() && state.results.is_empty();
                (format!("{songs} {}", state.query), vacant)
            }
            Route::Page(Page::Discover) => {
                let vacant = state.suggestions.is_empty()
                    && (!state.discovery_query.is_empty() || state.artist_seeds.is_empty());
                (state.discovery_query.clone(), vacant)
            }
            Route::Page(Page::Queue) => (String::new(), state.queue.is_empty()),
            Route::Page(Page::Requests) => (String::new(), state.requests.is_empty()),
            Route::Page(Page::Settings | Page::Diagnostics) => (String::new(), false),
        };
        (!vacant).then_some((route, name))
    }

    /// Decides what moves in this frame, before anything is built.
    fn choreograph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flights.begin_frame();
        let (route, opened) = (self.route(), self.collection());
        let moved = self.visits == 0 || route != self.route;
        if moved {
            self.travel = self.route.travel(route);
            let cover = match (self.route, route) {
                (Route::Page(from), Route::Collection(to)) if from == to => opened.clone(),
                (Route::Collection(from), Route::Page(to)) if from == to => self.opened.take(),
                _ => None,
            };
            self.carried = cover.is_some_and(|key| self.flights.depart(key, cx));
            if !self.carried {
                self.flights.land();
            }
            if self.route == Route::SignIn && self.state.connected {
                self.signed_in = Moment::now(cx);
            }
            // An open collection takes its songs with it when it closes. Any
            // other page is still there to fade out.
            self.leaving = match self.route {
                Route::Page(page) if self.visits > 0 && route != Route::SignIn => Some(page),
                _ => None,
            };
            self.route = route;
            self.visits += 1;
            self.page_in = Moment::now(cx);
            // A page someone returns to is as they left it.
            self.list_in = Moment::default();
        }
        self.opened = opened;
        let shelf = self.shelf();
        if shelf != self.shelf {
            let returning = moved && self.travel == Travel::Back;
            if shelf.is_some() && !returning {
                let wait = if moved && self.leaving.is_some() {
                    FADE_THROUGH
                } else {
                    0.
                };
                self.list_in = Moment::after(wait, cx);
            }
            self.shelf = shelf;
        }
        if self.page_in.running(cx) || self.list_in.running(cx) || self.signed_in.running(cx) {
            window.request_animation_frame();
        }
    }

    fn notice(&self, cx: &Context<Self>) -> Reveal {
        let ink = cx.scheme().on_error_container;
        let banner = banner(self.last_error.clone(), cx).child(
            Button::icon_only("dismiss", Symbol::Close, "Dismiss")
                .colors(on_container(ink))
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::DismissError))),
        );
        reveal("notice", self.state.error.is_some(), 0., banner)
    }

    fn login_fields(&self, window: &Window, cx: &Context<Self>) -> Div {
        let pending = self.state.connecting;
        let saved = self.state.can_retry_login;
        let field = |label, input, secure| text_field(input, label, secure, pending, window, cx);
        let methods = connected(
            [(false, "Password"), (true, "API key")].map(|(key, label)| {
                let button = Button::new(label, Emphasis::Tonal, label)
                    .fill()
                    .disabled(pending)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.key_auth != key {
                            clear_secret(&this.secret, window, cx);
                        }
                        this.key_auth = key;
                        cx.notify();
                    }));
                (button, self.key_auth == key)
            }),
        );
        col()
            .w_full()
            .max_w(px(400.))
            .gap_4()
            .child(
                col()
                    .gap_2()
                    .mb_2()
                    .child(
                        div()
                            .type_style(Type::DisplaySmall)
                            .child("Connect to Navidrome"),
                    )
                    .child(supporting(
                        "Use HTTPS and include any path after the server name.",
                        cx,
                    )),
            )
            .when(saved, |body| {
                body.child(self.notice(cx).gap(16.)).child(
                    row()
                        .w_full()
                        .gap_2()
                        .child(
                            Button::new(
                                "retry-saved-login",
                                Emphasis::Tonal,
                                if pending {
                                    "Connecting to Navidrome…"
                                } else {
                                    "Retry saved sign-in"
                                },
                            )
                            .icon(Symbol::Refresh)
                            .fill()
                            .busy(pending)
                            .on_click(
                                cx.listener(|this, _, _, _| this.client.send(Command::RetryLogin)),
                            ),
                        )
                        .child(self.sign_out_button(cx)),
                )
            })
            .child(field("Server address", &self.server, false))
            .child(methods)
            .child(reveal(
                "username",
                !self.key_auth,
                16.,
                field("Username", &self.username, false),
            ))
            .child(field(
                if self.key_auth {
                    "Navidrome API key"
                } else {
                    "Password"
                },
                &self.secret,
                true,
            ))
            .when(!saved, |body| body.child(self.notice(cx).gap(16.)))
            .child(
                row().mt_2().child(
                    Button::new(
                        "connect",
                        Emphasis::Filled,
                        if pending { "Connecting…" } else { "Connect" },
                    )
                    .scale(Scale::M)
                    .fill()
                    .busy(pending && !saved)
                    .disabled(pending && saved)
                    .on_click(cx.listener(|this, _, window, cx| this.login(window, cx))),
                ),
            )
    }

    fn login_form(&self, window: &Window, cx: &Context<Self>) -> Div {
        let s = cx.scheme();
        let diagnostics = |ink: Hsla| {
            Button::new("show-logs", Emphasis::Plain, "Diagnostics")
                .colors(on_container(ink))
                .icon(Symbol::Diagnostics)
                .tab_index(1)
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Diagnostics, cx)))
        };
        // A manual sign-in always has an address. Keep its fields in place.
        // A saved login needs no inputs.
        if self.state.connecting
            && !self.state.can_retry_login
            && self.server.read(cx).value().is_empty()
        {
            return col()
                .size_full()
                .p_6()
                .child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_6()
                        .child(
                            row()
                                .justify_center()
                                .size(px(96.))
                                .rounded_full()
                                .bg(s.primary_container)
                                .child(loading("connecting", 64., s.on_primary_container)),
                        )
                        .child(
                            div()
                                .type_style(Type::TitleLarge)
                                .child("Connecting to Navidrome…"),
                        )
                        .child(div().w_full().max_w(px(480.)).child(self.notice(cx))),
                )
                .child(row().child(diagnostics(s.on_surface_variant)));
        }
        let size = window.viewport_size();
        let side = (f32::from(size.width) * 0.42).round();
        let stage = side.min(f32::from(size.height) - 190.);
        row()
            .size_full()
            .p(px(EDGE))
            .child(
                col()
                    .w(px(side))
                    .h_full()
                    .flex_shrink_0()
                    .rounded(px(28.))
                    .overflow_hidden()
                    .bg(s.primary_container)
                    .p_6()
                    .child(brand(s.on_primary_container))
                    .child(
                        row()
                            .flex_1()
                            .min_h_0()
                            .justify_center()
                            .child(sign_in_shapes(stage, self.page_in, cx)),
                    )
                    .child(
                        row()
                            .ml(px(-12.))
                            .child(diagnostics(s.on_primary_container)),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(glide(&self.scroll.form))
                    .child(
                        div()
                            .id("sign-in")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll.form)
                            .child(
                                row()
                                    .min_h(size.height - px(2. * EDGE))
                                    .justify_center()
                                    .px_8()
                                    .py_6()
                                    .child(self.login_fields(window, cx)),
                            ),
                    ),
            )
    }
}

/// The app's mark as a record among the shapes its controls are made of. They
/// roll into place one after the other.
fn sign_in_shapes(stage: f32, since: Moment, cx: &App) -> Div {
    let s = cx.scheme();
    let mut order = 0.;
    let mut at = |x: f32, y: f32, shape: Shape, side: f32, color: Hsla, turn: f32| {
        let delay = 0.07 * order;
        order += 1.;
        let grown = since.travel(delay, SLOW, cx);
        let side = side * grown.max(0.01);
        let turn = turn - 1.6 * (1. - grown);
        div()
            .opacity(since.fade(delay, cx))
            .absolute()
            .left(px((x - side / 2.) * stage))
            .top(px((y - side / 2.) * stage))
            .child(shape.turned(side * stage, color, turn))
    };
    div()
        .relative()
        .size(px(stage))
        .flex_shrink_0()
        .child(at(0.79, 0.24, Shape::Sunny, 0.34, s.tertiary, 0.2))
        .child(at(0.2, 0.8, Shape::Pill, 0.4, s.secondary, 0.))
        .child(at(0.5, 0.5, Shape::Cookie9, 0.72, s.primary, 0.12))
        .child(at(0.82, 0.8, Shape::Clover, 0.2, s.inverse_primary, 0.4))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path("music/mark.svg")
                        .size(px(stage * 0.34))
                        .text_color(s.on_primary)
                        .opacity(since.fade(0.3, cx)),
                ),
        )
}

fn focus_if_blank(input: &Entity<InputState>, window: &mut Window, cx: &mut App) -> bool {
    if !input.read(cx).value().trim().is_empty() {
        return false;
    }
    input.focus_handle(cx).focus(window, cx);
    true
}

fn clear_secret(input: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    input.update(cx, |state, cx| {
        state.set_value("", window, cx);
        state.set_masked(true, window, cx);
    });
}

// Keep the scrolling page and the transport in sibling render trees. Clock
// ticks can then repaint the player without laying out the entire library.
struct MusicWindow(Entity<Shell>);

impl Render for MusicWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.0.read(cx);
        let s = cx.scheme();
        if shell.signed_in.running(cx) {
            window.request_animation_frame();
        }
        // The player comes up from below the window after signing in.
        let below = 1. - shell.signed_in.travel(0.08, DEFAULT, cx);
        shortcuts::Shortcuts::listen(&shell.shortcuts, col(), cx)
            .image_cache(shell.images.clone())
            .size_full()
            .bg(s.surface_container)
            .text_color(s.on_surface)
            .type_style(Type::BodyMedium)
            .child(
                self.0
                    .clone()
                    .cached(StyleRefinement::default().w_full().flex_1().min_h_0()),
            )
            .when(shell.state.connected, |el| {
                el.child(
                    div()
                        .relative()
                        .top(px((PLAYER_HEIGHT + 2. * EDGE) * below))
                        .p(px(EDGE))
                        .flex_shrink_0()
                        .child(shell.player.clone()),
                )
            })
    }
}

fn main() -> anyhow::Result<()> {
    let dirs = ProjectDirs::from("app", "UnnamedMusic", "UnnamedMusic")
        .ok_or_else(|| anyhow::anyhow!("Could not find your application data directory."))?;
    let root: PathBuf = dirs.data_local_dir().into();
    let choices = appearance::load(&root);
    let output = choices.output.as_ref().map(|output| output.id.clone());
    let (client, sound) = sound::Sound::open(root.clone(), output);
    gpui_platform::application()
        .with_assets(DesktopAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            menu::init(cx);
            appearance::install(choices, cx);
            let session = client.clone();
            let home = root.clone();
            cx.on_app_quit(move |cx| {
                // GPUI soon stops waiting for quit handlers. Start the save,
                // then write the small file here, where nothing cuts it off.
                let session = session.clone();
                let saved = cx.background_spawn(async move { session.checkpoint().await });
                appearance::finish(&home, cx.global::<appearance::Choices>());
                saved
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let startup = client.clone();
            let bounds = Bounds::centered(None, size(px(1190.), px(800.)), cx);
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(850.), px(640.))),
                    #[cfg(target_os = "linux")]
                    icon: Some(window_icon()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Unnamed Music".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    appearance::follow(window, cx);
                    let view = cx.new(|cx| {
                        Shell::new(window, cx, client, sound, appearance::Appearance::new(root))
                    });
                    let app = cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            appearance::follow(window, cx);
                        })
                        .detach();
                        // Windows only says so when asked, and this is the
                        // moment someone comes back from its settings.
                        cx.observe_window_activation(window, |_, window, cx| {
                            if window.is_window_active() {
                                gpui_base::apply_system_reduce_motion(cx);
                            }
                        })
                        .detach();
                        MusicWindow(view)
                    });
                    cx.new(|cx| Root::new(app, window, cx))
                },
            );
            cx.spawn(async move |cx| {
                if opening.await.is_ok() {
                    cx.update(|cx| cx.activate(true));
                } else {
                    // There is no window to host a GPUI error or emit a
                    // close event. Avoid leaving a hidden process running.
                    startup.send(Command::WindowUnavailable);
                    report_window_failure();
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    Ok(())
}

fn report_window_failure() {
    const MESSAGE: &str = "Unnamed Music couldn't open its window. Check your display and graphics driver, then try again.";
    eprintln!("{MESSAGE}");
    #[cfg(windows)]
    {
        use windows_sys::{
            Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
            core::w,
        };
        // The Windows release has no console. Both UTF-16 strings are
        // nul-terminated and valid until the modal call returns.
        let text: Vec<_> = MESSAGE.encode_utf16().chain([0]).collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                w!("Unnamed Music"),
                MB_ICONERROR | MB_OK,
            );
        }
    }
}

#[cfg(target_os = "linux")]
fn window_icon() -> Arc<image::RgbaImage> {
    let bytes = include_bytes!("../../../assets/icon.ico");
    let icon = image::load_from_memory_with_format(bytes, image::ImageFormat::Ico)
        .expect("bundled window icon");
    Arc::new(icon.into_rgba8())
}
