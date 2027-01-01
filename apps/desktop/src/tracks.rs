use super::*;
use gpui_base::ElementExt;
use gpui_component::scroll::ScrollableElement;
use menu::{Action, Target};
use music_core::{ArtworkRequest, Track};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Weak};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TrackSource {
    Library,
    Album,
    Playlist,
    Queue,
}

impl TrackSource {
    pub(super) fn tracks(self, state: &Snapshot) -> &Arc<[Track]> {
        match self {
            Self::Library => &state.results,
            Self::Album => &state.tracks,
            Self::Playlist => &state.playlists.tracks,
            Self::Queue => &state.queue,
        }
    }
}

/// A separate scroll handle keeps the chooser, each collection and the
/// currently playing queue from inheriting one another's positions.
pub(super) struct ListPositions {
    pub album: UniformListScrollHandle,
    pub playlists: UniformListScrollHandle,
    pub chooser: UniformListScrollHandle,
    pub playlist: UniformListScrollHandle,
    pub queue: UniformListScrollHandle,
    pub artists: ScrollHandle,
    pub suggestions: gpui_base::VirtualListScrollHandle,
    pub requests: gpui_base::VirtualListScrollHandle,
    pub catalog: discovery::CatalogSizes,
    pub diagnostics: UniformListScrollHandle,
    /// Settings or sign-in, whichever is open.
    pub form: ScrollHandle,
}

impl Default for ListPositions {
    fn default() -> Self {
        Self {
            album: UniformListScrollHandle::new(),
            playlists: UniformListScrollHandle::new(),
            chooser: UniformListScrollHandle::new(),
            playlist: UniformListScrollHandle::new(),
            queue: UniformListScrollHandle::new(),
            artists: ScrollHandle::new(),
            suggestions: gpui_base::VirtualListScrollHandle::new(),
            requests: gpui_base::VirtualListScrollHandle::new(),
            catalog: discovery::CatalogSizes::default(),
            diagnostics: UniformListScrollHandle::new(),
            form: ScrollHandle::new(),
        }
    }
}

fn row_visible(row: usize, top: f32, height: f32) -> bool {
    let y = row as f32 * SONG_HEIGHT;
    y + SONG_HEIGHT > top && y < top + height
}

impl ListPositions {
    pub fn follow_queue(&self, previous: &Snapshot, view: &Snapshot) {
        let Some(current) = view.current else { return };
        if previous.shuffled != view.shuffled {
            // Shuffling can move the playing occurrence thousands of rows.
            self.queue
                .scroll_to_item_strict(current, ScrollStrategy::Center);
        } else if let Some(old) = previous.current.filter(|old| *old != current) {
            // Leave the viewport alone when browsing away from playback.
            let following = {
                let list = self.queue.0.borrow();
                list.last_item_size.is_some_and(|size| {
                    row_visible(
                        old,
                        -f32::from(list.base_handle.offset().y),
                        size.item.height.into(),
                    )
                })
            };
            if following {
                self.queue.scroll_to_item(current, ScrollStrategy::Nearest);
            }
        }
    }
}

// Prepaint may run more than once as covers arrive. Hold one request per
// visible row and drop it after the first frame in which the row is absent.
struct RequestedRows<T, R = ArtworkRequest> {
    list: Option<Weak<[T]>>,
    requests: HashMap<usize, (R, bool)>,
}

impl<T, R> Default for RequestedRows<T, R> {
    fn default() -> Self {
        Self {
            list: None,
            requests: HashMap::new(),
        }
    }
}

impl<T, R> RequestedRows<T, R> {
    fn visible(&mut self, rows: &Arc<[T]>, index: usize, start: impl FnOnce() -> R) {
        let list = Arc::downgrade(rows);
        if !self.list.as_ref().is_some_and(|old| old.ptr_eq(&list)) {
            self.list = Some(list);
            self.requests.clear();
        }
        self.requests
            .entry(index)
            .or_insert_with(|| (start(), true))
            .1 = true;
    }

    fn finish_frame(&mut self) {
        self.requests
            .retain(|_, (_, visible)| std::mem::take(visible));
    }
}

pub(super) struct RowArt<T> {
    requested: Rc<RefCell<RequestedRows<T>>>,
    request: fn(&Client, &Arc<[T]>, usize) -> ArtworkRequest,
}

