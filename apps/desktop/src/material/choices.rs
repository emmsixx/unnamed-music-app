//! Controls for a setting: a switch, and one of a list of rows.
use super::{
    FADE, Symbol, Tones, Type, TypeScale, button::focus_ring, lerp, mix, motion, row, segment,
    surfaces::rounded, touch::state_layer,
};
use gpui::{prelude::*, *};
use gpui_base::{Radio, RadioGroup};
use std::rc::Rc;

const TRACK: (f32, f32) = (52., 32.);

/// The handle grows and carries a check when on, so color is not the only cue.
pub fn switch<F: Fn(bool, &mut Window, &mut App) + 'static>(
    id: &'static str,
    label: &'static str,
    on: bool,
    change: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let s = cx.scheme();
    let id = ElementId::from(id);
    let focus = window
        .use_keyed_state(motion::channel(&id, "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let focused = focus.is_focused(window) && window.last_input_was_keyboard();
    let lit = motion::fade(motion::channel(&id, "lit"), on, FADE, window, cx);
    // Ten steps, as the spring settles on tenths.
    let target = if on { 10. } else { 0. };
    let moved = motion::fast_spatial(motion::channel(&id, "moved"), target, window, cx) / 10.;
    let handle = lerp(16., 24., moved).clamp(14., 26.);
    let center = lerp(16., TRACK.0 - 16., moved);
    let radius = px(TRACK.1 / 2.);
    let ink = mix(s.on_surface, s.primary, lit);
    gpui_base::Switch::new(id)
        .checked(on)
        .track_focus(&focus)
        .accessibility_label(label)
        .on_change(move |on, _, window, cx| change(on, window, cx))
        .relative()
        .flex_shrink_0()
        .w(px(TRACK.0))
        .h(px(TRACK.1))
        .rounded_full()
        .cursor_pointer()
        .bg(mix(s.surface_container_highest, s.primary, lit))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .border_2()
                .border_color(mix(s.outline, s.primary, lit)),
        )
        .child(state_layer(ink, radius))
        .child(
            row()
                .absolute()
                .justify_center()
                .left(px(center - handle / 2.))
                .top(px((TRACK.1 - handle) / 2.))
                .size(px(handle))
                .rounded_full()
                .bg(mix(s.outline, s.on_primary, lit))
                .when(lit > 0., |el| {
                    el.child(Symbol::Check.el(16.).text_color(s.primary.opacity(lit)))
                }),
        )
        .when(focused, |el| {
            el.child(focus_ring(TRACK.1 / 2., s.secondary))
        })
}

/// Rows of which one is chosen. One tab stop, and arrow keys move the choice.
/// They sit between two rows of a segmented list.
pub fn radio_rows<F: Fn(usize, &mut Window, &mut App) + 'static>(
    id: &'static str,
    label: &'static str,
    names: Vec<SharedString>,
    chosen: Option<usize>,
    choose: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let s = cx.scheme();
    let choose = Rc::new(choose);
    let count = names.len();
    let rows: Vec<_> = names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let id = ElementId::from((id, index));
            let on = chosen == Some(index);
            let focus = window
                .use_keyed_state(motion::channel(&id, "focus"), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone();
            let focused = focus.is_focused(window) && window.last_input_was_keyboard();
            let lit = motion::fade(motion::channel(&id, "lit"), on, FADE, window, cx);
            let choose = choose.clone();
            let corners = segment(false, false, 0.);
            let dot = Radio::new(id)
                .track_focus(&focus)
                .accessibility_label(name.clone())
                .set_position(index + 1, count)
                .checked(on)
                .on_change(move |_, _, window, cx| choose(index, window, cx))
                .relative()
                .flex()
                .items_center()
                .gap_4()
                .w_full()
                .h(px(48.))
                .px_4()
                .cursor_pointer()
                .bg(mix(s.surface_container, s.secondary_container, lit))
                .text_color(mix(s.on_surface, s.on_secondary_container, lit))
                .child(state_layer(s.on_surface, corners))
                .child(
                    row().flex_shrink_0().size(px(24.)).justify_center().child(
                        row()
                            .justify_center()
                            .size(px(20.))
                            .rounded_full()
                            .border_2()
                            .border_color(mix(s.on_surface_variant, s.primary, lit))
                            .child(
                                div()
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(s.primary.opacity(lit)),
                            ),
                    ),
                )
                .child(
                    div()
                        .type_style(Type::BodyLarge)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(name),
                )
                .when(focused, |el| {
                    el.child(rounded(
                        div()
                            .absolute()
                            .inset_0()
                            .border_3()
                            .border_color(s.secondary),
                        corners,
                    ))
                });
            rounded(dot, corners)
        })
        .collect();
    RadioGroup::new(id)
        .axis(Axis::Vertical)
        .aria_label(label)
        .w_full()
        .flex()
        .flex_col()
        .gap(px(super::SEGMENT_GAP))
        .children(rows)
}
