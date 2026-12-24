//! M3 motion physics. Anything that moves uses a spatial spring, which may
//! pass its target. Color and opacity never do. When the system asks for
//! reduced motion nothing moves, but the fades stay.
use gpui::{prelude::*, *};
use gpui_base::motion::{
    Easing, MotionReveal, ReducedMotion, Spring, Transition, spring, transition,
};
use std::{
    f32::consts::TAU,
    sync::Arc,
    time::{Duration, Instant},
};

/// Hover and press.
pub const QUICK: Duration = Duration::from_millis(130);
/// Selection, banners, covers and popups.
pub const FADE: Duration = Duration::from_millis(220);
/// The player taking on the colors of the next cover.
const SLOW_FADE: Duration = Duration::from_millis(450);

/// Damping and stiffness of a published M3 spring.
#[derive(Clone, Copy)]
pub struct Physics(pub f32, pub f32);

/// Corners, widths and positions of small controls.
pub const FAST: Physics = Physics(0.6, 800.);
/// Rows, popups and the rail.
pub const DEFAULT: Physics = Physics(0.8, 380.);
/// A cover crossing the window.
pub const SLOW: Physics = Physics(0.8, 200.);

impl Physics {
    /// GPUI wants the undamped period, M3 publishes the stiffness.
    fn spring(self, epsilon: f32) -> Spring {
        Spring::new(Duration::from_secs_f32(TAU / self.1.sqrt()))
            .with_damping(self.0)
            .with_epsilon(epsilon)
    }

    /// Where a spring released at zero has got to. It ends at one.
    pub fn at(self, seconds: f32) -> f32 {
        let Self(damping, stiffness) = self;
        let natural = stiffness.sqrt();
        let damped = natural * (1. - damping * damping).max(1e-6).sqrt();
        let (sin, cos) = (damped * seconds).sin_cos();
        1. - (-damping * natural * seconds).exp() * (cos + damping * natural / damped * sin)
    }
}

/// One value needs one name within its element.
pub fn channel(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), SharedString::new_static(name))
}

/// Corners, widths and positions of small controls, in pixels.
pub fn fast_spatial(id: ElementId, target: f32, window: &mut Window, cx: &mut App) -> f32 {
    spring(id, target, FAST.spring(0.1), window, cx)
}

/// A larger surface crossing part of the window, in pixels.
pub fn default_spatial(id: ElementId, target: f32, window: &mut Window, cx: &mut App) -> f32 {
    spring(id, target, DEFAULT.spring(0.1), window, cx)
}

/// A share of one that fades in and out.
pub fn fade(id: ElementId, on: bool, over: Duration, window: &mut Window, cx: &mut App) -> f32 {
    transition(id, f32::from(on), dissolve(over), window, cx)
}

/// How far something has come that fades on its way, in or out. With reduced
/// motion it fades where it stands.
pub fn stand(moved: f32, cx: &App) -> f32 {
    if cx.reduce_motion() { 1. } else { moved }
}

/// The color of one record giving way to the next, normalized.
pub fn slow_effects(id: ElementId, target: f32, window: &mut Window, cx: &mut App) -> f32 {
    transition(id, target, dissolve(SLOW_FADE), window, cx)
}

fn dissolve(over: Duration) -> Transition {
    Transition::new(over)
        .ease(soft)
        .reduced_motion(ReducedMotion::Continue)
}

/// Draws something for how far a state has faded in, where there is no window
/// at hand to ask.
pub fn fading<E: IntoElement>(
    id: impl Into<ElementId>,
    on: bool,
    draw: impl FnOnce(f32) -> E + 'static,
) -> Fading {
    Fading {
        id: id.into(),
        on,
        draw: Box::new(move |shown| draw(shown).into_any_element()),
    }
}

#[derive(IntoElement)]
pub struct Fading {
    id: ElementId,
    on: bool,
    draw: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl RenderOnce for Fading {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = fade(self.id, self.on, FADE, window, cx);
        (self.draw)(shown)
    }
}

/// Opens up room for something that comes and goes, and closes it again. The
/// caller keeps passing the content while it leaves. `gap` is the space its
/// column would otherwise still put after it.
pub fn reveal(id: &'static str, on: bool, gap: f32, content: impl IntoElement) -> Reveal {
    Reveal {
        id,
        on,
        gap,
        content: content.into_any_element(),
    }
}

