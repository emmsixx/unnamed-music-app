//! The Settings page: what this device remembers, what the account does, and
//! where the servers are.
use super::*;
use appearance::{Animations, Choices, Mode, PlayerColor};
use gpui_component::scroll::ScrollableElement;
use music_core::{COVER_LIMITS, Leveling, Quality};
use sound::OutputDevice;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

/// The outputs the drivers reported when Settings opened.
pub(super) struct Outputs {
    pub open: bool,
    /// The button that opens the list.
    pub focus: FocusHandle,
    list: Option<Vec<OutputDevice>>,
    asking: Option<Task<()>>,
}

impl Outputs {
    pub fn new(cx: &App) -> Self {
        Self {
            open: false,
            focus: cx.focus_handle(),
            list: None,
            asking: None,
        }
    }
}

/// The system stays awake for as long as the task lives.
#[derive(Default)]
pub(super) struct Awake {
    hold: Option<Task<()>>,
    refused: bool,
}

fn output_detail(chosen: Option<&OutputDevice>, list: Option<&[OutputDevice]>) -> String {
    match (chosen, list) {
        (None, _) => "System default".into(),
        (Some(chosen), Some(list)) if !list.iter().any(|d| d.id == chosen.id) => {
            format!("Using the system default. {} isn’t connected.", chosen.name)
        }
        (Some(chosen), _) => chosen.name.clone(),
    }
}

/// A chosen output that is unplugged keeps its place, so it still shows as
/// the choice.
fn output_choices(
    chosen: Option<&OutputDevice>,
    list: Option<&[OutputDevice]>,
) -> Vec<Option<OutputDevice>> {
    let list = list.unwrap_or_default();
    let away = chosen.filter(|chosen| !list.iter().any(|d| d.id == chosen.id));
    std::iter::once(None)
        .chain(list.iter().chain(away).cloned().map(Some))
        .collect()
}

/// Small amounts show too, so clearing can be seen to work while the playing
/// song keeps its cover.
fn cover_size(bytes: u64) -> String {
    match bytes {
        0..MIB => format!("{} KB", bytes.div_ceil(KIB)),
        _ => format!("{} MB", bytes / MIB),
    }
}

fn limit_name(mib: u32) -> String {
    if mib < 1024 {
        format!("{mib} MB")
    } else {
        format!("{} GB", mib / 1024)
    }
}

fn section(title: &'static str) -> Div {
    col().w_full().gap(px(SEGMENT_GAP)).child(
        div()
            .id(title)
            .role(Role::Heading)
            .type_style(Type::TitleLarge)
            .pb_2()
            .child(title),
    )
}

fn segment(first: bool, last: bool, cx: &App) -> Div {
    let el = col()
        .w_full()
        .px_4()
        .py_3()
        .bg(cx.scheme().surface_container);
    rounded(el, material::segment(first, last, 0.))
}

/// The control sits at the end of its row, or under the text when the window
/// has no room for both.
fn setting(
    icon: Symbol,
    title: &'static str,
    detail: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    setting_with(icon, title, supporting(detail, cx), control, cx)
}

fn setting_with(
    icon: Symbol,
    title: &'static str,
    detail: Div,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row()
        .w_full()
        .min_h(px(48.))
        .gap_4()
        .child(icon.el(24.).text_color(cx.scheme().on_surface_variant))
        .child(
            row()
                .flex_1()
                .min_w_0()
                .flex_wrap()
                .gap_x_4()
                .gap_y_3()
                .child(
                    col()
                        .flex_grow(1.)
                        .flex_shrink(1.)
                        .flex_basis(px(260.))
                        .min_w_0()
                        .child(div().type_style(Type::TitleMedium).child(title))
                        .child(detail),
                )
                .child(div().flex_shrink_0().child(control)),
        )
}

/// One of a few, side by side.
fn options<T: Copy + PartialEq + 'static>(
    name: &'static str,
    items: impl IntoIterator<Item = (T, SharedString)>,
    chosen: T,
    choose: impl Fn(&mut Shell, T, &mut Window, &mut Context<Shell>) + Copy + 'static,
    cx: &Context<Shell>,
) -> Div {
    let buttons = items
        .into_iter()
        .enumerate()
        .map(|(index, (value, label))| {
            let button = Button::new((name, index), Emphasis::Tonal, label.clone())
                .accessibility_label(format!("{name}: {label}"))
                .on_click(cx.listener(move |this, _, window, cx| choose(this, value, window, cx)));
            (button, value == chosen)
        });
    connected(buttons)
}

