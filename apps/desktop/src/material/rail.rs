//! One destination of the navigation rail, collapsed or expanded.
use super::{
    Symbol, Tones, Type, TypeScale,
    button::focus_ring,
    color::{HOVER, PRESSED, layer},
    motion,
};
use gpui::{prelude::*, *};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct RailItem {
    name: &'static str,
    icon: Symbol,
    selected: bool,
    expanded: bool,
    height: f32,
    count: usize,
    on_click: OnClick,
}

impl RailItem {
    /// `icon` is the outlined and the filled form.
    pub fn new(
        name: &'static str,
        icon: (Symbol, Symbol),
        selected: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name,
            icon: if selected { icon.1 } else { icon.0 },
            selected,
            expanded: false,
            height: 64.,
            count: 0,
            on_click: Box::new(on_click),
        }
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }
}

/// M3 keeps a badge to four characters.
fn badge(count: usize) -> String {
    if count > 999 {
        "999+".into()
    } else {
        count.to_string()
    }
}

impl RenderOnce for RailItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const ICON: f32 = 24.;
        let s = cx.scheme();
        let id = ElementId::from(self.name);
        let focus = window
            .use_keyed_state(motion::channel(&id, "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        // The indicator grows outward from the icon on selection.
        let grown = motion::fast_spatial(
            motion::channel(&id, "indicator"),
            if self.selected { 100. } else { 0. },
            window,
            cx,
        ) / 100.;
        let group = SharedString::from(self.name);
        let ink = if self.selected {
            s.on_secondary_container
        } else {
            s.on_surface_variant
        };
        let label_ink = if self.selected && !self.expanded {
            s.secondary
        } else {
            ink
        };
        let resting = if self.selected {
            s.secondary_container
        } else {
            s.surface_container
        };
        let state = div()
            .id("state")
            .absolute()
            .inset_0()
            .rounded_full()
            .group_hover(group.clone(), |el| el.bg(layer(resting, ink, HOVER)))
            .group_active(group.clone(), |el| el.bg(layer(resting, ink, PRESSED)));
        let fill = |width: f32| {
            div().absolute().inset_0().flex().justify_center().child(
                div()
                    .h_full()
                    .w(px(width * grown.clamp(0., 1.05)))
                    .rounded_full()
                    .bg(s.secondary_container.opacity(grown.clamp(0., 1.))),
            )
        };
        let label = if self.count > 0 {
            format!("{}, {}", self.name, self.count)
        } else {
            self.name.to_owned()
        };
        let button = gpui_base::Button::new(id)
            .track_focus(&focus)
            .accessibility_label(label)
            .group(group)
            .flex_shrink_0()
            .w_full()
            .aria_selected(self.selected)
            .cursor_pointer()
            .on_click(self.on_click);
        if self.expanded {
            const WIDTH: f32 = 196.;
            return button.h(px(56.)).justify_start().child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .w(px(WIDTH))
                    .h_full()
                    .px_4()
                    .gap_2()
                    .rounded_full()
                    .child(fill(WIDTH))
                    .child(state)
                    .child(self.icon.el(ICON).relative().text_color(ink))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .type_style(Type::LabelLarge)
                            .text_color(label_ink)
                            .when(self.selected, |el| el.emphasized())
                            .child(self.name),
                    )
                    .when(self.count > 0, |el| {
                        el.child(
                            div()
                                .relative()
                                .type_style(Type::LabelLarge)
                                .tabular()
                                .text_color(ink)
                                .child(self.count.to_string()),
                        )
                    })
                    .when(focused, |el| el.child(focus_ring(28., s.secondary))),
            );
        }
        button
            .h(px(self.height))
            .flex_col()
            .gap_1()
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(56.))
                    .h(px(32.))
                    .rounded_full()
                    .child(fill(56.))
                    .child(state)
                    .child(self.icon.el(ICON).relative().text_color(ink))
                    .when(self.count > 0, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(-1.))
                                .left(px(30.))
                                .h(px(16.))
                                .min_w(px(16.))
                                .px(px(4.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(s.primary)
                                .text_color(s.on_primary)
                                .type_style(Type::LabelSmall)
                                .tabular()
                                .child(badge(self.count)),
                        )
                    })
                    .when(focused, |el| el.child(focus_ring(16., s.secondary))),
            )
            .child(
                div()
                    .type_style(Type::LabelMedium)
                    .text_color(label_ink)
                    .when(self.selected, |el| el.emphasized())
                    .child(self.name),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::badge;

    #[test]
    fn long_queues_keep_a_short_badge() {
        assert_eq!(badge(12), "12");
        assert_eq!(badge(999), "999");
        assert_eq!(badge(4100), "999+");
    }
}
