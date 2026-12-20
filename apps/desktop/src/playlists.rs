use super::*;
use crate::browser::TrackSource;
use gpui_component::tooltip::Tooltip;
use music_core::{Playlist, PlaylistAction};

fn summary(info: &Playlist) -> Div {
    let mut parts = vec![match info.song_count {
        1 => "1 song".into(),
        n => format!("{n} songs"),
    }];
    if info.duration > 0 {
        let minutes = info.duration.div_ceil(60);
        parts.push(match (minutes / 60, minutes % 60) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} hr"),
            (h, m) => format!("{h} hr {m} min"),
        });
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
                track: self.adding.as_ref().map(|track| track.id.clone()),
            }));
    }

    fn playlist_status(&self, cx: &Context<Self>) -> Div {
        let lists = &self.state.playlists;
        if lists.saving {
            secondary("Saving to Navidrome…")
        } else if lists.loading {
            secondary("Loading…")
        } else if let Some(error) = &lists.error {
            row()
                .gap_2()
                .px_3()
                .py_2()
                .bg(rgb(0x40252b))
                .rounded_md()
                .text_color(rgb(0xffced1))
                .child(symbol(Glyph::CircleAlert, 17.).text_color(rgb(0xffced1)))
                .child(div().flex_1().min_w_0().child(error.clone()))
                .child(
                    Button::new("playlist-error-refresh")
                        .label("Refresh")
                        .on_click(cx.listener(|this, _, _, _| {
                            this.removing = None;
                            if let Some(info) = &this.state.playlists.selected
                                && this.adding.is_none()
                            {
                                this.client.send(Command::OpenPlaylist(info.id.clone()));
                            } else {
                                this.client.send(Command::RefreshPlaylists);
                            }
                        })),
                )
        } else {
            div().hidden()
        }
    }

    pub(super) fn playlist_index(&self, cx: &Context<Self>) -> Div {
        let lists = &self.state.playlists;
        let adding = self.adding.is_some();
        let busy = lists.loading || lists.saving;
        let mut body =
            col().w_full().gap_4().child(
                row()
                    .gap_2()
                    .child(Self::heading(if adding {
                        "Add to playlist"
                    } else {
                        "Playlists"
                    }))
                    .child(div().flex_1())
                    .child(
                        icon_button("refresh-playlists", "Refresh playlists", Glyph::RefreshCw)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, _| {
                                this.client.send(Command::RefreshPlaylists)
                            })),
                    )
                    .when(adding, |bar| {
                        bar.child(
                            Button::new("cancel-add")
                                .label("Cancel")
                                .disabled(lists.saving)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.adding = None;
                                    cx.notify();
                                })),
                        )
                    }),
            );
        if let Some(track) = &self.adding {
            body = body.child(
                row()
                    .gap_3()
                    .child(cover(self.state.artwork(track.cover_art.as_deref()), 50.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(track.title.clone()),
                            )
                            .child(secondary(track.artist.clone()).truncate()),
                    ),
            );
        }
        body.child(
            row()
                .gap_2()
                .child(
                    div().flex_1().max_w(px(420.)).child(
                        Input::new(&self.playlist_name)
                            .aria_label("Playlist name")
                            .disabled(lists.saving),
                    ),
                )
                .child(
                    Button::new("create-playlist")
                        .primary()
                        .icon(Icon::new(Glyph::Plus))
                        .label(if adding {
                            "Create and add"
                        } else {
                            "Create playlist"
                        })
                        .disabled(busy || self.playlist_name.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|this, _, _, cx| this.create_playlist(cx))),
                ),
        )
        .child(self.playlist_status(cx))
        .when(
            !busy && lists.items.is_empty() && lists.error.is_none(),
            |el| el.child(secondary("Create a playlist here to save it on Navidrome.")),
        )
        .child(
            col()
                .w_full()
                .children(lists.items.iter().enumerate().map(|(i, info)| {
                    let id = info.id.clone();
                    let disabled = busy || (adding && info.readonly);
                    let label = match (adding, info.readonly) {
                        (true, true) => format!("{}, read-only", info.name),
                        (true, false) => format!("Add to {}", info.name),
                        (false, true) => format!("Open {}, read-only", info.name),
                        (false, false) => format!("Open {}", info.name),
                    };
                    row()
                        .id(("playlist", i))
                        .w_full()
                        .h(px(76.))
                        .px_2()
                        .gap_3()
                        .rounded_md()
                        .role(if disabled {
                            Role::ListItem
                        } else {
                            Role::Button
                        })
                        .aria_label(label)
                        .when(!disabled, |item| {
                            item.focusable()
                                .tab_stop(true)
                                .cursor_pointer()
                                .hover(|el| el.bg(rgb(PANEL)))
                                .focus_visible(|el| el.bg(rgb(ACTIVE)))
                                .on_click(cx.listener(move |this, _, _, _| {
                                    if let Some(song) = &this.adding {
                                        this.client.send(Command::EditPlaylist(
                                            PlaylistAction::Add {
                                                id: id.clone(),
                                                track: song.id.clone(),
                                            },
                                        ));
                                    } else {
                                        this.playlist_scroll = UniformListScrollHandle::new();
                                        this.removing = None;
                                        this.client.send(Command::OpenPlaylist(id.clone()));
                                    }
                                }))
                        })
                        .child(cover(self.state.artwork(info.cover_art.as_deref()), 56.))
                        .child(
                            col()
                                .min_w_0()
                                .flex_1()
                                .gap_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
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
                            .text_color(rgb(if adding && !disabled {
                                ACCENT
                            } else {
                                MUTED
                            })),
                        )
                })),
        )
    }

    pub(super) fn playlist_detail(&self, info: &Playlist, cx: &Context<Self>) -> Div {
        let lists = &self.state.playlists;
        let (play, refresh) = (info.id.clone(), info.id.clone());
        let title = info.name.clone();
        col()
            .gap_4()
            .w_full()
            .child(
                row()
                    .justify_between()
                    .child(
                        Button::new("back-playlists")
                            .ghost()
                            .label("Playlists")
                            .icon(Icon::new(Glyph::ArrowLeft))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.removing = None;
                                this.client.send(Command::ClosePlaylist);
                            })),
                    )
                    .child(
                        icon_button("refresh-playlist", "Refresh playlist", Glyph::RefreshCw)
                            .disabled(lists.loading || lists.saving)
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.removing = None;
                                this.client.send(Command::OpenPlaylist(refresh.clone()));
                            })),
                    ),
            )
            .child(
                row()
                    .gap_5()
                    .flex_shrink_0()
                    .child(cover(self.state.artwork(info.cover_art.as_deref()), 120.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(
                                Self::heading(info.name.clone())
                                    .truncate()
                                    .id("playlist-title")
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(title.clone()).build(window, cx)
                                    }),
                            )
                            .child(summary(info))
                            .child(
                                row().mt_1().child(
                                    Button::new("play-playlist")
                                        .primary()
                                        .icon(Icon::new(Glyph::Play))
                                        .label("Play playlist")
                                        .disabled(lists.tracks.is_empty())
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            this.client.send(Command::PlayPlaylist {
                                                id: play.clone(),
                                                index: 0,
                                            })
                                        })),
                                ),
                            ),
                    ),
            )
            .child(self.playlist_status(cx))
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
            .child(self.long_tracks(TrackSource::Playlist, cx))
    }

    pub(super) fn remove_controls(
        &self,
        index: usize,
        song: &music_core::Track,
        cx: &Context<Self>,
    ) -> Div {
        let lists = &self.state.playlists;
        let target = format!("song {}, {}", index + 1, song.title);
        let confirming = self
            .removing
            .as_ref()
            .is_some_and(|(i, id)| *i == index && id == &song.id);
        let track = song.id.clone();
        if !confirming {
            return row().child(
                icon_button(
                    ("remove-song", index),
                    "Remove from playlist",
                    Glyph::CircleMinus,
                )
                .accessibility_label(format!("Remove {target} from playlist"))
                .disabled(lists.loading || lists.saving)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.removing = Some((index, track.clone()));
                    cx.notify();
                })),
            );
        }
        row()
            .gap_1()
            .child(
                Button::new(("confirm-remove", index))
                    .small()
                    .danger()
                    .label("Remove")
                    .accessibility_label(format!("Confirm removal of {target} from playlist"))
                    .disabled(lists.loading || lists.saving)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.removing = None;
                        if let Some(list) = &this.state.playlists.selected {
                            this.client
                                .send(Command::EditPlaylist(PlaylistAction::Remove {
                                    id: list.id.clone(),
                                    index,
                                    track: track.clone(),
                                }));
                        }
                        cx.notify();
                    })),
            )
            .child(
                icon_button(("cancel-remove", index), "Cancel removal", Glyph::X)
                    .small()
                    .accessibility_label(format!("Cancel removal of {target}"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.removing = None;
                        cx.notify();
                    })),
            )
    }
}
