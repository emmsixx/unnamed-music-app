//! Presentation only. Commands and focus always target the new state immediately.
use super::*;
use gpui_base::{ElementExt, Spring};
use std::{cell::Cell, rc::Rc, time::Instant};

// Material 3 Expressive spatial springs. Base takes the undamped period and
// damping ratio. GPUI's element springs take stiffness and viscous damping.
#[derive(Clone, Copy)]
pub(super) struct Motion(f32, f32);

pub(super) const FAST: Motion = Motion(800., 0.6);
pub(super) const STANDARD: Motion = Motion(380., 0.8);
const LARGE: Motion = Motion(200., 0.8);
pub(super) const EFFECTS: Motion = Motion(1600., 1.);

impl Motion {
    fn config(self) -> SpringConfig {
        SpringConfig::new(self.0, 2. * self.1 * self.0.sqrt(), 1.)
    }

    pub fn spring(self) -> Spring {
        Spring::new(Duration::from_secs_f32(
            std::f32::consts::TAU / self.0.sqrt(),
        ))
        .with_damping(self.1)
        .with_epsilon(0.004)
    }

    pub fn toward(self, target: f32) -> SpringAnimation<f32> {
        SpringAnimation::new(self.config())
            .with_epsilon(0.004)
            .to(target)
    }

    pub fn progress(self, seconds: f32) -> f32 {
        self.config()
            .step(SpringState::default(), 1., seconds)
            .position
    }
}

impl Page {
    pub(super) fn rail_index(self) -> usize {
        match self {
            Self::Library => 0,
            Self::Playlists => 1,
            Self::Queue => 2,
            Self::Discover => 3,
            Self::Requests => 4,
            Self::Settings => 5,
            Self::Diagnostics => 6,
        }
    }
}

/// Parallel destinations share the rail's vertical axis. A collection or
/// playlist chooser opens along the horizontal axis, with Back reversing it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Destination {
    pub page: Page,
    pub detail: bool,
    pub chooser: bool,
}

impl Destination {
    fn offset_from(self, previous: Self) -> (f32, f32) {
        if self.page != previous.page {
            let down = self.page.rail_index() > previous.page.rail_index();
            (0., if down { 16. } else { -16. })
        } else if self.chooser != previous.chooser {
            (if self.chooser { 32. } else { -32. }, 0.)
        } else if self.detail != previous.detail {
            (if self.detail { 32. } else { -32. }, 0.)
        } else {
            (0., 0.)
        }
    }
}

#[derive(Default)]
pub(super) struct Pane {
    last: Option<Destination>,
    arrival: Option<(Instant, (f32, f32))>,
    sleeve: Option<Sleeve>,
}

impl Pane {
    pub fn present(&mut self, to: Destination, window: &Window, cx: &App) -> Div {
        let now = Instant::now();
        let animate = window.is_visible() && !cx.reduce_motion();
        let (x, y, opacity) = self.sample(to, now, animate);
        if self.arrival.is_some() {
            window.request_animation_frame();
        }
        col()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .left(px(x))
            .top(px(y))
            .opacity(opacity)
    }

    // No outgoing view or captured snapshot. In particular, an artwork reply,
    // cursor blink or list refresh must never start another entrance.
    fn sample(&mut self, to: Destination, now: Instant, animate: bool) -> (f32, f32, f32) {
        if let Some(last) = self.last.replace(to)
            && last != to
        {
            self.arrival = Some((now, to.offset_from(last)));
            if last.page != Page::Library || to.page != Page::Library || to.chooser || last.chooser
            {
                self.sleeve = None;
            } else if let Some(sleeve) = &mut self.sleeve {
                // Back during an opening starts from the last painted pose.
                sleeve.from = sleeve.current.get();
            }
        }
        if animate && let Some((start, (x, y))) = self.arrival {
            let seconds = now.saturating_duration_since(start).as_secs_f32();
            if seconds < 0.32 {
                if let Some(sleeve) = &mut self.sleeve {
                    sleeve.remaining = (1. - LARGE.progress(seconds)).clamp(0., 1.);
                }
                let remaining = 1. - STANDARD.progress(seconds);
                return (
                    x * remaining,
                    y * remaining,
                    0.2 + 0.8 * EFFECTS.progress(seconds),
                );
            }
        }
        if self.arrival.is_some() && !to.detail {
            self.sleeve = None;
        }
        if let Some(sleeve) = &mut self.sleeve {
            sleeve.remaining = 0.;
        }
        self.arrival = None;
        (0., 0., 1.)
    }

    pub fn select_album(&mut self, id: String, origin: Bounds<Pixels>) {
        self.sleeve = Some(Sleeve {
            id,
            from: origin,
            current: Rc::new(Cell::new(origin)),
            remaining: 0.,
        });
    }

