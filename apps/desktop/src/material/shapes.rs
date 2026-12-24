//! The M3 shape library, reduced to the silhouettes this app draws. Each one
//! is a radius per angle, so any two of them can morph.
use super::motion::spring_step;
use gpui::{prelude::*, *};
use std::{
    f32::consts::{FRAC_PI_4, PI, TAU},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Burst,
    Cookie9,
    Pentagon,
    Pill,
    Sunny,
    Cookie4,
    Oval,
    Clover,
}

impl Shape {
    /// Distance from the centre at an angle, with the widest point near 1.
    fn radius(self, angle: f32) -> f32 {
        let wave = |lobes: f32, depth: f32| 1. - depth * (1. - (lobes * angle).cos()) / 2.;
        match self {
            Self::Burst => wave(10., 0.27),
            Self::Cookie9 => wave(9., 0.13),
            Self::Sunny => wave(8., 0.17),
            Self::Cookie4 => wave(4., 0.24),
            Self::Clover => wave(4., 0.42),
            Self::Pentagon => {
                // A smooth maximum of the five edges rounds every corner.
                let edges: f32 = (0..5)
                    .map(|edge| (angle - edge as f32 * TAU / 5. - PI / 10.).cos().max(0.))
                    .map(|cos| cos.powi(13))
                    .sum();
                0.86 * edges.powf(-1. / 13.)
            }
            Self::Oval => {
                let (sin, cos) = (angle + FRAC_PI_4).sin_cos();
                0.7 / ((0.7 * cos).powi(2) + sin.powi(2)).sqrt()
            }
            Self::Pill => {
                const CAP: f32 = 0.6;
                let (sin, cos) = (angle + FRAC_PI_4).sin_cos();
                let (sin, cos) = (sin.abs(), cos.abs());
                let side = CAP / sin.max(1e-4);
                if side * cos <= 1. - CAP {
                    side
                } else {
                    let along = (1. - CAP) * cos;
                    along + (CAP * CAP - ((1. - CAP) * sin).powi(2)).max(0.).sqrt()
                }
            }
        }
    }

    pub fn el(self, size: f32, color: Hsla) -> impl IntoElement {
        self.turned(size, color, 0.)
    }

    /// The shape on its way out of a circle, for a choice that takes hold.
    pub fn emerging(self, size: f32, color: Hsla, t: f32) -> impl IntoElement {
        silhouette(size, color, 0., move |angle| {
            1. + (self.radius(angle) - 1.) * t
        })
    }

    pub fn turned(self, size: f32, color: Hsla, turn: f32) -> impl IntoElement {
        silhouette(size, color, turn, move |angle| self.radius(angle))
    }
}

fn silhouette(
    size: f32,
    color: Hsla,
    turn: f32,
    radius: impl Fn(f32) -> f32 + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let half = f32::from(bounds.size.width) / 2.;
            let center = bounds.center();
            // Sub-pixel facets at every size these are drawn.
            let steps = (half * 2.2).clamp(72., 420.) as usize;
            let points: Vec<_> = (0..steps)
                .map(|step| {
                    let angle = step as f32 / steps as f32 * TAU;
                    let (sin, cos) = (angle + turn).sin_cos();
                    let reach = half * radius(angle);
                    center + point(px(cos * reach), px(sin * reach))
                })
                .collect();
            let mut path = PathBuilder::fill();
            path.add_polygon(&points, true);
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(size))
    .flex_shrink_0()
}

const SEQUENCE: [Shape; 7] = [
    Shape::Burst,
    Shape::Cookie9,
    Shape::Pentagon,
    Shape::Pill,
    Shape::Sunny,
    Shape::Cookie4,
    Shape::Oval,
];
const MORPH: f32 = 0.65;

/// The M3 loading indicator, for waits between 200 ms and five seconds.
/// Reduced motion leaves its first shape still beside the visible label.
pub fn loading(id: impl Into<ElementId>, size: f32, color: Hsla) -> impl IntoElement {
    let cycle = MORPH * SEQUENCE.len() as f32;
    div().size(px(size)).flex_shrink_0().with_animation(
        id,
        // The view around the indicator is drawn again with it.
        Animation::new(Duration::from_secs_f32(cycle))
            .repeat()
            .with_max_fps(30.),
        move |el, t| {
            let at = t * SEQUENCE.len() as f32;
            let index = at as usize % SEQUENCE.len();
            let step = spring_step(0.6, 200., at.fract() * MORPH);
            let (from, to) = (SEQUENCE[index], SEQUENCE[(index + 1) % SEQUENCE.len()]);
            // A quarter turn per shape, over one slow full turn per cycle.
            let turn = (index as f32 + step) * PI / 2. + t * (TAU + PI / 2.);
            el.child(silhouette(size, color, turn, move |angle| {
                let (a, b) = (from.radius(angle), to.radius(angle));
                a + (b - a) * step
            }))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{SEQUENCE, Shape};
    use std::f32::consts::TAU;

    #[test]
    fn silhouettes_stay_inside_their_bounds_and_close() {
        for shape in SEQUENCE.into_iter().chain([Shape::Clover]) {
            for step in 0..720 {
                let r = shape.radius(step as f32 / 720. * TAU);
                assert!((0.5..=1.02).contains(&r), "{shape:?} reaches {r}");
            }
            assert!((shape.radius(0.) - shape.radius(TAU)).abs() < 1e-3);
        }
    }
}
