use super::*;
use gpui_base::{VirtualListScrollHandle, v_virtual_list};
use gpui_component::scroll::ScrollableElement;
use music_core::{DiscoveryRows, Stage};
use std::{cell::OnceCell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Catalog {
    Suggestions,
    Requests,
}

type RowSizes = Rc<Vec<Size<Pixels>>>;

/// Only changes to the catalog or request details can change row heights.
/// Keep both viewports intact through artwork and transport updates.
#[derive(Default)]
pub(super) struct CatalogSizes {
    suggestions: OnceCell<RowSizes>,
    requests: OnceCell<RowSizes>,
}

impl CatalogSizes {
    pub fn update(&mut self, previous: &Snapshot, next: &Snapshot) {
        if !Arc::ptr_eq(&previous.requests, &next.requests) {
            self.requests.take();
            self.suggestions.take();
        } else if !Arc::ptr_eq(&previous.suggestions, &next.suggestions) {
            self.suggestions.take();
        }
    }

    fn get(&self, source: Catalog, state: &Snapshot) -> RowSizes {
        let cell = match source {
            Catalog::Suggestions => &self.suggestions,
            Catalog::Requests => &self.requests,
        };
        cell.get_or_init(|| {
            let rows = source.rows(state);
            Rc::new(
                (0..rows.count())
                    .map(|i| {
                        let detail = rows
                            .at(i)
                            .and_then(|row| row.request)
                            .is_some_and(|r| r.detail.is_some());
                        size(px(0.), px(row_height(detail)))
                    })
                    .collect(),
            )
        })
        .clone()
    }
}

/// Multiple release groups can lead to the same album. Restore the row
/// that opened it, even if a later search response changed the order.
pub(super) struct CatalogOrigin {
    index: usize,
    group: String,
}

impl CatalogOrigin {
    pub fn locate(&self, rows: &DiscoveryRows, album_id: &str) -> Option<usize> {
        let matches = |i| {
            rows.at(i).is_some_and(|row| {
                row.item.group == self.group && row.album.is_some_and(|album| album.id == album_id)
            })
        };
        if matches(self.index) {
            Some(self.index)
        } else {
            (0..rows.count()).find(|&i| matches(i))
        }
    }
}

impl Catalog {
    pub fn for_page(page: Page) -> Option<Self> {
        match page {
            Page::Discover => Some(Self::Suggestions),
            Page::Requests => Some(Self::Requests),
            _ => None,
        }
    }

    pub fn rows(self, state: &Snapshot) -> DiscoveryRows {
        match self {
            Self::Suggestions => state.suggestion_rows(),
            Self::Requests => state.request_rows(),
        }
    }

    pub fn scroll(self, positions: &tracks::ListPositions) -> &VirtualListScrollHandle {
        match self {
            Self::Suggestions => &positions.suggestions,
            Self::Requests => &positions.requests,
        }
    }
}

impl Shell {
    pub(super) fn discover_term(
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

    fn discovery_row(&self, source: Catalog, i: usize, cx: &Context<Self>) -> Div {
        let state = &self.state;
        let visible = source.rows(state);
        let list = keyboard::Collection::Catalog(source);
        let Some(music_core::CatalogRow {
            item,
            album: resolved,
            request,
        }) = visible.at(i)
        else {
            return div();
        };
        let s = cx.scheme();
        let art = resolved.and_then(|a| a.cover_art.as_deref());
        const SLEEVE: (f32, f32) = (56., 8.);
        let sleeve = if source == Catalog::Requests {
            self.import_art
                .tile(self, &state.requests, i, art, SLEEVE, cx)
        } else {
            self.suggestion_art
                .tile(self, &state.suggestions, i, art, SLEEVE, cx)
        };
        let sleeve = match resolved {
            Some(album) => self
                .flights
                .perch(
                    flight::album(&album.id),
                    state.artwork(art).map(str::to_owned),
                    SLEEVE.1,
                    sleeve,
                )
                .into_any_element(),
            None => sleeve.into_any_element(),
        };
        let stage = request.map(|r| r.stage);
        let can_request = resolved.is_none()
            && matches!(stage, None | Some(Stage::Attention))
            && state.lidarr_connected
            && !state.requests_unavailable;
        let note = |icon: Symbol, label: SharedString, ink: Hsla| {
            row()
                .gap_2()
                .flex_shrink_0()
                .text_color(ink)
                .type_style(Type::LabelLarge)
                .child(icon.el(20.).text_color(ink))
                .child(label)
        };
        let status = if resolved.is_some() {
            row()
                .gap_1()
                .flex_shrink_0()
                .type_style(Type::LabelLarge)
                .text_color(s.on_surface_variant)
                .child(if source == Catalog::Requests {
                    "Open album"
                } else {
                    "In library"
                })
                .child(
                    Symbol::ChevronRight
                        .el(24.)
                        .text_color(s.on_surface_variant),
                )
                .into_any_element()
        } else if let Some(stage) = stage
            && stage != Stage::Attention
        {
            let icon = match stage {
                Stage::Requesting => Symbol::Sync,
                Stage::Searching => Symbol::Search,
                Stage::Monitoring => Symbol::Schedule,
                Stage::Downloading => Symbol::Download,
                Stage::Importing => Symbol::Folder,
                Stage::Indexing => Symbol::Library,
                Stage::Ready => Symbol::Check,
                Stage::Attention => Symbol::Error,
            };
            note(icon, stage.label().into(), s.primary).into_any_element()
        } else if can_request {
            let target = visible.target(i);
            let detail = format!(
                "Lidarr will monitor and search for “{}” by {}.",
                item.title, item.artist
            );
            Button::new(
                ("request", i),
                Emphasis::Tonal,
                if stage == Some(Stage::Attention) {
                    "Retry"
                } else {
                    "Request album"
                },
            )
            .when_some(self.row_focus(list, i), |button, focus| {
                button.track_focus(focus)
            })
            .accessibility_label(format!("Request {} by {}", item.title, item.artist))
            .on_click(cx.listener(move |this, _, window, cx| {
                let client = this.client.clone();
                let target = target.clone();
                confirm(
                    Confirm {
                        title: "Request this album?".into(),
                        detail: detail.clone().into(),
                        action: "Send to Lidarr",
                    },
                    move |_, _| client.send(Command::Request(target.clone())),
                    window,
                    cx,
                );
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
        let full = format!("{} — {by}", item.title);
        let detail = request.and_then(|r| r.detail.as_ref());
        let base = row().id(("catalog-row", i));
        let content = if can_request {
            self.list_keys(base, list, i, cx)
        } else {
            self.list_item(base, list, i, cx)
                .focus_visible(|el| el.border_color(s.secondary))
        };
        let (container, ink) = item_color(&s, false);
        let corners = segment(i == 0, i + 1 == visible.count(), 0.);
        let content = rounded(content, corners)
            .relative()
            .size_full()
            .border_3()
            .border_color(s.secondary.opacity(0.))
            .bg(container)
            .text_color(ink)
            .pl(px(5.))
            .pr(px(13.))
            .gap_4()
            .when(!can_request && resolved.is_none(), |el| {
                let label = stage.map_or_else(
                    || full.clone(),
                    |stage| format!("{full}, {}", stage.label()),
                );
                el.role(Role::ListItem)
                    .aria_label(label)
                    .key_context(crate::shortcuts::IDLE)
            })
            .when_some(resolved, |el, album| {
                let id = album.id.clone();
                let group = item.group.clone();
                el.role(Role::Button)
                    .aria_label(format!("Open {} by {} in library", item.title, item.artist))
                    .cursor_pointer()
                    .child(state_layer(ink, corners).outset(3.))
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.navigation.player_album_origin = None;
                        this.navigation.catalog = Some(CatalogOrigin {
                            index: i,
                            group: group.clone(),
                        });
                        this.client.send(Command::Album(id.clone()));
                    }))
            })
            .child(sleeve)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id(("catalog-name", i))
                            .tooltip(tip(full))
                            .type_style(Type::BodyLarge)
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(supporting(by, cx).truncate())
                    .when_some(detail, |body, msg| {
                        body.child(
                            div()
                                .mt_1()
                                .type_style(Type::BodySmall)
                                .text_color(s.error)
                                .line_clamp(3)
                                .text_ellipsis()
                                .child(msg.clone()),
                        )
                    }),
            )
            .child(status);
        div()
            .w_full()
            .h(px(row_height(detail.is_some())))
            .pb(px(SEGMENT_GAP))
            .child(content)
    }

    fn catalog_list(&self, source: Catalog, cx: &Context<Self>) -> Div {
        let scroll = source.scroll(&self.scroll);
        let id = match source {
            Catalog::Requests => "requests",
            Catalog::Suggestions => "discovered",
        };
        let rows = v_virtual_list(
            cx.entity(),
            id,
            self.scroll.catalog.get(source, &self.state),
            move |this, range, _, cx| {
                let first = range.start;
                range
                    .map(|index| {
                        let row = this.discovery_row(source, index, cx);
                        arrive(row, this.rows_in(), index - first, cx)
                    })
                    .collect()
            },
        )
        .pb(px(MARGIN))
        .track_scroll(scroll);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .mr(px(-SCROLL_GUTTER))
            .pr(px(SCROLL_GUTTER))
            .overflow_hidden()
            .child(glide(scroll))
            .child(rows)
            .vertical_scrollbar(scroll)
    }

    fn setup_lidarr(&self, cx: &Context<Self>) -> Button {
        if self.state.lidarr_connecting {
            Button::new("setup-lidarr", Emphasis::Tonal, "Connecting…").busy(true)
        } else if self.state.can_retry_lidarr {
            Button::new("setup-lidarr", Emphasis::Tonal, "Retry Lidarr")
                .icon(Symbol::Refresh)
                .accessibility_label("Retry saved Lidarr connection")
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RetryLidarr)))
        } else {
            Button::new("setup-lidarr", Emphasis::Tonal, "Set up Lidarr")
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Settings, cx)))
        }
    }

    pub(super) fn discover(&self, layout: Layout, window: &Window, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let mut body = col().w_full().gap_4().child(
            Self::page_bar()
                .child(Self::heading("Discover"))
                .when(s.discovering && !s.suggestions.is_empty(), |bar| {
                    bar.child(
                        row()
                            .ml_2()
                            .gap_2()
                            .child(loading("checking", 24., cx.scheme().primary))
                            .child(supporting("Checking…", cx)),
                    )
                })
                .child(self.search_bar(Page::Discover, window, cx)),
        );
        if !s.lidarr_connected || s.discovery_query.is_empty() {
            body = body.child(
                row()
                    .gap_3()
                    .flex_shrink_0()
                    .child(
                        supporting(
                            if s.discovery_query.is_empty() {
                                "Only searches and artists you choose are sent to MusicBrainz."
                            } else {
                                "Connect Lidarr to request albums."
                            },
                            cx,
                        )
                        .min_w_0()
                        .flex_1(),
                    )
                    .when(!s.lidarr_connected, |el| el.child(self.setup_lidarr(cx))),
            );
        }
        if s.requests_unavailable {
            body = body.child(self.requests_failure(cx));
        }
        if s.discovering && s.suggestions.is_empty() {
            return body.child(waiting("discover-wait", "Looking for albums…", cx));
        }
        if let Some(message) = &s.discovery_error {
            body = body.child(
                banner(message.clone(), cx).child(
                    banner_action("retry-discovery", "Retry", cx)
                        .busy(s.discovering)
                        .on_click(
                            cx.listener(|this, _, _, _| this.client.send(Command::RetryDiscovery)),
                        ),
                ),
            );
            if s.suggestions.is_empty() {
                return body;
            }
        }
        if !s.discovery_query.is_empty() {
            if s.suggestions.is_empty() {
                return body.child(empty(
                    Symbol::Search,
                    "No albums found",
                    "Try another title or the artist’s full name.",
                    cx,
                ));
            }
            return body.child(self.catalog_list(Catalog::Suggestions, cx));
        }
        if s.artist_seeds.is_empty() {
            return body.child(empty(
                Symbol::Discover,
                "Find music",
                "Search for an artist or album to explore the catalog.",
                cx,
            ));
        }
        let artists = (0..s.artist_seeds.len().div_ceil(layout.columns)).map(|r| {
            let start = r * layout.columns;
            let end = (start + layout.columns).min(s.artist_seeds.len());
            row()
                .items_start()
                .flex_shrink_0()
                .ml(px(-TILE_PAD))
                .children((start..end).map(|index| {
                    let tile = self.artist_tile(index, layout.sleeve, cx);
                    arrive(tile, self.rows_in(), 2 * r + index - start, cx)
                }))
        });
        body.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .mx(px(-SCROLL_GUTTER))
                .child(glide(&self.scroll.artists))
                .child(
                    col()
                        .id("artist-seeds")
                        .size_full()
                        .gap_2()
                        .px(px(SCROLL_GUTTER))
                        .pb(px(MARGIN))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll.artists)
                        .child(
                            div()
                                .type_style(Type::TitleLarge)
                                .flex_shrink_0()
                                .mb_1()
                                .child("More from artists in your library"),
                        )
                        .children(artists),
                )
                .vertical_scrollbar(&self.scroll.artists),
        )
    }

    /// Artists are round, so they never read as one more album to play.
    fn artist_tile(&self, index: usize, width: f32, cx: &Context<Self>) -> Stateful<Div> {
        let s = cx.scheme();
        let seeds = &self.state.artist_seeds;
        let album = &seeds[index];
        let artist = album.artist.clone();
        let name = format!("More from {artist}");
        col()
            .id(("by-artist", index))
            .w(px(width + 2. * TILE_PAD))
            .p(px(TILE_PAD - 3.))
            .rounded(px(24.))
            .border_3()
            .border_color(s.secondary.opacity(0.))
            .flex_shrink_0()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(name.clone())
            .tooltip(tip(name))
            .focus_visible(|el| el.border_color(s.secondary))
            .relative()
            .child(state_layer(s.on_surface, px(24.)).outset(3.))
            .cursor_pointer()
            .text_center()
            .child(self.album_art.tile(
                self,
                seeds,
                index,
                album.cover_art.as_deref(),
                (width, width / 2.),
                cx,
            ))
            .child(
                div()
                    .mt_2()
                    .type_style(Type::TitleSmall)
                    .truncate()
                    .child(artist.clone()),
            )
            .child(supporting(album.name.clone(), cx).truncate())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.discover_term(artist.clone(), true, window, cx)
            }))
    }

    fn requests_failure(&self, cx: &Context<Self>) -> Div {
        let checking = self.state.refreshing_requests;
        banner(
            "Couldn’t load saved requests. Retry before adding an album.",
            cx,
        )
        .child(
            banner_action(
                "retry-request-history",
                if checking { "Checking…" } else { "Retry" },
                cx,
            )
            .busy(checking)
            .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RefreshRequests))),
        )
    }

    pub(super) fn requests(&self, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let body =
            col()
                .w_full()
                .gap_4()
                .child(Self::page_bar().child(Self::heading("Requests")).when(
                    !s.requests.is_empty(),
                    |bar| {
                        bar.child(
                            Button::icon_only(
                                "check",
                                Symbol::Refresh,
                                if s.refreshing_requests {
                                    "Checking requests"
                                } else {
                                    "Refresh requests"
                                },
                            )
                            .busy(s.refreshing_requests)
                            .on_click(cx.listener(|this, _, _, _| {
                                this.client.send(Command::RefreshRequests)
                            })),
                        )
                    },
                ));
        if s.requests_unavailable {
            return body.child(self.requests_failure(cx));
        }
        if s.requests.is_empty() {
            let blank = |title, detail| empty(Symbol::Download, title, detail, cx);
            return body.child(if s.lidarr_connected {
                blank(
                    "No requests yet",
                    "Request an album in Discover to follow its progress here.",
                )
                .child(
                    div().mt_4().child(
                        Button::new("browse-discover", Emphasis::Tonal, "Discover music").on_click(
                            cx.listener(|this, _, _, cx| this.navigate(Page::Discover, cx)),
                        ),
                    ),
                )
            } else if s.lidarr_connecting {
                blank(
                    "Connecting to Lidarr…",
                    "Your request status will appear here.",
                )
            } else {
                let (title, detail) = if s.can_retry_lidarr {
                    (
                        "Lidarr unavailable",
                        "Reconnect to check your album requests.",
                    )
                } else {
                    (
                        "Connect Lidarr",
                        "Request albums from Discover and follow them into your library.",
                    )
                };
                blank(title, detail).child(
                    div()
                        .mt_4()
                        .child(self.setup_lidarr(cx).style(Emphasis::Filled)),
                )
            });
        }
        body.child(self.catalog_list(Catalog::Requests, cx))
    }
}

