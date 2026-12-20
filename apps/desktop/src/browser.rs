use super::*;
use gpui_component::scroll::ScrollableElement;
use music_core::{Album, Stage, Track};

const RAIL: f32 = 188.;
const MARGIN: f32 = 28.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TrackSource {
    Library,
    Playlist,
    Queue,
}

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
            .focus_visible(|el| el.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
            .rounded_md()
            .gap_3()
            .h(px(38.))
            .px_3()
            .cursor_pointer()
            .when(selected, |el| {
                el.bg(rgb(ACTIVE)).font_weight(FontWeight::MEDIUM)
            })
            .when(!selected, |el| el.hover(|item| item.bg(rgb(0x292a2e))))
            .child(symbol(glyph, 17.).text_color(rgb(if selected { ACCENT } else { MUTED })))
            .child(name)
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)))
    }
    fn sidebar(&self, cx: &Context<Self>) -> Div {
        col()
            .w(px(RAIL))
            .flex_shrink_0()
            .h_full()
            .px_3()
            .py_5()
            .gap_1()
            .bg(rgb(PANEL))
            .child(
                row().gap_2().px_1().mb_6().child(mark(29.)).child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Unnamed Music"),
                ),
            )
            .child(self.nav(Page::Library, "Library", Glyph::Library, cx))
            .child(self.nav(Page::Playlists, "Playlists", Glyph::ListMusic, cx))
            .child(self.nav(Page::Discover, "Discover", Glyph::Compass, cx))
            .child(self.nav(Page::Requests, "Requests", Glyph::CloudDownload, cx))
            .child(self.nav(Page::Queue, "Queue", Glyph::ListOrdered, cx))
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
        row()
            .w_full()
            .gap_2()
            .child(
                div().min_w(px(316.)).max_w(px(530.)).flex_1().child(
                    Input::new(field)
                        .aria_label("Search")
                        .prefix(Icon::new(Glyph::Search))
                        .cleanable(true),
                ),
            )
            .child(
                Button::new("search-submit")
                    .label("Search")
                    .on_click(cx.listener(move |this, _, _, cx| this.search(page, cx))),
            )
            .when(page == Page::Library, |bar| {
                bar.child(div().flex_1()).child(
                    icon_button("refresh", "Refresh recently added", Glyph::RefreshCw).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.query.update(cx, |s, cx| s.set_value("", window, cx));
                            this.client.send(Command::Library(String::new()));
                        }),
                    ),
                )
            })
    }
    pub(super) fn heading(title: impl Into<SharedString>) -> Div {
        div()
            .text_2xl()
            .font_weight(FontWeight::BOLD)
            .child(title.into())
    }
    fn album_tile(
        &self,
        album: &Album,
        index: usize,
        width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = album.id.clone();
        col()
            .id(("album", index))
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(format!("Open {}, {}", album.name, album.artist))
            .focus_visible(|el| el.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
            .w(px(width))
            .flex_shrink_0()
            .cursor_pointer()
            .gap_1()
            .hover(|item| item.text_color(rgb(ACCENT)))
            .on_click(
                cx.listener(move |this, _, _, _| this.client.send(Command::Album(id.clone()))),
            )
            .child(cover(self.state.artwork(album.cover_art.as_deref()), width))
            .child(
                div()
                    .mt_1()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(album.name.clone()),
            )
            .child(secondary(album.artist.clone()).truncate())
    }
    fn library(&self, window: &Window, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let available =
            (f32::from(window.viewport_size().width) - RAIL - 2. * MARGIN - 4.).max(300.);
        let columns = ((available + 18.) / 168.).floor().max(2.) as usize;
        let size = ((available - 18. * (columns - 1) as f32) / columns as f32).floor();
        let title = if s.query.is_empty() {
            "Recently added".into()
        } else {
            format!("Results for “{}”", s.query)
        };
        let mut body = col()
            .gap_4()
            .w_full()
            .child(self.search_bar(Page::Library, cx))
            .child(
                row()
                    .mt_2()
                    .gap_3()
                    .child(Self::heading(title).flex_1().min_w_0().truncate())
                    .when(s.busy, |h| h.child(secondary("Updating…"))),
            );
        if !s.busy && s.albums.is_empty() && s.results.is_empty() {
            body = body.child(secondary(if s.query.is_empty() {
                "No albums yet. Check your Navidrome library and refresh."
            } else {
                "No matches in your library."
            }));
        }
        if !s.query.is_empty() {
            let term = s.query.clone();
            body = body.child(
                row().child(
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
        if !s.albums.is_empty() {
            body = body.child(
                col()
                    .gap_5()
                    .children(s.albums.chunks(columns).enumerate().map(|(r, albums)| {
                        row().gap(px(18.)).children(
                            albums
                                .iter()
                                .enumerate()
                                .map(|(i, a)| self.album_tile(a, r * columns + i, size, cx)),
                        )
                    })),
            );
        }
        if s.more {
            body = body.child(
                row().justify_center().child(
                    Button::new("more")
                        .label("Load more albums")
                        .disabled(s.busy)
                        .on_click(cx.listener(|this, _, _, _| this.client.send(Command::More))),
                ),
            );
        }
        if !s.results.is_empty() {
            body = body
                .child(Self::heading("Songs"))
                .child(self.track_list(&s.results, cx));
        }
        body
    }

    fn track_list(&self, tracks: &[Track], cx: &Context<Self>) -> Div {
        col().w_full().children(
            tracks
                .iter()
                .enumerate()
                .map(|(i, t)| self.track_row(i, t, TrackSource::Library, cx)),
        )
    }

    pub(super) fn long_tracks(&self, source: TrackSource, cx: &Context<Self>) -> Div {
        let (tracks, scroll, id) = if source == TrackSource::Queue {
            (self.state.queue.clone(), &self.queue_scroll, "queue-songs")
        } else {
            (
                self.state.playlists.tracks.clone(),
                &self.playlist_scroll,
                "playlist-songs",
            )
        };
        div()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .relative()
            .child(
                uniform_list(
                    id,
                    tracks.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| this.track_row(i, &tracks[i], source, cx))
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(scroll),
            )
            .vertical_scrollbar(scroll)
    }

    fn track_row(&self, i: usize, t: &Track, source: TrackSource, cx: &Context<Self>) -> Div {
        let current = match source {
            TrackSource::Queue => self.state.current == Some(i),
            TrackSource::Playlist => self.state.playlists.current == Some(i),
            TrackSource::Library => self
                .state
                .now_playing()
                .is_some_and(|current| current.id == t.id),
        };
        let chosen = t.clone();
        let (play, enqueue) = (t.id.clone(), t.id.clone());
        let show_album = source != TrackSource::Library || self.state.detail.is_none();
        let number = if show_album {
            i + 1
        } else {
            t.track.map_or(i + 1, |n| n as usize)
        };
        row()
            .w_full()
            .h(px(56.))
            .when(source != TrackSource::Library, |item| item.pr_4())
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(LINE))
            .gap_3()
            .child(
                row()
                    .id(("track", i))
                    .focusable()
                    .tab_stop(true)
                    .role(Role::Button)
                    .aria_label(format!("Play {}, {}", t.title, t.artist))
                    .focus_visible(|el| el.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_3()
                    .px_2()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|el| el.bg(rgb(PANEL)))
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.client.send(match source {
                            TrackSource::Queue => Command::PlayQueue(i),
                            TrackSource::Library => Command::PlayTrack(play.clone()),
                            TrackSource::Playlist => {
                                let Some(list) = &this.state.playlists.selected else {
                                    return;
                                };
                                Command::PlayPlaylist {
                                    id: list.id.clone(),
                                    index: i,
                                }
                            }
                        })
                    }))
                    .child(
                        div()
                            .w(px(if source == TrackSource::Library {
                                27.
                            } else {
                                42.
                            }))
                            .flex_shrink_0()
                            .text_right()
                            .text_color(rgb(MUTED))
                            .when(current, |el| {
                                el.child(symbol(Glyph::AudioLines, 16.).text_color(rgb(ACCENT)))
                            })
                            .when(!current, |el| el.child(number.to_string())),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .when(current, |el| el.text_color(rgb(ACCENT)))
                                    .child(t.title.clone()),
                            )
                            .child(
                                secondary(if show_album && !t.album.is_empty() {
                                    format!("{}  ·  {}", t.artist, t.album)
                                } else {
                                    t.artist.clone()
                                })
                                .truncate(),
                            ),
                    )
                    .child(secondary(duration(t.duration))),
            )
            .when(source != TrackSource::Queue, |item| {
                item.child(
                    icon_button(("enqueue", i), "Add to queue", Glyph::ListPlus).on_click(
                        cx.listener(move |this, _, _, _| {
                            this.client.send(Command::Enqueue(enqueue.clone()))
                        }),
                    ),
                )
            })
            .child(
                icon_button(
                    ("add-to-playlist", i),
                    "Add to playlist",
                    Glyph::BookmarkPlus,
                )
                .accessibility_label(format!("Add {} to playlist", t.title))
                .disabled(self.state.playlists.saving)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.adding = Some(chosen.clone());
                    this.removing = None;
                    this.client.send(Command::RefreshPlaylists);
                    cx.notify();
                })),
            )
            .when(
                source == TrackSource::Playlist
                    && self
                        .state
                        .playlists
                        .selected
                        .as_ref()
                        .is_some_and(|p| !p.readonly),
                |item| item.child(self.remove_controls(i, t, cx)),
            )
    }
    fn album(&self, album: &Album, cx: &Context<Self>) -> Div {
        let artist = album.artist.clone();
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
                    .child(cover(self.state.artwork(album.cover_art.as_deref()), 178.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(Self::heading(album.name.clone()))
                            .child(
                                div()
                                    .text_lg()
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
                                        Button::new("play-album")
                                            .primary()
                                            .icon(Icon::new(Glyph::Play))
                                            .label("Play album")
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
                                            .label("More by this artist")
                                            .disabled(artist.is_empty())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.discover_term(artist.clone(), true, window, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(self.track_list(&self.state.tracks, cx))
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
        let status =
            if let Some(album) = available.or_else(|| request.and_then(|r| r.album.as_ref())) {
                let id = album.id.clone();
                Button::new(("open", i))
                    .label("Open album")
                    .icon(Icon::new(Glyph::ChevronRight))
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.client.send(Command::Album(id.clone()))
                    }))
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
            .child(symbol(Glyph::Disc3, 22.).text_color(rgb(MUTED)))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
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

    fn setup_lidarr(&self, cx: &Context<Self>) -> Div {
        row()
            .gap_3()
            .child(secondary("Connect Lidarr to request albums."))
            .child(
                Button::new("setup-lidarr")
                    .label("Set up Lidarr")
                    .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Settings, cx))),
            )
    }

    fn discover(&self, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let mut body = col()
            .gap_4()
            .w_full()
            .child(Self::heading("Discover"))
            .child(self.search_bar(Page::Discover, cx))
            .when(!s.lidarr_connected, |body| {
                body.child(self.setup_lidarr(cx))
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
        } else {
            let artists = s.artist_seeds.iter().enumerate().map(|(i, a)| {
                let artist = a.artist.clone();
                row()
                    .id(("by-artist", i))
                    .focusable()
                    .tab_stop(true)
                    .role(Role::Button)
                    .aria_label(format!("More from {}", a.artist))
                    .focus_visible(|el| el.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
                    .cursor_pointer()
                    .gap_3()
                    .p_2()
                    .rounded_md()
                    .hover(|el| el.bg(rgb(PANEL)))
                    .child(cover(s.artwork(a.cover_art.as_deref()), 44.))
                    .child(div().flex_1().truncate().child(a.artist.clone()))
                    .child(symbol(Glyph::ChevronRight, 16.).text_color(rgb(MUTED)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.discover_term(artist.clone(), true, window, cx)
                    }))
            });
            if !s.artist_seeds.is_empty() {
                body = body
                    .child(
                        div()
                            .mt_4()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("More from artists in your library"),
                    )
                    .child(col().children(artists));
            }
        }
        body
    }

    fn requests(&self, cx: &Context<Self>) -> Div {
        col()
            .w_full()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(Self::heading("Requests"))
                    .child(
                        icon_button("check", "Refresh requests", Glyph::RefreshCw).on_click(
                            cx.listener(|this, _, _, _| this.client.send(Command::RefreshRequests)),
                        ),
                    ),
            )
            .when(!self.state.lidarr_connected, |el| {
                el.child(self.setup_lidarr(cx))
            })
            .when(
                self.state.lidarr_connected && self.state.requests.is_empty(),
                |el| el.child(secondary("Request an album in Discover to follow it here.")),
            )
            .children(
                self.state
                    .requests
                    .iter()
                    .enumerate()
                    .map(|(i, row)| self.discovery_row(&row.item, row.album.as_ref(), i, cx)),
            )
    }

    fn settings(&self, cx: &Context<Self>) -> Div {
        let account = row()
            .justify_between()
            .child(
                col()
                    .gap_1()
                    .child("Navidrome")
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
            .max_w(px(510.))
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .child(Self::heading("Settings"))
                    .child(secondary(music_core::version())),
            )
            .child(account)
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
            .disabled(pending)
            .label(if pending {
                "Connecting…"
            } else {
                "Connect Lidarr"
            })
            .on_click(cx.listener(|this, _, window, cx| this.connect_lidarr(window, cx)));
        body.child(secondary("Requests monitor one album at a time. Navidrome must scan the folder where Lidarr imports music."))
            .child(self.field("Server address", &self.lid_server, false))
            .child(self.field("Lidarr API key", &self.lid_key, true))
            .child(self.field("Root folder path on the server", &self.root, false))
            .child(row().child(connect))
    }

    fn diagnostics(&self, cx: &Context<Self>) -> Div {
        let filter = self.log_filter.read(cx).value().to_lowercase();
        let lines = self.client.diagnostics();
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
                    .cleanable(true),
            )
            .child(secondary(
                "Newest first. Server addresses, credentials and track names are excluded.",
            ))
            .child(
                col().gap_1().children(
                    lines
                        .lines()
                        .rev()
                        .filter(|line| line.to_lowercase().contains(&filter))
                        .map(|line| div().text_sm().child(line.to_owned())),
                ),
            )
    }
}
impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = col()
            .size_full()
            .text_color(rgb(TEXT))
            .bg(rgb(GROUND))
            .text_sm();
        if !self.state.connected && self.page != Page::Diagnostics {
            return shell.child(self.login_form(cx));
        }
        let content = if self.adding.is_some() {
            self.playlist_index(cx)
        } else if let Some(album) = &self.state.detail {
            self.album(album, cx)
        } else {
            match self.page {
                Page::Library => self.library(window, cx),
                Page::Playlists => match &self.state.playlists.selected {
                    Some(info) => self.playlist_detail(info, cx),
                    None => self.playlist_index(cx),
                },
                Page::Queue => col()
                    .gap_4()
                    .child(Self::heading("Queue"))
                    .when(self.state.queue.is_empty(), |el| {
                        el.child(secondary("Play an album or add a song from your library."))
                    })
                    .child(self.long_tracks(TrackSource::Queue, cx)),
                Page::Discover => self.discover(cx),
                Page::Requests => self.requests(cx),
                Page::Settings => self.settings(cx),
                Page::Diagnostics => self.diagnostics(cx),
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
                    .when(self.state.connected, |el| el.child(self.sidebar(cx)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(self.state.error.is_some(), |body| {
                                body.child(div().px_6().pt_3().child(self.notice(cx)))
                            })
                            .child(if virtualized {
                                content.flex_1().min_h_0().p(px(MARGIN)).into_any_element()
                            } else {
                                div()
                                    .id(SharedString::from(key))
                                    .flex_1()
                                    .min_h_0()
                                    .child(div().p(px(MARGIN)).child(content))
                                    .overflow_y_scrollbar()
                                    .into_any_element()
                            }),
                    ),
            )
            .when(self.state.connected, |body| body.child(self.player.clone()))
    }
}
