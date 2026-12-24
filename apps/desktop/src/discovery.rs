use super::*;
use gpui_base::{VirtualListScrollHandle, v_virtual_list};
use gpui_component::{scroll::ScrollableElement, tooltip::Tooltip};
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
        let s = &self.state;
        let visible = source.rows(s);
        let list = keyboard::Collection::Catalog(source);
        let Some(music_core::CatalogRow {
            item,
            album: resolved,
            request,
        }) = visible.at(i)
        else {
            return div();
        };
        let art = resolved.and_then(|a| a.cover_art.as_deref());
        let sleeve = if source == Catalog::Requests {
            self.import_art.tile(cx, self, &s.requests, i, art, 56.)
        } else {
            self.suggestion_art
                .tile(cx, self, &s.suggestions, i, art, 56.)
        };
        let stage = request.map(|r| r.stage);
        let can_request = resolved.is_none()
            && matches!(stage, None | Some(Stage::Attention))
            && s.lidarr_connected
            && !s.requests_unavailable;
        let status = if resolved.is_some() {
            row()
                .gap_2()
                .child(secondary(
                    cx,
                    if source == Catalog::Requests {
                        "Open album"
                    } else {
                        "In library"
                    },
                ))
                .child(
                    symbol(Glyph::ChevronRight, 17.).text_color(rgb(colors(cx).on_surface_variant)),
                )
                .into_any_element()
        } else if let Some(stage) = stage
            && stage != Stage::Attention
        {
            let icon = match stage {
                Stage::Requesting => Glyph::RefreshCw,
                Stage::Searching => Glyph::Search,
                Stage::Monitoring => Glyph::Clock,
                Stage::Downloading => Glyph::CloudDownload,
                Stage::Importing => Glyph::FolderOpen,
                Stage::Indexing => Glyph::Library,
                Stage::Ready => Glyph::Check,
                Stage::Attention => Glyph::CircleAlert,
            };
            row()
                .rounded(px(12.))
                .bg(rgb(colors(cx).high))
                .px_3()
                .py_2()
                .gap_2()
                .flex_shrink_0()
                .child(symbol(icon, 20.).text_color(rgb(colors(cx).primary)))
                .child(secondary(cx, stage.label()).text_color(rgb(colors(cx).on_surface)))
                .into_any_element()
        } else if can_request {
            let target = visible.target(i);
            let detail = format!(
                "Lidarr will monitor and search for “{}” by {}.",
                item.title, item.artist
            );
            action_button(("request", i))
                .when_some(self.row_focus(list, i), |button, focus| {
                    button.track_focus(focus)
                })
                .accessibility_label(format!("Request {} by {}", item.title, item.artist))
                .label(if stage == Some(Stage::Attention) {
                    "Retry"
                } else {
                    "Request album"
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let client = this.client.clone();
                    let target = target.clone();
                    let detail = detail.clone();
                    window.open_alert_dialog(cx, move |dialog, _, cx| {
                        let client = client.clone();
                        let target = target.clone();
                        confirmation(dialog, cx)
                            .title("Request this album?")
                            .description(detail.clone())
                            .ok_text("Send to Lidarr")
                            .on_ok(move |_, _, _| {
                                client.send(Command::Request(target.clone()));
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
        let full = format!("{} — {by}", item.title);
        let detail = request.and_then(|r| r.detail.as_ref());
        let base = row().id(("catalog-row", i));
        let content = if can_request {
            self.list_keys(base, list, i, cx)
        } else {
            self.list_item(base, list, i, cx)
                .border(px(FOCUS_RING))
                .border_color(transparent_black())
                .focus_visible(|el| el.border_color(rgb(colors(cx).primary)))
        };
        let content = content
            .w_full()
            .h_full()
            .rounded(px(16.))
            .pl_2()
            .pr(px(16.))
            .gap_3()
            .when(!can_request && resolved.is_none(), |el| {
                let label = stage.map_or_else(
                    || full.clone(),
                    |stage| format!("{full}, {}", stage.label()),
                );
                el.role(Role::ListItem).aria_label(label)
            })
            .when_some(resolved, |el, album| {
                let id = album.id.clone();
                let group = item.group.clone();
                el.role(Role::Button)
                    .aria_label(format!("Open {} by {} in library", item.title, item.artist))
                    .cursor_pointer()
                    .hover(|el| el.bg(colors(cx).hover()))
                    .on_click(cx.listener(move |this, _, _, _| {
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
                    .gap(px(3.))
                    .child(
                        div()
                            .id(("catalog-name", i))
                            .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(secondary(cx, by).truncate())
                    .when_some(detail, |body, msg| {
                        body.child(
                            secondary(cx, msg.clone())
                                .text_color(rgb(colors(cx).primary))
                                .line_clamp(3)
                                .text_ellipsis(),
                        )
                    }),
            )
            .child(status);
        div()
            .w_full()
            .h(px(row_height(detail.is_some())))
            .py(px(2.))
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
                range
                    .map(|index| this.discovery_row(source, index, cx))
                    .collect()
            },
        )
        .track_scroll(scroll);
        div()
            .w_full()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(rows)
            .vertical_scrollbar(scroll)
    }

    fn setup_lidarr(&self, cx: &Context<Self>) -> Button {
        let button = action_button("setup-lidarr");
        if self.state.lidarr_connecting {
            button.label("Connecting…").disabled(true)
        } else if self.state.can_retry_lidarr {
            button
                .label("Retry Lidarr")
                .accessibility_label("Retry saved Lidarr connection")
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RetryLidarr)))
        } else {
            button
                .label("Set up Lidarr")
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Settings, cx)))
        }
    }

    pub(super) fn discover(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let mut body = col().w_full().gap_5().child(
            row()
                .w_full()
                .gap_3()
                .flex_shrink_0()
                .justify_between()
                .child(
                    row()
                        .gap_3()
                        .child(Self::heading("Discover"))
                        .when(s.discovering && !s.suggestions.is_empty(), |bar| {
                            bar.child(secondary(cx, "Checking…"))
                        }),
                )
                .child(self.search_bar(Page::Discover, cx)),
        );
        if !s.lidarr_connected || s.discovery_query.is_empty() {
            body = body.child(
                row()
                    .gap_3()
                    .flex_shrink_0()
                    .child(
                        secondary(
                            cx,
                            if s.discovery_query.is_empty() {
                                "Only searches and artists you choose are sent to MusicBrainz."
                            } else {
                                "Connect Lidarr to request albums."
                            },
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
            return body.child(secondary(cx, "Looking for albums…"));
        }
        if let Some(message) = &s.discovery_error {
            body = body.child(
                notice_bar(cx, message.clone()).child(
                    action_button("retry-discovery")
                        .label("Retry")
                        .disabled(s.discovering)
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
                return body.child(empty_message(
                    cx,
                    Glyph::Search,
                    "No albums found",
                    "Try another title or the artist’s full name.",
                ));
            }
            return body.child(self.catalog_list(Catalog::Suggestions, cx));
        }
        if s.artist_seeds.is_empty() {
            return body.child(empty_message(
                cx,
                Glyph::Compass,
                "Find music",
                "Search for an artist or album to explore the catalog.",
            ));
        }
        let artists = s
            .artist_seeds
            .chunks(layout.columns)
            .enumerate()
            .map(|(r, albums)| {
                row()
                    .gap(px(layout.gap))
                    .children(albums.iter().enumerate().map(|(i, album)| {
                        let index = r * layout.columns + i;
                        let artist = album.artist.clone();
                        let hover = format!("More from {artist}");
                        cover_target(col().id(("by-artist", index)), layout.sleeve, cx)
                            .focusable()
                            .tab_stop(true)
                            .role(Role::Button)
                            .aria_label(hover.clone())
                            .tooltip(move |window, cx| {
                                Tooltip::new(hover.clone()).build(window, cx)
                            })
                            .child(self.album_art.tile(
                                cx,
                                self,
                                &s.artist_seeds,
                                index,
                                album.cover_art.as_deref(),
                                layout.sleeve - 2. * FOCUS_RING,
                            ))
                            .child(
                                row()
                                    .w_full()
                                    .mt_2()
                                    .px_1()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(16.))
                                            .line_height(px(24.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(artist.clone()),
                                    )
                                    .child(
                                        symbol(Glyph::ChevronRight, 20.)
                                            .text_color(rgb(colors(cx).on_surface_variant)),
                                    ),
                            )
                            .child(secondary(cx, album.name.clone()).mx_1().mb_1().truncate())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.discover_term(artist.clone(), true, window, cx)
                            }))
                    }))
            });
        body.child(
            div()
                .id("artist-seeds")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(
                    col()
                        .gap(px(SHELF_GAP))
                        .pb_5()
                        .child(
                            div()
                                .text_size(px(22.))
                                .line_height(px(28.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("More from artists in your library"),
                        )
                        .children(artists),
                ),
        )
    }

    fn requests_failure(&self, cx: &Context<Self>) -> Div {
        let checking = self.state.refreshing_requests;
        notice_bar(
            cx,
            "Couldn’t load saved requests. Retry before adding an album.".into(),
        )
        .child(
            action_button("retry-request-history")
                .label(if checking { "Checking…" } else { "Retry" })
                .disabled(checking)
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::RefreshRequests))),
        )
    }

    pub(super) fn requests(&self, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let body = col().w_full().gap_4().child(
            row()
                .gap_3()
                .flex_shrink_0()
                .child(Self::heading("Requests"))
                .when(!s.requests.is_empty(), |bar| {
                    bar.child(
                        icon_button("check", "Refresh requests", Glyph::RefreshCw)
                            .disabled(s.refreshing_requests)
                            .text_color(rgb(colors(cx).on_surface_variant))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.client.send(Command::RefreshRequests)
                            })),
                    )
                    .when(s.refreshing_requests, |bar| {
                        bar.child(secondary(cx, "Checking…"))
                    })
                }),
        );
        if s.requests_unavailable {
            return body.child(self.requests_failure(cx));
        }
        if s.requests.is_empty() {
            return body.child(if s.lidarr_connected {
                empty_message(
                    cx,
                    Glyph::CloudDownload,
                    "No requests yet",
                    "Request an album in Discover to follow its progress here.",
                )
                .child(
                    action_button("browse-discover")
                        .mt_3()
                        .label("Discover music")
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Discover, cx))),
                )
            } else if s.lidarr_connecting {
                empty_message(
                    cx,
                    Glyph::CloudDownload,
                    "Connecting to Lidarr…",
                    "Your request status will appear here.",
                )
            } else if s.can_retry_lidarr {
                empty_message(
                    cx,
                    Glyph::CloudDownload,
                    "Lidarr unavailable",
                    "Reconnect to check your album requests.",
                )
                .child(self.setup_lidarr(cx).mt_3().primary())
            } else {
                empty_message(
                    cx,
                    Glyph::CloudDownload,
                    "Connect Lidarr",
                    "Request albums from Discover and follow them into your library.",
                )
                .child(self.setup_lidarr(cx).mt_3().primary())
            });
        }
        body.child(self.catalog_list(Catalog::Requests, cx))
    }
}

fn row_height(has_detail: bool) -> f32 {
    if has_detail { 136. } else { 80. }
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
        assert_eq!(suggestions[0].height, px(80.));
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
        assert_eq!(sizes.get(Catalog::Suggestions, &state)[0].height, px(136.));
        let larger = sizes.get(Catalog::Requests, &state);
        assert_eq!(larger[0].height, px(136.));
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
