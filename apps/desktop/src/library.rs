use super::*;
use gpui_base::{ElementExt, VirtualListScrollHandle, v_virtual_list};
use gpui_component::{scroll::ScrollableElement, tooltip::Tooltip};
use music_core::Album;
use std::rc::Rc;
use tracks::TrackSource;

fn cover_visible(cover: Bounds<Pixels>, clip: Bounds<Pixels>, scale: f32) -> bool {
    // Intersecting and subtracting fractional corners can change a width by
    // a rounding error. Include coincident edges, but reject a lost pixel.
    cover.is_contained_within(&clip.dilate(px(0.5 / scale)))
}

impl Shell {
    pub(super) fn retry_notice(
        message: &str,
        retry: impl Fn() -> Command + 'static,
        cx: &Context<Self>,
    ) -> Div {
        notice_bar(cx, message.to_owned()).child(
            action_button("retry-browse")
                .label("Retry")
                .on_click(cx.listener(move |this, _, _, _| this.client.send(retry()))),
        )
    }

    pub(super) fn library_bar(&self, cx: &Context<Self>) -> Div {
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
                .text_color(rgb(colors(cx).on_surface_variant))
                .loading(self.state.busy)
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
        let origin = Rc::new(std::cell::Cell::new(None));
        let measured = origin.clone();
        let on_deck = self
            .state
            .now_playing()
            .is_some_and(|track| track.album_id.as_deref() == Some(id.as_str()));
        let artwork = self
            .album_art
            .tile(
                cx,
                self,
                &self.state.albums,
                index,
                album.cover_art.as_deref(),
                width - 2. * FOCUS_RING,
            )
            .on_prepaint(move |bounds, window, _| {
                let visible =
                    cover_visible(bounds, window.content_mask().bounds, window.scale_factor());
                measured.set(visible.then_some(bounds));
            })
            .when(on_deck, |art| {
                art.child(
                    row()
                        .absolute()
                        .bottom_2()
                        .left_2()
                        .size(px(36.))
                        .rounded_full()
                        .justify_center()
                        .bg(rgb(colors(cx).primary))
                        .child(
                            symbol(Glyph::AudioLines, 22.).text_color(rgb(colors(cx).on_primary)),
                        ),
                )
            });
        let caption = format!("{} — {}", album.name, album.artist);
        let target = self.list_item(
            col().id(("album", index)),
            keyboard::Collection::Albums,
            index,
            cx,
        );
        cover_target(target, width, cx)
            .role(Role::Button)
            .aria_label(format!("Open {}, {}", album.name, album.artist))
            .tooltip(move |window, cx| Tooltip::new(caption.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !cx.reduce_motion()
                    && let Some(bounds) = origin.get()
                {
                    this.pane_motion.select_album(id.clone(), bounds);
                }
                this.client.send(Command::Album(id.clone()))
            }))
            .child(self.pane_motion.album_cover(
                &album.id,
                artwork,
                width - 2. * FOCUS_RING,
                &self.images,
            ))
            .child(
                div()
                    .mx(px(4.))
                    .mt(px(8.))
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(album.name.clone()),
            )
            .child(secondary(cx, album.artist.clone()).mx(px(4.)).truncate())
            .pb(px(4.))
    }

    pub(super) fn album(&self, album: &Album, layout: Layout, cx: &Context<Self>) -> Div {
        let artist = album.artist.clone();
        let title = album.name.clone();
        let mut summary = Vec::new();
        if let Some(year) = album.year.filter(|year| *year > 0) {
            summary.push(year.to_string());
        }
        if self.state.busy {
            summary.push("Loading songs…".into());
        } else if !self.state.tracks.is_empty() {
            summary.push(match self.state.tracks.len() {
                1 => "1 track".into(),
                n => format!("{n} tracks"),
            });
            if let Some(duration) = self.state.album_duration {
                summary.push(collection_duration(duration));
            }
        }
        let first = TrackRow::new(&self.state.tracks, 0);
        let metadata = col()
            .min_w_0()
            .gap_2()
            .child(
                Self::heading(album.name.clone())
                    .line_clamp(2)
                    .text_ellipsis()
                    .id("album-title")
                    .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx)),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .truncate()
                    .text_color(rgb(colors(cx).primary))
                    .child(album.artist.clone()),
            )
            .when(!summary.is_empty(), |body| {
                body.child(secondary(cx, summary.join("  ·  ")))
            })
            .child(
                row()
                    .mt_2()
                    .gap_2()
                    .child(
                        play_button("play-album", "Play album", self.state.tracks.is_empty())
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.client.send(Command::PlayTrack(first.clone()));
                            })),
                    )
                    .child(
                        action_button("artist-releases")
                            .h(px(48.))
                            .rounded(px(24.))
                            .label("More by this artist")
                            .disabled(artist.is_empty())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.discover_term(artist.clone(), true, window, cx)
                            })),
                    ),
            );
        let messages = col()
            .gap_3()
            .when_some(self.state.album_error.as_deref(), |content, message| {
                let id = album.id.clone();
                content.child(Self::retry_notice(
                    message,
                    move || Command::Album(id.clone()),
                    cx,
                ))
            })
            .when(
                !self.state.busy
                    && self.state.tracks.is_empty()
                    && self.state.album_error.is_none(),
                |content| content.child(secondary(cx, "No songs are available on this album.")),
            );
        col()
            .w_full()
            .gap_4()
            .child(
                row().flex_shrink_0().child(
                    action_button("return")
                        .track_focus(&self.navigation.back)
                        .ghost()
                        .icon(Icon::new(Glyph::ArrowLeft))
                        .label("Back")
                        .on_click(
                            cx.listener(|this, _, _, _| this.client.send(Command::CloseAlbum)),
                        ),
                ),
            )
            .child(self.collection(
                TrackSource::Album,
                layout,
                self.state.artwork(album.cover_art.as_deref()),
                metadata,
                messages,
                cx,
            ))
    }
}

