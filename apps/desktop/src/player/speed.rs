//! The speed popover opens above the readout, leaving volume in reach.
use super::*;
use gpui_base::Popover;
use music_core::{DOUBLE, HALF, NORMAL};

fn speed_value(rate: u16) -> String {
    format!("{}.{:02}×", rate / 100, rate % 100)
}

// Each shortcut sits directly under its position on the continuous range.
// The slider remains the first keyboard target and supports single hundredths.
const SPEED_MARKS: [(u16, &str); 7] = [
    (MIN, "0.5"),
    (HALF, "0.75"),
    (NORMAL, "1"),
    (125, "1.25"),
    (DOUBLE, "1.5"),
    (175, "1.75"),
    (MAX, "2"),
];

// Keep the measurement and hit targets independent of the surface expanding
// up and left from the speed button.
fn speed_surface(progress: f32, cx: &App) -> Div {
    // Let the surface clear the bounds of the title and the slider before
    // their ink appears.
    let extent = 1. - (1. - progress).powi(2);
    div()
        .absolute()
        .bottom_0()
        .right_0()
        .w(relative(0.78 + 0.22 * extent))
        .h(relative(0.58 + 0.42 * extent))
        .rounded(px(24.))
        .bg(rgb(colors(cx).high))
        .opacity((progress * 1.6).min(1.))
        .shadow_lg()
}

// GPUI gives focus back as soon as the popover closes. Reuse the panel's
// layout for the fade, substituting plain ink for all interactive elements.
// This keeps the exiting view out of hit testing and the keyboard tab order.
fn speed_panel(
    speed: &Entity<SliderState>,
    actions: Option<(&FocusHandle, &Arc<Client>)>,
    progress: f32,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let p = colors(cx);
    let rate = speed.read(cx).value().end().round() as u16;
    let label_ink = || {
        row()
            .justify_center()
            .h_8()
            .text_size(px(14.))
            .line_height(relative(1.))
            .text_color(rgb(p.on_surface_variant))
    };
    let disabled_ink = Hsla::from(rgb(p.on_surface_variant)).opacity(0.5);
    let change = |id, label, glyph, delta, disabled| {
        if actions.is_none() {
            return row()
                .justify_center()
                .size(px(40.))
                .rounded_full()
                .bg(rgb(p.secondary_container))
                .child(symbol(glyph, 24.).text_color(if disabled {
                    disabled_ink
                } else {
                    rgb(p.on_secondary_container).into()
                }))
                .into_any_element();
        }
        let speed = speed.clone();
        icon_button(id, label, glyph)
            .secondary()
            .disabled(disabled)
            .on_click(move |_, window, cx| {
                speed.update(cx, |s, cx| s.step_thumb(false, delta, window, cx));
            })
            .into_any_element()
    };
    let heading = row()
        .pl_3()
        .justify_between()
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .child("Playback speed"),
        )
        .child(if let Some((_, client)) = actions {
            let reset = client.clone();
            Button::new("reset-speed")
                .ghost()
                .label("Reset")
                .accessibility_label("Reset playback speed to 1×")
                .rounded_full()
                .h(px(36.))
                .disabled(rate == NORMAL)
                .when(rate != NORMAL, |b| b.text_color(rgb(p.primary)))
                .on_click(move |_, _, _| reset.send(Command::Speed(NORMAL)))
                .into_any_element()
        } else {
            label_ink()
                .h(px(36.))
                .px_2p5()
                .text_color(rgb(p.primary))
                .when(rate == NORMAL, |el| el.text_color(disabled_ink))
                .child("Reset")
                .into_any_element()
        });
    let readout = row()
        .mx_3()
        .my_2()
        .justify_between()
        .child(change(
            "slower",
            "Decrease speed by 0.01×",
            Glyph::Minus,
            -1.,
            rate == MIN,
        ))
        .child(
            div()
                .text_size(px(32.))
                .line_height(px(40.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(p.primary))
                .child(speed_value(rate)),
        )
        .child(change(
            "faster",
            "Increase speed by 0.01×",
            Glyph::Plus,
            1.,
            rate == MAX,
        ));
    let marks = row().w_full().children(SPEED_MARKS.map(|(rate, label)| {
        let Some((_, client)) = actions else {
            return label_ink().flex_1().child(label).into_any_element();
        };
        let client = client.clone();
        Button::new(("speed-mark", rate as usize))
            .ghost()
            .rounded_full()
            .px_0()
            .flex_1()
            .label(label)
            .accessibility_label(format!("Set playback speed to {label}×"))
            .text_color(rgb(p.on_surface_variant))
            .on_click(move |_, _, _| client.send(Command::Speed(rate)))
            .into_any_element()
    }));
    let range = if let Some((focus, _)) = actions {
        slider(speed, RangeKind::Speed(focus.clone()), window, cx).into_any_element()
    } else {
        let f = speed.read(cx).percentage().end;
        row()
            .h(px(32.))
            .px(px(END_PAD))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(8.))
                    .child(rail_fill(f, 8., 0., p.outline_variant, cx))
                    .child(
                        thumb_mark(24., p.high, p.primary)
                            .absolute()
                            .inset_s(relative(f), cx)
                            .ms(px(-6.), cx)
                            .top(px(-8.)),
                    ),
            )
            .into_any_element()
    };
    let controls = col()
        .p_3()
        .text_color(rgb(p.on_surface))
        .font_features(tabular_numbers())
        .when_some(actions, |el, (_, client)| {
            let playback = client.clone();
            el.capture_any_mouse_down(move |_, _, _| playback.prepare_adjustment())
        })
        .child(heading)
        .child(readout)
        .child(div().mx_3().child(range))
        .child(marks);
    col()
        .relative()
        .w(px(SPEED_PANEL_WIDTH))
        .child(speed_surface(progress, cx))
        .child(controls.opacity(((progress - 0.57) / 0.43).clamp(0., 1.)))
}

