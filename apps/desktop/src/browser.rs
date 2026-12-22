use super::*;
use gpui_component::scroll::ScrollableElement;
use tracks::TrackSource;

impl Shell {
    fn nav(
        &self,
        page: Page,
        name: &'static str,
        glyph: Glyph,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let selected = self.page == page;
        row()
            .id(name)
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(name)
            .aria_selected(selected)
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(|el| el.border_color(rgb(ACCENT)))
            .rounded(px(9.))
            .gap_3()
            .h(px(41.))
            .px_3()
            .cursor_pointer()
            .text_color(rgb(0xcdcdd5))
            .when(selected, |el| {
                el.bg(rgb(TINT))
                    .text_color(rgb(ACCENT))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!selected, |el| {
                el.hover(|item| item.bg(rgb(HOVER)).text_color(rgb(TEXT)))
            })
            .child(symbol(glyph, 18.).text_color(rgb(if selected { ACCENT } else { MUTED })))
            .child(name)
            .when(page == Page::Queue && !self.state.queue.is_empty(), |el| {
                el.child(div().flex_1())
                    .child(secondary(self.state.queue.len().to_string()).text_xs())
            })
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)))
    }

    fn sidebar(&self, layout: Layout, cx: &Context<Self>) -> Div {
        col()
            .w(px(layout.rail))
            .flex_shrink_0()
            .h_full()
            .px_3()
            .pt(px(26.))
            .pb_5()
            .gap(px(3.))
            .bg(rgb(RAIL))
            .child(
                row()
                    .pl(px(if layout.compact { 4. } else { 10. }))
                    .mb_6()
                    .child(brand()),
            )
            .child(self.nav(Page::Library, "Library", Glyph::Library, cx))
            .child(self.nav(Page::Playlists, "Playlists", Glyph::ListMusic, cx))
            .child(self.nav(Page::Queue, "Queue", Glyph::ListOrdered, cx))
            .child(div().h(px(1.)).mx_3().my_3().bg(rgb(LINE)))
            .child(self.nav(Page::Discover, "Discover", Glyph::Compass, cx))
            .child(self.nav(Page::Requests, "Requests", Glyph::CloudDownload, cx))
            .child(div().flex_1())
            .when(self.show_saved, |rail| {
                rail.child(
                    row()
                        .px_3()
                        .h(px(38.))
                        .gap_2()
                        .child(symbol(Glyph::Check, 16.).text_color(rgb(ACCENT)))
                        .child(secondary("Playlist saved")),
                )
            })
            .child(self.nav(Page::Settings, "Settings", Glyph::Settings, cx))
            .child(self.nav(Page::Diagnostics, "Diagnostics", Glyph::FileText, cx))
    }

    pub(super) fn search_bar(&self, page: Page, cx: &Context<Self>) -> Div {
        let field = if page == Page::Library {
            &self.query
        } else {
            &self.discovery
        };
        let submit = icon_button("search-submit", "Search", Glyph::Search)
            .small()
            .text_color(rgb(MUTED))
            .on_click(cx.listener(move |this, _, _, cx| this.search(page, cx)));
        div().w(px(378.)).min_w(px(270.)).child(
            Input::new(field)
                .aria_label(if page == Page::Library {
                    "Search library"
                } else {
                    "Search for an album or artist"
                })
                .prefix(submit)
                .cleanable(true)
                .min_h(px(38.))
                .rounded(px(12.))
                .bg(rgb(HOVER))
                .border_color(rgb(LINE)),
        )
    }

    pub(super) fn heading(title: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(27.))
            .line_height(px(36.))
            .font_weight(FontWeight::BOLD)
            .child(title.into())
    }

    fn queue(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let count = self.state.queue.len();
        let header = row()
            .gap_3()
            .child(Self::heading("Queue"))
            .when(count > 0, |el| {
                el.child(secondary(if count == 1 {
                    "1 song".to_string()
                } else {
                    format!("{count} songs")
                }))
            });
        let body = col().gap_4().child(header);
        if count == 0 {
            body.child(
                empty_message(
                    Glyph::ListMusic,
                    "Your queue is empty",
                    "Play an album or add a song from your library.",
                )
                .child(
                    Button::new("browse-library")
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
        Button::new("sign-out")
            .label("Sign out")
            .disabled(self.state.connecting)
            .on_click(cx.listener(|this, _, window, cx| {
                let client = this.client.clone();
                let detail = if this.state.connected {
                    "Playback will stop and saved server credentials will be removed."
                } else {
                    "Saved Navidrome and Lidarr credentials will be removed from this device."
                };
                window.open_alert_dialog(cx, move |dialog, _, _| {
                    let client = client.clone();
                    dialog
                        .confirm()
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

    fn settings(&self, cx: &Context<Self>) -> Div {
        let service = |icon, title: &'static str, detail: &'static str| {
            row()
                .w_full()
                .gap_3()
                .child(symbol(icon, 22.).text_color(rgb(ACCENT)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(secondary(detail).whitespace_normal()),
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
                Button::new("retry-lidarr")
                    .icon(Icon::new(Glyph::RefreshCw).text_color(rgb(ACCENT)))
                    .label("Retry")
                    .accessibility_label("Retry saved Lidarr connection")
                    .disabled(pending)
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RetryLidarr))),
            )
        })
        .when(connected || saved, |el| {
            el.child(
                Button::new("unlink")
                    .label(if saved { "Forget" } else { "Disconnect" })
                    .accessibility_label(if saved { "Forget saved Lidarr connection" } else { "Disconnect Lidarr" })
                    .disabled(pending)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let client = this.client.clone();
                        window.open_alert_dialog(cx, move |dialog, _, _| {
                            let client = client.clone();
                            dialog.confirm()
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
            .max_w(px(604.))
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .child(Self::heading("Settings"))
                    .child(secondary(music_core::version())),
            )
            .child(account.mt_4())
            .child(div().my_2().h(px(1.)).bg(rgb(LINE)))
            .child(lidarr);
        if connected {
            return body.child(
                secondary("New artists use the root folder’s default profiles.").pl(px(34.)),
            );
        }
        let connect = primary_button("link", pending)
            .h(px(38.))
            .px_4()
            .font_weight(FontWeight::SEMIBOLD)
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
                    self.field("Server address", &self.lid_server, false)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    self.field("Lidarr API key", &self.lid_key, true)
                        .flex_1()
                        .min_w_0(),
                ),
        )
        .child(
            self.field("Root folder path on the server", &self.root, false)
                .child(secondary(
                    "Choose a folder that Navidrome scans. Only the requested album is monitored.",
                )),
        )
        .child(row().child(connect))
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
            .text_color(rgb(TEXT))
            .bg(rgb(GROUND))
            .text_sm();
        if !self.state.connected && self.page != Page::Diagnostics {
            return shell.child(self.login_form(window, cx));
        }
        let layout = Layout::new(window.viewport_size().width.into());
        let show_library = self.state.connected
            && self.page == Page::Library
            && self.state.detail.is_none()
            && self.adding.is_none();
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
                Page::Settings => self.settings(cx),
                Page::Diagnostics => self.diagnostics(layout, cx),
            }
        };
        self.reveal_after_resize(window);
        let settings =
            self.page == Page::Settings && self.state.detail.is_none() && self.adding.is_none();
        shell.child(
            row()
                .w_full()
                .flex_1()
                .min_h_0()
                .when(self.state.connected, |el| {
                    el.child(self.sidebar(layout, cx))
                })
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when(self.state.error.is_some(), |body| {
                            body.child(div().px(px(layout.margin)).pt_3().child(self.notice(cx)))
                        })
                        .when(show_library, |body| {
                            body.child(
                                div()
                                    .px(px(layout.margin))
                                    .pt(px(26.))
                                    .pb(px(22.))
                                    .child(self.library_bar(cx)),
                            )
                        })
                        .child(if !settings {
                            content
                                .flex_1()
                                .min_h_0()
                                .px(px(layout.margin))
                                .when(!show_library, |el| el.pt(px(26.)))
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
                                        .pt(px(26.))
                                        .child(content),
                                )
                                .overflow_y_scrollbar()
                                .into_any_element()
                        }),
                ),
        )
    }
}
