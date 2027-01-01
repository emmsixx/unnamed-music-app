//! Buttons, icon buttons and connected groups. GPUI Base owns activation,
//! focus and accessibility, this file owns the M3 anatomy.
use super::{
    Symbol, Tones, Type, TypeScale,
    color::{DISABLED, DISABLED_CONTAINER, Scheme, mix},
    motion::{self, FADE},
    symbols::morphing,
    tip,
    touch::state_layer,
};
use gpui::{prelude::*, *};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    Filled,
    Tonal,
    Outlined,
    /// Text button, or a standard icon button without a label.
    Plain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    /// 32 px, for dense clusters.
    Xs,
    /// 40 px, the default.
    S,
    /// 56 px, for the one prominent action.
    M,
}

struct Metrics {
    height: f32,
    padding: f32,
    icon: f32,
    gap: f32,
    square: f32,
    pressed: f32,
    label: Type,
}

impl Scale {
    fn metrics(self) -> Metrics {
        match self {
            Self::Xs => Metrics {
                height: 32.,
                padding: 12.,
                icon: 20.,
                gap: 4.,
                square: 12.,
                pressed: 8.,
                label: Type::LabelLarge,
            },
            Self::S => Metrics {
                height: 40.,
                padding: 16.,
                icon: 20.,
                gap: 8.,
                square: 12.,
                pressed: 8.,
                label: Type::LabelLarge,
            },
            Self::M => Metrics {
                height: 56.,
                padding: 24.,
                icon: 24.,
                gap: 8.,
                square: 16.,
                pressed: 12.,
                label: Type::TitleMedium,
            },
        }
    }
}

/// Container and content for the resting and the selected state.
#[derive(Clone, Copy)]
pub struct Colors {
    pub container: Hsla,
    pub content: Hsla,
    pub selected_container: Hsla,
    pub selected_content: Hsla,
}

impl Emphasis {
    fn colors(self, s: &Scheme) -> Colors {
        let clear = s.surface.opacity(0.);
        let (container, content, selected_container, selected_content) = match self {
            Self::Filled => (s.primary, s.on_primary, s.primary, s.on_primary),
            Self::Tonal => (
                s.secondary_container,
                s.on_secondary_container,
                s.secondary,
                s.on_secondary,
            ),
            Self::Outlined => (
                clear,
                s.on_surface_variant,
                s.inverse_surface,
                s.inverse_on_surface,
            ),
            Self::Plain => (clear, s.primary, clear, s.primary),
        };
        Colors {
            container,
            content,
            selected_container,
            selected_content,
        }
    }
}

