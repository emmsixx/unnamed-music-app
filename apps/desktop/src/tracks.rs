use super::*;
use gpui_base::ElementExt;
use gpui_component::scroll::ScrollableElement;
use gpui_component::tooltip::Tooltip;
use music_core::Track;
use std::{cell::RefCell, collections::HashSet, rc::Rc, sync::Weak};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TrackSource {
    Library,
    Playlist,
    Queue,
}

// A prepaint can repeat for the same visible rows while other covers arrive.
// Remember misses per immutable list so a failed download can't trigger a loop.
#[derive(Default)]
struct RequestedRows {
    list: Option<Weak<[Track]>>,
    indices: HashSet<usize>,
}

impl RequestedRows {
    fn first_request(&mut self, tracks: &Arc<[Track]>, index: usize) -> bool {
        let list = Arc::downgrade(tracks);
        if !self.list.as_ref().is_some_and(|old| old.ptr_eq(&list)) {
            self.list = Some(list);
            self.indices.clear();
        }
        self.indices.insert(index)
    }
}

#[derive(Default)]
pub(super) struct RowArt(Rc<RefCell<RequestedRows>>);

impl Shell {
    fn track_cover(&self, tracks: &Arc<[Track]>, index: usize, current: bool) -> Div {
        let art = tracks[index]
            .cover_art
            .as_deref()
            .filter(|id| !id.is_empty());
        let file = self.state.artwork(art);
        cover(file, 42.)
            .when(file.is_none() && art.is_some(), |tile| {
                let client = self.client.clone();
                let requested = self.row_art.0.clone();
                let tracks = tracks.clone();
                tile.on_prepaint(move |bounds, window, _| {
                    if bounds.intersects(&window.content_mask().bounds)
                        && requested.borrow_mut().first_request(&tracks, index)
                    {
                        client.request_track_artwork(&tracks, index);
                    }
                })
            })
            .when(current, |tile| {
                tile.child(
                    row()
                        .absolute()
                        .inset_0()
                        .justify_center()
                        .bg(rgba(0x101014b5))
                        .child(symbol(Glyph::AudioLines, 22.).text_color(rgb(ACCENT))),
                )
            })
    }

    pub(super) fn track_list(
        &self,
        tracks: &Arc<[Track]>,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        col().w_full().children(
            (0..tracks.len()).map(|i| self.track_row(i, tracks, TrackSource::Library, layout, cx)),
        )
    }

    pub(super) fn long_tracks(
        &self,
        source: TrackSource,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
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
                            .map(|i| this.track_row(i, &tracks, source, layout, cx))
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(scroll),
            )
            .vertical_scrollbar(scroll)
    }

    fn track_row(
        &self,
        i: usize,
        tracks: &Arc<[Track]>,
        source: TrackSource,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Div {
        let t = &tracks[i];
        let current = match source {
            TrackSource::Queue => self.state.current == Some(i),
            TrackSource::Playlist => self.state.playlists.current == Some(i),
            TrackSource::Library => self
                .state
                .now_playing()
                .is_some_and(|current| current.id == t.id),
        };
        let album = source == TrackSource::Library && self.state.detail.is_some();
        let show_artist = !album
            || self
                .state
                .detail
                .as_ref()
                .is_some_and(|a| a.artist != t.artist);
        let wide = layout.content >= 760.;
        let album_column = !album && wide;
        let number = if album {
            t.track.map_or(i + 1, |n| n as usize)
        } else {
            i + 1
        };
        let subtitle = if !album && !album_column && !t.album.is_empty() {
            format!("{}  ·  {}", t.artist, t.album)
        } else {
            t.artist.clone()
        };
        let play = t.id.clone();
        let label = format!("{} — {}", t.title, t.artist);
        let play_target = row()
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
            .pl_2()
            .pr_3()
            .cursor_pointer()
            .rounded(px(8.))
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
            .when(album || source != TrackSource::Library, |item| {
                item.child(
                    row()
                        .w(px(if album || !wide { 32. } else { 42. }))
                        .flex_shrink_0()
                        .justify_center()
                        .when(album && current, |el| {
                            el.child(symbol(Glyph::AudioLines, 18.).text_color(rgb(ACCENT)))
                        })
                        .when(!(album && current), |el| {
                            el.child(secondary(number.to_string()))
                        }),
                )
            })
            .when(!album, |item| {
                item.child(self.track_cover(tracks, i, current))
            })
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("track-title")
                            .truncate()
                            .tooltip(move |window, cx| {
                                Tooltip::new(label.clone()).build(window, cx)
                            })
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(current, |el| el.text_color(rgb(ACCENT)))
                            .child(t.title.clone()),
                    )
                    .when(show_artist, |col| col.child(secondary(subtitle).truncate())),
            )
            .when(album_column, |item| {
                item.child(
                    secondary(t.album.clone())
                        .w(px((layout.content * 0.26).min(370.)))
                        .truncate(),
                )
            })
            .child(
                secondary(duration(t.duration))
                    .flex_shrink_0()
                    .w(px(52.))
                    .text_right(),
            );

        let list = tracks.clone();
        row()
            .w_full()
            .h(px(if album { 50. } else { 62. }))
            .pr(px(if source == TrackSource::Library {
                4.
            } else {
                14.
            }))
            .flex_shrink_0()
            .rounded(px(9.))
            .gap_1()
            .when(current, |item| item.bg(rgb(TINT)))
            .hover(move |item| item.bg(rgb(if current { 0x492b34 } else { HOVER })))
            .child(play_target)
            .when(source != TrackSource::Queue, |item| {
                let enqueue = t.id.clone();
                item.child(
                    icon_button(("enqueue", i), "Add to queue", Glyph::ListPlus)
                        .text_color(rgb(MUTED))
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
                .text_color(rgb(MUTED))
                .accessibility_label(format!("Add {} to playlist", t.title))
                .disabled(self.state.playlists.saving)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.adding = Some(list[i].clone());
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
}

#[cfg(test)]
mod tests {
    use super::{Arc, RequestedRows, Track};

    #[test]
    fn prepaint_requests_once_per_row_and_retries_for_a_new_list() {
        let mut requests = RequestedRows::default();
        let tracks: Arc<[Track]> = Arc::from([Track::default(), Track::default()]);
        assert!(requests.first_request(&tracks, 0));
        assert!(!requests.first_request(&tracks.clone(), 0));
        assert!(requests.first_request(&tracks, 1));
        assert!(!requests.first_request(&tracks, 0));
        let replacement: Arc<[Track]> = Arc::from(tracks.as_ref());
        drop(tracks);
        assert!(requests.first_request(&replacement, 0));
    }
}
