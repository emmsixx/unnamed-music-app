//! One destination of the navigation rail. Its icon, label and indicator
//! travel between the collapsed and the expanded form.
use super::{
    Symbol, Tones, Type, TypeScale,
    button::focus_ring,
    color::mix,
    motion::{self, FADE, FAST, Moment, lerp},
    symbols::morphing,
    touch::state_layer,
};
use gpui::{prelude::*, *};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

pub const COLLAPSED: f32 = 96.;
pub const EXPANDED: f32 = 220.;
const MARGIN: f32 = 12.;
const ICON: f32 = 24.;

#[derive(IntoElement)]
pub struct RailItem {
    name: &'static str,
    icon: Symbol,
    selected: bool,
    open: f32,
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
            open: 0.,
            height: 64.,
            count: 0,
            on_click: Box::new(on_click),
        }
    }

    /// How far the rail has expanded, from zero to one.
    pub fn open(mut self, open: f32) -> Self {
        self.open = open;
        self
    }

    /// The height while collapsed.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }
}

/// Where everything in an item goes, measured from its top left.
struct Places {
    height: f32,
    pill: Bounds<f32>,
    icon: Point<f32>,
    /// The label below the icon and the one beside it. Only one of them is
    /// visible at either end.
    below: (f32, f32),
    beside: (f32, f32),
}