impl<T: 'static> RowArt<T> {
    pub fn new(request: fn(&Client, &Arc<[T]>, usize) -> ArtworkRequest) -> Self {
        Self {
            requested: Rc::default(),
            request,
        }
    }

    pub fn finish_frame(&self) {
        self.requested.borrow_mut().finish_frame();
    }

    pub fn tile(
        &self,
        shell: &Shell,
        rows: &Arc<[T]>,
        index: usize,
        art: Option<&str>,
        (width, radius): (f32, f32),
        cx: &App,
    ) -> Div {
        let file = shell.state.artwork(art);
        cover(file, width, radius, cx).when(
            file.is_none() && art.is_some_and(|id| !id.is_empty()),
            |tile| {
                let client = shell.client.clone();
                let requested = self.requested.clone();
                let flights = shell.flights.clone();
                let request = self.request;
                let rows = rows.clone();
                tile.on_prepaint(move |bounds, window, _| {
                    if !flights.behind() && bounds.intersects(&window.content_mask().bounds) {
                        requested
                            .borrow_mut()
                            .visible(&rows, index, || request(&client, &rows, index));
                    }
                })
            },
        )
    }
}

impl Shell {
    pub(super) fn add_to_playlist(
        &mut self,
        row: Option<(TrackSource, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let track = match row {
            Some((source, index)) => source.tracks(&self.state).get(index),
            None => self.state.now_playing(),
        };
        let Some(track) = track else { return };
        self.scroll.chooser = UniformListScrollHandle::new();
        self.adding = Some(playlists::AddSong {
            track: track.clone(),
            row,
            active: matches!(row, Some((TrackSource::Queue, i)) if self.state.current == Some(i))
                .then_some(self.state.track_revision),
        });
        if window.last_input_was_keyboard() {
            // A repeated X11 Enter must not submit a draft from a previous visit.
            if cx.compositor_name() == "X11"
                && !self.playlist_name.read(cx).value().trim().is_empty()
            {
                self.navigation.back.focus(window, cx);
            } else {
                self.playlist_name.focus_handle(cx).focus(window, cx);
            }
        }
        self.client.send(Command::RefreshPlaylists);
        cx.notify();
    }

    fn track_cover(&self, tracks: &Arc<[Track]>, index: usize, current: bool, cx: &App) -> Div {
        const SIDE: f32 = 44.;
        const RADIUS: f32 = 8.;
        let s = cx.scheme();
        let still = cx.reduce_motion();
        self.row_art
            .tile(
                self,
                tracks,
                index,
                tracks[index].cover_art.as_deref(),
                (SIDE, RADIUS),
                cx,
            )
            .child(fading(("on-air", index), current, move |shown| {
                row()
                    .absolute()
                    .inset_0()
                    .rounded(px(RADIUS))
                    .justify_center()
                    .bg(s.primary.opacity(0.86 * shown))
                    .when(shown > 0., |el| {
                        el.child(
                            Symbol::Equalizer
                                .scaled(24., if still { 1. } else { shown })
                                .text_color(s.on_primary),
                        )
                    })
            }))
    }

    pub(super) fn scrolling_rows<R: IntoElement>(
        id: &'static str,
        count: usize,
        scroll: &UniformListScrollHandle,
        cx: &Context<Self>,
        render_row: impl Fn(&Self, usize, &Context<Self>) -> R + 'static,
    ) -> Div {
        // Rows end at the page margin and the scrollbar takes the margin. One
        // blank row lifts the end of the list clear of the pane's corners.
        // GPUI stops drawing rows above a uniform list's bottom padding.
        div()
            .flex_1()
            .min_h_0()
            .mr(px(-SCROLL_GUTTER))
            .pr(px(SCROLL_GUTTER))
            .overflow_hidden()
            .relative()
            .child(glide(scroll))
            .child(
                uniform_list(
                    id,
                    count + 1,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let first = range.start;
                        range
                            .map(|i| {
                                let row = (i < count).then(|| render_row(this, i, cx));
                                let slot = div().w_full().children(row);
                                arrive(slot, this.rows_in(), i - first, cx)
                            })
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(scroll),
            )
            .vertical_scrollbar(scroll)
    }

    pub(super) fn track_list(
        &self,
        source: TrackSource,
    ) -> (&Arc<[Track]>, &UniformListScrollHandle, &'static str) {
        let (scroll, id) = match source {
            TrackSource::Library => (&self.library_pane.songs, "matching-songs"),
            TrackSource::Album => (&self.scroll.album, "album-songs"),
            TrackSource::Queue => (&self.scroll.queue, "queue-songs"),
            TrackSource::Playlist => (&self.scroll.playlist, "playlist-songs"),
        };
        (source.tracks(&self.state), scroll, id)
    }

    pub(super) fn long_tracks(
        &self,
        source: TrackSource,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        let (tracks, scroll, id) = self.track_list(source);
        let tracks = tracks.clone();
        let more = source == TrackSource::Library && self.state.more_songs;
        let count = tracks.len() + usize::from(more);
        Self::scrolling_rows(id, count, scroll, cx, move |this, i, cx| {
            if i == tracks.len() {
                return row()
                    .w_full()
                    .h(px(SONG_HEIGHT))
                    .child(this.more_results(true, cx));
            }
            this.track_row(i, &tracks, source, layout, cx)
        })
    }

    fn track_row(
        &self,
        i: usize,
        tracks: &Arc<[Track]>,
        source: TrackSource,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        let s = cx.scheme();
        let t = &tracks[i];
        let current = match source {
            TrackSource::Queue => self.state.current == Some(i),
            TrackSource::Playlist => self.state.playlists.current == Some(i),
            TrackSource::Album | TrackSource::Library => self
                .state
                .now_playing()
                .is_some_and(|current| current.id == t.id),
        };
        let album = source == TrackSource::Album;
        let show_artist = !album
            || self
                .state
                .detail
                .as_ref()
                .is_some_and(|a| a.artist != t.artist);
        let beside_cover = source == TrackSource::Playlist && layout.two_pane();
        let album_column = layout.album_column(beside_cover).filter(|_| !album);
        let multi = album && self.state.multiple_discs;
        let number = if album {
            t.track.filter(|n| *n > 0).map_or(i + 1, |n| n as usize)
        } else {
            i + 1
        };
        let subtitle = if !album && album_column.is_none() && !t.album.is_empty() {
            format!("{}  ·  {}", t.artist, t.album)
        } else {
            t.artist.clone()
        };
        let target = Target::Track(source, tracks.clone(), i);
        let disc = t.disc_number.unwrap_or(1).max(1);
        let label = if multi {
            format!("{} — {}, disc {disc}, track {number}", t.title, t.artist)
        } else {
            format!("{} — {}", t.title, t.artist)
        };
        let ink = item_color(&s, current).1;
        let (first, last) = (i == 0, i + 1 == tracks.len());
        let corners = segment(first, last, f32::from(current));
        let quiet = if current { ink } else { s.on_surface_variant };
        let still = cx.reduce_motion();
        let collection = keyboard::Collection::Tracks(source);
        // Numbers in a long queue need more room than an album's.
        let number_width = if multi {
            44.
        } else if tracks.len() > 999 && !album {
            40.
        } else {
            28.
        };
        let play_target = self
            .list_target(row().id(("track", i)), collection, i)
            .role(Role::Button)
            .aria_label(format!("Play {label}"))
            .border_3()
            .border_color(s.secondary.opacity(0.))
            .focus_visible(|el| el.border_color(s.secondary))
            .rounded(px(14.))
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_3()
            .pl(px(if source == TrackSource::Library {
                7.
            } else {
                9.
            }))
            .pr_2()
            .cursor_pointer()
            .on_click(target.click(Action::Play, cx))
            .when(source != TrackSource::Library, |item| {
                item.child(
                    row()
                        .w(px(number_width))
                        .flex_shrink_0()
                        .justify_center()
                        .text_color(quiet)
                        .tabular()
                        .child(fading("number", album && current, move |shown| {
                            // The number gives way to the song that is on.
                            row()
                                .relative()
                                .w_full()
                                .h(px(24.))
                                .justify_center()
                                .when(shown < 1., |el| {
                                    el.child(div().opacity(1. - shown).child(if multi {
                                        format!("{disc}–{number:02}")
                                    } else {
                                        number.to_string()
                                    }))
                                })
                                .when(shown > 0., |el| {
                                    el.child(
                                        row().absolute().inset_0().justify_center().child(
                                            Symbol::Equalizer
                                                .scaled(24., if still { 1. } else { shown })
                                                .text_color(ink.opacity(shown)),
                                        ),
                                    )
                                })
                        })),
                )
            })
            .when(!album, |item| {
                item.child(self.track_cover(tracks, i, current, cx))
            })
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("track-title")
                            .type_style(Type::BodyLarge)
                            .when(current, |el| el.font_weight(FontWeight::MEDIUM))
                            .truncate()
                            .tooltip(tip(label))
                            .child(t.title.clone()),
                    )
                    .when(show_artist, |col| {
                        col.child(div().text_color(quiet).truncate().child(subtitle))
                    }),
            )
            .when_some(album_column, |item, width| {
                item.child(
                    div()
                        .w(px(width))
                        .flex_shrink_0()
                        .text_color(quiet)
                        .truncate()
                        .child(t.album.clone()),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(SONG_TIME))
                    .text_right()
                    .text_color(quiet)
                    .tabular()
                    .child(duration(t.duration)),
            );

        let lists = &self.state.playlists;
        let action = |button: Button| button.icon_size(20.).colors(on_container(quiet));
        // Listen on the row so list navigation also works from its buttons.
        let item = self
            .list_keys(row().id(("song", i)), collection, i, cx)
            .relative()
            .size_full()
            .pr_2()
            .text_color(ink)
            .child(state_layer(ink, corners))
            .child(play_target)
            .when(source != TrackSource::Queue, |item| {
                item.child(
                    action(Button::icon_only(
                        ("enqueue", i),
                        Symbol::PlaylistAdd,
                        "Add to queue",
                    ))
                    .accessibility_label(format!("Add {} to queue", t.title))
                    .on_click(target.click(Action::Enqueue, cx)),
                )
            })
            .child(
                action(Button::icon_only(
                    ("add-to-playlist", i),
                    Symbol::BookmarkAdd,
                    "Add to playlist",
                ))
                .accessibility_label(format!("Add {} to playlist", t.title))
                .disabled(!menu::can_add_to_playlist(&self.state))
                .on_click(target.click(Action::AddToPlaylist, cx)),
            )
            .when(target.can_remove(&self.state), |item| {
                item.child(action(
                    Button::icon_only(("remove-song", i), Symbol::Remove, "Remove from playlist")
                        .accessibility_label(format!(
                            "Remove song {}, {}, from playlist",
                            i + 1,
                            t.title
                        ))
                        .disabled(lists.loading || lists.saving)
                        .on_click(target.click(Action::Remove, cx)),
                ))
            });
        let item = menu::attach(item, target, cx.weak_entity());
        let item = fading(("playing", i), current, move |shown| {
            let rest = item_color(&s, false).0;
            let playing = item_color(&s, true).0;
            rounded(item, segment(first, last, shown)).bg(mix(rest, playing, shown))
        });
        div()
            .w_full()
            .h(px(if album {
                ALBUM_SONG_HEIGHT
            } else {
                SONG_HEIGHT
            }))
            .pb(px(SEGMENT_GAP))
            .child(item)
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, RequestedRows, SONG_HEIGHT, Track, row_visible};

    #[test]
    fn queue_follows_only_when_the_playing_row_is_visible() {
        let (top, height) = (10. * SONG_HEIGHT, 4. * SONG_HEIGHT);
        assert!(!row_visible(9, top, height));
        assert!(row_visible(10, top, height));
        assert!(row_visible(13, top, height));
        assert!(!row_visible(14, top, height));
        assert!(row_visible(14, top + 0.5, height));
        assert!(!row_visible(4099, top + 0.5, height));
    }

    #[test]
    fn prepaint_requests_once_per_row_and_retries_for_a_new_list() {
        let mut requests = RequestedRows::default();
        let tracks: Arc<[Track]> = Arc::from([Track::default(), Track::default()]);
        let first = Arc::new(());
        let second = Arc::new(());
        requests.visible(&tracks, 0, || first.clone());
        requests.visible(&tracks.clone(), 0, || panic!("duplicate request"));
        requests.visible(&tracks, 1, || second.clone());
        requests.finish_frame();
        assert_eq!(Arc::strong_count(&first), 2);
        requests.visible(&tracks, 1, || panic!("still visible"));
        requests.finish_frame();
        assert_eq!(Arc::strong_count(&first), 1);
        assert_eq!(Arc::strong_count(&second), 2);
        requests.visible(&tracks, 0, || first.clone());
        requests.visible(&tracks, 1, || panic!("still visible"));
        assert_eq!(Arc::strong_count(&first), 2);
        let replacement: Arc<[Track]> = Arc::from(tracks.as_ref());
        drop(tracks);
        requests.visible(&replacement, 0, || Arc::new(()));
        assert_eq!(Arc::strong_count(&first), 1);
        assert_eq!(Arc::strong_count(&second), 1);
    }
}
