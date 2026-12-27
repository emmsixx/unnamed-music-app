//! The M3 slider: a track split by a handle, with a gap on both sides. The
//! seek bar uses the wavy form for the part that has been played.
use super::{
    Type, TypeScale,
    button::focus_ring,
    motion::{self, Moment, QUICK, soft},
};
use gpui::{prelude::*, *};
use gpui_base::{LogicalStyledExt, Slider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_component::slider::SliderState;
use std::{f32::consts::PI, time::Duration};

/// Pointer target beyond both ends of the track. The indicator's measured
/// bounds stay unchanged, so dragging and keyboard steps keep their precision.
pub const END_PAD: f32 = 8.;
const HANDLE: f32 = 4.;
const GAP: f32 = 6.;

#[derive(Clone, Copy)]
pub struct Look {
    pub active: Hsla,
    pub inactive: Hsla,
    pub focus: Hsla,
    pub track: f32,
    pub handle: f32,
    /// Zero draws a plain track.
    pub wave: f32,
    /// The wave travels toward the handle.
    pub flowing: bool,
    pub bubble: Option<Bubble>,
}

/// The value above the handle, shown while the listener holds it.
#[derive(Clone, Copy)]
pub struct Bubble {
    pub unit: &'static str,
    pub container: Hsla,
    pub content: Hsla,
}

/// GPUI owns keyboard, touch, dragging and accessibility. The handle and both
/// halves of the track share the same measured bounds. A `focus` lets a popup
/// open with the keyboard already on its slider.
pub fn slider(
    state: &Entity<SliderState>,
    label: &'static str,
    look: Look,
    focus: Option<FocusHandle>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let key = ElementId::from(("range", state.entity_id()));
    let focus = focus.unwrap_or_else(|| {
        window
            .use_keyed_state(motion::channel(&key, "focus"), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone()
    });
    let held = window.use_keyed_state(motion::channel(&key, "held"), cx, |_, _| false);
    let focused = focus.is_focused(window) && window.last_input_was_keyboard();
    // The handle narrows while it has the pointer or the keyboard.
    let slim = !disabled && (focused || *held.read(cx));
    let handle = motion::fast_spatial(
        motion::channel(&key, "handle"),
        if slim { HANDLE / 2. } else { HANDLE },
        window,
        cx,
    )
    .clamp(1., HANDLE + 1.);
    let fraction = state.read(cx).percentage().end;
    let fraction = settle(&key, fraction, *held.read(cx), window, cx);
    let raised = motion::fade(motion::channel(&key, "bubble"), slim, QUICK, window, cx);
    let clear = px(HANDLE / 2. + GAP);
    let radius = px(look.track / 2.);
    let split = px((look.track / 2.).min(2.));
    let played = if look.wave > 0. {
        let (lift, track, ink) = (look.wave, look.track, look.active);
        if look.flowing {
            div()
                .size_full()
                .with_animation(
                    motion::channel(&key, "flow"),
                    Animation::new(Duration::from_millis(1800))
                        .repeat()
                        .with_max_fps(20.),
                    move |el, t| el.child(wave(lift, track, ink, t)),
                )
                .into_any_element()
        } else {
            wave(lift, track, ink, 0.).into_any_element()
        }
    } else {
        div()
            .size_full()
            .rounded_l(radius)
            .rounded_r(split)
            .bg(look.active)
            .into_any_element()
    };
    let rail = SliderIndicator::new(state)
        .relative()
        .w_full()
        .h(px(look.track))
        .when(disabled, |rail| {
            rail.child(div().size_full().rounded(radius).bg(look.inactive))
        })
        .when(!disabled, |rail| {
            rail.child(
                div()
                    .absolute()
                    .h_full()
                    .inset_s(px(0.), cx)
                    .w(relative(fraction))
                    .pe(clear, cx)
                    .child(played),
            )
            .child(
                div()
                    .absolute()
                    .h_full()
                    .inset_s(relative(fraction), cx)
                    .w(relative(1. - fraction))
                    .ps(clear, cx)
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_end()
                            .overflow_hidden()
                            .rounded_l(split)
                            .rounded_r(radius)
                            .bg(look.inactive)
                            .child(
                                div()
                                    .size(px(4.))
                                    .mr(px((look.track - 4.) / 2.))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(look.active),
                            ),
                    ),
            )
            .child(
                SliderThumb::new(state)
                    .inset_s(relative(fraction), cx)
                    .ms(px(-10.), cx)
                    .absolute()
                    .top(px((look.track - look.handle) / 2.))
                    .w(px(20.))
                    .h(px(look.handle))
                    .flex()
                    .justify_center()
                    .items_center()
                    .cursor_pointer()
                    .when_some(look.bubble.filter(|_| raised > 0.), |thumb, bubble| {
                        let value = state.read(cx).value().end().round();
                        let lift = look.handle + 4. - 6. * (1. - raised);
                        thumb.child(value_bubble(bubble, value, lift).opacity(raised))
                    })
                    .child(
                        div()
                            .relative()
                            .w(px(handle))
                            .h_full()
                            .rounded_full()
                            .bg(look.active)
                            .when(focused, |el| el.child(focus_ring(HANDLE / 2., look.focus))),
                    ),
            )
        });
    let down = held.clone();
    let up = held.clone();
    let out = held;
    let set = |held: &Entity<bool>, on: bool, cx: &mut App| {
        if *held.read(cx) != on {
            held.update(cx, |state, cx| {
                *state = on;
                cx.notify();
            });
        }
    };
    div()
        .key_context(crate::shortcuts::IDLE)
        .w_full()
        .capture_any_mouse_down(move |event, _, cx| {
            set(&down, event.button == MouseButton::Left, cx);
        })
        .capture_any_mouse_up(move |_, _, cx| set(&up, false, cx))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| set(&out, false, cx))
        .child(
            Slider::new(state)
                .accessibility_label(label)
                .disabled(disabled)
                .when(!disabled || focus.is_focused(window), |el| {
                    el.track_focus(&focus.tab_stop(!disabled))
                })
                .w_full()
                .flex()
                .items_center()
                .child(
                    SliderTrack::new(state)
                        .disabled(disabled)
                        .flex()
                        .items_center()
                        .px(px(END_PAD))
                        .w_full()
                        .h(px(look.handle.max(24.)))
                        .when(!disabled, |el| el.cursor_pointer())
                        .child(rail),
                ),
        )
}

