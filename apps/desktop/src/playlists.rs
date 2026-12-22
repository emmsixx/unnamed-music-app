use super::*;
use gpui_component::tooltip::Tooltip;
use music_core::{Playlist, PlaylistAction};
use tracks::TrackSource;

pub(super) struct AddSong {
    pub track: music_core::Track,
    pub source: TrackSource,
    pub index: usize,
    pub active: Option<u64>,
}

fn summary(info: &Playlist) -> Div {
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
            line.child(secondary("Read-only  ·").flex_shrink_0())
        })
        .child(secondary(parts.join("  ·  ")).min_w_0().truncate())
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
        icon_button("refresh-playlists", label, Glyph::RefreshCw)
            .loading(lists.saving || lists.loading)
            .text_color(rgb(MUTED))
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
        notice_bar(error.to_owned()).mb_3().child(
            Button::new("playlist-error-refresh")
                .label("Refresh")
                .disabled(lists.loading || lists.saving)
                .on_click(cx.listener(|this, _, _, _| this.refresh_playlists())),
        )
    }

    pub(super) fn playlist_index(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let lists = &self.state.playlists;
        let adding = self.adding.is_some();
        let busy = lists.loading || lists.saving;
        let create = row()
            .gap_2()
            .w_full()
            .max_w(px(476.))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.playlist_name)
                        .aria_label("Playlist name")
                        .min_h(px(38.))
                        .bg(rgb(HOVER))
                        .disabled(lists.saving),
                ),
            )
            .child(
                primary_button(
                    "create-playlist",
                    busy || self.playlist_name.read(cx).value().trim().is_empty(),
                )
                .h(px(38.))
                .px_3()
                .icon(Icon::new(Glyph::Plus))
                .label(if adding {
                    "Create and add"
                } else {
                    "Create playlist"
                })
                .on_click(cx.listener(|this, _, _, cx| this.create_playlist(cx))),
            );

        let heading = row()
            .gap_3()
            .child(Self::heading(if adding {
                "Add to playlist"
            } else {
                "Playlists"
            }))
            .child(self.playlist_refresh("Refresh playlists", cx))
            .child(div().flex_1())
            .when(adding, |bar| {
                bar.child(
                    Button::new("cancel-add")
                        .label("Cancel")
                        .disabled(lists.saving)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_chooser(window, cx);
                        })),
                )
            });
        let mut body = col().w_full().gap_4();
        body = if layout.content >= 720. && !adding {
            body.child(heading.child(create))
        } else {
            body.child(heading).child(create)
        };
        if let Some(AddSong { track, .. }) = &self.adding {
            body = body.child(
                row()
                    .gap_3()
                    .child(cover(self.state.artwork(track.cover_art.as_deref()), 42.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(track.title.clone()),
                            )
                            .child(secondary(track.artist.clone()).truncate()),
                    ),
            );
        }
        let items = lists.items.clone();
        let (id, scroll) = if adding {
            ("playlist-chooser", &self.scroll.chooser)
        } else {
            ("playlist-index", &self.scroll.playlists)
        };
        body.when(
            !busy && lists.items.is_empty() && lists.error.is_none(),
            |el| {
                el.child(empty_message(
                    Glyph::ListMusic,
                    "No playlists yet",
                    "Give your first playlist a name to save it on Navidrome.",
                ))
            },
        )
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
    ) -> Stateful<Div> {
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
        let title = info.name.clone();
        row()
            .id((ElementId::from("playlist"), id.clone()))
            .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
            .w_full()
            .h(px(78.))
            .pl_2()
            .pr(px(16.))
            .gap_3()
            .rounded_md()
            .role(if disabled {
                Role::ListItem
            } else {
                Role::Button
            })
            .aria_label(label)
            .when(!disabled, |item| {
                self.list_item(item, keyboard::Collection::Playlists, i, cx)
                    .border_1()
                    .border_color(rgba(0x00000000))
                    .pl(px(7.))
                    .pr(px(15.))
                    .cursor_pointer()
                    .hover(|el| el.bg(rgb(HOVER)))
                    .focus_visible(|el| el.border_color(rgb(ACCENT)))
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
                self.playlist_art
                    .tile(self, items, i, info.cover_art.as_deref(), 56.),
            )
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(info.name.clone()),
                    )
                    .child(summary(info)),
            )
            .child(
                symbol(
                    if !adding {
                        Glyph::ChevronRight
                    } else if info.readonly {
                        Glyph::Lock
                    } else {
                        Glyph::Plus
                    },
                    17.,
                )
                .text_color(rgb(if adding && !disabled { ACCENT } else { MUTED })),
            )
    }

    pub(super) fn playlist_detail(
        &self,
        info: &Playlist,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        let lists = &self.state.playlists;
        let play = TrackRow::new(&lists.tracks, 0);
        let title = info.name.clone();
        col()
            .gap_4()
            .w_full()
            .child(
                row()
                    .justify_between()
                    .child(
                        Button::new("back-playlists")
                            .track_focus(&self.navigation.back)
                            .ghost()
                            .label("Playlists")
                            .icon(Icon::new(Glyph::ArrowLeft))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.client.send(Command::ClosePlaylist);
                            })),
                    )
                    .child(self.playlist_refresh("Refresh playlist", cx)),
            )
            .child(
                row()
                    .gap_5()
                    .flex_shrink_0()
                    .child(cover(
                        self.state.artwork(info.cover_art.as_deref()),
                        if layout.compact { 120. } else { 156. },
                    ))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(
                                Self::heading(info.name.clone())
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .id("playlist-title")
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(title.clone()).build(window, cx)
                                    }),
                            )
                            .child(summary(info))
                            .child(
                                row().mt_1().child(
                                    play_button(
                                        "play-playlist",
                                        "Play playlist",
                                        lists.tracks.is_empty(),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, _| {
                                            this.client.send(Command::PlayPlaylist(play.clone()))
                                        },
                                    )),
                                ),
                            ),
                    ),
            )
            .when(
                lists.tracks.is_empty() && !lists.loading && lists.error.is_none(),
                |el| {
                    el.child(secondary(if info.readonly {
                        "This playlist is empty."
                    } else {
                        "Choose Add to playlist beside a song in your library or queue."
                    }))
                },
            )
            .child(self.long_tracks(TrackSource::Playlist, layout, cx))
            .when_some(lists.error.as_deref(), |body, error| {
                body.child(self.playlist_error(error, cx))
            })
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
        icon_button(
            ("remove-song", index),
            "Remove from playlist",
            Glyph::CircleMinus,
        )
        .text_color(rgb(MUTED))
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
            window.open_alert_dialog(cx, move |dialog, _, _| {
                let client = client.clone();
                let id = id.clone();
                let visible = visible.clone();
                dialog
                    .confirm()
                    .title(title.clone())
                    .description(detail.clone())
                    .ok_text("Remove")
                    .ok_variant(gpui_component::button::ButtonVariant::Danger)
                    .on_ok(move |_, _, _| {
                        client.send(Command::EditPlaylist(PlaylistAction::Remove {
                            id: id.clone(),
                            index,
                            track: visible[index].id.clone(),
                            visible: visible.clone(),
                        }));
                        true
                    })
            });
        }))
    }
}
