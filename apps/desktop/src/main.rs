#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod browser;
mod player;
mod playlists;
mod sound;

use directories::ProjectDirs;
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Icon, Root, Selectable, Sizable, Theme, ThemeMode, WindowExt,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
};
use gpui_kit_assets::{AllAssets, IconName as Glyph};
use music_core::{Client, Command, Connection, Credentials, LidarrConnection, Snapshot};
use std::{path::PathBuf, sync::Arc, time::Duration};

const GROUND: u32 = 0x151618;
const PANEL: u32 = 0x1e1f22;
const ACTIVE: u32 = 0x333438;
const TEXT: u32 = 0xf6f6f7;
const MUTED: u32 = 0xb3b4bc;
const ACCENT: u32 = 0xff6975;
const LINE: u32 = 0x303137;

fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn secondary(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(MUTED)).child(text.into())
}
fn symbol(icon: Glyph, size: f32) -> Svg {
    svg().path(icon.path()).size(px(size)).flex_shrink_0()
}
fn mark(size: f32) -> Div {
    row()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.26))
        .justify_center()
        .bg(rgb(0xda3247))
        .text_color(rgb(0xffffff))
        .font_weight(FontWeight::BOLD)
        .text_size(px(size * 0.40))
        .child("UM")
}
fn icon_button(id: impl Into<ElementId>, name: &'static str, icon: Glyph) -> Button {
    Button::new(id)
        .ghost()
        .icon(Icon::new(icon))
        .tooltip(name)
        .accessibility_label(name)
}
fn cover(file: Option<&str>, width: f32) -> Div {
    let base = row()
        .size(px(width))
        .flex_shrink_0()
        .justify_center()
        .rounded(px((width * 0.05).clamp(4., 10.)))
        .overflow_hidden()
        .bg(rgb(0x28292e))
        .text_color(rgb(0x777880));
    match file {
        Some(file) => base.child(
            img(PathBuf::from(file))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(px((width * 0.05).clamp(4., 10.))),
        ),
        None => base.child(symbol(Glyph::Disc3, width * 0.38).text_color(rgb(0x777880))),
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
    playlist_name: Entity<InputState>,
    show_saved: bool,
    adding: Option<music_core::Track>,
    removing: Option<(usize, String)>,
    playlist_scroll: UniformListScrollHandle,
    queue_scroll: UniformListScrollHandle,
    copied: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        client: Arc<Client>,
        sound: sound::Sound,
    ) -> Self {
        let mut field = |name: &'static str, secure: bool| {
            cx.new(|cx| InputState::new(window, cx).placeholder(name).masked(secure))
        };
        let server = field("https://music.example.com", false);
        let username = field("Username", false);
        let secret = field("", true);
        let lid_server = field("https://lidarr.example.com", false);
        let lid_key = field("", true);
        let root = field("Optional for a single root folder", false);
        let query = field("Search albums, artists and songs", false);
        let discovery = field("Search for an album or artist", false);
        let log_filter = field("Filter events", false);
        let playlist_name = field("Playlist name", false);
        let mut subscriptions = Vec::new();
        for control in [&secret, &server, &username] {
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
        for (control, page) in [(&query, Page::Library), (&discovery, Page::Discover)] {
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
        subscriptions.push(cx.subscribe(&log_filter, |_, _, _: &InputEvent, cx| cx.notify()));
        subscriptions.push(cx.subscribe(
            &playlist_name,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.create_playlist(cx);
                }
                cx.notify();
            },
        ));
        let mut changes = client.subscribe();
        let state = changes.borrow_and_update().clone();
        let mut playing = state.playing;
        let player = cx.new(|cx| player::Player::new(client.clone(), cx));
        cx.spawn_in(window, async move |this, cx| {
            loop {
                if playing {
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;
                } else if changes.changed().await.is_err() {
                    break;
                }
                let view = changes.borrow_and_update().clone();
                playing = view.playing;
                if this
                    .update_in(cx, |this, window, cx| {
                        this.sound.update(view.playing);
                        let changed = view.revision != this.state.revision;
                        if changed {
                            if this.state.connected && !view.connected {
                                this.page = Page::Library;
                                this.adding = None;
                                this.removing = None;
                                this.show_saved = false;
                                for input in [
                                    &this.query,
                                    &this.discovery,
                                    &this.lid_key,
                                    &this.playlist_name,
                                ] {
                                    input.update(cx, |field, cx| field.set_value("", window, cx));
                                }
                            }
                            if view.playlists.saved > this.state.playlists.saved {
                                this.adding = None;
                                this.removing = None;
                                this.playlist_name
                                    .update(cx, |field, cx| field.set_value("", window, cx));
                                this.show_saved = true;
                                let saved = view.playlists.saved;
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
                            this.state = view;
                            cx.notify();
                        }
                        if changed || this.state.playing {
                            this.player.update(cx, |player, cx| {
                                player.update(this.state.clone(), window, cx)
                            });
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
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
            playlist_name,
            show_saved: false,
            adding: None,
            removing: None,
            playlist_scroll: UniformListScrollHandle::new(),
            queue_scroll: UniformListScrollHandle::new(),
            copied: false,
            _subscriptions: subscriptions,
        }
    }

    fn login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.connecting {
            return;
        }
        let secret = self.secret.read(cx).value().to_string();
        let credentials = if self.key_auth {
            Credentials::ApiKey(secret)
        } else {
            Credentials::Password {
                username: self.username.read(cx).value().into(),
                password: secret,
            }
        };
        self.secret
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.client.send(Command::Connect(Connection {
            server: self.server.read(cx).value().into(),
            credentials,
        }));
    }
    fn connect_lidarr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.client.send(Command::ConnectLidarr(LidarrConnection {
            server: self.lid_server.read(cx).value().into(),
            api_key: self.lid_key.read(cx).value().into(),
            root: self.root.read(cx).value().into(),
        }));
        self.lid_key
            .update(cx, |state, cx| state.set_value("", window, cx));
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
        self.removing = None;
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

    fn field(&self, title: &'static str, input: &Entity<InputState>, secure: bool) -> Div {
        col()
            .gap_1p5()
            .child(div().font_weight(FontWeight::MEDIUM).text_sm().child(title))
            .child(
                Input::new(input)
                    .aria_label(title)
                    .large()
                    .when(secure, |input| input.mask_toggle()),
            )
    }
    fn notice(&self, cx: &Context<Self>) -> Div {
        let Some(message) = self.state.error.clone() else {
            return div();
        };
        row()
            .w_full()
            .gap_2()
            .px_3()
            .py_2()
            .bg(rgb(0x40252b))
            .rounded_md()
            .text_sm()
            .text_color(rgb(0xffced1))
            .child(symbol(Glyph::CircleAlert, 17.).text_color(rgb(0xffced1)))
            .child(div().flex_1().child(message))
            .child(
                icon_button("dismiss", "Dismiss", Glyph::X)
                    .small()
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::DismissError))),
            )
    }
    fn login_form(&self, cx: &Context<Self>) -> Div {
        let pending = self.state.connecting;
        let selector = row().gap_1().rounded_lg().p_1().bg(rgb(0x26272b)).children(
            [(false, "Password"), (true, "API key")].map(|(key, label)| {
                Button::new(label)
                    .label(label)
                    .ghost()
                    .flex_1()
                    .when(self.key_auth == key, |button| {
                        button.icon(Icon::new(Glyph::Check))
                    })
                    .selected(self.key_auth == key)
                    .aria_selected(self.key_auth == key)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.key_auth != key {
                            this.secret
                                .update(cx, |state, cx| state.set_value("", window, cx));
                        }
                        this.key_auth = key;
                        cx.notify();
                    }))
            }),
        );
        col().size_full().items_center().justify_center().child(
            col()
                .w(px(388.))
                .min_h(px(558.))
                .gap_4()
                .child(
                    col()
                        .gap_2()
                        .mb_2()
                        .child(mark(50.))
                        .child(
                            div()
                                .mt_2()
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .child("Connect to Navidrome"),
                        )
                        .child(secondary("Sign in to listen to your music library.")),
                )
                .child(self.field("Server address", &self.server, false))
                .child(selector)
                .when(!self.key_auth, |body| {
                    body.child(self.field("Username", &self.username, false))
                })
                .child(self.field(
                    if self.key_auth {
                        "Navidrome API key"
                    } else {
                        "Password"
                    },
                    &self.secret,
                    true,
                ))
                .when(self.state.error.is_some(), |body| {
                    body.child(self.notice(cx))
                })
                .child(
                    Button::new("connect")
                        .w_full()
                        .primary()
                        .large()
                        .label(if pending { "Connecting…" } else { "Connect" })
                        .disabled(pending)
                        .on_click(cx.listener(|this, _, window, cx| this.login(window, cx))),
                )
                .child(
                    Button::new("show-logs")
                        .ghost()
                        .label("Diagnostics")
                        .small()
                        .on_click(
                            cx.listener(|this, _, _, cx| this.navigate(Page::Diagnostics, cx)),
                        ),
                ),
        )
    }
}

