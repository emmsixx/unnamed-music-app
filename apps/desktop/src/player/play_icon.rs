//! The two halves of the play arrow open into the stems of the pause symbol.
//! Keep the resting Material Symbols and interpolate only while changing state.
use super::*;

const SIZE: f32 = 33.;
type Vertex = (f32, f32);

// Material's 24-unit viewport. Each corner is a quadratic curve, joined to
// the next by a straight edge. Repeated points collapse the cut in the arrow.
const ARROW: [[Vertex; 12]; 2] = [
    [
        (8., 6.8),
        (8., 5.2),
        (9.5, 6.),
        (12., 7.6),
        (12., 7.6),
        (12., 7.6),
        (12., 16.4),
        (12., 16.4),
        (12., 16.4),
        (9.5, 18.),
        (8., 18.8),
        (8., 17.2),
    ],
    [
        (12., 7.6),
        (12., 7.6),
        (12., 7.6),
        (17.7, 11.15),
        (18.1, 11.4),
        (18.1, 12.),
        (18.1, 12.),
        (18.1, 12.6),
        (17.7, 12.85),
        (12., 16.4),
        (12., 16.4),
        (12., 16.4),
    ],
];
const STEM: [Vertex; 12] = [
    (6., 7.),
    (6., 5.),
    (8., 5.),
    (8., 5.),
    (10., 5.),
    (10., 7.),
    (10., 17.),
    (10., 19.),
    (8., 19.),
    (8., 19.),
    (6., 19.),
    (6., 17.),
];

pub(super) fn glyph(progress: f32) -> AnyElement {
    if progress <= 0. || progress >= 1. {
        let glyph = if progress <= 0. {
            Glyph::Play
        } else {
            Glyph::Pause
        };
        return Icon::new(glyph).with_size(px(SIZE)).into_any_element();
    }
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let scale = bounds.size.width / 24.;
            let mut path = PathBuilder::fill();
            for (index, half) in ARROW.iter().enumerate() {
                let position = |i: usize| {
                    let (x, y) = half[i];
                    let (u, v) = STEM[i];
                    bounds.origin
                        + point(
                            scale * (x + (u + 8. * index as f32 - x) * progress),
                            scale * (y + (v - y) * progress),
                        )
                };
                path.move_to(position(0));
                for corner in [0, 3, 6, 9] {
                    if corner > 0 {
                        path.line_to(position(corner));
                    }
                    path.curve_to(position(corner + 2), position(corner + 1));
                }
                path.close();
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, window.text_style().color);
            }
        },
    )
    .size(px(SIZE))
    .flex_shrink_0()
    .into_any_element()
}
