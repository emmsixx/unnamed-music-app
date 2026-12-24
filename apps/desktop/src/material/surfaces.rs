//! Containers around content: fields, banners, dialogs, tooltips, empty
//! states and the shared card and list shapes.
use super::{
    Button, Emphasis, Shape, Symbol, Tones, Type, TypeScale,
    color::{HOVER, Scheme, layer},
    motion,
};
use gpui::{prelude::*, *};
use gpui_component::{
    WindowExt,
    dialog::DialogEntrance,
    input::{Input, InputState},
    tooltip::Tooltip,
};
use std::{rc::Rc, time::Duration};

pub fn row() -> Div {
    div().flex().items_center()
}

pub fn col() -> Div {
    div().flex().flex_col()
}

/// Supporting text beside or below a title.
pub fn supporting(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .type_style(Type::BodyMedium)
        .text_color(cx.scheme().on_surface_variant)
        .child(text.into())
}

/// Plain tooltip.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let s = cx.scheme();
        Tooltip::new(text.clone())
            .type_style(Type::BodySmall)
            .bg(s.inverse_surface)
            .text_color(s.inverse_on_surface)
            .border_0()
            .shadow_none()
            .rounded(px(4.))
            .px_2()
            .py_1()
            .max_w(px(320.))
            .build(window, cx)
    }
}

/// Corner radii of one item in a segmented list.
pub fn segment_corners<E: Styled>(el: E, first: bool, last: bool) -> E {
    const INNER: f32 = 4.;
    const OUTER: f32 = 16.;
    el.rounded_t(px(if first { OUTER } else { INNER }))
        .rounded_b(px(if last { OUTER } else { INNER }))
}

/// Space between the items of a segmented list.
pub const SEGMENT_GAP: f32 = 2.;

/// Failures stay beside the content they belong to until they are resolved.
pub fn banner(message: impl Into<SharedString>, cx: &App) -> Div {
    let s = cx.scheme();
    row()
        .w_full()
        .flex_shrink_0()
        .min_h(px(56.))
        .gap_3()
        .pl_4()
        .pr_2()
        .py_2()
        .rounded(px(16.))
        .bg(s.error_container)
        .text_color(s.on_error_container)
        .child(Symbol::Error.el(24.).text_color(s.on_error_container))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .type_style(Type::BodyMedium)
                .whitespace_normal()
                .child(message.into()),
        )
}

/// The banner's own action, readable on the error container.
pub fn banner_action(id: &'static str, label: &'static str, cx: &App) -> Button {
    let s = cx.scheme();
    Button::new(id, Emphasis::Plain, label).colors(on_container(s.on_error_container))
}

/// Transparent controls that take the content color of their container.
pub fn on_container(content: Hsla) -> super::Colors {
    super::Colors {
        container: content.opacity(0.),
        content,
        selected_container: content.opacity(0.),
        selected_content: content,
    }
}

pub fn empty(icon: Symbol, title: &'static str, detail: &'static str, cx: &App) -> Div {
    let s = cx.scheme();
    col()
        .w_full()
        .flex_1()
        .min_h_0()
        .justify_center()
        .items_center()
        .text_center()
        .gap_2()
        .pb_6()
        .child(
            row()
                .relative()
                .justify_center()
                .size(px(120.))
                .mb_4()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(Shape::Cookie9.el(120., s.secondary_container)),
                )
                .child(icon.el(48.).text_color(s.on_secondary_container)),
        )
        .child(div().type_style(Type::TitleLarge).child(title))
        .child(supporting(detail, cx).max_w(px(420.)))
}

/// The label a wait needs while its shape morphs.
pub fn waiting(id: &'static str, label: impl Into<SharedString>, cx: &App) -> Div {
    let s = cx.scheme();
    col()
        .w_full()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap_4()
        .pb_6()
        .child(super::loading(id, 48., s.primary))
        .child(supporting(label, cx))
}

fn input_text(input: Input, cx: &App) -> Input {
    input
        .appearance(false)
        .p_0()
        .type_style(Type::BodyLarge)
        .text_color(cx.scheme().on_surface)
}

/// Filled text field with its label always visible above the entered text.
pub fn text_field(
    state: &Entity<InputState>,
    label: &'static str,
    secure: bool,
    disabled: bool,
    window: &Window,
    cx: &App,
) -> Div {
    let s = cx.scheme();
    let focused = state.focus_handle(cx).is_focused(window) && !disabled;
    let container = s.surface_container_highest;
    let target = state.clone();
    let reveal = secure.then(|| {
        let masked = state.read(cx).presentation().is_masked();
        let state = state.clone();
        Button::icon_only(
            ("reveal", state.entity_id()),
            if masked { Symbol::Show } else { Symbol::Hide },
            if masked { "Show" } else { "Hide" },
        )
        .accessibility_label(format!("{} {label}", if masked { "Show" } else { "Hide" }))
        .disabled(disabled)
        .on_click(move |_, window, cx| {
            state.update(cx, |state, cx| state.set_masked(!masked, window, cx));
        })
    });
    row()
        .relative()
        .w_full()
        .h(px(56.))
        .pl_4()
        .pr(px(if secure { 8. } else { 16. }))
        .gap_2()
        .rounded(px(16.))
        .bg(container)
        .cursor_text()
        .when(disabled, |el| el.opacity(0.6))
        .when(!disabled, |el| {
            el.hover(|el| el.bg(layer(container, s.on_surface, HOVER)))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let focus = target.focus_handle(cx);
                    if !focus.is_focused(window) {
                        focus.focus(window, cx);
                    }
                })
        })
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .type_style(Type::BodySmall)
                        .text_color(if focused {
                            s.primary
                        } else {
                            s.on_surface_variant
                        })
                        .child(label),
                )
                .child(
                    input_text(Input::new(state), cx)
                        .aria_label(label)
                        .disabled(disabled)
                        .h(px(24.)),
                ),
        )
        .children(reveal)
        .when(focused, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(16.))
                    .border_2()
                    .border_color(s.primary),
            )
        })
}

