//! Containers around content: fields, banners, dialogs, tooltips, empty
//! states and the shared card and list shapes.
use super::{
    Button, Emphasis, Shape, Symbol, Tones, Type, TypeScale,
    color::Scheme,
    motion::{DEFAULT, Moment, Physics, fading, lerp},
    touch::state_layer,
};
use gpui::{prelude::*, *};
use gpui_component::{
    WindowExt,
    dialog::{DialogEntrance, DialogId},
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

// Check focus directly, as the key context still describes the previous
// frame when a menu opens underneath an already visible tooltip.
struct HideTips(WeakFocusHandle);
impl Global for HideTips {}

pub fn hide_tips_while_focused(focus: &FocusHandle, cx: &mut App) {
    cx.set_global(HideTips(focus.downgrade()));
}

struct Tip(AnyView);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hidden = cx
            .try_global::<HideTips>()
            .and_then(|tips| tips.0.upgrade())
            .is_some_and(|focus| focus.is_focused(window));
        div().when(!hidden, |el| el.child(self.0.clone()))
    }
}

/// Plain tooltip.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let s = cx.scheme();
        let view = Tooltip::new(text.clone())
            .type_style(Type::BodySmall)
            .bg(s.inverse_surface)
            .text_color(s.inverse_on_surface)
            .border_0()
            .shadow_none()
            .rounded(px(4.))
            .px_2()
            .py_1()
            .max_w(px(320.))
            .build(window, cx);
        cx.new(|_| Tip(view)).into()
    }
}

/// Corner radii of one item in a segmented list. A `lifted` item, such as the
/// song that is playing, rounds all of them.
pub fn segment(first: bool, last: bool, lifted: f32) -> Corners<Pixels> {
    const INNER: f32 = 4.;
    const OUTER: f32 = 16.;
    let side = |outer: bool| {
        px(if outer {
            OUTER
        } else {
            lerp(INNER, OUTER, lifted)
        })
    };
    Corners {
        top_left: side(first),
        top_right: side(first),
        bottom_left: side(last),
        bottom_right: side(last),
    }
}

pub fn rounded<E: Styled>(el: E, corners: Corners<Pixels>) -> E {
    el.rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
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
                .child(div().absolute().inset_0().with_animation(
                    ("empty", icon as usize),
                    Animation::new(Duration::from_millis(700)),
                    move |el, t| {
                        // It rolls in and comes to rest behind the icon.
                        let grown = Physics(0.7, 200.).at(t * 0.7);
                        let side = 120. * grown.max(0.01);
                        el.child(div().absolute().inset(px((120. - side) / 2.)).child(
                            Shape::Cookie9.turned(side, s.secondary_container, 1.4 * (grown - 1.)),
                        ))
                    },
                ))
                .child(icon.el(48.).relative().text_color(s.on_secondary_container)),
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
            el.child(state_layer(s.on_surface, px(16.))).on_mouse_down(
                MouseButton::Left,
                move |_, window, cx| {
                    let focus = target.focus_handle(cx);
                    if !focus.is_focused(window) {
                        focus.focus(window, cx);
                    }
                },
            )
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
        .child(focus_edge(state, focused, 16., s.primary))
}

/// The outline of the field that has the keyboard. It fades with the focus.
fn focus_edge(
    state: &Entity<InputState>,
    focused: bool,
    radius: f32,
    ink: Hsla,
) -> impl IntoElement {
    fading(("focus-edge", state.entity_id()), focused, move |shown| {
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .border_2()
            .border_color(ink)
            .opacity(shown)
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
        .child(state_layer(s.on_surface, px(28.)))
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
        .child(focus_edge(
            state,
            focused && window.last_input_was_keyboard(),
            28.,
            s.primary,
        ))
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
    ask(text, accept, |_, _| (), None, window, cx);
}

/// Like `confirm`, with a decline callback. Pass a focus handle when
/// confirmation requires selecting the action button explicitly.
pub fn ask(
    text: Confirm,
    accept: impl Fn(&mut Window, &mut App) + 'static,
    decline: impl Fn(&mut Window, &mut App) + 'static,
    require_focus: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let (accept, decline) = (Rc::new(accept), Rc::new(decline));
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let (accept, decline) = (accept.clone(), decline.clone());
        let focus = require_focus.clone();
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
            .capture_key_up(crate::shortcuts::Shortcuts::dialog_release)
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
                Button::new("dialog-accept", Emphasis::Plain, text.action)
                    .when_some(focus.as_ref(), |button, handle| button.track_focus(handle))
                    .on_click(|_, window, cx| {
                        let action = gpui_base::actions::Confirm { secondary: false };
                        window.dispatch_action(Box::new(action), cx)
                    }),
            );
        dialog
            .child(body)
            .footer(buttons)
            .centered()
            .width(px(400.))
            .entrance(DialogEntrance::FadeSlide)
            .on_ok(move |_, window, cx| {
                if focus
                    .as_ref()
                    .is_some_and(|handle| !handle.is_focused(window))
                {
                    return false;
                }
                accept(window, cx);
                true
            })
            .on_cancel(move |_, window, cx| {
                decline(window, cx);
                true
            })
            .bg(s.surface_container_high)
            .text_color(s.on_surface)
            .border_0()
            .rounded(px(28.))
            .p_6()
    })
}

/// Which way the reader moves through the app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Travel {
    /// Between top-level destinations.
    Across,
    Forward,
    Back,
}

/// Content fades in as it comes to rest. Destinations rise into place, and
/// going deeper or back moves sideways. A `carried` page has a cover flying
/// into it, which already shows where it came from. A page that follows
/// another one waits `delay` seconds for it to clear.
pub fn enter(
    content: Div,
    (since, delay): (Moment, f32),
    travel: Travel,
    carried: bool,
    cx: &App,
) -> Div {
    let left = 1. - since.travel(delay, DEFAULT, cx);
    let content = content.opacity(since.fade(delay, cx));
    match travel {
        _ if carried => content,
        Travel::Across => content.top(px(20. * left)),
        Travel::Forward => content.left(px(56. * left)),
        Travel::Back => content.left(px(-56. * left)),
    }
}

/// One of several rows or tiles that arrive together, each a beat after the
/// one before it. Nobody waits for the end of a long list.
pub fn arrive<E: Styled>(item: E, since: Moment, order: usize, cx: &App) -> E {
    if !since.running(cx) {
        return item;
    }
    let delay = 0.028 * order.min(14) as f32;
    item.relative()
        .top(px(32. * (1. - since.travel(delay, DEFAULT, cx))))
        .opacity(since.fade(delay, cx))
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

/// The color of a list item for its state.
pub fn item_color(s: &Scheme, selected: bool) -> (Hsla, Hsla) {
    if selected {
        (s.secondary_container, s.on_secondary_container)
    } else {
        (s.surface_container_low, s.on_surface)
    }
}