#[derive(IntoElement)]
pub struct Reveal {
    id: &'static str,
    on: bool,
    gap: f32,
    content: AnyElement,
}

impl Reveal {
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }
}

impl RenderOnce for Reveal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::from(self.id);
        let shown = fade(channel(&id, "shown"), self.on, FADE, window, cx);
        let room = if cx.reduce_motion() {
            f32::from(self.on)
        } else {
            shown
        };
        div()
            .w_full()
            .flex_shrink_0()
            .mb(px(-self.gap * (1. - room)))
            .when(room > 0., |el| {
                el.child(MotionReveal::new(
                    channel(&id, "room"),
                    room,
                    div()
                        .w_full()
                        .opacity(shown)
                        .child(self.content)
                        .into_any_element(),
                ))
            })
    }
}

/// Eases both ends, so a fade is seen for as long as it lasts.
pub fn soft(t: f32) -> f32 {
    Easing::cubic_bezier(0.4, 0., 0.2, 1.).map_or(t, |curve| curve.sample(t.clamp(0., 1.)))
}

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Something that happened once: a page opened, a cover finished loading.
/// Everything that arrives with it can work out its own place from the time
/// that has passed, so rows scrolled in later are already at rest.
#[derive(Clone, Copy, Default)]
pub struct Moment(Option<Instant>);

impl Moment {
    /// The longest a page takes to come to rest, the last row included.
    const SETTLED: f32 = 1.1;

    pub fn now(cx: &App) -> Self {
        Self(Some(cx.background_executor().now()))
    }

    /// It is about to happen.
    pub fn after(seconds: f32, cx: &App) -> Self {
        let now = cx.background_executor().now();
        Self(Some(now + Duration::from_secs_f32(seconds)))
    }

    fn seconds(self, cx: &App) -> f32 {
        self.0.map_or(f32::MAX, |start| {
            let now = cx.background_executor().now();
            now.saturating_duration_since(start).as_secs_f32()
        })
    }

    /// Whether the view still has to ask for frames.
    pub fn running(self, cx: &App) -> bool {
        self.seconds(cx) < Self::SETTLED
    }

    /// Progress of a movement that starts `delay` seconds in.
    pub fn travel(self, delay: f32, physics: Physics, cx: &App) -> f32 {
        if cx.reduce_motion() {
            1.
        } else {
            travelled(self.seconds(cx) - delay, physics)
        }
    }

    /// Progress of a fade that starts `delay` seconds in. With reduced motion
    /// nothing arrives in turn, so everything fades at once.
    pub fn fade(self, delay: f32, cx: &App) -> f32 {
        let delay = if cx.reduce_motion() { 0. } else { delay };
        soft((self.seconds(cx) - delay).max(0.) / FADE.as_secs_f32())
    }
}

fn travelled(seconds: f32, physics: Physics) -> f32 {
    if seconds <= 0. {
        0.
    } else if seconds > Moment::SETTLED {
        1.
    } else {
        physics.at(seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT, FAST, Moment, Physics, SLOW, soft, travelled};

    #[test]
    fn springs_start_at_rest_overshoot_and_settle() {
        assert!(Physics(0.6, 200.).at(0.).abs() < 1e-6);
        assert!(Physics(0.6, 200.).at(0.28) > 1.);
        for spring in [FAST, DEFAULT, SLOW] {
            // A page must be at rest before it stops asking for frames, even
            // the row that starts last.
            assert!((spring.at(Moment::SETTLED - 0.42) - 1.).abs() < 0.002);
        }
    }

    #[test]
    fn a_movement_waits_for_its_turn_and_ends_exactly() {
        assert_eq!(travelled(-0.1, DEFAULT), 0.);
        assert!(travelled(0.06, DEFAULT) < 0.6);
        assert_eq!(travelled(f32::MAX, DEFAULT), 1.);
    }

    #[test]
    fn a_fade_is_spread_over_its_whole_duration() {
        assert_eq!((soft(0.), soft(1.), soft(f32::MAX)), (0., 1., 1.));
        // The curve this replaced had covered four fifths by now.
        assert!(soft(0.1) < 0.1);
        assert!(soft(0.5) > 0.5 && soft(0.5) < 0.9);
    }
}
