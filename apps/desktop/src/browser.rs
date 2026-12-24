use super::*;
use gpui_component::scroll::ScrollableElement;
use tracks::TrackSource;

struct Rail {
    height: f32,
    header: f32,
    row: f32,
    indicator_inset: f32,
}

impl Rail {
    fn new(layout: Layout) -> Self {
        Self {
            height: layout.height - PLAYER_HEIGHT - INSET,
            header: if layout.compact { 60. } else { 80. },
            row: if layout.compact { 60. } else { 56. },
            indicator_inset: if layout.compact { 4. } else { 0. },
        }
    }

    fn top(&self, page: Page) -> f32 {
        let index = page.rail_index() as f32;
        let origin = match page {
            Page::Settings | Page::Diagnostics => self.height - 8. - (7. - index) * self.row,
            _ => self.header + index * self.row,
        };
        origin + self.indicator_inset
    }
}

impl Shell {
    fn nav(
        &self,
        page: Page,
        rail: &Rail,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (name, outline, filled) = match page {
            Page::Library => ("Library", Glyph::Library, Glyph::LibraryFilled),
            Page::Playlists => ("Playlists", Glyph::ListMusic, Glyph::PlaylistsFilled),
            Page::Queue => ("Queue", Glyph::ListOrdered, Glyph::QueueFilled),
            Page::Discover => ("Discover", Glyph::Compass, Glyph::DiscoverFilled),
            Page::Requests => ("Requests", Glyph::CloudDownload, Glyph::RequestsFilled),
            Page::Settings => ("Settings", Glyph::Settings, Glyph::SettingsFilled),
            Page::Diagnostics => ("Diagnostics", Glyph::FileText, Glyph::DiagnosticsFilled),
        };
        let selected = self.page == page;
        let count =
            (page == Page::Queue && !self.state.queue.is_empty()).then_some(self.state.queue.len());
        let p = colors(cx);
        let glyph = if selected { filled } else { outline };
        let icon = symbol(glyph, 24.).text_color(rgb(if selected {
            p.on_secondary_container
        } else {
            p.on_surface_variant
        }));
        let target = row()
            .id(name)
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(match count {
                Some(1) => "Queue, 1 song".to_owned(),
                Some(n) => format!("Queue, {n} songs"),
                None => name.to_owned(),
            })
            .aria_selected(selected)
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|el| el.border_color(rgb(p.primary)))
            .rounded(px(28.))
            .h(px(rail.row))
            .flex_shrink_0()
            .justify_center()
            .cursor_pointer()
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(if selected {
                p.on_secondary_container
            } else {
                p.on_surface_variant
            }))
            .hover(|el| el.bg(p.hover()))
            .active(|el| el.bg(p.pressed()))
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)));
        if compact {
            target
                .flex_col()
                .gap_1()
                .text_size(px(12.))
                .line_height(px(16.))
                .child(
                    row()
                        .relative()
                        .w(px(56.))
                        .h(px(32.))
                        .justify_center()
                        .child(icon)
                        .when_some(count, |el, n| {
                            el.child(
                                row()
                                    .absolute()
                                    .left(px(37.))
                                    .top(px(-2.))
                                    .min_w(px(16.))
                                    .h(px(16.))
                                    .px_1()
                                    .rounded_full()
                                    .justify_center()
                                    .text_size(px(11.))
                                    .line_height(px(16.))
                                    .bg(rgb(p.primary))
                                    .text_color(rgb(p.on_primary))
                                    .child(if n > 99 { "99+".into() } else { n.to_string() }),
                            )
                        }),
                )
                .child(name)
        } else {
            target
                .justify_start()
                .px_4()
                .gap_3()
                .child(icon)
                .child(name)
                .when_some(count, |el, n| {
                    el.child(div().flex_1())
                        .child(secondary(cx, n.to_string()).text_xs())
                })
        }
    }

    fn sidebar(&self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let compact = layout.compact;
        // One underlay slides behind fixed pointer targets. Use the actual
        // geometry as part of its key so resizing never chases the window.
        let rail = Rail::new(layout);
        let top = gpui_base::spring(
            (
                rail.height as usize,
                if compact { "compact-rail" } else { "wide-rail" },
            ),
            rail.top(self.page),
            motion::STANDARD.spring().with_epsilon(0.2),
            window,
            cx,
        );
        let nav = |page| self.nav(page, &rail, compact, cx);
        col()
            .relative()
            .w(px(layout.rail))
            .flex_shrink_0()
            .h_full()
            .px(px(if compact { 4. } else { 12. }))
            .pb_2()
            .child(
                div()
                    .absolute()
                    .top(px(
                        top.clamp(rail.top(Page::Library), rail.top(Page::Diagnostics))
                    ))
                    .left(px(if compact { 20. } else { 12. }))
                    .w(px(if compact { 56. } else { layout.rail - 24. }))
                    .h(px(if compact { 32. } else { 56. }))
                    .rounded_full()
                    .bg(rgb(colors(cx).secondary_container)),
            )
            .child(
                row()
                    .h(px(rail.header))
                    .flex_shrink_0()
                    .when(compact, |el| el.justify_center().child(emblem(cx, 40.)))
                    .when(!compact, |el| el.pl_2().child(brand(cx))),
            )
            .child(nav(Page::Library))
            .child(nav(Page::Playlists))
            .child(nav(Page::Queue))
            .child(nav(Page::Discover))
            .child(nav(Page::Requests))
            .child(div().flex_1())
            .child(nav(Page::Settings))
            .child(nav(Page::Diagnostics))
    }

    pub(super) fn search_bar(&self, page: Page, cx: &Context<Self>) -> Div {
        let (field, label) = if page == Page::Library {
            (&self.query, "Search library")
        } else {
            (&self.discovery, "Search for an album or artist")
        };
        let submit = icon_button("search-submit", "Search", Glyph::Search)
            .text_color(rgb(colors(cx).on_surface_variant))
            .on_click(cx.listener(move |this, _, _, cx| this.search(page, cx)));
        div()
            .w(px(480.))
            .min_w(px(320.))
            .child(search_input(cx, field, label).prefix(submit))
    }

    pub(super) fn heading(title: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(32.))
            .line_height(px(40.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title.into())
    }

    fn queue(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let count = self.state.queue.len();
        let header = row()
            .gap_3()
            .child(Self::heading("Queue"))
            .when(count > 0, |el| {
                el.child(secondary(
                    cx,
                    if count == 1 {
                        "1 song".to_string()
                    } else {
                        format!("{count} songs")
                    },
                ))
            });
        let body = col().gap_4().child(header);
        if count == 0 {
            body.child(
                empty_message(
                    cx,
                    Glyph::ListMusic,
                    "Your queue is empty",
                    "Play an album or add a song from your library.",
                )
                .child(
                    action_button("browse-library")
                        .mt_3()
                        .label("Browse library")
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Library, cx))),
                ),
            )
        } else {
            body.child(self.long_tracks(TrackSource::Queue, layout, cx))
        }
    }

    pub(super) fn sign_out_button(&self, cx: &Context<Self>) -> Button {
        action_button("sign-out")
            .label("Sign out")
            .disabled(self.state.connecting)
            .on_click(cx.listener(|this, _, window, cx| {
                let client = this.client.clone();
                let detail = if this.state.connected {
                    "Playback will stop and saved server credentials will be removed."
                } else {
                    "Saved Navidrome and Lidarr credentials will be removed from this device."
                };
                window.open_alert_dialog(cx, move |dialog, _, cx| {
                    let client = client.clone();
                    confirmation(dialog, cx)
                        .title("Sign out of Navidrome?")
                        .description(detail)
                        .ok_text("Sign out")
                        .ok_variant(gpui_component::button::ButtonVariant::Danger)
                        .on_ok(move |_, _, _| {
                            client.send(Command::SignOut);
                            true
                        })
                });
            }))
    }

    fn settings(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let short = layout.height < 720.;
        let service = |icon, title: &'static str, detail: &'static str| {
            row()
                .w_full()
                .gap_3()
                .child(
                    row()
                        .size(px(48.))
                        .rounded_full()
                        .justify_center()
                        .bg(rgb(colors(cx).primary_container))
                        .child(symbol(icon, 24.).text_color(rgb(colors(cx).on_primary_container))),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(22.))
                                .line_height(px(28.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(secondary(cx, detail).whitespace_normal()),
                )
        };
        let account = service(Glyph::Library, "Navidrome", "Connected to your library")
            .child(self.sign_out_button(cx));
        let connected = self.state.lidarr_connected;
        let saved = self.state.can_retry_lidarr;
        let pending = self.state.lidarr_connecting;
        let lidarr = service(
            Glyph::CloudDownload,
            "Lidarr",
            if connected {
                "Connected for album requests"
            } else if pending {
                "Connecting to Lidarr…"
            } else if saved {
                "Saved connection unavailable"
            } else {
                "Request one album at a time from Discover."
            },
        )
        .when(saved, |el| {
            el.child(
                action_button("retry-lidarr")
                    .icon(Icon::new(Glyph::RefreshCw).text_color(rgb(colors(cx).primary)))
                    .label("Retry")
                    .accessibility_label("Retry saved Lidarr connection")
                    .disabled(pending)
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RetryLidarr))),
            )
        })
        .when(connected || saved, |el| {
            el.child(
                action_button("unlink")
                    .label(if saved { "Forget" } else { "Disconnect" })
                    .accessibility_label(if saved { "Forget saved Lidarr connection" } else { "Disconnect Lidarr" })
                    .disabled(pending)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let client = this.client.clone();
                        window.open_alert_dialog(cx, move |dialog, _, cx| {
                            let client = client.clone();
                            confirmation(dialog, cx)
                                .title(if saved { "Forget saved Lidarr connection?" } else { "Disconnect Lidarr?" })
                                .description("The saved key will be removed. Requests already sent to Lidarr will keep running.")
                                .ok_text(if saved { "Forget" } else { "Disconnect" })
                                .ok_variant(gpui_component::button::ButtonVariant::Danger)
                                .on_ok(move |_, _, _| {
                                    client.send(Command::DisconnectLidarr);
                                    true
                                })
                        });
                    })),
            )
        });
        let body = col()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .gap(px(if short { 10. } else { 16. }))
            .child(
                row()
                    .justify_between()
                    .child(Self::heading("Settings"))
                    .child(secondary(cx, music_core::version())),
            )
            .child(theme_picker(cx))
            .child(
                account
                    .when(!short, |el| el.mt_2())
                    .px_4()
                    .py(px(if short { 8. } else { 16. }))
                    .bg(rgb(colors(cx).container))
                    .rounded(px(20.)),
            )
            .child(
                lidarr
                    .px_4()
                    .py(px(if short { 8. } else { 16. }))
                    .bg(rgb(colors(cx).container))
                    .rounded(px(20.)),
            );
        if connected {
            return body.child(
                secondary(cx, "New artists use the root folder’s default profiles.").pl(px(34.)),
            );
        }
        let connect = primary_button("link", pending)
            .label(if pending {
                "Connecting…"
            } else {
                "Connect Lidarr"
            })
            .on_click(cx.listener(|this, _, window, cx| this.connect_lidarr(window, cx)));
        body.child(
            row()
                .gap_4()
                .child(
                    self.field(cx, "Server address", &self.lid_server, false)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    self.field(cx, "Lidarr API key", &self.lid_key, true)
                        .flex_1()
                        .min_w_0(),
                ),
        )
        .child(self.field(cx, "Root folder path on the server", &self.root, false))
        .child(
            row().gap_4()
                .child(
                    secondary(cx, "Choose a folder that Navidrome scans. Only the requested album is monitored.")
                        .min_w_0()
                        .flex_1()
                        .whitespace_normal(),
                )
                .child(connect),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        artwork::Covers::begin_frame(&self.images, window, cx);
        let view = cx.weak_entity();
        window.defer(cx, move |_, cx| {
            if let Some(shell) = view.upgrade() {
                let shell = shell.read(cx);
                shell.row_art.finish_frame();
                shell.album_art.finish_frame();
                shell.playlist_art.finish_frame();
                shell.suggestion_art.finish_frame();
                shell.import_art.finish_frame();
            }
        });
        let shell = col()
            .size_full()
            .text_color(rgb(colors(cx).on_surface))
            .bg(rgb(colors(cx).container))
            .text_sm();
        if !self.state.connected && self.page != Page::Diagnostics {
            return shell.child(self.login_form(window, cx));
        }
        let size = window.viewport_size();
        let layout = Layout::new(size.width.into(), size.height.into());
        let show_library = self.state.connected
            && self.page == Page::Library
            && self.state.detail.is_none()
            && self.adding.is_none();
        let destination = motion::Destination {
            page: self.page,
            detail: self.state.detail.is_some()
                || self.page == Page::Playlists && self.state.playlists.selected.is_some(),
            chooser: self.adding.is_some(),
        };
        let pane = self.pane_motion.present(destination, window, cx);
        let content = if self.adding.is_some() {
            self.playlist_index(layout, cx)
        } else if let Some(album) = &self.state.detail {
            self.album(album, layout, cx)
        } else {
            match self.page {
                Page::Library => self.library(layout, cx),
                Page::Playlists => match &self.state.playlists.selected {
                    Some(info) => self.playlist_detail(info, layout, cx),
                    None => self.playlist_index(layout, cx),
                },
                Page::Queue => self.queue(layout, cx),
                Page::Discover => self.discover(layout, cx),
                Page::Requests => self.requests(cx),
                Page::Settings => self.settings(layout, cx),
                Page::Diagnostics => self.diagnostics(layout, cx),
            }
        };
        self.reveal_after_resize(window);
        let settings =
            self.page == Page::Settings && self.state.detail.is_none() && self.adding.is_none();
        let pane = pane
            .when(show_library, |body| {
                body.child(
                    div()
                        .px(px(layout.margin))
                        .pt(px(24.))
                        .pb(px(24.))
                        .child(self.library_bar(cx)),
                )
            })
            .child(if !settings {
                content
                    .flex_1()
                    .min_h_0()
                    .px(px(layout.margin))
                    .when(!show_library, |el| el.pt(px(24.)))
                    .into_any_element()
            } else {
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .px(px(layout.margin))
                            .pb(px(layout.margin))
                            .pt(px(if layout.height < 720. { 16. } else { 24. }))
                            .child(content),
                    )
                    .overflow_y_scrollbar()
                    .into_any_element()
            });
        shell.child(
            row()
                .relative()
                .pt(px(INSET))
                .pr(px(INSET))
                .w_full()
                .flex_1()
                .min_h_0()
                .when(!self.state.connected, |el| el.pl(px(INSET)).pb(px(INSET)))
                .when(self.state.connected, |el| {
                    el.child(self.sidebar(layout, window, cx))
                })
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .rounded(px(28.))
                        .overflow_hidden()
                        .pb_3()
                        .bg(rgb(colors(cx).surface))
                        .when(self.state.error.is_some(), |body| {
                            body.child(div().px(px(layout.margin)).pt_3().child(self.notice(cx)))
                        })
                        .child(pane),
                )
                .when(self.show_saved, |el| {
                    el.child(
                        row()
                            .absolute()
                            .bottom_4()
                            .left(px(layout.rail + layout.margin))
                            .h(px(48.))
                            .px_4()
                            .rounded(px(8.))
                            .gap_3()
                            .bg(rgb(colors(cx).on_surface))
                            .text_color(rgb(colors(cx).surface))
                            .child(symbol(Glyph::Check, 20.).text_color(rgb(colors(cx).surface)))
                            .child("Playlist saved"),
                    )
                }),
        )
    }
}