fn main() -> anyhow::Result<()> {
    let dirs = ProjectDirs::from("app", "UnnamedMusic", "UnnamedMusic")
        .ok_or_else(|| anyhow::anyhow!("Could not find your application data directory."))?;
    let (client, sound) = sound::Sound::open(dirs.data_local_dir().into());
    gpui_platform::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            Theme::update(cx, |theme| {
                let c = &mut theme.colors;
                c.primary = rgb(0xd32741).into();
                c.primary_hover = rgb(0xdf3149).into();
                c.primary_active = rgb(0xb62238).into();
                c.primary_foreground = rgb(0xffffff).into();
                c.button_primary = c.primary;
                c.button_primary_foreground = c.primary_foreground;
                c.button_primary_hover = c.primary_hover;
                c.button_primary_active = c.primary_active;
                c.ring = rgb(ACCENT).into();
                c.slider_bar = rgb(ACCENT).into();
                c.slider_thumb = rgb(TEXT).into();
                c.background = rgb(GROUND).into();
                c.foreground = rgb(TEXT).into();
                c.muted_foreground = rgb(MUTED).into();
            });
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
            let bounds = Bounds::centered(None, size(px(1190.), px(800.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(850.), px(640.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Unnamed Music".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| Shell::new(window, cx, client, sound));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}