impl Places {
    fn new(collapsed: f32, open: f32) -> Self {
        const LINE: f32 = 16.;
        let at = |from, to| lerp(from, to, open);
        // The icon, a gap and one line of text, centered.
        let top = (collapsed - 32. - 4. - LINE) / 2.;
        let height = at(collapsed, 56.);
        let pill = Bounds::new(
            point(at((COLLAPSED - 56.) / 2., MARGIN), at(top, 0.)),
            size(at(56., EXPANDED - 2. * MARGIN), at(32., 56.)),
        );
        Self {
            height,
            icon: point(
                at((COLLAPSED - ICON) / 2., MARGIN + 16.),
                pill.origin.y + (pill.size.height - ICON) / 2.,
            ),
            pill,
            below: (at(top + 36., 40.), (1. - 2.2 * open).clamp(0., 1.)),
            beside: (
                at((COLLAPSED + ICON) / 2., MARGIN + 16. + ICON) + 8.,
                (2.2 * open - 1.2).clamp(0., 1.),
            ),
        }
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

struct Tally {
    count: usize,
    at: Moment,
}

/// A song that joins the queue makes the badge jump once.
fn bump(id: &ElementId, count: usize, window: &mut Window, cx: &mut App) -> f32 {
    let tally = window.use_keyed_state(motion::channel(id, "count"), cx, |_, _| Tally {
        count,
        at: Moment::default(),
    });
    let at = tally.update(cx, |tally, cx| {
        if count > tally.count {
            tally.at = Moment::now(cx);
        }
        tally.count = count;
        tally.at
    });
    if at.running(cx) {
        window.request_animation_frame();
    }
    1. - at.travel(0., FAST, cx)
}

impl RenderOnce for RailItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = cx.scheme();
        let id = ElementId::from(self.name);
        let focus = window
            .use_keyed_state(motion::channel(&id, "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        // The indicator grows outward from the icon on selection.
        let grown = motion::default_spatial(
            motion::channel(&id, "indicator"),
            if self.selected { 100. } else { 0. },
            window,
            cx,
        ) / 100.;
        let on = motion::fade(
            motion::channel(&id, "selected"),
            self.selected,
            FADE,
            window,
            cx,
        );
        let at = Places::new(self.height, self.open);
        let pill = at.pill.map(px);
        let ink = mix(s.on_surface_variant, s.on_secondary_container, on);
        let label = |text: Type| {
            div()
                .absolute()
                .whitespace_nowrap()
                .type_style(text)
                .when(self.selected, |el| el.emphasized())
                .child(self.name)
        };
        let accessible = if self.count > 0 {
            format!("{}, {}", self.name, self.count)
        } else {
            self.name.to_owned()
        };
        let width = at.pill.size.width * motion::stand(grown, cx).clamp(0., 1.08);
        let icon = morphing(&id, self.icon, ICON, ink, window, cx);
        let jump = bump(&id, self.count, window, cx);
        gpui_base::Button::new(id)
            .track_focus(&focus)
            .accessibility_label(accessible)
            .aria_selected(self.selected)
            .on_click(self.on_click)
            .relative()
            .flex_shrink_0()
            .w_full()
            .h(px(at.height))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .left(pill.center().x - px(width / 2.))
                    .top(pill.top())
                    .w(px(width))
                    .h(pill.size.height)
                    .rounded_full()
                    .bg(s.secondary_container.opacity(on)),
            )
            .child(state_layer(ink, pill.size.height / 2.).area(pill))
            .child(icon.absolute().left(px(at.icon.x)).top(px(at.icon.y)))
            .when(at.below.1 > 0., |el| {
                el.child(
                    label(Type::LabelMedium)
                        .left_0()
                        .top(px(at.below.0))
                        .w(px(COLLAPSED))
                        .text_center()
                        .text_color(mix(s.on_surface_variant, s.secondary, on))
                        .opacity(at.below.1),
                )
                .when(self.count > 0, |el| {
                    // The badge keeps its left edge and its middle.
                    let side = 16. + 5. * jump;
                    el.child(
                        div()
                            .absolute()
                            .left(pill.left() + px(30.))
                            .top(pill.top() + px(7. - side / 2.))
                            .h(px(side))
                            .min_w(px(side))
                            .px(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(s.primary)
                            .text_color(s.on_primary)
                            .type_style(Type::LabelSmall)
                            .tabular()
                            .opacity(at.below.1)
                            .child(badge(self.count)),
                    )
                })
            })
            .when(at.beside.1 > 0., |el| {
                el.child(
                    label(Type::LabelLarge)
                        .left(px(at.beside.0))
                        .top(pill.top() + (pill.size.height - px(20.)) / 2.)
                        .text_color(ink)
                        .opacity(at.beside.1),
                )
                .when(self.count > 0, |el| {
                    el.child(
                        div()
                            .absolute()
                            .right(px(MARGIN + 16.))
                            .top(pill.top() + (pill.size.height - px(20.)) / 2. - px(4. * jump))
                            .type_style(Type::LabelLarge)
                            .tabular()
                            .text_color(ink)
                            .opacity(at.beside.1)
                            .child(self.count.to_string()),
                    )
                })
            })
            .when(focused, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(pill.left())
                        .top(pill.top())
                        .w(pill.size.width)
                        .h(pill.size.height)
                        .child(focus_ring(at.pill.size.height / 2., s.secondary)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{COLLAPSED, EXPANDED, Places, badge};

    #[test]
    fn long_queues_keep_a_short_badge() {
        assert_eq!(badge(12), "12");
        assert_eq!(badge(999), "999");
        assert_eq!(badge(4100), "999+");
    }

    #[test]
    fn an_item_stays_inside_the_rail_and_shows_one_label() {
        for height in [56., 64.] {
            for step in 0..=10 {
                let open = step as f32 / 10.;
                let at = Places::new(height, open);
                let rail = COLLAPSED + (EXPANDED - COLLAPSED) * open;
                assert!(at.pill.origin.x >= 0. && at.pill.origin.y >= 0.);
                assert!(at.pill.origin.x + at.pill.size.width <= rail);
                assert!(at.pill.origin.y + at.pill.size.height <= at.height + 0.01);
                assert!(at.below.1 == 0. || at.beside.1 == 0.);
            }
            assert_eq!(Places::new(height, 0.).below.1, 1.);
            assert_eq!(Places::new(height, 1.).beside.1, 1.);
        }
    }
}