/// The two grids retain independent scroll positions while an album is
/// open. Resizing keeps the previously visible album in the first row.
#[derive(Default)]
pub(super) struct LibraryPane {
    recent: AlbumGrid,
    results: AlbumGrid,
    pub songs: UniformListScrollHandle,
    show_songs: bool,
}

impl LibraryPane {
    pub(super) fn album_scroll(&self, recent: bool) -> (usize, &VirtualListScrollHandle) {
        let grid = if recent { &self.recent } else { &self.results };
        (grid.shape.map_or(1, |shape| shape.columns), &grid.scroll)
    }

    pub fn new_search(&mut self) {
        self.results = AlbumGrid::default();
        self.songs = UniformListScrollHandle::new();
        self.show_songs = false;
    }
}

#[derive(Clone, Copy, PartialEq)]
struct GridShape {
    columns: usize,
    height: f32,
    rows: usize,
    more: bool,
}

impl GridShape {
    fn new(layout: Layout, albums: usize, more: bool) -> Self {
        Self {
            columns: layout.columns,
            height: layout.sleeve + ALBUM_CAPTION + SHELF_GAP,
            rows: albums.div_ceil(layout.columns),
            more,
        }
    }

    fn offset_after_resize(self, old: Self, offset: f32) -> f32 {
        let top = (offset / old.height).max(0.);
        let first = top.floor() as usize * old.columns;
        ((first / self.columns) as f32 + top.fract()) * self.height
    }
}

struct AlbumGrid {
    scroll: VirtualListScrollHandle,
    shape: Option<GridShape>,
    sizes: Rc<Vec<Size<Pixels>>>,
}

impl Default for AlbumGrid {
    fn default() -> Self {
        Self {
            scroll: VirtualListScrollHandle::new(),
            shape: None,
            sizes: Rc::default(),
        }
    }
}

impl AlbumGrid {
    fn prepare(&mut self, shape: GridShape) {
        if self.shape == Some(shape) {
            return;
        }
        if let Some(old) = self.shape
            && (old.columns != shape.columns || old.height != shape.height)
        {
            let top = shape.offset_after_resize(old, -f32::from(self.scroll.offset().y));
            self.scroll.set_offset(point(px(0.), px(-top)));
        }
        let mut sizes = vec![size(px(0.), px(shape.height)); shape.rows];
        if shape.more {
            sizes.push(size(px(0.), px(68.)));
        }
        self.sizes = Rc::new(sizes);
        self.shape = Some(shape);
    }
}

impl Shell {
    pub(super) fn more_results(&self, songs: bool, cx: &Context<Self>) -> Div {
        let (error, title) = if songs {
            (&self.state.more_songs_error, "Load more songs")
        } else {
            (&self.state.more_error, "Load more albums")
        };
        let button = action_button("more")
            .track_focus(&self.navigation.more)
            .label(if self.state.busy {
                "Loading…"
            } else if error.is_some() {
                "Retry"
            } else {
                title
            })
            .disabled(self.state.busy)
            .on_click(cx.listener(move |this, _, _, _| {
                this.client.send(if songs {
                    Command::MoreSongs
                } else {
                    Command::More
                })
            }));
        if let Some(message) = error {
            notice_bar(cx, message.clone()).child(button)
        } else {
            row().w_full().justify_center().child(button)
        }
    }

    fn grid(&mut self, layout: Layout, cx: &Context<Self>) -> Div {
        let recent = self.state.query.is_empty();
        let shape = GridShape::new(layout, self.state.albums.len(), self.state.more);
        let grid = if recent {
            &mut self.library_pane.recent
        } else {
            &mut self.library_pane.results
        };
        grid.prepare(shape);
        let rows = v_virtual_list(
            cx.entity(),
            if recent {
                "recent-albums"
            } else {
                "matching-albums"
            },
            grid.sizes.clone(),
            move |this, range, _, cx| {
                range
                    .map(|row_index| {
                        if row_index == shape.rows {
                            return this.more_results(false, cx);
                        }
                        let start = row_index * layout.columns;
                        let end = (start + layout.columns).min(this.state.albums.len());
                        row()
                            .w_full()
                            .gap(px(layout.gap))
                            .children((start..end).map(|index| {
                                this.album_tile(&this.state.albums[index], index, layout.sleeve, cx)
                            }))
                    })
                    .collect()
            },
        )
        .track_scroll(&grid.scroll);

        div()
            .w_full()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(rows)
            .vertical_scrollbar(&grid.scroll)
    }

