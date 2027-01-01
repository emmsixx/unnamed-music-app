use super::*;
use gpui_base::{VirtualListScrollHandle, v_virtual_list};
use gpui_component::scroll::ScrollableElement;
use music_core::Album;
use std::rc::Rc;
use tracks::TrackSource;

impl Shell {
    pub(super) fn retry_notice(
        message: &str,
        retry: impl Fn() -> Command + 'static,
        cx: &Context<Self>,
    ) -> Div {
        banner(message.to_owned(), cx).child(
            banner_action("retry-browse", "Retry", cx)
                .on_click(cx.listener(move |this, _, _, _| this.client.send(retry()))),
        )
    }

    fn show_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Updating InputState programmatically doesn't emit Change.
        self.query.update(cx, |s, cx| s.set_value("", window, cx));
        self.client.send(Command::Library(String::new()));
    }

    fn library_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let recent = self.state.query.is_empty();
        Self::page_bar()
            .when(!recent, |bar| {
                bar.child(
                    Button::icon_only("back-recent", Symbol::Back, "Show recently added")
                        .disabled(self.state.busy)
                        .on_click(cx.listener(|this, _, window, cx| this.show_recent(window, cx))),
                )
            })
            .child(Self::heading(if recent {
                "Recently added"
            } else {
                "Search results"
            }))
            .when(recent, |bar| {
                bar.child(
                    Button::icon_only("refresh", Symbol::Refresh, "Refresh recently added")
                        .busy(self.state.busy && !self.flights.behind())
                        .on_click(cx.listener(|this, _, window, cx| this.show_recent(window, cx))),
                )
            })
            .child(self.search_bar(Page::Library, window, cx))
    }

    fn album_tile(
        &self,
        album: &Album,
        index: usize,
        width: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let s = cx.scheme();
        let id = album.id.clone();
        let key = flight::album(&id);
        let landed = self.flights.landed(&key, cx);
        let still = cx.reduce_motion();
        let on_deck = self
            .state
            .now_playing()
            .is_some_and(|track| track.album_id.as_deref() == Some(id.as_str()));
        let artwork = self
            .album_art
            .tile(
                self,
                &self.state.albums,
                index,
                album.cover_art.as_deref(),
                (width, 16.),
                cx,
            )
            .child(fading(("on-deck", index), on_deck, move |shown| {
                let shown = shown * landed;
                let grown = if still { 1. } else { shown };
                row()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .size(px(36.))
                    .rounded(px(12.))
                    .justify_center()
                    .opacity(shown)
                    .bg(s.primary)
                    .child(
                        Symbol::Equalizer
                            .scaled(24., grown)
                            .text_color(s.on_primary),
                    )
            }));
        let file = self.state.artwork(album.cover_art.as_deref());
        let artwork = self
            .flights
            .perch(key, file.map(str::to_owned), 16., artwork);
        let tile = self.list_item(
            col().id(("album", index)),
            keyboard::Collection::Albums,
            index,
            cx,
        );
        menu::attach(
            tile,
            menu::Target::Album(self.state.albums.clone(), index),
            cx.weak_entity(),
        )
        .role(Role::Button)
        .aria_label(format!("Open {}, {}", album.name, album.artist))
        .w(px(width + 2. * TILE_PAD))
        .p(px(TILE_PAD - 3.))
        .rounded(px(24.))
        .border_3()
        .border_color(s.secondary.opacity(0.))
        .focus_visible(|el| el.border_color(s.secondary))
        .flex_shrink_0()
        .cursor_pointer()
        .relative()
        .child(state_layer(s.on_surface, px(24.)).outset(3.))
        .tooltip(tip(format!("{} — {}", album.name, album.artist)))
        .on_click(cx.listener(move |this, _, _, _| {
            this.navigation.player_album_origin = None;
            this.client.send(Command::Album(id.clone()));
        }))
        .child(artwork)
        .child(
            div()
                .mt_2()
                .px_1()
                .type_style(Type::TitleSmall)
                .truncate()
                .child(album.name.clone()),
        )
        .child(supporting(album.artist.clone(), cx).px_1().truncate())
    }

    pub(super) fn album(&self, album: &Album, layout: Layout, cx: &Context<Self>) -> Div {
        let artist = album.artist.clone();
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
        let id = album.id.clone();
        let failed = self
            .state
            .album_error
            .as_deref()
            .map(|message| Self::retry_notice(message, move || Command::Album(id.clone()), cx));
        let vacant =
            !self.state.busy && self.state.tracks.is_empty() && self.state.album_error.is_none();
        let songs = col().size_full().gap_4().children(failed).child(if vacant {
            empty(
                Symbol::Note,
                "No songs yet",
                "No songs are available on this album.",
                cx,
            )
        } else {
            self.long_tracks(TrackSource::Album, layout, cx)
        });
        Collection {
            back: Button::icon_only("return", Symbol::Back, "Back")
                .track_focus(&self.navigation.back)
                .on_click(cx.listener(|this, _, _, _| this.client.send(Command::CloseAlbum))),
            tools: None,
            title: album.name.clone(),
            byline: Some(album.artist.clone()),
            summary: supporting(summary.join("  ·  "), cx),
            art: self
                .state
                .artwork(album.cover_art.as_deref())
                .map(str::to_owned),
            actions: vec![
                Button::new("play-album", Emphasis::Filled, "Play album")
                    .icon(Symbol::Play)
                    .scale(Scale::M)
                    .disabled(self.state.tracks.is_empty())
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.client.send(Command::PlayTrack(first.clone()));
                    })),
                Button::new("artist-releases", Emphasis::Tonal, "More releases")
                    .disabled(artist.is_empty())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.discover_term(artist.clone(), true, window, cx)
                    })),
            ],
        }
        .render(songs, (&self.flights, flight::album(&album.id)), layout, cx)
    }
}