/// Where a segment sits in a connected group.
#[derive(Clone, Copy)]
struct Segment {
    first: bool,
    last: bool,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    show_label: bool,
    icon: Option<Symbol>,
    icon_size: Option<f32>,
    style: Emphasis,
    scale: Scale,
    colors: Option<Colors>,
    selected: Option<bool>,
    toggles: bool,
    square: bool,
    disabled: bool,
    busy: bool,
    segment: Option<Segment>,
    /// Set by the popup this button opens.
    open: Option<bool>,
    tooltip: Option<SharedString>,
    accessibility_label: Option<SharedString>,
    width: Option<f32>,
    fill: bool,
    focus: Option<FocusHandle>,
    pressed: Option<(Entity<Option<usize>>, usize)>,
    tab_index: isize,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, style: Emphasis, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            show_label: true,
            icon: None,
            icon_size: None,
            style,
            scale: Scale::S,
            colors: None,
            selected: None,
            toggles: false,
            square: false,
            disabled: false,
            busy: false,
            segment: None,
            open: None,
            tooltip: None,
            accessibility_label: None,
            width: None,
            fill: false,
            focus: None,
            pressed: None,
            tab_index: 0,
            on_click: None,
        }
    }

    /// Icons always carry their name in a tooltip and for screen readers.
    pub fn icon_only(
        id: impl Into<ElementId>,
        icon: Symbol,
        name: impl Into<SharedString>,
    ) -> Self {
        let name = name.into();
        let mut button = Self::new(id, Emphasis::Plain, name.clone());
        button.show_label = false;
        button.tooltip = Some(name);
        button.icon = Some(icon);
        button
    }

    pub fn icon(mut self, icon: Symbol) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    pub fn style(mut self, style: Emphasis) -> Self {
        self.style = style;
        self
    }

    pub fn scale(mut self, scale: Scale) -> Self {
        self.scale = scale;
        self
    }

    pub fn colors(mut self, colors: Colors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// A toggle that can be switched off again. It turns from round to
    /// square while selected.
    pub fn toggled(mut self, on: bool) -> Self {
        self.selected = Some(on);
        self.toggles = true;
        self.square(on)
    }

    /// The active form of a round button, without announcing a toggle.
    pub fn square(mut self, square: bool) -> Self {
        self.square = square;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Replace the icon with a loading indicator and ignore presses.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Take an equal share of the available width.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Share the pressed button's index so its neighbors can make room.
    pub fn pressed_in(mut self, group: &Entity<Option<usize>>, index: usize) -> Self {
        self.pressed = Some((group.clone(), index));
        self
    }

    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = index;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

/// Lets a popup tell its button that it is open.
impl gpui_base::Selectable for Button {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    fn is_selected(&self) -> bool {
        self.selected == Some(true)
    }

    fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self.square |= open;
        self
    }

    fn is_open(&self) -> bool {
        self.open == Some(true)
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scheme = cx.scheme();
        let m = self.scale.metrics();
        let selected = self.selected.unwrap_or(false);
        let off = self.disabled || self.busy;
        let base = self.colors.unwrap_or_else(|| {
            let mut colors = self.style.colors(&scheme);
            if self.style == Emphasis::Plain && !self.show_label && !selected {
                colors.content = scheme.on_surface_variant;
            }
            colors
        });
        let on = motion::fade(
            motion::channel(&self.id, "selected"),
            selected,
            FADE,
            window,
            cx,
        );
        let container = mix(base.container, base.selected_container, on);
        let content = mix(base.content, base.selected_content, on);
        let (container, content) = if self.disabled {
            let ink = self.colors.map_or(scheme.on_surface, |c| c.content);
            let faded = ink.opacity(if container.a == 0. {
                0.
            } else {
                DISABLED_CONTAINER
            });
            (faded, ink.opacity(DISABLED))
        } else {
            (container, content)
        };

        let own = window.use_keyed_state(motion::channel(&self.id, "pressed"), cx, |_, _| None);
        let (press, index) = self.pressed.unwrap_or((own, 0));
        let down = *press.read(cx) == Some(index) && !off;
        let full = m.height / 2.;
        // A round button squares off under the pointer, then springs back.
        let (outer, inner) = match self.segment {
            None if down => (m.pressed, m.pressed),
            None if self.square => (m.square, m.square),
            None => (full, full),
            Some(_) if selected => (full, full),
            Some(_) if down => (full, 4.),
            Some(_) => (full, 8.),
        };
        let outer = motion::fast_spatial(motion::channel(&self.id, "outer"), outer, window, cx);
        let inner = motion::fast_spatial(motion::channel(&self.id, "inner"), inner, window, cx);
        let (outer, inner) = (outer.clamp(0., full), inner.clamp(0., full));
        let corners = match self.segment {
            Some(s) => (
                if s.first { outer } else { inner },
                if s.last { outer } else { inner },
            ),
            None => (outer, outer),
        };

        let focus = self.focus.unwrap_or_else(|| {
            window
                .use_keyed_state(motion::channel(&self.id, "focus"), cx, |_, cx| {
                    cx.focus_handle()
                })
                .read(cx)
                .clone()
        });
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let square = !self.show_label;
        let icon_size = self
            .icon_size
            .unwrap_or(if square && self.scale == Scale::S {
                24.
            } else {
                m.icon
            });
        let leading = if self.busy {
            Some(
                super::loading(motion::channel(&self.id, "busy"), icon_size, content)
                    .into_any_element(),
            )
        } else {
            self.icon.map(|icon| {
                morphing(&self.id, icon, icon_size, content, window, cx).into_any_element()
            })
        };
        let outlined = self.style == Emphasis::Outlined && self.colors.is_none() && !selected;
        // Once pressed, a button needs no explaining until the pointer returns.
        let used = window.use_keyed_state(motion::channel(&self.id, "used"), cx, |_, _| false);
        let known = *used.read(cx);
        let spent = used.clone();
        let release = press.clone();
        let release_out = press.clone();
        let width_key = motion::channel(&self.id, "width");
        let mut button = gpui_base::Button::new(self.id)
            .disabled(off)
            .track_focus(&focus)
            .tab_index(self.tab_index)
            .accessibility_label(
                self.accessibility_label
                    .unwrap_or_else(|| self.label.clone()),
            )
            .relative()
            .flex_shrink_0()
            .h(px(m.height))
            .rounded_l(px(corners.0))
            .rounded_r(px(corners.1))
            .bg(container)
            .text_color(content)
            .when(outlined, |el| {
                el.border_1().border_color(if self.disabled {
                    scheme.on_surface.opacity(DISABLED_CONTAINER)
                } else {
                    scheme.outline_variant
                })
            })
            .when(!off, |el| {
                el.cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        spent.write(cx, true);
                        press.update(cx, |state, cx| {
                            *state = Some(index);
                            cx.notify();
                        })
                    })
                    .on_hover(move |over, _, cx| {
                        if !over && *used.read(cx) {
                            used.write(cx, false);
                        }
                    })
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| lift(&release, index, cx))
                    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                        lift(&release_out, index, cx)
                    })
            })
            // A busy button still owns keyboard activation. A second Space
            // during a save must not turn into a play/pause shortcut.
            .when(self.disabled, |el| el.key_context(crate::shortcuts::IDLE))
            .when_some(self.open, |el, open| el.aria_expanded(open))
            // The popup already says what its button is for.
            .when_some(
                self.tooltip.filter(|_| !known && self.open != Some(true)),
                |el, text| el.tooltip(tip(text)),
            )
            .when_some(self.on_click, |el, handler| el.on_click(handler));
        button = match self.selected {
            Some(on) if self.toggles => button.aria_toggled(if on {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            }),
            Some(on) => button.aria_selected(on),
            None => button,
        };
        button = if self.fill {
            button.flex_1().min_w_0()
        } else if let Some(width) = self.width {
            let width = motion::fast_spatial(width_key, width, window, cx);
            button.w(px(width.max(m.height * 0.6)))
        } else if square {
            button.w(px(m.height))
        } else {
            button
        };
        let edges = Corners {
            top_left: px(corners.0),
            bottom_left: px(corners.0),
            top_right: px(corners.1),
            bottom_right: px(corners.1),
        };
        button
            .when(!off, |el| {
                let border = if outlined { 1. } else { 0. };
                el.child(state_layer(content, edges).outset(border))
            })
            .when(self.show_label, |el| {
                let icon_side = if leading.is_some() {
                    // Optical balance: the icon carries its own side bearing.
                    m.padding - 4.
                } else {
                    m.padding
                };
                el.gap(px(m.gap)).pl(px(icon_side)).pr(px(m.padding))
            })
            .children(leading)
            .when(self.show_label, |el| {
                el.child(
                    div()
                        .type_style(m.label)
                        .whitespace_nowrap()
                        .truncate()
                        .child(self.label),
                )
            })
            .when(focused, |el| {
                el.child(focus_ring(
                    (corners.0.max(corners.1)).min(full),
                    self.colors.map_or(scheme.secondary, |c| c.content),
                ))
            })
    }
}