struct Slide {
    value: f32,
    /// The distance left over from the last jump.
    behind: f32,
    at: Moment,
}

/// The handle crosses the track when something else moves the value: a
/// preset, the mute button, the next song. It follows the pointer and the
/// clock directly.
fn settle(key: &ElementId, value: f32, held: bool, window: &mut Window, cx: &mut App) -> f32 {
    const JUMP: f32 = 0.012;
    let slide = window.use_keyed_state(motion::channel(key, "slide"), cx, |_, _| Slide {
        value,
        behind: 0.,
        at: Moment::default(),
    });
    let still = cx.reduce_motion() || held;
    let shown = slide.update(cx, |slide, cx| {
        let left = |slide: &Slide| slide.behind * (1. - slide.at.fade(0., cx));
        if still {
            slide.behind = 0.;
        } else if (value - slide.value).abs() > JUMP {
            slide.behind = slide.value + left(slide) - value;
            slide.at = Moment::now(cx);
        }
        slide.value = value;
        value + left(slide)
    });
    if (shown - value).abs() > 1e-4 {
        window.request_animation_frame();
    }
    shown.clamp(0., 1.)
}

fn value_bubble(look: Bubble, value: f32, lift: f32) -> Div {
    const WIDTH: f32 = 52.;
    div()
        .absolute()
        .bottom(px(lift))
        .left(px((20. - WIDTH) / 2.))
        .w(px(WIDTH))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(look.container)
        .text_color(look.content)
        .type_style(Type::LabelLarge)
        .tabular()
        .child(format!("{value}{}", look.unit))
}

const WAVELENGTH: f32 = 40.;

/// `phase` counts whole waves, so a repeating animation has no seam.
fn wave(amplitude: f32, thickness: f32, color: Hsla, phase: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            if width <= thickness {
                return;
            }
            let inset = thickness / 2.;
            let length = width - thickness;
            let at = |x: f32| {
                // It swells from the still end of the track.
                let swell = soft(x / WAVELENGTH);
                let lift = amplitude * swell * ((x / WAVELENGTH - phase) * 2. * PI).sin();
                point(
                    bounds.left() + px(inset + x),
                    bounds.top() + bounds.size.height / 2. - px(lift),
                )
            };
            let steps = (length / 2.).ceil().max(1.) as usize;
            let mut path =
                PathBuilder::stroke(px(thickness)).with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: thickness,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
            path.move_to(at(0.));
            for step in 1..=steps {
                path.line_to(at(length * step as f32 / steps as f32));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size_full()
}