/// An album or a playlist: its cover and actions beside the songs, or above
/// them where the window has no room for both.
pub(super) struct Collection {
    pub back: Button,
    pub tools: Option<Button>,
    pub title: String,
    pub byline: Option<String>,
    pub summary: Div,
    pub art: Option<String>,
    pub actions: Vec<Button>,
}

impl Collection {
    pub fn render(
        self,
        songs: Div,
        (flights, key): (&flight::Flights, SharedString),
        layout: Layout,
        cx: &App,
    ) -> Div {
        let sleeve = |side: f32, radius: f32| {
            let art = cover(self.art.as_deref(), side, radius, cx);
            flights.perch(key, self.art.clone(), radius, art)
        };
        let s = cx.scheme();
        let two_pane = layout.two_pane();
        let title = div()
            .id("collection-title")
            .type_style(if two_pane {
                Type::HeadlineSmall
            } else {
                Type::HeadlineMedium
            })
            .line_clamp(if two_pane { 3 } else { 2 })
            .text_ellipsis()
            .tooltip(tip(self.title.clone()))
            .child(self.title);
        let text = col()
            .w_full()
            .min_w_0()
            .gap_1()
            .child(title)
            .when_some(self.byline, |el, byline| {
                el.child(
                    div()
                        .type_style(Type::TitleMedium)
                        .text_color(s.primary)
                        .truncate()
                        .child(byline),
                )
            })
            .child(self.summary);
        let bar = row()
            .flex_shrink_0()
            .min_h(px(40.))
            .ml(px(-8.))
            .justify_between()
            .child(self.back)
            .children(self.tools);
        if !two_pane {
            const COVER: f32 = 152.;
            return col()
                .w_full()
                .gap_4()
                .child(bar)
                .child(
                    row()
                        .gap_6()
                        .flex_shrink_0()
                        .child(sleeve(COVER, 20.))
                        .child(
                            col().flex_1().min_w_0().gap_4().child(text).child(
                                row().gap_2().children(
                                    self.actions
                                        .into_iter()
                                        .map(|action| action.scale(Scale::S)),
                                ),
                            ),
                        ),
                )
                .child(div().flex_1().min_h_0().w_full().child(songs));
        }
        let pane = layout.supporting_pane();
        // The words and the actions keep their room in a short window.
        let side = pane.min((layout.height - 334.).max(168.));
        row()
            .items_start()
            .w_full()
            .gap(px(MARGIN))
            .child(
                col()
                    .w(px(pane))
                    .h_full()
                    .flex_shrink_0()
                    .gap_4()
                    .child(bar)
                    .child(sleeve(side, 28.))
                    .child(text)
                    .child(row().flex_wrap().gap_2().children(self.actions)),
            )
            .child(div().flex_1().min_w_0().h_full().child(songs))
    }
}

/// The two grids retain independent scroll positions while an album is
/// open. Resizing keeps the previously visible album in the first row.
#[derive(Default)]
pub(super) struct LibraryPane {
    recent: AlbumGrid,
    results: AlbumGrid,
    pub songs: UniformListScrollHandle,
    pub show_songs: bool,
}