impl Shell {
    /// Ask once for each time playback starts, not for every update.
    pub(super) fn keep_awake(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.global::<Choices>().awake;
        let wanted = chosen && self.state.connected && self.state.playing;
        self.awake.refused &= chosen;
        if wanted == self.awake.hold.is_some() {
            return;
        }
        self.awake.hold = wanted.then(|| {
            let request = cx.prevent_idle_sleep("Playing music");
            cx.spawn(async move |this, cx| {
                let guard = request.await;
                let _ = this.update(cx, |this, cx| {
                    if this.awake.refused != guard.is_err() {
                        this.awake.refused = guard.is_err();
                        cx.notify();
                    }
                });
                if guard.is_ok() {
                    std::future::pending::<()>().await;
                }
            })
        });
    }

    pub(super) fn list_outputs(&mut self, cx: &mut Context<Self>) {
        let list = self.sound.list_outputs();
        self.outputs.asking = Some(cx.spawn(async move |this, cx| {
            if let Ok(list) = list.recv().await {
                let _ = this.update(cx, |this, cx| {
                    this.outputs.list = Some(list);
                    cx.notify();
                });
            }
        }));
    }

    pub(super) fn settings_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // The colors on this page have hover circles that reach outside it.
        let gutter = px(SCROLL_GUTTER);
        let content = col()
            .w_full()
            .max_w(px(720.))
            .gap_8()
            .pb(px(MARGIN))
            .child(Self::page_bar().child(Self::heading("Settings")))
            .child(self.appearance_section(window, cx))
            .child(self.playback_section(window, cx))
            .child(self.server_section(window, cx))
            .child(self.storage_section(cx))
            .child(Self::shortcut_section(cx))
            .child(self.about_section(cx));
        col().child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .mx(-gutter)
                .child(glide(&self.scroll.form))
                .child(
                    div()
                        .id("settings-page")
                        .size_full()
                        .px(gutter)
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll.form)
                        .child(content),
                )
                .vertical_scrollbar(&self.scroll.form),
        )
    }

    fn appearance_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let choices = cx.global::<Choices>().clone();
        let choose = cx.listener(|this, accent: &Accent, window, cx| {
            let accent = *accent;
            this.choose(|c| c.accent = accent, window, cx);
        });
        let colors = swatches(
            "Theme color",
            cx.accent(),
            move |accent, window, cx| choose(&accent, window, cx),
            window,
            cx,
        );
        let modes = options(
            "Light or dark",
            Mode::ALL.iter().map(|&mode| (mode, mode.name().into())),
            choices.mode,
            |this, mode, window, cx| this.choose(|c| c.mode = mode, window, cx),
            cx,
        );
        let player = options(
            "Player color",
            [
                (PlayerColor::Cover, "Album cover".into()),
                (PlayerColor::Theme, "Theme color".into()),
            ],
            choices.player,
            |this, player, window, cx| this.choose(|c| c.player = player, window, cx),
            cx,
        );
        let animations = options(
            "Animations",
            Animations::ALL
                .iter()
                .map(|&item| (item, item.name().into())),
            choices.animations,
            |this, item, window, cx| this.choose(|c| c.animations = item, window, cx),
            cx,
        );
        section("Appearance")
            .child(segment(true, false, cx).child(setting(
                Symbol::Contrast,
                "Light or dark",
                match choices.mode {
                    Mode::System => "Follows your system",
                    Mode::Light => "Always light",
                    Mode::Dark => "Always dark",
                },
                modes,
                cx,
            )))
            .child(
                segment(false, false, cx)
                    .gap_2()
                    .child(setting(
                        Symbol::Palette,
                        "Theme color",
                        cx.accent().name(),
                        div(),
                        cx,
                    ))
                    // Lines the first color up with the text above it.
                    .child(div().pl(px(36.)).child(colors)),
            )
            .child(segment(false, false, cx).child(setting(
                Symbol::Album,
                "Player color",
                match choices.player {
                    PlayerColor::Cover => "Changes with the cover that is playing",
                    PlayerColor::Theme => "Matches the rest of the app",
                },
                player,
                cx,
            )))
            .child(segment(false, true, cx).child(setting(
                Symbol::Animation,
                "Animations",
                match choices.animations {
                    Animations::System if cx.reduce_motion() => {
                        "Reduced, as animations are turned off in your system"
                    }
                    Animations::System => "Follows your system",
                    Animations::Full => "Always on, even if your system turns them off",
                    Animations::Reduced => "Fades only, nothing moves",
                },
                animations,
                cx,
            )))
    }

    fn playback_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let preferences = self.state.preferences;
        let chosen = cx.global::<Choices>().output.clone();
        let list = self.outputs.list.as_deref();
        let open = self.outputs.open;
        let change = Button::new(
            "change-output",
            Emphasis::Tonal,
            if open { "Done" } else { "Change" },
        )
        .accessibility_label(if open {
            "Close the list of output devices"
        } else {
            "Change output device"
        })
        .track_focus(&self.outputs.focus)
        .on_click(cx.listener(|this, _, _, cx| {
            this.outputs.open = !this.outputs.open;
            if this.outputs.open {
                this.list_outputs(cx);
            }
            cx.notify();
        }));
        let devices = output_choices(chosen.as_ref(), list);
        let names = devices
            .iter()
            .map(|device| {
                device
                    .as_ref()
                    .map_or("System default".into(), |device| device.name.clone().into())
            })
            .collect();
        let picked = devices.iter().position(|device| {
            device.as_ref().map(|d| &d.id) == chosen.as_ref().map(|chosen| &chosen.id)
        });
        let pick = cx.listener(move |this, index: &usize, window, cx| {
            let output = devices[*index].clone();
            this.choose(|c| c.output = output, window, cx);
        });
        let outputs = radio_rows(
            "outputs",
            "Output device",
            names,
            picked,
            move |index, window, cx| pick(&index, window, cx),
            window,
            cx,
        );
        let quality = options(
            "Streaming quality",
            Quality::ALL.map(|quality| {
                let name = quality
                    .kbps()
                    .map_or("Original".into(), |kbps| format!("{kbps} kbps").into());
                (quality, name)
            }),
            preferences.quality,
            |this, quality, _, _| this.client.send(Command::Quality(quality)),
            cx,
        );
        let quality_detail = match preferences.quality.kbps() {
            None => "Plays each file as it is on your server",
            Some(_) => "MP3 for larger files, from the next song",
        };
        let leveling = options(
            "Volume leveling",
            [
                (Leveling::Off, "Off".into()),
                (Leveling::Song, "Song".into()),
                (Leveling::Album, "Album".into()),
            ],
            preferences.leveling,
            |this, mode, _, _| this.client.send(Command::Leveling(mode)),
            cx,
        );
        let leveling_detail = match preferences.leveling {
            Leveling::Off => "Plays at the recorded level",
            Leveling::Song => "Evens out songs with ReplayGain tags",
            Leveling::Album => "Keeps volume differences within albums",
        };
        let report = cx.listener(|this, on: &bool, _, _| {
            this.client.send(Command::ReportPlays(*on));
        });
        let plays = switch(
            "report-plays",
            "Count plays on Navidrome",
            preferences.report_plays,
            move |on, window, cx| report(&on, window, cx),
            window,
            cx,
        );
        let ask = cx.listener(|this, on: &bool, _, _| {
            this.client.send(Command::AskReplace(*on));
        });
        let ask = switch(
            "ask-replace",
            "Ask before replacing the queue",
            preferences.ask_replace,
            move |on, window, cx| ask(&on, window, cx),
            window,
            cx,
        );
        let media = cx.listener(|this, on: &bool, window, cx| {
            this.choose(|c| c.media_keys_off = !on, window, cx);
        });
        let media = switch(
            "media-keys",
            "System media controls",
            !cx.global::<Choices>().media_keys_off,
            move |on, window, cx| media(&on, window, cx),
            window,
            cx,
        );
        let awake = cx.global::<Choices>().awake;
        let hold = cx.listener(|this, on: &bool, window, cx| {
            let on = *on;
            this.choose(|c| c.awake = on, window, cx);
        });
        let hold = switch(
            "stay-awake",
            "Keep the computer awake",
            awake,
            move |on, window, cx| hold(&on, window, cx),
            window,
            cx,
        );
        section("Playback")
            .child(segment(true, false, cx).child(setting_with(
                Symbol::Speaker,
                "Output device",
                // A long name must not move the list below it.
                supporting(output_detail(chosen.as_ref(), list), cx).truncate(),
                change,
                cx,
            )))
            .child(reveal("output-list", open, SEGMENT_GAP, outputs))
            .child(segment(false, false, cx).child(setting(
                Symbol::Note,
                "Streaming quality",
                quality_detail,
                quality,
                cx,
            )))
            .child(segment(false, false, cx).child(setting(
                Symbol::Equalizer,
                "Volume leveling",
                leveling_detail,
                leveling,
                cx,
            )))
            .child(segment(false, false, cx).child(setting(
                Symbol::Queue,
                "Ask before replacing the queue",
                "When you play something else after adding songs",
                ask,
                cx,
            )))
            .child(segment(false, false, cx).child(setting(
                Symbol::Count,
                "Count plays on Navidrome",
                "Sent after half a song or four minutes. Navidrome passes plays on to services you linked there, such as Last.fm.",
                plays,
                cx,
            )))
            .child(segment(false, false, cx).child(setting(
                Symbol::Next,
                "System media controls",
                "Show the song and use media keys or headset buttons",
                media,
                cx,
            )))
            .child(segment(false, true, cx).child(setting(
                Symbol::Coffee,
                "Keep the computer awake",
                if self.awake.refused {
                    "Your system didn’t allow it"
                } else {
                    "It won’t go to sleep while music plays"
                },
                hold,
                cx,
            )))
    }

    fn server_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let account = self.state.account.as_deref();
        let detail = account.map_or("Connected to your library".into(), |account| {
            let who = account.username.as_ref().map_or_else(
                || "Signed in with an API key".into(),
                |name| format!("Signed in as {name}"),
            );
            let server = &account.server;
            match &account.version {
                Some(version) => format!("{who} · Version {version}\n{server}"),
                None => format!("{who}\n{server}"),
            }
        });
        let navidrome = setting(
            Symbol::Server,
            "Navidrome",
            detail,
            self.sign_out_button(cx),
            cx,
        );
        let body = section("Servers").child(segment(true, false, cx).child(navidrome));
        let connected = self.state.lidarr_connected;
        let saved = self.state.can_retry_lidarr;
        let pending = self.state.lidarr_connecting;
        let detail = if connected {
            "Connected for album requests. New artists use the root folder’s default profiles."
        } else if pending {
            "Connecting to Lidarr…"
        } else if saved {
            "Saved connection unavailable"
        } else {
            "Request one album at a time from Discover."
        };
        let actions = row()
            .gap_2()
            .when(saved, |el| {
                el.child(
                    Button::new("retry-lidarr", Emphasis::Tonal, "Retry")
                        .icon(Symbol::Refresh)
                        .accessibility_label("Retry saved Lidarr connection")
                        .busy(pending)
                        .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RetryLidarr))),
                )
            })
            .when(connected || saved, |el| {
                let (label, name, title) = if saved {
                    (
                        "Forget",
                        "Forget saved Lidarr connection",
                        "Forget saved Lidarr connection?",
                    )
                } else {
                    ("Disconnect", "Disconnect Lidarr", "Disconnect Lidarr?")
                };
                el.child(
                    Button::new("unlink", Emphasis::Outlined, label)
                        .accessibility_label(name)
                        .disabled(pending)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let client = this.client.clone();
                            confirm(
                                Confirm {
                                    title: title.into(),
                                    detail: "The saved key will be removed. Requests already sent to Lidarr will keep running.".into(),
                                    action: label,
                                },
                                move |_, _| client.send(Command::DisconnectLidarr),
                                window,
                                cx,
                            );
                        })),
                )
            });
        let lidarr = setting(Symbol::Download, "Lidarr", detail, actions, cx);
        if connected {
            return body.child(segment(false, true, cx).child(lidarr));
        }
        let s = cx.scheme();
        let field = |label, input, secure| {
            text_field(
                input,
                label,
                secure,
                pending || self.state.connecting,
                window,
                cx,
            )
        };
        let connect = Button::new(
            "link",
            Emphasis::Filled,
            if pending {
                "Connecting…"
            } else {
                "Connect Lidarr"
            },
        )
        .busy(pending)
        .on_click(cx.listener(|this, _, window, cx| this.connect_lidarr(window, cx)));
        body.child(segment(false, false, cx).child(lidarr)).child(
            segment(false, true, cx)
                .py_4()
                        .gap_4()
                        .child(
                            row()
                                .gap_4()
                                .child(
                                    field("Server address", &self.lid_server, false)
                                        .flex_1()
                                        .min_w_0(),
                                )
                                .child(
                                    field("Lidarr API key", &self.lid_key, true)
                                        .flex_1()
                                        .min_w_0(),
                                ),
                        )
                        .child(
                            col()
                                .gap(px(4.))
                                .child(field(
                                    "Root folder path on the server",
                                    &self.root,
                                    false,
                                ))
                                .child(
                                    div()
                                        .type_style(Type::BodySmall)
                                        .text_color(s.on_surface_variant)
                                        .px_4()
                                        .child("Choose a folder that Navidrome scans. Only the requested album is monitored."),
                                ),
                        )
                        .child(row().justify_end().child(connect)),
        )
    }

    fn storage_section(&self, cx: &Context<Self>) -> Div {
        let limit = self.state.preferences.cover_limit;
        let clearing = self.state.clearing_covers;
        let used = self.state.cover_bytes;
        let detail = match used {
            _ if clearing => "Clearing…".into(),
            None => "Measuring…".into(),
            Some(0) => "None saved yet".into(),
            Some(bytes) => format!("{} on this device", cover_size(bytes)),
        };
        let clear = Button::new("clear-covers", Emphasis::Outlined, "Clear")
            .accessibility_label("Clear saved covers")
            .busy(clearing)
            .disabled(clearing || used.is_none_or(|bytes| bytes == 0))
            .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ClearCovers)));
        let limits = options(
            "Space for covers",
            COVER_LIMITS.map(|mib| (mib, limit_name(mib).into())),
            limit,
            |this, mib, _, _| this.client.send(Command::CoverLimit(mib)),
            cx,
        );
        section("Storage")
            .child(segment(true, false, cx).child(setting(
                Symbol::Image,
                "Saved covers",
                detail,
                clear,
                cx,
            )))
            .child(segment(false, true, cx).child(setting(
                Symbol::Drive,
                "Space for covers",
                "Those unseen for longest go first",
                limits,
                cx,
            )))
    }

    fn shortcut_section(cx: &App) -> Div {
        const COMMAND: &str = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        const SHIFT: &str = if cfg!(target_os = "macos") {
            "⇧"
        } else {
            "Shift"
        };
        let shortcuts: [(&str, &[&str]); 12] = [
            ("Play or pause", &["Space"]),
            ("Next song", &[COMMAND, "→"]),
            ("Previous song, or restart this one", &[COMMAND, "←"]),
            ("Volume up", &[COMMAND, "↑"]),
            ("Volume down", &[COMMAND, "↓"]),
            ("Mute or unmute", &[COMMAND, SHIFT, "↓"]),
            ("Search on this page", &[COMMAND, "F"]),
            ("Go back, or cancel a seek", &["Esc"]),
            ("Move through a list or a slider", &["Arrow keys"]),
            ("First or last in a list", &["Home", "End"]),
            ("Open or press what is selected", &["Enter"]),
            ("Next control", &["Tab"]),
        ];
        let s = cx.scheme();
        let last = shortcuts.len() - 1;
        let key = |name: &str| {
            row()
                .h(px(28.))
                .min_w(px(28.))
                .px_2()
                .justify_center()
                .rounded(px(8.))
                .bg(s.surface_container_highest)
                .text_color(s.on_surface_variant)
                .type_style(Type::LabelMedium)
                .child(SharedString::from(name.to_owned()))
        };
        section("Keyboard shortcuts").children(shortcuts.into_iter().enumerate().map(
            |(index, (what, keys))| {
                segment(index == 0, index == last, cx).py_2().child(
                    row()
                        .gap_4()
                        .min_h(px(32.))
                        .child(
                            div()
                                .type_style(Type::BodyLarge)
                                .flex_1()
                                .min_w_0()
                                .child(what),
                        )
                        .child(row().gap_1().children(keys.iter().map(|name| key(name)))),
                )
            },
        ))
    }

    fn about_section(&self, cx: &Context<Self>) -> Div {
        section("About")
            .child(segment(true, false, cx).child(setting(
                Symbol::Info,
                "Unnamed Music",
                format!("Version {}", music_core::version()),
                div(),
                cx,
            )))
            .child(
                segment(false, true, cx).child(setting(
                    Symbol::Diagnostics,
                    "Diagnostics",
                    "What went wrong and when. It never includes songs, addresses or passwords.",
                    Button::new("open-diagnostics", Emphasis::Tonal, "Open")
                        .accessibility_label("Open diagnostics")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.navigate(Page::Diagnostics, cx)),
                        ),
                    cx,
                )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{OutputDevice, output_choices, output_detail};

    #[test]
    fn an_unplugged_output_stays_the_choice_and_says_what_plays_instead() {
        let device = |id: &str| OutputDevice {
            id: id.into(),
            name: format!("Device {id}"),
        };
        let list = [device("a"), device("b")];
        let away = device("c");
        assert_eq!(output_detail(None, Some(&list)), "System default");
        assert_eq!(output_detail(Some(&list[1]), Some(&list)), "Device b");
        // The drivers have not answered yet, so nothing is known to be gone.
        assert_eq!(output_detail(Some(&away), None), "Device c");
        assert!(output_detail(Some(&away), Some(&list)).contains("isn’t connected"));
        let choices = output_choices(Some(&away), Some(&list));
        assert_eq!(choices.len(), 4);
        assert_eq!(choices[0], None);
        assert_eq!(choices[3], Some(away));
        assert_eq!(output_choices(Some(&list[0]), Some(&list)).len(), 3);
        assert_eq!(output_choices(None, None), [None]);
    }
}
