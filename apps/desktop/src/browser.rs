use super::*;
use gpui_component::scroll::ScrollableElement;
use gpui_component::tooltip::Tooltip;
use music_core::{Album, Stage};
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

    fn search_bar(&self, page: Page, cx: &Context<Self>) -> Div {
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

    fn library_bar(&self, cx: &Context<Self>) -> Div {
        let recent = self.state.query.is_empty();
        row()
            .w_full()
            .gap_3()
            .flex_shrink_0()
            .child(
                Self::heading(if recent {
                    "Recently added"
                } else {
                    "Search results"
                })
                .flex_shrink_0(),
            )
            .child(
                icon_button(
                    "refresh",
                    if recent {
                        "Refresh recently added"
                    } else {
                        "Show recently added"
                    },
                    if recent {
                        Glyph::RefreshCw
                    } else {
                        Glyph::ArrowLeft
                    },
                )
                .text_color(rgb(MUTED))
                .disabled(self.state.busy)
                .on_click(cx.listener(|this, _, window, cx| {
                    // Updating InputState programmatically doesn't emit Change.
                    this.query.update(cx, |s, cx| s.set_value("", window, cx));
                    this.client.send(Command::Library(String::new()));
                })),
            )
            .child(div().flex_1())
            .child(self.search_bar(Page::Library, cx))
    }

    fn album_tile(
        &self,
        album: &Album,
        index: usize,
        width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = album.id.clone();
        let on_deck = self
            .state
            .now_playing()
            .is_some_and(|track| track.album_id.as_deref() == Some(id.as_str()));
        let artwork =
            cover(self.state.artwork(album.cover_art.as_deref()), width).when(on_deck, |art| {
                art.child(
                    row()
                        .absolute()
                        .bottom_2()
                        .left_2()
                        .size(px(30.))
                        .rounded_full()
                        .justify_center()
                        .bg(rgba(0x111116e8))
                        .child(symbol(Glyph::AudioLines, 17.).text_color(rgb(ACCENT))),
                )
            });
        let caption = format!("{} — {}", album.name, album.artist);
        col()
            .id(("album", index))
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(format!("Open {}, {}", album.name, album.artist))
            .focus_visible(|el| el.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
            .w(px(width))
            .rounded(px(10.))
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|item| item.text_color(rgb(ACCENT)))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(caption.clone()).build(window, cx)
            })
            .on_click(
                cx.listener(move |this, _, _, _| this.client.send(Command::Album(id.clone()))),
            )
            .child(artwork)
            .child(
                div()
                    .mt(px(9.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(album.name.clone()),
            )
            .child(secondary(album.artist.clone()).truncate())
    }

    fn library(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let mut body = col().gap_5().w_full();
        if s.busy && s.albums.is_empty() {
            body = body.child(secondary(if s.query.is_empty() {
                "Loading albums…"
            } else {
                "Searching…"
            }));
        }
        if !s.query.is_empty() {
            let term = s.query.clone();
            body = body.child(
                row()
                    .gap_2()
                    .child(
                        secondary(format!("Results for “{}”", s.query))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Button::new("discover-more")
                            .ghost()
                            .icon(Icon::new(Glyph::Compass))
                            .label("Search outside my library")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.discover_term(term.clone(), false, window, cx)
                            })),
                    ),
            );
        }
        if !s.busy && s.albums.is_empty() && s.results.is_empty() && s.error.is_none() {
            return body.child(if s.query.is_empty() {
                empty_message(
                    Glyph::Library,
                    "No albums yet",
                    "Check your Navidrome library, then refresh.",
                )
            } else {
                empty_message(
                    Glyph::Search,
                    "No matches in your library",
                    "Try a different title or artist.",
                )
            });
        }
        if !s.albums.is_empty() {
            body =
                body.child(
                    col()
                        .gap(px(24.))
                        .children(s.albums.chunks(layout.columns).enumerate().map(
                            |(r, albums)| {
                                row()
                                    .gap(px(layout.gap))
                                    .children(albums.iter().enumerate().map(|(i, a)| {
                                        self.album_tile(
                                            a,
                                            r * layout.columns + i,
                                            layout.sleeve,
                                            cx,
                                        )
                                    }))
                            },
                        )),
                );
        }
        if s.more {
            body = body.child(
                row().justify_center().child(
                    Button::new("more")
                        .label(if s.busy {
                            "Loading…"
                        } else {
                            "Load more albums"
                        })
                        .disabled(s.busy)
                        .on_click(cx.listener(|this, _, _, _| this.client.send(Command::More))),
                ),
            );
        }
        if !s.results.is_empty() {
            body = body.child(
                col()
                    .gap_2()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Songs"),
                    )
                    .child(self.track_list(&s.results, layout, cx)),
            );
        }
        body
    }

    fn album(&self, album: &Album, layout: Layout, cx: &Context<Self>) -> Div {
        let artist = album.artist.clone();
        let title = album.name.clone();
        let total = self
            .state
            .tracks
            .iter()
            .map(|t| u64::from(t.duration))
            .sum::<u64>();
        let summary = if self.state.busy {
            "Loading songs…".into()
        } else {
            format!(
                "{} {}  ·  {} min",
                self.state.tracks.len(),
                if self.state.tracks.len() == 1 {
                    "track"
                } else {
                    "tracks"
                },
                total.div_ceil(60)
            )
        };
        let first = self.state.tracks.first().map(|t| t.id.clone());
        col()
            .w_full()
            .gap_5()
            .child(
                row().child(
                    Button::new("return")
                        .ghost()
                        .icon(Icon::new(Glyph::ArrowLeft))
                        .label("Back")
                        .on_click(
                            cx.listener(|this, _, _, _| this.client.send(Command::CloseAlbum)),
                        ),
                ),
            )
            .child(
                row()
                    .gap_6()
                    .child(cover(
                        self.state.artwork(album.cover_art.as_deref()),
                        if layout.compact { 154. } else { 186. },
                    ))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(
                                Self::heading(album.name.clone())
                                    .truncate()
                                    .id("album-title")
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(title.clone()).build(window, cx)
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .truncate()
                                    .text_color(rgb(ACCENT))
                                    .child(album.artist.clone()),
                            )
                            .child(secondary(if let Some(year) = album.year {
                                format!("{year}  ·  {summary}")
                            } else {
                                summary
                            }))
                            .child(
                                row()
                                    .mt_2()
                                    .gap_2()
                                    .child(
                                        play_button("play-album", "Play album")
                                            .disabled(first.is_none())
                                            .on_click(cx.listener(move |this, _, _, _| {
                                                if let Some(id) = &first {
                                                    this.client
                                                        .send(Command::PlayTrack(id.clone()));
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("artist-releases")
                                            .h(px(38.))
                                            .rounded(px(20.))
                                            .px_4()
                                            .label("More by this artist")
                                            .disabled(artist.is_empty())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.discover_term(artist.clone(), true, window, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(self.track_list(&self.state.tracks, layout, cx))
    }

    fn discover_term(
        &mut self,
        query: String,
        by_artist: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.discovery
            .update(cx, |input, cx| input.set_value(query.clone(), window, cx));
        self.navigate(Page::Discover, cx);
        self.client.send(Command::Discover { query, by_artist });
    }

    fn discovery_row(
        &self,
        item: &music_core::Candidate,
        available: Option<&Album>,
        i: usize,
        cx: &Context<Self>,
    ) -> Div {
        let request = self.state.request_for(&item.group);
        let stage = request.map(|r| r.stage);
        let group = item.group.clone();
        let resolved = available.or_else(|| request.and_then(|r| r.album.as_ref()));
        let status = if let Some(album) = resolved {
            let id = album.id.clone();
            Button::new(("open", i))
                .label("Open album")
                .icon(Icon::new(Glyph::ChevronRight))
                .on_click(
                    cx.listener(move |this, _, _, _| this.client.send(Command::Album(id.clone()))),
                )
                .into_any_element()
        } else if let Some(stage) = stage
            && stage != Stage::Attention
        {
            secondary(stage.label()).into_any_element()
        } else if self.state.lidarr_connected {
            let detail = format!(
                "Lidarr will monitor and search for “{}” by {}.",
                item.title, item.artist
            );
            Button::new(("request", i))
                .label(if stage == Some(Stage::Attention) {
                    "Retry"
                } else {
                    "Request album"
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let client = this.client.clone();
                    let group = group.clone();
                    let detail = detail.clone();
                    window.open_alert_dialog(cx, move |dialog, _, _| {
                        let client = client.clone();
                        let group = group.clone();
                        dialog
                            .confirm()
                            .title("Request this album?")
                            .description(detail.clone())
                            .ok_text("Send to Lidarr")
                            .on_ok(move |_, _, _| {
                                client.send(Command::Request(group.clone()));
                                true
                            })
                    });
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let by = if let Some(year) = item.year {
            format!("{}  ·  {year}", item.artist)
        } else {
            item.artist.clone()
        };
        row()
            .w_full()
            .gap_3()
            .py_3()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(cover(
                self.state
                    .artwork(resolved.and_then(|a| a.cover_art.as_deref())),
                48.,
            ))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(secondary(by).truncate())
                    .when_some(request.and_then(|r| r.detail.clone()), |body, msg| {
                        body.child(secondary(msg).text_color(rgb(ACCENT)))
                    }),
            )
            .child(status)
    }

    fn setup_lidarr(&self, cx: &Context<Self>) -> Button {
        Button::new("setup-lidarr")
            .label("Set up Lidarr")
            .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Settings, cx)))
    }

    fn discover(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let mut body = col()
            .gap_5()
            .w_full()
            .child(
                row()
                    .justify_between()
                    .gap_6()
                    .child(Self::heading("Discover"))
                    .child(self.search_bar(Page::Discover, cx)),
            )
            .when(!s.lidarr_connected, |body| {
                body.child(
                    row()
                        .gap_3()
                        .child(secondary("Connect Lidarr to request albums."))
                        .child(self.setup_lidarr(cx)),
                )
            })
            .when(s.discovery_query.is_empty(), |body| {
                body.child(secondary(
                    "Only searches and artists you choose are sent to MusicBrainz.",
                ))
            });
        if s.discovering {
            body = body.child(secondary("Looking for albums…"));
        } else if let Some(message) = &s.discovery_error {
            body = body.child(secondary(message.clone()));
        } else if !s.discovery_query.is_empty() {
            if s.suggestions.is_empty() {
                body = body.child(secondary("No albums found. Try the artist’s full name."));
            }
            body = body.child(
                col().children(
                    s.suggestions
                        .iter()
                        .enumerate()
                        .map(|(i, s)| self.discovery_row(&s.item, s.album.as_ref(), i, cx)),
                ),
            );
        } else if !s.artist_seeds.is_empty() {
            let columns = ((layout.content + 16.) / 276.).floor().max(1.) as usize;
            let width = (layout.content + 16.) / columns as f32 - 16.;
            let artists = s
                .artist_seeds
                .chunks(columns)
                .enumerate()
                .map(|(r, albums)| {
                    row()
                        .gap_4()
                        .children(albums.iter().enumerate().map(|(i, a)| {
                            let artist = a.artist.clone();
                            row()
                                .id(("by-artist", r * columns + i))
                                .w(px(width))
                                .flex_shrink_0()
                                .focusable()
                                .tab_stop(true)
                                .role(Role::Button)
                                .aria_label(format!("More from {}", a.artist))
                                .focus_visible(|el| el.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
                                .cursor_pointer()
                                .gap_3()
                                .p_2()
                                .rounded_md()
                                .hover(|el| el.bg(rgb(HOVER)))
                                .child(cover(s.artwork(a.cover_art.as_deref()), 64.))
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(a.artist.clone()),
                                        )
                                        .child(secondary(a.name.clone()).truncate()),
                                )
                                .child(symbol(Glyph::ChevronRight, 16.).text_color(rgb(MUTED)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.discover_term(artist.clone(), true, window, cx)
                                }))
                        }))
                });
            body = body
                .child(
                    div()
                        .mt_3()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("More from artists in your library"),
                )
                .child(col().gap_2().children(artists));
        }
        body
    }

    fn requests(&self, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let mut body =
            col()
                .w_full()
                .gap_4()
                .child(row().gap_3().child(Self::heading("Requests")).when(
                    s.lidarr_connected || !s.requests.is_empty(),
                    |bar| {
                        bar.child(
                            icon_button("check", "Refresh requests", Glyph::RefreshCw)
                                .text_color(rgb(MUTED))
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.client.send(Command::RefreshRequests)
                                })),
                        )
                    },
                ));
        if s.requests.is_empty() {
            return body.child(if s.lidarr_connected {
                empty_message(
                    Glyph::CloudDownload,
                    "No requests yet",
                    "Request an album in Discover to follow its progress here.",
                )
                .child(
                    Button::new("browse-discover")
                        .mt_3()
                        .label("Discover music")
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Discover, cx))),
                )
            } else {
                empty_message(
                    Glyph::CloudDownload,
                    "Connect Lidarr",
                    "Request albums from Discover and follow them into your library.",
                )
                .child(self.setup_lidarr(cx).mt_3().primary())
            });
        }
        if !s.lidarr_connected {
            body = body.child(row().child(self.setup_lidarr(cx)));
        }
        body.children(
            s.requests
                .iter()
                .enumerate()
                .map(|(i, row)| self.discovery_row(&row.item, row.album.as_ref(), i, cx)),
        )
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

    fn settings(&self, cx: &Context<Self>) -> Div {
        let account = row()
            .justify_between()
            .child(
                col()
                    .gap_1()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Navidrome"),
                    )
                    .child(secondary("Connected to your library")),
            )
            .child(
                Button::new("sign-out")
                    .label("Sign out")
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::SignOut))),
            );
        let title = div()
            .mt_3()
            .pt_5()
            .border_t_1()
            .border_color(rgb(LINE))
            .text_xl()
            .font_weight(FontWeight::SEMIBOLD)
            .child("Lidarr");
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
            .child(title);
        if self.state.lidarr_connected {
            let unlink = Button::new("unlink")
                .label("Disconnect Lidarr")
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::DisconnectLidarr)));
            return body
                .child(secondary(
                    "Connected. New artists use the root folder’s default profiles.",
                ))
                .child(row().child(unlink));
        }
        let pending = self.state.lidarr_connecting;
        let connect = Button::new("link")
            .primary()
            .h(px(38.))
            .px_4()
            .font_weight(FontWeight::SEMIBOLD)
            .disabled(pending)
            .label(if pending {
                "Connecting…"
            } else {
                "Connect Lidarr"
            })
            .on_click(cx.listener(|this, _, window, cx| this.connect_lidarr(window, cx)));
        body.child(secondary("Lidarr monitors only the album you request. Navidrome needs to scan the folder where Lidarr imports music."))
            .child(self.field("Server address", &self.lid_server, false))
            .child(self.field("Lidarr API key", &self.lid_key, true))
            .child(self.field("Root folder path on the server", &self.root, false))
            .child(row().child(connect))
    }

    fn diagnostics(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let filter = self.log_filter.read(cx).value().to_lowercase();
        let lines = self.client.diagnostics();
        let mut events = lines.lines();
        let version = events.next().unwrap_or_default();
        let columns = events.next().unwrap_or_default();
        let compact = layout.content < 780.;
        let mut matches = events
            .rev()
            .filter(|line| line.to_lowercase().contains(&filter))
            .peekable();
        let no_matches = matches.peek().is_none();
        col()
            .gap_3()
            .w_full()
            .when(!self.state.connected, |el| {
                el.child(
                    row().child(
                        Button::new("back-login")
                            .ghost()
                            .label("Back to sign in")
                            .icon(Icon::new(Glyph::ArrowLeft))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.navigate(Page::Library, cx)),
                            ),
                    ),
                )
            })
            .child(
                row()
                    .justify_between()
                    .child(Self::heading("Diagnostics"))
                    .child(
                        Button::new("copy-log")
                            .label(if self.copied { "Copied" } else { "Copy log" })
                            .icon(Icon::new(Glyph::Copy))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    this.client.diagnostics(),
                                ));
                                this.copied = true;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Input::new(&self.log_filter)
                    .aria_label("Filter events")
                    .min_h(px(38.))
                    .bg(rgb(HOVER))
                    .prefix(Icon::new(Glyph::Search).text_color(rgb(MUTED)))
                    .cleanable(true),
            )
            .child(secondary(
                "Newest first. Server addresses, credentials and track names are excluded.",
            ))
            .child(secondary(version.to_owned()))
            .child(log_row(columns, true, compact, cx))
            .when(no_matches, |body| {
                body.child(secondary("No matching events."))
            })
            .child(col().children(matches.map(|line| log_row(line, false, compact, cx))))
    }
}

