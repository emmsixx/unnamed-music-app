//! The M3 state layer: a tint while the pointer is over a control and a
//! ripple from the point where it is pressed.
use super::{
    color::{HOVER, PRESSED},
    motion::{self, QUICK, soft},
};
use gpui::{prelude::*, *};
use std::{
    cell::{Cell, RefCell},
    f32::consts::TAU,
    rc::Rc,
    time::Instant,
};

const GROW: f32 = 0.42;
/// A quick click still shows its ripple for this long.
const HOLD: f32 = 0.2;
const LIFT: f32 = 0.3;

thread_local! {
    /// The innermost control under a press takes it, so a button in a row
    /// doesn't also set off the row.
    static TAKEN: Cell<bool> = const { Cell::new(false) };
}

/// Sits behind the content of a `relative` container and fills it.
pub fn state_layer(ink: Hsla, corners: impl Into<Corners<Pixels>>) -> StateLayer {
    StateLayer {
        ink,
        corners: corners.into(),
        outset: px(0.),
        area: None,
    }
}

pub struct StateLayer {
    ink: Hsla,
    corners: Corners<Pixels>,
    outset: Pixels,
    area: Option<Bounds<Pixels>>,
}

impl StateLayer {
    /// Reach over the border of the container.
    pub fn outset(mut self, width: f32) -> Self {
        self.outset = px(width);
        self
    }

    /// React to the whole container but only tint this part of it.
    pub fn area(mut self, area: Bounds<Pixels>) -> Self {
        self.area = Some(area);
        self
    }
}

#[derive(Default)]
struct Touch {
    over: bool,
    from: f32,
    since: Option<Instant>,
    press: Option<Press>,
}

struct Press {
    /// From the top left of the tinted area.
    at: Point<Pixels>,
    since: Instant,
    lifted: Option<f32>,
}

impl Touch {
    fn tint(&self, now: Instant) -> f32 {
        let to = f32::from(self.over);
        let t = self.since.map_or(1., |since| {
            soft((now - since).as_secs_f32() / QUICK.as_secs_f32())
        });
        motion::lerp(self.from, to, t)
    }

    fn aim(&mut self, over: bool, now: Instant) {
        if self.over != over {
            self.from = self.tint(now);
            self.over = over;
            self.since = Some(now);
        }
    }

    fn moving(&self, now: Instant) -> bool {
        self.press.is_some() || self.since.is_some_and(|since| now - since < QUICK)
    }
}

impl Press {
    /// How far the ripple has spread and how strong it is.
    fn at(&self, now: Instant) -> (f32, f32) {
        let age = (now - self.since).as_secs_f32();
        let left = self.lifted.map_or(1., |lifted| {
            1. - soft((age - lifted.max(HOLD)).max(0.) / LIFT)
        });
        let spread = 1. - (1. - (age / GROW).min(1.)).powi(3);
        (spread, left * (age / 0.05).min(1.))
    }
}

/// How far the edge of a rounded box is from a point inside it.
fn edge(
    size: Size<f32>,
    corners: &Corners<Pixels>,
    from: Point<f32>,
    (sin, cos): (f32, f32),
) -> f32 {
    let along = |at: f32, length: f32, step: f32| {
        if step > 1e-6 {
            (length - at) / step
        } else if step < -1e-6 {
            -at / step
        } else {
            f32::MAX
        }
    };
    let reach = along(from.x, size.width, cos).min(along(from.y, size.height, sin));
    let (x, y) = (from.x + cos * reach, from.y + sin * reach);
    let (left, top) = (x < size.width / 2., y < size.height / 2.);
    let radius = f32::from(match (left, top) {
        (true, true) => corners.top_left,
        (false, true) => corners.top_right,
        (false, false) => corners.bottom_right,
        (true, false) => corners.bottom_left,
    })
    .min(size.width / 2.)
    .min(size.height / 2.);
    let center = point(
        if left { radius } else { size.width - radius },
        if top { radius } else { size.height - radius },
    );
    let inside_x = if left { x < center.x } else { x > center.x };
    let inside_y = if top { y < center.y } else { y > center.y };
    if !inside_x || !inside_y {
        return reach;
    }
    let (dx, dy) = (from.x - center.x, from.y - center.y);
    let half = dx * cos + dy * sin;
    let rest = half * half - (dx * dx + dy * dy - radius * radius);
    (-half + rest.max(0.).sqrt()).clamp(0., reach)
}