    pub fn album_cover(
        &self,
        id: &str,
        art: Div,
        width: f32,
        cache: &Entity<artwork::Covers>,
    ) -> AnyElement {
        let Some(sleeve) = self.sleeve.as_ref().filter(|s| s.id == id) else {
            return art.into_any_element();
        };
        let current = sleeve.current.clone();
        let from = sleeve.from;
        let remaining = sleeve.remaining;
        if remaining == 0. {
            return art
                .on_prepaint(move |bounds, _, _| current.set(bounds))
                .into_any_element();
        }
        // The layout always reserves the destination. Defer only the cover,
        // outside the two scroll masks, keeping the same account image cache.
        let cache = cache.clone();
        deferred(
            canvas(
                move |bounds, window, cx| {
                    let pose = sleeve_pose(from, bounds, remaining);
                    current.set(pose);
                    let mut image = art
                        .image_cache(cache)
                        .size(pose.size.width)
                        .into_any_element();
                    image.prepaint_as_root(
                        pose.origin,
                        pose.size.map(AvailableSpace::Definite),
                        window,
                        cx,
                    );
                    image
                },
                |_, mut image, window, cx| {
                    // A resize or scroll mid-flight can put either endpoint
                    // outside the pane. Never paint over navigation or playback.
                    let viewport = window.viewport_size();
                    let layout = Layout::new(viewport.width.into(), viewport.height.into());
                    let mask = ContentMask {
                        bounds: Bounds::from_corners(
                            point(px(layout.rail), px(INSET)),
                            point(
                                viewport.width - px(INSET),
                                viewport.height - px(PLAYER_HEIGHT),
                            ),
                        ),
                    };
                    window.with_content_mask(Some(mask), |window| image.paint(window, cx));
                },
            )
            .size(px(width))
            .flex_shrink_0(),
        )
        .into_any_element()
    }
}

/// Keep one identifier and measured positions, never a second image or list.
struct Sleeve {
    id: String,
    current: Rc<Cell<Bounds<Pixels>>>,
    from: Bounds<Pixels>,
    remaining: f32,
}

fn sleeve_pose(from: Bounds<Pixels>, to: Bounds<Pixels>, remaining: f32) -> Bounds<Pixels> {
    Bounds {
        origin: to.origin + (from.origin - to.origin) * remaining,
        size: to.size + (from.size - to.size).map(|delta| delta * remaining),
    }
}

#[cfg(test)]
mod tests {
    use super::{Destination, Page, Pane, sleeve_pose};
    use gpui::{Bounds, point, px, size};
    use std::time::{Duration, Instant};

    const LIBRARY: Destination = Destination {
        page: Page::Library,
        detail: false,
        chooser: false,
    };
    const ALBUM: Destination = Destination {
        detail: true,
        ..LIBRARY
    };
    const QUEUE: Destination = Destination {
        page: Page::Queue,
        ..LIBRARY
    };
    const REST: (f32, f32, f32) = (0., 0., 1.);

    #[test]
    fn content_updates_do_not_replay_navigation() {
        let mut pane = Pane::default();
        let start = Instant::now();
        assert_eq!(pane.sample(LIBRARY, start, true), REST);
        let (x, y, alpha) = pane.sample(QUEUE, start, true);
        assert!(x == 0. && y > 0. && alpha < 1.);
        let (x, next_y, next_alpha) = pane.sample(QUEUE, start + Duration::from_millis(90), true);
        assert!(x == 0. && next_y < y && next_alpha > alpha);
        let later = start + Duration::from_millis(340);
        assert_eq!(pane.sample(QUEUE, later, true), REST);
        assert!(pane.arrival.is_none());
        assert!(pane.sample(LIBRARY, later, true).1 < 0.);
        assert!(pane.sample(ALBUM, later, true).0 > 0.);
        let chooser = Destination {
            chooser: true,
            ..ALBUM
        };
        assert!(pane.sample(chooser, later, true).0 > 0.);
        assert!(pane.sample(ALBUM, later, true).0 < 0.);
    }

    #[test]
    fn back_reverses_from_the_painted_cover_and_clears_the_link() {
        let mut pane = Pane::default();
        let start = Instant::now();
        let tile = Bounds::new(point(px(940.), px(130.)), size(px(170.), px(170.)));
        let detail = Bounds::new(point(px(120.), px(96.)), size(px(340.), px(340.)));
        pane.sample(LIBRARY, start, true);
        pane.select_album("album".into(), tile);
        pane.sample(ALBUM, start, true);
        let back = start + Duration::from_millis(95);
        pane.sample(ALBUM, back, true);
        let sleeve = pane.sleeve.as_ref().unwrap();
        let midway = sleeve_pose(sleeve.from, detail, sleeve.remaining);
        assert!(midway.origin.x < tile.origin.x && midway.origin.x > detail.origin.x);
        assert_eq!(midway.size.width, midway.size.height);
        sleeve.current.set(midway);
        assert!(pane.sample(LIBRARY, back, true).0 < 0.);
        let returning = pane.sleeve.as_ref().unwrap();
        assert_eq!(returning.from, midway);
        assert_eq!(returning.remaining, 1.);
        assert_eq!(
            pane.sample(LIBRARY, back + Duration::from_millis(350), true),
            REST
        );
        assert!(pane.sleeve.is_none());
    }

    #[test]
    fn hidden_and_reduced_motion_finish_without_resuming_an_old_transition() {
        let mut pane = Pane::default();
        let now = Instant::now();
        pane.sample(LIBRARY, now, true);
        pane.sample(ALBUM, now, true);
        assert_eq!(pane.sample(ALBUM, now, false), REST);
        assert!(pane.arrival.is_none());
        assert_eq!(pane.sample(ALBUM, now, true), REST);
        assert_eq!(pane.sample(QUEUE, now, false), REST);
        assert!(pane.arrival.is_none());
    }
}
