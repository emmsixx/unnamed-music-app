//! A row of theme colors. One tab stop, and arrow keys move the choice.
use super::{Accent, HOVER, Shape, Symbol, Tones, button::focus_ring, motion, tip};
use gpui::{prelude::*, *};
use gpui_base::{Radio, RadioGroup};
use std::rc::Rc;

const TARGET: f32 = 48.;
const SWATCH: f32 = 40.;

/// The chosen color changes shape and carries a check, so it doesn't rely
/// on telling two hues apart.
pub fn swatches<F: Fn(Accent, &mut Window, &mut App) + 'static>(
    label: &'static str,
    chosen: Accent,
    choose: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let s = cx.scheme();
    let dark = cx.is_dark();
    let choose = Rc::new(choose);
    let count = Accent::ALL.len();
    let items = Accent::ALL.into_iter().enumerate().map(|(index, accent)| {
        let id = ElementId::from(("accent", index));
        let on = accent == chosen;
        let focus = window
            .use_keyed_state(motion::channel(&id, "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        // Ten steps, as the spring settles on tenths.
        let turned = if on { 10. } else { 0. };
        let shape = motion::fast_spatial(motion::channel(&id, "shape"), turned, window, cx) / 10.;
        let colors = accent.palette().scheme(dark);
        let choose = choose.clone();
        Radio::new(id)
            .track_focus(&focus)
            .accessibility_label(accent.name())
            .set_position(index + 1, count)
            .checked(on)
            .on_change(move |_, _, window, cx| choose(accent, window, cx))
            .tooltip(tip(accent.name()))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(TARGET))
            .rounded_full()
            .cursor_pointer()
            .hover(|el| el.bg(s.on_surface.opacity(HOVER)))
            .child(
                div()
                    .absolute()
                    .inset(px((TARGET - SWATCH) / 2.))
                    .child(Shape::Cookie9.emerging(SWATCH, colors.primary, shape)),
            )
            .when(on, |el| {
                el.child(Symbol::Check.el(24.).text_color(colors.on_primary))
            })
            .when(focused, |el| {
                el.child(focus_ring(TARGET / 2., s.secondary).inset(px(-3.)))
            })
    });
    let items: Vec<_> = items.collect();
    RadioGroup::new("accents")
        .axis(Axis::Horizontal)
        .aria_label(label)
        .flex()
        .flex_wrap()
        .gap_1()
        .children(items)
}