impl Element for StateLayer {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some("state-layer".into())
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
            inset: Edges::all((-self.outset).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Hitbox {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(id) = id else { return };
        let touch = window.with_element_state(id, |state: Option<Rc<RefCell<Touch>>>, _| {
            let state = state.unwrap_or_default();
            (state.clone(), state)
        });
        let area = self.area.map_or(bounds, |area| area + bounds.origin);
        let now = cx.background_executor().now();
        {
            let mut touch = touch.borrow_mut();
            touch.aim(hitbox.is_hovered(window), now);
            let tint = touch.tint(now) * HOVER;
            if tint > 0.001 {
                window.paint_quad(fill(area, self.ink.opacity(tint)).corner_radii(self.corners));
            }
            if let Some(press) = &touch.press {
                let (spread, strength) = press.at(now);
                self.ripple(area, press.at, spread, strength, window, cx);
                if strength <= 0. && press.lifted.is_some() {
                    touch.press = None;
                }
            }
            if touch.moving(now) {
                window.request_animation_frame();
            }
        }
        listen(touch, hitbox, area.origin, window);
    }
}

impl StateLayer {
    fn ripple(
        &self,
        area: Bounds<Pixels>,
        at: Point<Pixels>,
        spread: f32,
        strength: f32,
        window: &mut Window,
        cx: &App,
    ) {
        let ink = self.ink.opacity(PRESSED * strength);
        let size = area.size.map(f32::from);
        let at = point(
            f32::from(at.x).clamp(0., size.width),
            f32::from(at.y).clamp(0., size.height),
        );
        let far = (at.x.max(size.width - at.x)).hypot(at.y.max(size.height - at.y));
        let reach = motion::lerp(far * 0.15, far + 1., spread);
        if cx.reduce_motion() || reach >= far {
            window.paint_quad(fill(area, ink).corner_radii(self.corners));
            return;
        }
        const STEPS: usize = 96;
        let points: Vec<_> = (0..STEPS)
            .map(|step| {
                let turn = (step as f32 / STEPS as f32 * TAU).sin_cos();
                let length = edge(size, &self.corners, at, turn).min(reach);
                area.origin + point(px(at.x + turn.1 * length), px(at.y + turn.0 * length))
            })
            .collect();
        let mut path = PathBuilder::fill();
        path.add_polygon(&points, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    }
}

fn listen(touch: Rc<RefCell<Touch>>, hitbox: &Hitbox, origin: Point<Pixels>, window: &mut Window) {
    let view = window.current_view();
    let (state, target) = (touch.clone(), hitbox.clone());
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() && target.is_hovered(window) != state.borrow().over {
            cx.notify(view);
        }
    });
    let (state, target) = (touch.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase.capture() {
            TAKEN.set(false);
        } else if event.button == MouseButton::Left
            && target.is_hovered(window)
            && !TAKEN.replace(true)
        {
            state.borrow_mut().press = Some(Press {
                at: event.position - origin,
                since: cx.background_executor().now(),
                lifted: None,
            });
            cx.notify(view);
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase.capture()
            && let Some(press) = &mut touch.borrow_mut().press
            && press.lifted.is_none()
        {
            let now = cx.background_executor().now();
            press.lifted = Some((now - press.since).as_secs_f32());
            cx.notify(view);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Corners, HOLD, LIFT, Press, TAU, edge, point, px, size};
    use std::time::{Duration, Instant};

    #[test]
    fn a_ripple_never_leaves_its_rounded_container() {
        let (width, height, radius) = (120., 40., 20.);
        let corners = Corners::all(px(radius));
        for from in [point(3., 20.), point(60., 20.), point(100., 38.)] {
            for step in 0..360 {
                let turn = (step as f32 / 360. * TAU).sin_cos();
                let length = edge(size(width, height), &corners, from, turn);
                let (x, y) = (from.x + turn.1 * length, from.y + turn.0 * length);
                // Distance from the pill's own spine.
                let spine = x.clamp(radius, width - radius);
                let off = (x - spine).hypot(y - height / 2.);
                assert!(off <= radius + 0.01, "{off} at {step} from {from:?}");
                assert!(off >= radius - 0.01, "{off} at {step} from {from:?}");
            }
        }
    }

    #[test]
    fn a_quick_click_still_shows_its_ripple() {
        let since = Instant::now();
        let press = Press {
            at: point(px(0.), px(0.)),
            since,
            lifted: Some(0.02),
        };
        let at = |seconds: f32| press.at(since + Duration::from_secs_f32(seconds));
        assert_eq!(at(HOLD - 0.01).1, 1.);
        assert!(at(HOLD + LIFT / 2.).1 < 1.);
        assert!(at(HOLD + LIFT + 0.01).1 <= 0.);
        assert!(at(0.1).0 < at(0.2).0);
    }
}
