//! A notch of a mouse wheel moves a list by several lines at once. This
//! spreads the step over a few frames and adds up notches that follow each
//! other. Trackpads and touch already move smoothly and pass straight on.
use gpui::{prelude::*, *};
use gpui_component::scroll::ScrollbarHandle;
use std::{cell::RefCell, rc::Rc, time::Instant};

/// Goes before the list it moves, in the same `relative` container.
pub fn glide<H: ScrollbarHandle + Clone>(handle: &H) -> Glide<H> {
    Glide {
        handle: handle.clone(),
    }
}

pub struct Glide<H> {
    handle: H,
}

pub struct Run {
    spring: SpringState,
    target: f32,
    /// Where the last step left the list. Anything else that moves it, such
    /// as the scrollbar or the arrow keys, takes over.
    left: f32,
    stamp: Instant,
}

/// Critically damped: the list may not run past the row it stops at.
fn physics() -> SpringConfig {
    const STIFFNESS: f32 = 420.;
    SpringConfig::new(STIFFNESS, 2. * STIFFNESS.sqrt(), 1.)
}

impl Run {
    /// The next position, or nothing once the list has arrived.
    fn step(&mut self, offset: f32, now: Instant) -> Option<f32> {
        if (offset - self.left).abs() > 1. {
            return None;
        }
        let elapsed = now.saturating_duration_since(self.stamp).as_secs_f32();
        self.stamp = now;
        self.spring = physics().step(self.spring, self.target, elapsed);
        let settled =
            (self.spring.position - self.target).abs() < 0.4 && self.spring.velocity.abs() < 12.;
        self.left = if settled {
            self.target
        } else {
            self.spring.position
        };
        Some(self.left)
    }
}

type Shared = Rc<RefCell<Option<Run>>>;

impl<H: ScrollbarHandle + Clone> Element for Glide<H> {
    type RequestLayoutState = ();
    type PrepaintState = (Hitbox, Shared);

    fn id(&self) -> Option<ElementId> {
        Some("glide".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(px(0.).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let run = id.map_or_else(Shared::default, |id| {
            window.with_element_state(id, |state: Option<Shared>, _| {
                let state = state.unwrap_or_default();
                (state.clone(), state)
            })
        });
        let mut current = run.borrow_mut();
        if let Some(active) = current.as_mut() {
            let offset = self.handle.offset();
            let now = cx.background_executor().now();
            let next = active.step(offset.y.into(), now);
            let arrived = next == Some(active.target);
            if let Some(y) = next {
                self.handle.set_offset(point(offset.x, px(y)));
            }
            if next.is_none() || arrived {
                *current = None;
            } else {
                window.request_animation_frame();
            }
        }
        drop(current);
        (window.insert_hitbox(bounds, HitboxBehavior::Normal), run)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        (hitbox, run): &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        let (hitbox, run, handle) = (hitbox.clone(), run.clone(), self.handle.clone());
        let view = window.current_view();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if !phase.capture()
                || event.delta.precise()
                || cx.reduce_motion()
                || !hitbox.should_handle_scroll(window)
            {
                return;
            }
            let step = f32::from(event.delta.pixel_delta(window.line_height()).y);
            let room = f32::from(handle.content_size().height)
                - f32::from(handle.viewport_bounds().size.height);
            if step == 0. || room <= 0. {
                return;
            }
            let offset = f32::from(handle.offset().y);
            let now = cx.background_executor().now();
            let mut run = run.borrow_mut();
            let run = run.get_or_insert_with(|| Run {
                spring: SpringState {
                    position: offset,
                    velocity: 0.,
                },
                target: offset,
                left: offset,
                stamp: now,
            });
            run.target = (run.target + step).clamp(-room, 0.);
            cx.notify(view);
            cx.stop_propagation();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Run, SpringState};
    use std::time::{Duration, Instant};

    fn run(now: Instant) -> Run {
        Run {
            spring: SpringState {
                position: 0.,
                velocity: 0.,
            },
            target: -60.,
            left: 0.,
            stamp: now,
        }
    }

    #[test]
    fn a_notch_is_spread_over_frames_and_lands_exactly() {
        let start = Instant::now();
        let mut run = run(start);
        let mut offset = 0.;
        let mut frames = 0;
        while offset != run.target {
            frames += 1;
            let next = run
                .step(offset, start + Duration::from_millis(16 * frames))
                .unwrap();
            assert!(next <= offset && next >= run.target, "{offset} to {next}");
            offset = next;
        }
        assert!((8..=30).contains(&frames), "{frames} frames");
    }

    #[test]
    fn a_dragged_scrollbar_takes_over() {
        let start = Instant::now();
        let mut run = run(start);
        let moved = run.step(0., start + Duration::from_millis(16)).unwrap();
        assert!(
            run.step(moved - 400., start + Duration::from_millis(32))
                .is_none()
        );
    }
}
