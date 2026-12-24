use super::*;
use gpui_base::ElementExt;
use gpui_component::scroll::ScrollableElement;
use gpui_component::tooltip::Tooltip;
use music_core::{ArtworkRequest, Track};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Weak};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TrackSource {
    Library,
    Album,
    Playlist,
    Queue,
}

/// A separate scroll handle keeps the chooser, each collection and the
/// currently playing queue from inheriting one another's positions.
pub(super) struct ListPositions {
    pub album: UniformListScrollHandle,
    pub playlists: UniformListScrollHandle,
    pub chooser: UniformListScrollHandle,
    pub playlist: UniformListScrollHandle,
    pub queue: UniformListScrollHandle,
    pub suggestions: gpui_base::VirtualListScrollHandle,
    pub requests: gpui_base::VirtualListScrollHandle,
    pub catalog: discovery::CatalogSizes,
    pub diagnostics: UniformListScrollHandle,
}

impl Default for ListPositions {
    fn default() -> Self {
        Self {
            album: UniformListScrollHandle::new(),
            playlists: UniformListScrollHandle::new(),
            chooser: UniformListScrollHandle::new(),
            playlist: UniformListScrollHandle::new(),
            queue: UniformListScrollHandle::new(),
            suggestions: gpui_base::VirtualListScrollHandle::new(),
            requests: gpui_base::VirtualListScrollHandle::new(),
            catalog: discovery::CatalogSizes::default(),
            diagnostics: UniformListScrollHandle::new(),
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
        cx: &App,
        shell: &Shell,
        rows: &Arc<[T]>,
        index: usize,
        art: Option<&str>,
        width: f32,
    ) -> Div {
        let file = shell.state.artwork(art);
        cover(cx, file, width).when(
            file.is_none() && art.is_some_and(|id| !id.is_empty()),
            |tile| {
                let client = shell.client.clone();
                let requested = self.requested.clone();
                let request = self.request;
                let rows = rows.clone();
                tile.on_prepaint(move |bounds, window, _| {
                    if bounds.intersects(&window.content_mask().bounds) {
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
    fn editable_playlist(&self, source: TrackSource) -> Option<&music_core::Playlist> {
        self.state
            .playlists
            .selected
            .as_ref()
            .filter(|info| source == TrackSource::Playlist && !info.readonly)
    }

    fn track_cover(&self, cx: &App, tracks: &Arc<[Track]>, index: usize, current: bool) -> Div {
        self.row_art
            .tile(
                cx,
                self,
                tracks,
                index,
                tracks[index].cover_art.as_deref(),
                48.,
            )
            .when(current, |tile| {
                tile.child(
                    row()
                        .absolute()
                        .inset_0()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(rgba(0x1b1038b5))
                        .child(symbol(Glyph::AudioLines, 24.).text_color(rgb(0xffffff))),
                )
            })
    }

    pub(super) fn scrolling_rows<R: IntoElement>(
        id: &'static str,
        count: usize,
        scroll: &UniformListScrollHandle,
        cx: &Context<Self>,
        render_row: impl Fn(&Self, usize, &Context<Self>) -> R + 'static,
    ) -> Div {
        div()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .relative()
            .child(
                uniform_list(
                    id,
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| render_row(this, i, cx)).collect()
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
        match source {
            TrackSource::Library => (
                &self.state.results,
                &self.library_pane.songs,
                "matching-songs",
            ),
            TrackSource::Album => (&self.state.tracks, &self.scroll.album, "album-songs"),
            TrackSource::Queue => (&self.state.queue, &self.scroll.queue, "queue-songs"),
            TrackSource::Playlist => (
                &self.state.playlists.tracks,
                &self.scroll.playlist,
                "playlist-songs",
            ),
        }
    }

    /// The same controls and virtual list survive both orientations. A
    /// shorter window always keeps actions above the scrollable track list.
    pub(super) fn collection(
        &self,
        source: TrackSource,
        layout: Layout,
        file: Option<&str>,
        metadata: Div,
        messages: Div,
        cx: &Context<Self>,
    ) -> Div {
        let side = layout.collection_side();
        let width = side.unwrap_or(if layout.compact { 160. } else { 192. });
        let artwork = cover(cx, file, width);
        let artwork = if source == TrackSource::Album
            && let Some(album) = &self.state.detail
        {
            self.pane_motion
                .album_cover(&album.id, artwork, width, &self.images)
        } else {
            artwork.into_any_element()
        };
        let tracks = |layout| {
            messages
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(self.long_tracks(source, layout, cx))
        };
        if let Some(side) = side {
            let list = Layout {
                content: layout.content - side - 32.,
                ..layout
            };
            div()
                .flex()
                .w_full()
                .min_h_0()
                .flex_1()
                .gap_8()
                .child(
                    div()
                        .id("collection-info")
                        .w(px(side))
                        .flex_shrink_0()
                        .h_full()
                        .overflow_y_scrollbar()
                        .child(col().gap_4().child(artwork).child(metadata)),
                )
                .child(tracks(list))
        } else {
            col()
                .w_full()
                .min_h_0()
                .flex_1()
                .gap_4()
                .child(
                    row()
                        .flex_shrink_0()
                        .gap_6()
                        .child(artwork)
                        .child(metadata.flex_1()),
                )
                .child(tracks(layout))
        }
    }

    pub(super) fn long_tracks(
        &self,
        source: TrackSource,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        let (tracks, scroll, id) = self.track_list(source);
        let tracks = tracks.clone();
        let empty = tracks.is_empty();
        let more = source == TrackSource::Library && self.state.more_songs;
        let count = tracks.len() + usize::from(more);
        let rows = Self::scrolling_rows(id, count, scroll, cx, move |this, i, cx| {
            if i == tracks.len() {
                return row()
                    .w_full()
                    .h(px(SONG_HEIGHT))
                    .child(this.more_results(true, cx))
                    .into_any_element();
            }
            this.track_row(i, &tracks, source, layout, cx)
        });
        let Some(width) = layout
            .album_column()
            .filter(|_| !empty && source != TrackSource::Album)
        else {
            return rows;
        };
        // Match the play target's insets, leaving one slot per action.
        let buttons = 1
            + usize::from(source != TrackSource::Queue)
            + usize::from(self.editable_playlist(source).is_some());
        let labels = row()
            .w_full()
            .flex_shrink_0()
            .pl_2()
            .pr(px(14. + 12. + (SONG_ACTION + 4.) * buttons as f32))
            .gap_3()
            .pb_2()
            .border_b_1()
            .border_color(rgb(colors(cx).outline_variant))
            .when(source != TrackSource::Library, |el| {
                el.child(secondary(cx, "#").text_center().w(px(SONG_NUMBER)))
            })
            .child(secondary(cx, "Song").flex_1())
            .child(secondary(cx, "Album").w(px(width)))
            .child(secondary(cx, "Time").text_right().w(px(SONG_TIME)));
        col()
            .w_full()
            .flex_1()
            .min_h_0()
            .gap_1()
            .child(labels)
            .child(rows)
    }

    fn track_row(
        &self,
        i: usize,
        tracks: &Arc<[Track]>,
        source: TrackSource,
        layout: Layout,
        cx: &Context<Self>,
    ) -> AnyElement {
        let p = colors(cx);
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
        let album_column = layout.album_column().filter(|_| !album);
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
        let play = TrackRow::new(tracks, i);
        let disc = t.disc_number.unwrap_or(1).max(1);
        let label = if multi {
            format!("{} — {}, disc {disc}, track {number}", t.title, t.artist)
        } else {
            format!("{} — {}", t.title, t.artist)
        };
        let collection = keyboard::Collection::Tracks(source);
        let play_target = self
            .list_target(row().id(("track", i)), collection, i)
            .role(Role::Button)
            .aria_label(format!("Play {label}"))
            .border(px(FOCUS_RING))
            .border_color(rgba(0x00000000))
            .focus_visible(|el| el.border_color(rgb(colors(cx).primary)))
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_3()
            .pl(px(8. - FOCUS_RING))
            .pr(px(12. - FOCUS_RING))
            .cursor_pointer()
            .rounded(px(8.))
            .on_click(cx.listener(move |this, _, _, _| {
                this.client.send(match source {
                    TrackSource::Queue => Command::PlayQueue(play.clone()),
                    TrackSource::Album | TrackSource::Library => Command::PlayTrack(play.clone()),
                    TrackSource::Playlist => Command::PlayPlaylist(play.clone()),
                })
            }))
            .when(source != TrackSource::Library, |item| {
                item.child(
                    row()
                        .w(px(if multi {
                            52.
                        } else if album || album_column.is_none() {
                            32.
                        } else {
                            SONG_NUMBER
                        }))
                        .flex_shrink_0()
                        .justify_center()
                        .when(album && current, |el| {
                            el.child(
                                symbol(Glyph::AudioLines, 18.).text_color(rgb(colors(cx).primary)),
                            )
                        })
                        .when(!(album && current), |el| {
                            el.child(secondary(
                                cx,
                                if multi {
                                    format!("{disc}–{number:02}")
                                } else {
                                    number.to_string()
                                },
                            ))
                        }),
                )
            })
            .when(!album, |item| {
                item.child(self.track_cover(cx, tracks, i, current))
            })
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("track-title")
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .truncate()
                            .tooltip(move |window, cx| {
                                Tooltip::new(label.clone()).build(window, cx)
                            })
                            .font_weight(FontWeight::MEDIUM)
                            .when(current, |el| el.text_color(rgb(p.on_secondary_container)))
                            .child(t.title.clone()),
                    )
                    .when(show_artist, |col| {
                        col.child(secondary(cx, subtitle).truncate())
                    }),
            )
            .when_some(album_column, |item, width| {
                item.child(
                    secondary(cx, t.album.clone())
                        .w(px(width))
                        .flex_shrink_0()
                        .truncate(),
                )
            })
            .child(
                secondary(cx, duration(t.duration))
                    .font_features(tabular_numbers())
                    .flex_shrink_0()
                    .w(px(SONG_TIME))
                    .text_right(),
            );

        let list = tracks.clone();
        // Listen on the row so list navigation also works from its buttons.
        self.list_keys(row(), collection, i, cx)
            .w_full()
            .h(px(if album { 56. } else { SONG_HEIGHT }))
            .pr(px(14.))
            .flex_shrink_0()
            .rounded(px(16.))
            .gap_1()
            .hover(move |item| {
                item.bg(if current {
                    p.selected_hover()
                } else {
                    p.hover()
                })
            })
            .child(play_target)
            .when(source != TrackSource::Queue, |item| {
                let enqueue = TrackRow::new(tracks, i);
                item.child(
                    icon_button(("enqueue", i), "Add to queue", Glyph::ListPlus)
                        .size(px(SONG_ACTION))
                        .accessibility_label(format!("Add {} to queue", t.title))
                        .text_color(rgb(colors(cx).on_surface_variant))
                        .on_click(cx.listener(move |this, _, _, _| {
                            this.client.send(Command::Enqueue(enqueue.clone()))
                        })),
                )
            })
            .child(
                icon_button(
                    ("add-to-playlist", i),
                    "Add to playlist",
                    Glyph::BookmarkPlus,
                )
                .size(px(SONG_ACTION))
                .when(!self.state.playlists.saving, |button| {
                    button.text_color(rgb(p.on_surface_variant))
                })
                .accessibility_label(format!("Add {} to playlist", t.title))
                .disabled(self.state.playlists.saving)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.scroll.chooser = UniformListScrollHandle::new();
                    this.adding = Some(playlists::AddSong {
                        track: list[i].clone(),
                        source,
                        index: i,
                        active: (source == TrackSource::Queue && this.state.current == Some(i))
                            .then_some(this.state.track_revision),
                    });
                    if window.last_input_was_keyboard() {
                        this.playlist_name.focus_handle(cx).focus(window, cx);
                    }
                    this.client.send(Command::RefreshPlaylists);
                    cx.notify();
                })),
            )
            .when_some(self.editable_playlist(source), |item, info| {
                item.child(self.remove_button(i, t, info, cx).size(px(SONG_ACTION)))
            })
            // Initial paint (including a row scrolling into view) starts at
            // the target. Only a change of occurrence fades the tonal fill.
            .with_spring(
                ("current-row", i),
                motion::EFFECTS.toward(if current { 1. } else { 0. }),
                move |row, t| row.when(t > 0., |el| el.bg(rgb(p.secondary_container).alpha(t))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, RequestedRows, SONG_HEIGHT, Track, row_visible};

    #[test]
    fn queue_follows_only_when_the_playing_row_is_visible() {
        let top = 10. * SONG_HEIGHT;
        let height = 4. * SONG_HEIGHT;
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