impl Player {
    pub(super) fn speed_control(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let progress = gpui_base::spring(
            "speed-surface",
            if self.speed_open { 1_f32 } else { 0. },
            if self.speed_open {
                motion::STANDARD.spring()
            } else {
                motion::EFFECTS.spring()
            },
            window,
            cx,
        )
        .clamp(0., 1.);
        let p = colors(cx);
        let rate = self.state.speed;
        let value = speed_value(rate);
        let trigger = Button::new("adjust-speed")
            .ghost()
            .rounded_full()
            .h(px(36.))
            .px_3()
            .icon(Icon::new(Glyph::Gauge))
            .accessibility_label(format!("Playback speed, {value}"))
            .label(value)
            .tooltip("Playback speed")
            .text_color(rgb(if rate == NORMAL {
                p.on_surface_variant
            } else {
                p.primary
            }))
            .when(rate != NORMAL, |b| b.font_weight(FontWeight::MEDIUM));
        let client = self.client.clone();
        let focus = self.speed_focus.clone();
        let speed = self.speed.clone();
        if self.speed_open {
            self.speed_reveal = progress;
        }
        let popover = Popover::new("playback-speed")
            .anchor(Anchor::BottomRight)
            .offset(px(8.))
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.speed_open = *open;
                cx.notify();
            }))
            .trigger_with(move |open, _, _| {
                trigger
                    .aria_expanded(open)
                    .when(open, |b| b.secondary())
                    .into_any_element()
            })
            .track_focus(&focus)
            .content(move |popover, window, cx| {
                // Tab and Find can transfer focus without an outside press.
                // Keep this subscription only while the panel is on screen.
                let panel = cx.weak_entity();
                window.use_state(cx, |window, local| {
                    window.on_focus_out(
                        &popover.focus_handle(local),
                        local,
                        move |_, window, cx| {
                            let _ = panel.update(cx, |panel, cx| panel.dismiss(window, cx));
                        },
                    )
                });
                speed_panel(&speed, Some((&focus, &client)), progress, window, cx)
            });
        // Fade surface and contents as a unit, starting from the last open
        // frame even if the listener dismissed the panel during its reveal.
        div().relative().child(popover).when(
            !self.speed_open && progress > 0. && self.speed_reveal > 0.,
            |el| {
                let alpha = (progress / self.speed_reveal).min(1.);
                el.child(
                    div()
                        .absolute()
                        .right_0()
                        .bottom(px(36. + 8. - 6. * (1. - alpha)))
                        .w(px(SPEED_PANEL_WIDTH))
                        .opacity(alpha)
                        .child(speed_panel(
                            &self.speed,
                            None,
                            self.speed_reveal,
                            window,
                            cx,
                        )),
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX, MIN, SPEED_MARKS, speed_value};

    #[test]
    fn speed_marks_match_their_position_and_the_player_shows_every_hundredth() {
        for (index, (rate, label)) in SPEED_MARKS.into_iter().enumerate() {
            let intervals = SPEED_MARKS.len() - 1;
            assert_eq!(
                usize::from(rate - MIN) * intervals,
                index * usize::from(MAX - MIN)
            );
            assert_eq!(label.parse::<f32>().unwrap() * 100., f32::from(rate));
        }
        for rate in MIN..=MAX {
            let value = speed_value(rate);
            assert_eq!(value.chars().count(), 5);
            let decimal = value.strip_suffix('×').unwrap().parse::<f32>().unwrap();
            assert_eq!((decimal * 100.).round() as u16, rate);
        }
    }
}