fn row_height(has_detail: bool) -> f32 {
    if has_detail { 124. } else { 74. }
}

#[cfg(test)]
mod tests {
    use super::{Catalog, CatalogOrigin, CatalogSizes};
    use gpui::px;
    use music_core::{AlbumInfo, Candidate, Request, Snapshot, Stage, Suggestion};
    use std::{rc::Rc, sync::Arc};

    #[test]
    fn row_sizes_follow_new_errors_and_survive_artwork_and_speed_updates() {
        let item = Candidate {
            group: "album".into(),
            ..Default::default()
        };
        let mut state = Snapshot {
            suggestions: vec![Suggestion {
                item: item.clone(),
                album: None,
            }]
            .into(),
            requests: vec![Request {
                item,
                stage: Stage::Indexing,
                album: None,
                detail: None,
                submission_revision: 1,
            }]
            .into(),
            ..Default::default()
        };
        let mut sizes = CatalogSizes::default();
        let suggestions = sizes.get(Catalog::Suggestions, &state);
        let requests = sizes.get(Catalog::Requests, &state);
        assert_eq!(suggestions[0].height, px(74.));
        let previous = state.clone();
        state.speed = 150;
        state.art.insert("art".into(), "path".into());
        sizes.update(&previous, &state);
        assert!(Rc::ptr_eq(
            &sizes.get(Catalog::Suggestions, &state),
            &suggestions
        ));
        assert!(Rc::ptr_eq(&sizes.get(Catalog::Requests, &state), &requests));

        let previous = state.clone();
        Arc::make_mut(&mut state.requests)[0].detail = Some("Check your connection.".into());
        sizes.update(&previous, &state);
        assert_eq!(sizes.get(Catalog::Suggestions, &state)[0].height, px(124.));
        let larger = sizes.get(Catalog::Requests, &state);
        assert_eq!(larger[0].height, px(124.));
        let previous = state.clone();
        state.suggestions = Arc::default();
        sizes.update(&previous, &state);
        assert!(sizes.get(Catalog::Suggestions, &state).is_empty());
        assert!(Rc::ptr_eq(&sizes.get(Catalog::Requests, &state), &larger));
    }

    #[test]
    fn back_follows_the_catalog_entry_even_if_two_groups_open_the_same_album() {
        let rows = |groups: &[&str]| {
            let suggestions = groups
                .iter()
                .map(|&group| Suggestion {
                    item: Candidate {
                        group: group.into(),
                        ..Default::default()
                    },
                    album: Some(Arc::new(AlbumInfo {
                        id: "shared".into(),
                        ..Default::default()
                    })),
                })
                .collect();
            Snapshot {
                suggestions,
                ..Default::default()
            }
            .suggestion_rows()
        };
        let origin = CatalogOrigin {
            index: 1,
            group: "live".into(),
        };
        assert_eq!(origin.locate(&rows(&["other", "live"]), "shared"), Some(1));
        assert_eq!(origin.locate(&rows(&["live", "other"]), "shared"), Some(0));
        assert_eq!(origin.locate(&rows(&["other"]), "shared"), None);
        assert_eq!(origin.locate(&rows(&["live"]), "changed"), None);
    }
}
