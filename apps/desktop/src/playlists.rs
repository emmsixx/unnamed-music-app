use super::*;
use library::Collection;
use music_core::{Playlist, PlaylistAction};
use tracks::TrackSource;

pub(super) struct AddSong {
    pub track: music_core::Track,
    pub source: TrackSource,
    pub index: usize,
    pub active: Option<u64>,
}

fn summary(info: &Playlist, cx: &App) -> Div {
    let mut parts = vec![match info.song_count {
        1 => "1 song".into(),
        n => format!("{n} songs"),
    }];
    if info.duration > 0 {
        parts.push(collection_duration(info.duration.into()));
    }
    if let Some(owner) = info.owner.as_ref().filter(|s| !s.is_empty()) {
        parts.push(owner.clone());
    }
    row()
        .min_w_0()
        .gap_2()
        .when(info.readonly, |line| {
            line.child(supporting("Read-only  ·", cx).flex_shrink_0())
        })
        .child(supporting(parts.join("  ·  "), cx).min_w_0().truncate())
}

impl Shell {
    pub(super) fn create_playlist(&self, cx: &App) {
        let lists = &self.state.playlists;
        let name = self.playlist_name.read(cx).value();
        if lists.saving
            || lists.loading
            || name.trim().is_empty()
            || (self.adding.is_none() && (self.page != Page::Playlists || lists.selected.is_some()))
        {
            return;
        }
        self.client
            .send(Command::EditPlaylist(PlaylistAction::Create {
                name: name.into(),
                track: self.adding.as_ref().map(|song| song.track.id.clone()),
            }));
    }

    // Keep activity in the existing heading slot. Inserting a progress row
    // moves the next playlist under a pointer aimed at its neighbour.
    fn playlist_refresh(&self, name: &'static str, cx: &Context<Self>) -> Button {
        let lists = &self.state.playlists;
        let label = if lists.saving {
            "Saving to Navidrome…"
        } else if lists.loading {
            "Loading playlists…"
        } else {
            name
        };
        Button::icon_only("refresh-playlists", Symbol::Refresh, label)
            .busy(lists.saving || lists.loading)
            .on_click(cx.listener(|this, _, _, _| this.refresh_playlists()))
    }

    fn refresh_playlists(&self) {
        if let Some(info) = &self.state.playlists.selected
            && self.adding.is_none()
        {
            self.client.send(Command::OpenPlaylist(info.id.clone()));
        } else {
            self.client.send(Command::RefreshPlaylists);
        }
    }

    fn playlist_error(&self, error: &str, cx: &Context<Self>) -> Div {
        let lists = &self.state.playlists;
        banner(error.to_owned(), cx).mb_4().child(
            banner_action("playlist-error-refresh", "Refresh", cx)
                .busy(lists.loading || lists.saving)
                .on_click(cx.listener(|this, _, _, _| this.refresh_playlists())),
        )
    }