fn lift(press: &Entity<Option<usize>>, index: usize, cx: &mut App) {
    if *press.read(cx) == Some(index) {
        press.update(cx, |state, cx| {
            *state = None;
            cx.notify();
        });
    }
}

/// The M3 focus indicator: 3 px, 2 px clear of the container.
pub fn focus_ring(radius: f32, color: Hsla) -> Div {
    div()
        .absolute()
        .inset(px(-5.))
        .rounded(px(radius + 5.))
        .border_3()
        .border_color(color)
}

/// One choice among a few. The selected segment turns fully round.
pub fn connected(buttons: impl IntoIterator<Item = (Button, bool)>) -> Div {
    let buttons: Vec<_> = buttons.into_iter().collect();
    let last = buttons.len().saturating_sub(1);
    div()
        .flex()
        .gap(px(2.))
        .children(
            buttons
                .into_iter()
                .enumerate()
                .map(|(i, (mut button, on))| {
                    button.selected = Some(on);
                    button.segment = Some(Segment {
                        first: i == 0,
                        last: i == last,
                    });
                    button
                }),
        )
}

/// A pressed button grows by 15% and its neighbors give up that room.
pub fn group_widths<const N: usize>(base: [f32; N], pressed: Option<usize>) -> [f32; N] {
    let mut widths = base;
    if let Some(down) = pressed.filter(|down| *down < N) {
        let growth = base[down] * 0.15;
        let sides = usize::from(down > 0) + usize::from(down + 1 < N);
        for (index, width) in widths.iter_mut().enumerate() {
            match index.abs_diff(down) {
                0 => *width += growth,
                1 => *width -= growth / sides as f32,
                _ => {}
            }
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::group_widths;

    #[test]
    fn a_pressed_button_borrows_width_without_moving_the_group() {
        const BASE: [f32; 5] = [40., 48., 72., 48., 40.];
        for down in 0..5 {
            let widths = group_widths(BASE, Some(down));
            assert!((widths.iter().sum::<f32>() - 248.).abs() < 0.001);
            assert!(widths[down] > BASE[down]);
            assert!(widths.iter().all(|width| *width >= 32.));
        }
        assert_eq!(group_widths(BASE, None), BASE);
    }
}
