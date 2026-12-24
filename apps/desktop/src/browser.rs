use super::*;
use gpui_component::scroll::ScrollableElement;
use tracks::TrackSource;

const DESTINATIONS: [(Page, &str, (Symbol, Symbol)); 7] = [
    (
        Page::Library,
        "Library",
        (Symbol::Library, Symbol::LibraryFill),
    ),
    (
        Page::Playlists,
        "Playlists",
        (Symbol::Playlists, Symbol::PlaylistsFill),
    ),
    (Page::Queue, "Queue", (Symbol::Queue, Symbol::QueueFill)),
    (
        Page::Discover,
        "Discover",
        (Symbol::Discover, Symbol::DiscoverFill),
    ),
    (
        Page::Requests,
        "Requests",
        (Symbol::Download, Symbol::DownloadFill),
    ),
    (
        Page::Settings,
        "Settings",
        (Symbol::Settings, Symbol::SettingsFill),
    ),
    (
        Page::Diagnostics,
        "Diagnostics",
        (Symbol::Diagnostics, Symbol::DiagnosticsFill),
    ),
];

impl Shell {
    /// `open` is how far the rail has got between its two forms.
    fn rail(&self, layout: Layout, open: f32, cx: &Context<Self>) -> Div {
        let expanded = layout.expanded;
        // Seven destinations fit the smallest window without scrolling.
        let item = if layout.height >= 580. { 64. } else { 56. };
        let menu = Button::icon_only(
            "rail-menu",
            if expanded {
                Symbol::MenuOpen
            } else {
                Symbol::Menu
            },
            if expanded {
                "Collapse menu"
            } else {
                "Expand menu"
            },
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.rail_expanded = Some(!expanded);
            cx.notify();
        }));
        let queued = self.state.queue.len();
        let away = 1. - self.signed_in.travel(0., DEFAULT, cx);
        col()
            .relative()
            .left(px(-layout.rail * away))
            .w(px(layout.rail))
            .flex_shrink_0()
            .h_full()
            .pt(px(EDGE + 8.))
            .child(
                row()
                    .flex_shrink_0()
                    .h(px(40.))
                    .mb_3()
                    .pl(px(lerp((COLLAPSED - 40.) / 2., 20., open)))
                    .child(menu),
            )
            .child(
                col()
                    .gap(px((4. * (1. - open)).max(0.)))
                    .children(DESTINATIONS.map(|(page, name, icon)| {
                        RailItem::new(
                            name,
                            icon,
                            self.page == page,
                            cx.listener(move |this, _, _, cx| this.navigate(page, cx)),
                        )
                        .open(open)
                        .height(item)
                        .count(if page == Page::Queue {
                            queued
                        } else {
                            0
                        })
                    })),
            )
    }

    fn page(
        &mut self,
        page: Page,
        layout: Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let content = match page {
            Page::Library => self.library(layout, window, cx),
            Page::Playlists => self.playlist_index(layout, window, cx),
            Page::Queue => self.queue(layout, cx),
            Page::Discover => self.discover(layout, window, cx),
            Page::Requests => self.requests(cx),
            Page::Settings => self.settings_page(window, cx),
            Page::Diagnostics => self.diagnostics(layout, window, cx),
        };
        content.size_full()
    }

    fn settings_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // The colors on this page have hover circles that reach outside it.
        let gutter = px(SCROLL_GUTTER);
        let content = self.settings(window, cx).pb(px(MARGIN));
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

    fn arriving(&self, content: Div, cx: &App) -> Div {
        // With nothing to wait for, the page is quick to fill the pane.
        let delay = if self.leaving.is_some() {
            FADE_THROUGH
        } else {
            -0.05
        };
        enter(
            content,
            (self.page_in, delay),
            self.travel,
            self.carried,
            cx,
        )
    }

    pub(super) fn search_bar(&self, page: Page, window: &Window, cx: &Context<Self>) -> Div {
        let (field, label) = if page == Page::Library {
            (&self.query, "Search library")
        } else {
            (&self.discovery, "Search for an album or artist")
        };
        let submit = Button::icon_only("search-submit", Symbol::Search, "Search")
            .on_click(cx.listener(move |this, _, _, cx| this.search(page, cx)));
        search_field(field, label, submit, window, cx)
            .ml_auto()
            .flex_1()
            .min_w(px(220.))
            .max_w(px(400.))
    }

    /// The first line of every page.
    pub(super) fn heading(title: impl Into<SharedString>) -> Div {
        div()
            .type_style(Type::HeadlineMedium)
            .flex_shrink_0()
            .whitespace_nowrap()
            .child(title.into())
    }

    pub(super) fn page_bar() -> Div {
        row().w_full().flex_shrink_0().min_h(px(56.)).gap_2()
    }

    fn queue(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let count = self.state.queue.len();
        let header = Self::page_bar()
            .gap_3()
            .child(Self::heading("Queue"))
            .when(count > 0, |el| {
                el.child(
                    supporting(
                        if count == 1 {
                            "1 song".to_string()
                        } else {
                            format!("{count} songs")
                        },
                        cx,
                    )
                    .pt_1(),
                )
            });
        let body = col().w_full().gap_4().child(header);
        if count == 0 {
            body.child(
                empty(
                    Symbol::Queue,
                    "Your queue is empty",
                    "Play an album or add a song from your library.",
                    cx,
                )
                .child(
                    div().mt_4().child(
                        Button::new("browse-library", Emphasis::Tonal, "Browse library").on_click(
                            cx.listener(|this, _, _, cx| this.navigate(Page::Library, cx)),
                        ),
                    ),
                ),
            )
        } else {
            body.child(self.long_tracks(TrackSource::Queue, layout, cx))
        }
    }

    pub(super) fn sign_out_button(&self, cx: &Context<Self>) -> Button {
        Button::new("sign-out", Emphasis::Outlined, "Sign out")
            .disabled(self.state.connecting)
            .on_click(cx.listener(|this, _, window, cx| {
                let client = this.client.clone();
                let detail = if this.state.connected {
                    "Playback will stop and saved server credentials will be removed."
                } else {
                    "Saved Navidrome and Lidarr credentials will be removed from this device."
                };
                confirm(
                    Confirm {
                        title: "Sign out of Navidrome?".into(),
                        detail: detail.into(),
                        action: "Sign out",
                    },
                    move |_, _| client.send(Command::SignOut),
                    window,
                    cx,
                );
            }))
    }

    fn settings(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let choose = cx.listener(|this, accent: &Accent, _, cx| this.choose_accent(*accent, cx));
        let colors = swatches(
            "Theme color",
            cx.accent(),
            move |accent, window, cx| choose(&accent, window, cx),
            window,
            cx,
        );
        let s = cx.scheme();
        let segment = |first, last| {
            let el = col().w_full().p_4().bg(s.surface_container);
            rounded(el, material::segment(first, last, 0.))
        };
        let service = |icon: Symbol, title: &'static str, detail: &'static str| {
            row()
                .w_full()
                .gap_4()
                .child(
                    row()
                        .size(px(48.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded_full()
                        .bg(s.secondary_container)
                        .child(icon.el(24.).text_color(s.on_secondary_container)),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().type_style(Type::TitleMedium).child(title))
                        .child(supporting(detail, cx)),
                )
        };
        let theme = service(
            Symbol::Palette,
            "Theme color",
            "The player follows the cover that is playing.",
        );
        let account = service(
            Symbol::LibraryFill,
            "Navidrome",
            "Connected to your library",
        )
        .child(self.sign_out_button(cx));
        let connected = self.state.lidarr_connected;
        let saved = self.state.can_retry_lidarr;
        let pending = self.state.lidarr_connecting;
        let lidarr = service(
            Symbol::DownloadFill,
            "Lidarr",
            if connected {
                "Connected for album requests. New artists use the root folder’s default profiles."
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
        let body = col()
            .w_full()
            .max_w(px(720.))
            .gap_6()
            .child(
                Self::page_bar()
                    .justify_between()
                    .child(Self::heading("Settings"))
                    .child(supporting(music_core::version(), cx).tabular()),
            )
            .child(segment(true, true).gap_4().child(theme).child(colors))
            .child(segment(true, true).child(account));
        if connected {
            return body.child(segment(true, true).child(lidarr));
        }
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
        body.child(
            col()
                .w_full()
                .gap(px(SEGMENT_GAP))
                .child(segment(true, false).child(lidarr))
                .child(
                    segment(false, true)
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
                ),
        )
    }

    fn snackbar(&self, shown: f32, risen: f32, cx: &Context<Self>) -> Div {
        let s = cx.scheme();
        row()
            .absolute()
            .bottom(px(EDGE - 40. * (1. - risen)))
            .opacity(shown)
            .left_0()
            .w_full()
            .justify_center()
            .child(
                row()
                    .id("saved")
                    .role(Role::Status)
                    .h(px(48.))
                    .px_4()
                    .rounded(px(4.))
                    .bg(s.inverse_surface)
                    .text_color(s.inverse_on_surface)
                    .shadow_md()
                    .child("Playlist saved"),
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
        self.choreograph(window, cx);
        let route = self.route;
        // Every visit is its own page, so nothing carries on from the last.
        let page = div().id(("page", self.visits)).size_full();
        let shell = col().relative().size_full();
        if route == Route::SignIn {
            let form = self.login_form(window, cx).relative();
            return shell.child(page.child(self.arriving(form, cx)));
        }
        let connected = self.state.connected;
        let (layout, open) = if connected {
            let layout = Layout::new(window.viewport_size(), self.rail_expanded);
            let target = if layout.expanded { 100. } else { 0. };
            let open = default_spatial("rail".into(), target, window, cx) / 100.;
            (layout.with_rail(lerp(COLLAPSED, EXPANDED, open)), open)
        } else {
            (Layout::without_rail(window.viewport_size()), 0.)
        };
        let saved = self.show_saved;
        let shown = fade("saved-shown".into(), saved, FADE, window, cx);
        let target = if saved { 100. } else { 0. };
        let risen = default_spatial("saved-risen".into(), target, window, cx) / 100.;
        let risen = stand(risen, cx);
        // Still on its way out while the new page comes in.
        let gone = self.page_in.fade(-0.08, cx);
        let leaving = self.leaving.filter(|_| gone < 1.).map(|page| {
            let flights = self.flights.clone();
            let page = flights.while_behind(|| self.page(page, layout, window, cx));
            let page = div().id(("page", self.visits - 1)).size_full().child(page);
            flights.backstage(page, 1. - gone)
        });
        let content = match route {
            Route::Page(page) => self.page(page, layout, window, cx),
            Route::Chooser(_) => self.playlist_index(layout, window, cx).size_full(),
            _ => match (&self.state.detail, &self.state.playlists.selected) {
                (Some(album), _) => self.album(album, layout, cx).size_full(),
                (None, Some(info)) => self.playlist_detail(info, layout, cx).size_full(),
                _ => div(),
            },
        };
        self.reveal_after_resize(window);
        let pane = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .rounded(px(28.))
            .bg(cx.scheme().surface)
            .pt(px(20.))
            .px(px(MARGIN))
            .gap_3()
            .child(self.notice(cx).gap(12.))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .children(leaving)
                    .child(page.child(self.arriving(content.relative(), cx))),
            );
        shell
            .child(
                row()
                    .items_start()
                    .size_full()
                    .when(connected, |el| el.child(self.rail(layout, open, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pt(px(EDGE))
                            .pr(px(EDGE))
                            .when(!connected, |el| el.pl(px(EDGE)).pb(px(EDGE)))
                            .child(pane.size_full()),
                    ),
            )
            .when(shown > 0., |el| el.child(self.snackbar(shown, risen, cx)))
    }
}
