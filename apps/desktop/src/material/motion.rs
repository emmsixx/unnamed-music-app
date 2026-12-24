//! M3 motion physics. Spatial springs may pass their target, effects never
//! do. GPUI drops the movement when the system asks for reduced motion.
use gpui::{App, ElementId, SharedString, Window};
use gpui_base::motion::{Spring, spring};
use std::{f32::consts::TAU, sync::Arc, time::Duration};

/// GPUI wants the undamped period, M3 publishes the stiffness.
fn physics(damping: f32, stiffness: f32, epsilon: f32) -> Spring {
    Spring::new(Duration::from_secs_f32(TAU / stiffness.sqrt()))
        .with_damping(damping)
        .with_epsilon(epsilon)
}

/// One value needs one name within its element.
pub fn channel(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), SharedString::new_static(name))
}

/// Corners, widths and positions of small controls, in pixels.
pub fn fast_spatial(id: ElementId, target: f32, window: &mut Window, cx: &mut App) -> f32 {
    spring(id, target, physics(0.6, 800., 0.1), window, cx)
}

/// A larger surface crossing part of the window.
pub fn default_spatial(id: ElementId, target: f32, window: &mut Window, cx: &mut App) -> f32 {
    spring(id, target, physics(0.8, 380., 0.1), window, cx)
}

/// Colour and opacity, normalized.
pub fn slow_effects(id: ElementId, target: f32, window: &mut Window, cx: &mut App) -> f32 {
    spring(id, target, physics(1., 80., 0.004), window, cx)
}

/// The emphasized-decelerate curve for content that enters the screen.
pub fn decelerate(t: f32) -> f32 {
    let curve = gpui_base::motion::Easing::cubic_bezier(0.05, 0.7, 0.1, 1.);
    curve.map_or(t, |curve| curve.sample(t))
}

/// Closed form of a spring's step response, for looping shape morphs that
/// have no retained state.
pub fn spring_step(damping: f32, stiffness: f32, seconds: f32) -> f32 {
    let natural = stiffness.sqrt();
    let damped = natural * (1. - damping * damping).max(1e-6).sqrt();
    let (sin, cos) = (damped * seconds).sin_cos();
    1. - (-damping * natural * seconds).exp() * (cos + damping * natural / damped * sin)
}

#[cfg(test)]
mod tests {
    use super::spring_step;

    #[test]
    fn a_step_starts_at_rest_overshoots_and_settles() {
        assert!(spring_step(0.6, 200., 0.).abs() < 1e-6);
        assert!(spring_step(0.6, 200., 0.28) > 1.);
        assert!((spring_step(0.6, 200., 1.) - 1.).abs() < 0.002);
    }
}