    fn search_categories(&self, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let term = s.query.clone();
        let mut bar = row().w_full().flex_shrink_0().gap_3().justify_between();
        if !s.albums.is_empty() && !s.results.is_empty() {
            let tabs = [
                (false, "Albums", s.albums.len(), s.more),
                (true, "Songs", s.results.len(), s.more_songs),
            ];
            bar = bar.child(row().gap(px(2.)).children(tabs.map(
                |(songs, category, count, more)| {
                    let suffix = if more { "+" } else { "" };
                    let active = self.library_pane.show_songs == songs;
                    segment(cx, category, active, !songs)
                        .flex_none()
                        .px_3()
                        .label(format!("{category}  {count}{suffix}"))
                        .accessibility_label(format!(
                            "Show {count}{suffix} {}",
                            category.to_lowercase()
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library_pane.show_songs = songs;
                            cx.notify();
                        }))
                },
            )));
        } else {
            let label = if s.busy {
                format!("Searching for “{}”…", s.query)
            } else {
                format!("Results for “{}”", s.query)
            };
            bar = bar.child(secondary(cx, label).flex_1().min_w_0().truncate());
        }
        bar.child(
            action_button("discover-more")
                .ghost()
                .icon(Icon::new(Glyph::Compass))
                .label("Search outside my library")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.discover_term(term.clone(), false, window, cx)
                })),
        )
    }

    pub(super) fn library(&mut self, layout: Layout, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let recent = s.query.is_empty();
        let mut body = col().w_full().gap_4();
        if !recent {
            body = body.child(self.search_categories(cx));
        }
        if let Some(message) = &s.library_error {
            let query = s.query.clone();
            body = body.child(Self::retry_notice(
                message,
                move || Command::Library(query.clone()),
                cx,
            ));
        }
        if s.albums.is_empty() && s.results.is_empty() {
            if s.busy {
                if recent {
                    body = body.child(secondary(cx, "Loading albums…"));
                }
                return body;
            }
            if s.library_error.is_some() {
                return body;
            }
            return body.child(if recent {
                empty_message(
                    cx,
                    Glyph::Library,
                    "No albums yet",
                    "Check your Navidrome library, then refresh.",
                )
            } else {
                empty_message(
                    cx,
                    Glyph::Search,
                    "No matches in your library",
                    "Try a different title or artist.",
                )
            });
        }
        if !s.results.is_empty() && (self.library_pane.show_songs || s.albums.is_empty()) {
            body.child(self.long_tracks(TrackSource::Library, layout, cx))
        } else {
            body.child(self.grid(layout, cx))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GridShape, Layout, cover_visible};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn cover_visibility_survives_fractional_display_scaling() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            // Device pixel coordinates of a tile in the fourth column.
            let unit = |v: f32| px(v / scale);
            let tile = Bounds::new(point(unit(941.), unit(148.)), size(unit(238.), unit(238.)));
            let viewport =
                Bounds::new(point(unit(120.), unit(145.)), size(unit(1350.), unit(690.)));
            assert!(cover_visible(tile, viewport, scale));
            assert!(cover_visible(tile, tile, scale));
            let mut clipped = tile;
            clipped.size.height -= unit(1.);
            assert!(!cover_visible(tile, clipped, scale));
            let mut scrolled = viewport;
            scrolled.origin.y = tile.top() + unit(1.);
            assert!(!cover_visible(tile, scrolled, scale));
        }
    }

    #[test]
    fn short_releases_keep_seconds_and_long_collections_round_to_minutes() {
        assert_eq!(crate::collection_duration(181), "3:01");
        assert_eq!(crate::collection_duration(601), "10 min");
        assert_eq!(crate::collection_duration(3595), "1 hr");
        assert_eq!(crate::collection_duration(3700), "1 hr 2 min");
    }

    #[test]
    fn resizing_the_grid_keeps_the_first_visible_cover_in_view() {
        let wide = GridShape::new(Layout::new(1190., 800.), 121, true);
        let compact = GridShape::new(Layout::new(850., 640.), 121, true);
        assert_eq!((wide.rows, compact.rows), (25, 41));
        for row in 0..wide.rows {
            let offset = compact.offset_after_resize(wide, (row as f32 + 0.25) * wide.height);
            let after = offset / compact.height;
            assert!((after.fract() - 0.25).abs() < 0.001);
            let first = after.floor() as usize * compact.columns;
            assert!((first..first + compact.columns).contains(&(row * wide.columns)));
        }
    }
}