// Preserve the exported text for copying. Align its four columns for reading
// on screen, and keep unfamiliar lines intact across upgrades.
fn log_row(line: &str, header: bool, compact: bool, cx: &App) -> Div {
    let mut columns = line.splitn(4, "  ");
    let (Some(time), Some(component), Some(event), Some(value)) = (
        columns.next(),
        columns.next(),
        columns.next(),
        columns.next(),
    ) else {
        return secondary(line.to_owned());
    };
    let timestamp = if header {
        time.to_owned()
    } else {
        time.trim_end_matches('Z')
            .replacen('T', if compact { "\n" } else { " " }, 1)
    };
    let label = |text: &str| div().min_w_0().child(text.to_owned());
    row()
        .gap_3()
        .py_1p5()
        .border_b_1()
        .border_color(rgb(LINE))
        .text_size(px(13.))
        .when(header, |el| el.font_weight(FontWeight::SEMIBOLD))
        .child(
            label(&timestamp)
                .w(px(if compact { 95. } else { 192. }))
                .when(!header, |el| {
                    el.font_family(Theme::global(cx).mono_font_family.clone())
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                }),
        )
        .child(label(component).w(relative(0.26)))
        .child(label(event).flex_1())
        .child(
            label(value)
                .text_right()
                .w(px(if compact { 110. } else { 156. })),
        )
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let virtualized = self.adding.is_none()
            && self.state.detail.is_none()
            && (self.page == Page::Queue
                || self.page == Page::Playlists && self.state.playlists.selected.is_some());
        let key = if self.adding.is_some() {
            "choose-playlist".into()
        } else if self.state.detail.is_some() {
            "detail".into()
        } else {
            format!("page-{}", self.page as u8)
        };
        shell
            .child(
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
                                body.child(
                                    div().px(px(layout.margin)).pt_3().child(self.notice(cx)),
                                )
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
                            .child(if virtualized {
                                content
                                    .flex_1()
                                    .min_h_0()
                                    .px(px(layout.margin))
                                    .pt(px(26.))
                                    .into_any_element()
                            } else {
                                div()
                                    .id(SharedString::from(key))
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        div()
                                            .px(px(layout.margin))
                                            .pb(px(layout.margin))
                                            .when(!show_library, |el| el.pt(px(26.)))
                                            .child(content),
                                    )
                                    .overflow_y_scrollbar()
                                    .into_any_element()
                            }),
                    ),
            )
            .when(self.state.connected, |body| body.child(self.player.clone()))
    }
}