    pub(super) fn playlist_index(
        &self,
        layout: Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let lists = &self.state.playlists;
        let adding = self.adding.is_some();
        let busy = lists.loading || lists.saving;
        let blank = self.playlist_name.read(cx).value().trim().is_empty();
        let create = row()
            .gap_2()
            .flex_1()
            .min_w_0()
            .max_w(px(480.))
            .child(
                text_field(
                    &self.playlist_name,
                    "New playlist",
                    false,
                    lists.saving,
                    window,
                    cx,
                )
                .flex_1()
                .min_w_0(),
            )
            .child(
                Button::new(
                    "create-playlist",
                    Emphasis::Filled,
                    if adding { "Create and add" } else { "Create" },
                )
                .scale(Scale::M)
                .icon(Symbol::Add)
                .accessibility_label(if adding {
                    "Create playlist and add song"
                } else {
                    "Create playlist"
                })
                .disabled(busy || blank)
                .on_click(cx.listener(|this, _, _, cx| this.create_playlist(cx))),
            );
        let heading = Self::page_bar()
            .when(adding, |bar| {
                bar.child(
                    Button::icon_only("cancel-add", Symbol::Close, "Cancel")
                        .disabled(lists.saving)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_chooser(window, cx)),
                        ),
                )
            })
            .child(Self::heading(if adding {
                "Add to playlist"
            } else {
                "Playlists"
            }))
            .child(self.playlist_refresh("Refresh playlists", cx));
        let mut body = col().w_full().gap_4();
        let beside = layout.content >= 640. && !adding;
        let (beside, below) = if beside {
            (Some(create), None)
        } else {
            (None, Some(create.flex_none().w_full()))
        };
        body = body.child(heading.child(div().flex_1()).children(beside));
        if let Some(AddSong { track, .. }) = &self.adding {
            let s = cx.scheme();
            // The song being placed, then where it can go.
            body = body.child(
                row()
                    .flex_shrink_0()
                    .p_3()
                    .pr_4()
                    .gap_4()
                    .rounded(px(16.))
                    .bg(s.secondary_container)
                    .text_color(s.on_secondary_container)
                    .child(cover(
                        self.state.artwork(track.cover_art.as_deref()),
                        56.,
                        8.,
                        cx,
                    ))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .type_style(Type::BodyLarge)
                                    .truncate()
                                    .child(track.title.clone()),
                            )
                            .child(div().truncate().child(track.artist.clone())),
                    ),
            );
        }
        body = body.children(below);
        let items = lists.items.clone();
        let (id, scroll) = if adding {
            ("playlist-chooser", &self.scroll.chooser)
        } else {
            ("playlist-index", &self.scroll.playlists)
        };
        body.when(lists.items.is_empty() && lists.error.is_none(), |el| {
            el.child(if busy {
                waiting("playlists-wait", "Loading playlists…", cx)
            } else {
                empty(
                    Symbol::Playlists,
                    "No playlists yet",
                    "Give your first playlist a name to save it on Navidrome.",
                    cx,
                )
            })
        })
        .when(!items.is_empty(), |el| {
            el.child(Self::scrolling_rows(
                id,
                items.len(),
                scroll,
                cx,
                move |this, i, cx| this.playlist_row(&items, i, adding, cx),
            ))
        })
        .when_some(lists.error.as_deref(), |body, error| {
            body.child(self.playlist_error(error, cx))
        })
    }

    fn playlist_row(
        &self,
        items: &Arc<[Playlist]>,
        i: usize,
        adding: bool,
        cx: &Context<Self>,
    ) -> Div {
        let info = &items[i];
        let id = info.id.clone();
        // Opening a cached playlist supersedes the outstanding read. Writes
        // must wait until the server has refreshed the writable entries.
        let lists = &self.state.playlists;
        let disabled = lists.saving || (adding && (lists.loading || info.readonly));
        let label = match (adding, info.readonly) {
            (true, true) => format!("{}, read-only", info.name),
            (true, false) => format!("Add to {}", info.name),
            (false, true) => format!("Open {}, read-only", info.name),
            (false, false) => format!("Open {}", info.name),
        };
        let s = cx.scheme();
        let (container, ink) = item_color(&s, false);
        let corners = segment(i == 0, i + 1 == items.len(), 0.);
        let item = row()
            .id((ElementId::from("playlist"), id.clone()))
            .tooltip(tip(info.name.clone()))
            .size_full()
            .pl(px(5.))
            .pr(px(13.))
            .gap_4()
            .border_3()
            .border_color(s.secondary.opacity(0.))
            .relative()
            .bg(container)
            .text_color(ink)
            .role(if disabled {
                Role::ListItem
            } else {
                Role::Button
            })
            .aria_label(label)
            .when(!disabled, |item| {
                self.list_item(item, keyboard::Collection::Playlists, i, cx)
                    .cursor_pointer()
                    .child(state_layer(ink, corners).outset(3.))
                    .focus_visible(|el| el.border_color(s.secondary))
                    .on_click(cx.listener(move |this, _, _, _| {
                        if let Some(song) = &this.adding {
                            this.client.send(Command::EditPlaylist(PlaylistAction::Add {
                                id: id.clone(),
                                track: song.track.id.clone(),
                            }));
                        } else {
                            this.scroll.playlist = UniformListScrollHandle::new();
                            this.client.send(Command::OpenPlaylist(id.clone()));
                        }
                    }))
            })
            .child(
                self.flights.perch(
                    flight::playlist(&info.id),
                    self.state
                        .artwork(info.cover_art.as_deref())
                        .map(str::to_owned),
                    8.,
                    self.playlist_art.tile(
                        self,
                        items,
                        i,
                        info.cover_art.as_deref(),
                        (56., 8.),
                        cx,
                    ),
                ),
            )
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .type_style(Type::BodyLarge)
                            .when(disabled, |el| el.text_color(s.on_surface_variant))
                            .truncate()
                            .child(info.name.clone()),
                    )
                    .child(summary(info, cx)),
            )
            .child(
                if !adding {
                    Symbol::ChevronRight
                } else if info.readonly {
                    Symbol::Lock
                } else {
                    Symbol::Add
                }
                .el(24.)
                .text_color(if adding && !disabled {
                    s.primary
                } else {
                    s.on_surface_variant
                }),
            );
        div()
            .w_full()
            .h(px(72. + SEGMENT_GAP))
            .pb(px(SEGMENT_GAP))
            .child(rounded(item, corners))
    }

    pub(super) fn playlist_detail(
        &self,
        info: &Playlist,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        let lists = &self.state.playlists;
        let play = TrackRow::new(&lists.tracks, 0);
        let vacant = lists.tracks.is_empty() && !lists.loading && lists.error.is_none();
        let songs = col()
            .size_full()
            .gap_4()
            .child(if vacant {
                empty(
                    Symbol::Note,
                    "This playlist is empty",
                    if info.readonly {
                        "It’s read-only, so songs can’t be added here."
                    } else {
                        "Choose Add to playlist beside a song in your library or queue."
                    },
                    cx,
                )
            } else {
                self.long_tracks(TrackSource::Playlist, layout, cx)
            })
            .when_some(lists.error.as_deref(), |body, error| {
                body.child(self.playlist_error(error, cx))
            });
        Collection {
            back: Button::icon_only("back-playlists", Symbol::Back, "Back to playlists")
                .track_focus(&self.navigation.back)
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ClosePlaylist))),
            tools: Some(self.playlist_refresh("Refresh playlist", cx)),
            title: info.name.clone(),
            byline: None,
            summary: summary(info, cx),
            art: self
                .state
                .artwork(info.cover_art.as_deref())
                .map(str::to_owned),
            actions: vec![
                Button::new("play-playlist", Emphasis::Filled, "Play playlist")
                    .icon(Symbol::Play)
                    .scale(Scale::M)
                    .disabled(lists.tracks.is_empty())
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.client.send(Command::PlayPlaylist(play.clone()))
                    })),
            ],
        }
        .render(
            songs,
            (&self.flights, flight::playlist(&info.id)),
            layout,
            cx,
        )
    }

    pub(super) fn remove_button(
        &self,
        index: usize,
        song: &music_core::Track,
        playlist: &Playlist,
        cx: &Context<Self>,
    ) -> Button {
        let lists = &self.state.playlists;
        let id = playlist.id.clone();
        let visible = lists.tracks.clone();
        Button::icon_only(
            ("remove-song", index),
            Symbol::Remove,
            "Remove from playlist",
        )
        .accessibility_label(format!(
            "Remove song {}, {}, from playlist",
            index + 1,
            song.title
        ))
        .disabled(lists.loading || lists.saving)
        .on_click(cx.listener(move |this, _, window, cx| {
            let Some(info) = this
                .state
                .playlists
                .selected
                .as_ref()
                .filter(|p| p.id == id)
            else {
                return;
            };
            let Some(song) = visible.get(index) else {
                return;
            };
            let detail = format!(
                "Remove “{}” by {} from “{}” on Navidrome?",
                song.title, song.artist, info.name
            );
            let title = format!("Remove song {}?", index + 1);
            let client = this.client.clone();
            let id = id.clone();
            let visible = visible.clone();
            confirm(
                Confirm {
                    title: title.into(),
                    detail: detail.into(),
                    action: "Remove",
                },
                move |_, _| {
                    client.send(Command::EditPlaylist(PlaylistAction::Remove {
                        id: id.clone(),
                        index,
                        track: visible[index].id.clone(),
                        visible: visible.clone(),
                    }))
                },
                window,
                cx,
            );
        }))
    }
}