/// The M3 search bar, with the submit action as its leading icon.
pub fn search_field(
    state: &Entity<InputState>,
    label: &'static str,
    leading: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Div {
    let s = cx.scheme();
    let focused = state.focus_handle(cx).is_focused(window);
    let container = s.surface_container_high;
    let target = state.clone();
    let filled = !state.read(cx).value().is_empty();
    let clear = filled.then(|| {
        let state = state.clone();
        Button::icon_only(("clear", state.entity_id()), Symbol::Close, "Clear")
            // The field itself is the only stop, as clearing is one key away.
            .tab_index(-1)
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| {
                    state.clean(window, cx);
                    state.focus(window, cx);
                });
            })
    });
    row()
        .relative()
        .h(px(56.))
        .pl_2()
        .pr(px(if filled { 8. } else { 16. }))
        .gap_1()
        .rounded_full()
        .bg(container)
        .cursor_text()
        .hover(|el| el.bg(layer(container, s.on_surface, HOVER)))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let focus = target.focus_handle(cx);
            if !focus.is_focused(window) {
                focus.focus(window, cx);
            }
        })
        .child(leading)
        .child(
            input_text(Input::new(state), cx)
                .aria_label(label)
                .flex_1()
                .min_w_0()
                .h(px(40.)),
        )
        .children(clear)
        .when(focused && window.last_input_was_keyboard(), |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .border_2()
                    .border_color(s.primary),
            )
        })
}

pub struct Confirm {
    pub title: SharedString,
    pub detail: SharedString,
    pub action: &'static str,
}

/// Basic dialog. The host keeps Escape, the focus trap and the scrim. Only
/// the confirming button or Enter runs the action.
pub fn confirm(
    text: Confirm,
    accept: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let accept = Rc::new(accept);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let accept = accept.clone();
        let s = cx.scheme();
        // The host only names itself from a title in its own type style.
        let body = col()
            .id("dialog-text")
            .role(Role::Group)
            .aria_label(text.title.clone())
            .aria_description(text.detail.clone())
            .gap_4()
            .child(
                div()
                    .type_style(Type::HeadlineSmall)
                    .child(text.title.clone()),
            )
            .child(supporting(text.detail.clone(), cx));
        let buttons = row()
            .w_full()
            .justify_end()
            .gap_2()
            .child(
                Button::new("dialog-cancel", Emphasis::Plain, "Cancel").on_click(
                    |_, window, cx| {
                        window.dispatch_action(Box::new(gpui_base::actions::Cancel), cx)
                    },
                ),
            )
            .child(
                Button::new("dialog-accept", Emphasis::Plain, text.action).on_click(
                    |_, window, cx| {
                        let action = gpui_base::actions::Confirm { secondary: false };
                        window.dispatch_action(Box::new(action), cx)
                    },
                ),
            );
        dialog
            .child(body)
            .footer(buttons)
            .centered()
            .width(px(400.))
            .entrance(DialogEntrance::FadeSlide)
            .on_ok(move |_, window, cx| {
                accept(window, cx);
                true
            })
            .bg(s.surface_container_high)
            .text_color(s.on_surface)
            .border_0()
            .rounded(px(28.))
            .p_6()
    });
}

/// Which way the reader moves through the app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Travel {
    /// Between top-level destinations.
    Across,
    Forward,
    Back,
}

/// Content enters with a short fade. Going deeper or back also slides.
pub fn enter(content: Div, serial: usize, travel: Travel) -> impl IntoElement {
    let slide = match travel {
        Travel::Across => 0.,
        Travel::Forward => 30.,
        Travel::Back => -30.,
    };
    content.with_animation(
        ("page", serial),
        Animation::new(Duration::from_millis(280)).with_easing(motion::decelerate),
        move |el, t| {
            el.opacity(0.2 + 0.8 * t.clamp(0., 1.))
                .left(px(slide * (1. - t)))
        },
    )
}

/// Reaches past every edge of the window behind a popup, so the press that
/// closes it doesn't also start the song underneath.
pub fn backdrop(window: &Window) -> Div {
    let size = window.viewport_size();
    div()
        .absolute()
        .left(-size.width)
        .top(-size.height)
        .w(size.width * 3.)
        .h(size.height * 3.)
        .occlude()
}

/// A popup above its button rises the last few pixels into place. GPUI fades
/// a surface and its shadow separately, so the shadow waits until the surface
/// covers it.
pub fn rise(id: &'static str, surface: Stateful<Div>) -> impl IntoElement {
    surface.with_animation(
        id,
        Animation::new(Duration::from_millis(200)).with_easing(motion::decelerate),
        |el, t| {
            let t = t.clamp(0., 1.);
            el.opacity(t).top(px(8. * (1. - t))).shadow(vec![BoxShadow {
                color: black().opacity(0.24 * t.powi(3)),
                offset: point(px(0.), px(4.)),
                blur_radius: px(16.),
                spread_radius: px(0.),
                inset: false,
            }])
        },
    )
}

/// The color of a list item for its state.
pub fn item_color(s: &Scheme, selected: bool) -> (Hsla, Hsla) {
    if selected {
        (s.secondary_container, s.on_secondary_container)
    } else {
        (s.surface_container_low, s.on_surface)
    }
}