impl LibraryPane {
    pub(super) fn shows_songs(&self, state: &Snapshot) -> bool {
        !state.results.is_empty() && (self.show_songs || state.albums.is_empty())
    }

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
            height: layout.sleeve + ALBUM_CAPTION + 2. * TILE_PAD,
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
            sizes.push(size(px(0.), px(80.)));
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
        let label = if self.state.busy {
            "Loading…"
        } else if error.is_some() {
            "Retry"
        } else {
            title
        };
        let button = if error.is_some() {
            banner_action("more", label, cx)
        } else {
            Button::new("more", Emphasis::Tonal, label)
        }
        .track_focus(&self.navigation.more)
        .busy(self.state.busy)
        .on_click(cx.listener(move |this, _, _, _| {
            this.client.send(if songs {
                Command::MoreSongs
            } else {
                Command::More
            })
        }));
        if let Some(message) = error {
            banner(message.clone(), cx).child(button)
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
                let first = range.start;
                range
                    .map(|row_index| {
                        if row_index == shape.rows {
                            return row().size_full().child(this.more_results(false, cx));
                        }
                        let start = row_index * layout.columns;
                        let end = (start + layout.columns).min(this.state.albums.len());
                        row()
                            .items_start()
                            .ml(px(-TILE_PAD))
                            .children((start..end).map(|index| {
                                let album = &this.state.albums[index];
                                let tile = this.album_tile(album, index, layout.sleeve, cx);
                                let order = 2 * (row_index - first) + index - start;
                                arrive(tile, this.rows_in(), order, cx)
                            }))
                    })
                    .collect()
            },
        )
        // The hover container of the outer tiles reaches into the margin, so
        // the list itself has to be wide enough to show it.
        .px(px(SCROLL_GUTTER))
        .pb(px(MARGIN))
        .track_scroll(&grid.scroll);

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .mx(px(-SCROLL_GUTTER))
            .overflow_hidden()
            .child(glide(&grid.scroll))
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
            bar = bar.child(connected(tabs.map(|(songs, category, count, more)| {
                let suffix = if more { "+" } else { "" };
                let button = Button::new(
                    category,
                    Emphasis::Tonal,
                    format!("{category}  {count}{suffix}"),
                )
                .accessibility_label(format!("Show {count}{suffix} {}", category.to_lowercase()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.library_pane.show_songs = songs;
                    cx.notify();
                }));
                (button, self.library_pane.show_songs == songs)
            })));
        } else {
            let label = if s.busy {
                format!("Searching for “{}”…", s.query)
            } else {
                format!("Results for “{}”", s.query)
            };
            bar = bar.child(supporting(label, cx).flex_1().min_w_0().truncate());
        }
        bar.child(
            Button::new(
                "discover-more",
                Emphasis::Plain,
                "Search outside my library",
            )
            .icon(Symbol::SearchOnline)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.discover_term(term.clone(), false, window, cx)
            })),
        )
    }

    pub(super) fn library(&mut self, layout: Layout, window: &Window, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let recent = s.query.is_empty();
        let mut body = col().w_full().gap_3().child(self.library_bar(window, cx));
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
                return body.child(waiting(
                    "library-wait",
                    if recent {
                        "Loading albums…"
                    } else {
                        "Searching your library…"
                    },
                    cx,
                ));
            }
            if s.library_error.is_some() {
                return body;
            }
            return body.child(if recent {
                empty(
                    Symbol::Library,
                    "No albums yet",
                    "Check your Navidrome library, then refresh.",
                    cx,
                )
            } else {
                empty(
                    Symbol::Search,
                    "No matches in your library",
                    "Try a different title or artist.",
                    cx,
                )
            });
        }
        if self.library_pane.shows_songs(s) {
            body.child(self.long_tracks(TrackSource::Library, layout, cx))
        } else {
            body.child(self.grid(layout, cx))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GridShape, Layout};

    #[test]
    fn short_releases_keep_seconds_and_long_collections_round_to_minutes() {
        assert_eq!(crate::collection_duration(181), "3:01");
        assert_eq!(crate::collection_duration(601), "10 min");
        assert_eq!(crate::collection_duration(3595), "1 hr");
        assert_eq!(crate::collection_duration(3700), "1 hr 2 min");
    }

    #[test]
    fn resizing_the_grid_keeps_the_first_visible_cover_in_view() {
        let at = |width| Layout::new(gpui::size(gpui::px(width), gpui::px(800.)), None);
        let wide = GridShape::new(at(1190.), 121, true);
        let compact = GridShape::new(at(850.), 121, true);
        assert_eq!((wide.rows, compact.rows), (25, 31));
        for row in 0..wide.rows {
            let offset = compact.offset_after_resize(wide, (row as f32 + 0.25) * wide.height);
            let after = offset / compact.height;
            assert!((after.fract() - 0.25).abs() < 0.001);
            let first = after.floor() as usize * compact.columns;
            assert!((first..first + compact.columns).contains(&(row * wide.columns)));
        }
    }
}
