#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
mod artwork;
mod browser;
mod diagnostics;
mod discovery;
mod keyboard;
mod layout;
mod library;
mod material;
mod player;
mod playlists;
mod sound;
mod speed;
mod tracks;

use layout::*;
use material::*;

use directories::ProjectDirs;
use gpui::{prelude::*, *};
use gpui_component::{
    Root, WindowExt,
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
    navigation: keyboard::Navigation,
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
    route: Route,
    travel: Travel,
    visits: usize,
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
        let player = cx.new(|cx| player::Player::new(client.clone(), window, cx));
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
            navigation: keyboard::Navigation::new(cx),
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
            route: Route::SignIn,
            travel: Travel::Across,
            visits: 0,
            subscriptions: Vec::new(),
        };
        shell.bind_inputs(window, cx);
        shell
    }

    fn apply(&mut self, view: Arc<Snapshot>, window: &mut Window, cx: &mut Context<Self>) {
        self.sound.update(&view);
        if view.revision == self.state.revision {
            return;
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
        self.update_navigation(&previous, window, cx);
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

    fn notice(&self, cx: &Context<Self>) -> Option<Div> {
        let message = self.state.error.clone()?;
        let ink = cx.scheme().on_error_container;
        Some(
            banner(message, cx).child(
                Button::icon_only("dismiss", Symbol::Close, "Dismiss")
                    .colors(on_container(ink))
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::DismissError))),
            ),
        )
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
                body.children(self.notice(cx)).child(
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
            .when(!self.key_auth, |body| {
                body.child(field("Username", &self.username, false))
            })
            .child(field(
                if self.key_auth {
                    "Navidrome API key"
                } else {
                    "Password"
                },
                &self.secret,
                true,
            ))
            .when(!saved, |body| body.children(self.notice(cx)))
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
                        .children(self.notice(cx).map(|notice| notice.max_w(px(480.)))),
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
                            .child(sign_in_shapes(stage, cx)),
                    )
                    .child(
                        row()
                            .ml(px(-12.))
                            .child(diagnostics(s.on_primary_container)),
                    ),
            )
            .child(
                div()
                    .id("sign-in")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        row()
                            .min_h(size.height - px(2. * EDGE))
                            .justify_center()
                            .px_8()
                            .py_6()
                            .child(self.login_fields(window, cx)),
                    ),
            )
    }
}

/// The app's mark as a record among the shapes its controls are made of.
fn sign_in_shapes(stage: f32, cx: &App) -> Div {
    let s = cx.scheme();
    let at = |x: f32, y: f32, shape: Shape, side: f32, color: Hsla, turn: f32| {
        div()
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
                        .text_color(s.on_primary),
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.0.read(cx);
        let s = cx.scheme();
        col()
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
    let accent = appearance::load(&root);
    let (client, sound) = sound::Sound::open(root.clone());
    gpui_platform::application()
        .with_assets(DesktopAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            material::install(accent, cx);
            let session = client.clone();
            cx.on_app_quit(move |_| {
                let session = session.clone();
                async move { session.checkpoint().await }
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
                    let view = cx.new(|cx| {
                        Shell::new(window, cx, client, sound, appearance::Appearance::new(root))
                    });
                    let app = cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            follow_appearance(window.appearance(), cx);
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
