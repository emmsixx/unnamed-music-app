use super::*;
use gpui_base::{LogicalStyledExt, Slider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_component::button::ButtonCustomVariant;
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use music_core::{DOUBLE, HALF, MAX, MIN, NORMAL, Repeat, Transport};

// A thin rail inside a 24px pointer target. GPUI still owns keyboard, touch,
// dragging and accessibility. The thumb and fill share the same measured bounds.
fn slider(
    state: &Entity<SliderState>,
    label: &'static str,
    color: u32,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let focus = window
        .use_keyed_state(("range-focus", state.entity_id()), cx, |_, cx| {
            cx.focus_handle()
        })
        .read(cx)
        .clone();
    let focused = focus.is_focused(window) && window.last_input_was_keyboard();
    let fraction = state.read(cx).percentage().end;
    let rail = SliderIndicator::new(state)
        .relative()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(rgb(if disabled { ACTIVE } else { 0x494952 }))
        .when(!disabled, |rail| {
            rail.child(
                div()
                    .absolute()
                    .h_full()
                    .rounded_full()
                    .inset_s(px(0.), cx)
                    .w(relative(fraction))
                    .bg(rgb(color)),
            )
            .child(
                SliderThumb::new(state)
                    .inset_s(relative(fraction), cx)
                    .ms(px(-9.), cx)
                    .absolute()
                    .top(px(-7.))
                    .size(px(18.))
                    .rounded_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .cursor_pointer()
                    .when(focused, |el| el.border_2().border_color(rgb(ACCENT)))
                    .hover(|el| el.bg(rgba(0xffffff42)))
                    .child(div().size(px(10.)).rounded_full().bg(rgb(TEXT))),
            )
        });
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
                .w_full()
                .h(px(24.))
                .when(!disabled, |el| el.cursor_pointer())
                .child(rail),
        )
}

fn selected_mode(button: Button, selected: bool) -> Button {
    button
        .ghost()
        .selected(selected)
        .when(selected, |b| b.bg(rgb(ACCENT)).text_color(rgb(GROUND)))
        .when(!selected, |b| b.text_color(rgb(0xd0d0da)))
}

pub struct Player {
    client: Arc<Client>,
    state: Arc<Snapshot>,
    speed: Entity<SliderState>,
    volume: Entity<SliderState>,
    seek: Entity<SliderState>,
    scrubbing: bool,
    position: u32,
    _subscriptions: Vec<Subscription>,
}

impl Player {
    pub fn new(client: Arc<Client>, cx: &mut Context<Self>) -> Self {
        let state = client.snapshot();
        let speed = cx.new(|_| {
            SliderState::new()
                .min(MIN.into())
                .max(MAX.into())
                .step(1.)
                .default_value(state.speed as f32)
        });
        let seek = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(f32::from(state.volume.percent()))
        });
        let s1 = cx.subscribe(&speed, |this: &mut Self, _, ev: &SliderEvent, _| {
            if let SliderEvent::Change(SliderValue::Single(rate)) = ev {
                this.client.send(Command::Speed(rate.round() as u16));
            }
        });
        let s2 = cx.subscribe(&seek, |this: &mut Self, _, ev: &SliderEvent, cx| {
            let Some(track) = this.state.now_playing().filter(|t| t.duration > 0) else {
                this.scrubbing = false;
                return;
            };
            match ev {
                SliderEvent::Change(SliderValue::Single(f)) => {
                    this.scrubbing = true;
                    this.position = (f * track.duration as f32 * 1000.) as u32;
                    cx.notify();
                }
                SliderEvent::Release(SliderValue::Single(f)) if this.scrubbing => {
                    this.scrubbing = false;
                    this.client
                        .send(Command::Seek((f * track.duration as f32 * 1000.) as u32));
                }
                _ => {}
            }
        });
        let s3 = cx.subscribe(&volume, |this: &mut Self, _, ev: &SliderEvent, _| {
            if let SliderEvent::Change(SliderValue::Single(level)) = ev {
                this.client.send(Command::Volume(level.round() as u8));
            }
        });
        Self {
            state,
            client,
            speed,
            volume,
            seek,
            scrubbing: false,
            position: 0,
            _subscriptions: vec![s1, s2, s3],
        }
    }

    pub fn update(&mut self, state: Arc<Snapshot>, window: &mut Window, cx: &mut Context<Self>) {
        if !window.is_window_active()
            || self.state.current != state.current
            || self.state.now_playing().map(|t| &t.id) != state.now_playing().map(|t| &t.id)
        {
            self.scrubbing = false;
        }
        if self.state.speed != state.speed {
            self.speed
                .update(cx, |s, cx| s.set_value(state.speed as f32, window, cx));
        }
        if self.state.volume != state.volume {
            self.volume.update(cx, |slider, cx| {
                slider.set_value(f32::from(state.volume.percent()), window, cx)
            });
        }
        if !self.scrubbing {
            self.position = self.client.position_ms();
            let duration = state.now_playing().map_or(0, |s| s.duration);
            let fraction = (self.position as f32 / (duration.max(1) as f32 * 1000.)).clamp(0., 1.);
            self.seek
                .update(cx, |s, cx| s.set_value(fraction, window, cx));
        }
        self.state = state;
        cx.notify();
    }

    fn transport(
        &self,
        id: &'static str,
        label: &'static str,
        icon: Icon,
        action: Transport,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .icon(icon)
            .rounded(px(30.))
            .accessibility_label(label)
            .tooltip(label)
            .disabled(self.state.current.is_none())
            .on_click(
                cx.listener(move |this, _, _, _| this.client.send(Command::Transport(action))),
            )
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let repeat = self.state.repeat;
        let (title, glyph) = if self.state.playing {
            ("Pause", "music/pause.svg")
        } else {
            ("Play", "music/play.svg")
        };
        let active = self.state.current.is_some();
        let play = self
            .transport(
                "play",
                title,
                Icon::default().path(glyph),
                Transport::Toggle,
                cx,
            )
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(rgb(GROUND).into())
                    .hover(rgb(0xffffff).into())
                    .active(rgb(0xdadbe0).into()),
            )
            .with_size(px(32.))
            .size(px(44.))
            .bg(rgb(if active { TEXT } else { 0x45454f }))
            .text_color(rgb(if active { GROUND } else { MUTED }));
        let prev = self.transport(
            "previous",
            "Previous track",
            Icon::default().path("music/previous.svg"),
            Transport::Previous,
            cx,
        );
        let next = self.transport(
            "next",
            "Next track",
            Icon::default().path("music/next.svg"),
            Transport::Next,
            cx,
        );
        let shuffle = self.transport(
            "shuffle",
            "Shuffle",
            Icon::new(Glyph::Shuffle).size(px(18.)),
            Transport::Shuffle,
            cx,
        );
        let repeat_button = self.transport(
            "repeat",
            match repeat {
                Repeat::Off => "Repeat",
                Repeat::All => "Repeat queue",
                Repeat::One => "Repeat one",
            },
            Icon::new(if repeat == Repeat::One {
                Glyph::Repeat1
            } else {
                Glyph::Repeat
            })
            .size(px(18.)),
            Transport::Repeat,
            cx,
        );
        row()
            .justify_center()
            .gap_3()
            .child(
                selected_mode(shuffle, self.state.shuffled)
                    .toggled(self.state.shuffled)
                    .when(!active, |el| el.text_color(rgb(0x666672))),
            )
            .child(prev.with_size(px(28.)).size(px(34.)))
            .child(play)
            .child(next.with_size(px(28.)).size(px(34.)))
            .child(
                selected_mode(repeat_button, repeat != Repeat::Off)
                    .toggled(repeat != Repeat::Off)
                    .when(!active, |el| el.text_color(rgb(0x666672))),
            )
    }

    fn levels(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let level = self.state.volume.percent();
        let (label, glyph) = match level {
            0 => ("Unmute", Glyph::VolumeX),
            1..=49 => ("Mute", Glyph::Volume1),
            _ => ("Mute", Glyph::Volume2),
        };
        let presets = row()
            .w_full()
            .gap(px(3.))
            .bg(rgb(GROUND))
            .rounded(px(9.))
            .p(px(3.))
            .children(
                [
                    (HALF, "HT", "Half Time"),
                    (NORMAL, "1×", "Normal speed"),
                    (DOUBLE, "DT", "Double Time"),
                ]
                .map(|(rate, label, name)| {
                    let on = self.state.speed == rate;
                    selected_mode(
                        Button::new(label)
                            .small()
                            .flex_1()
                            .rounded(px(6.))
                            .label(label)
                            .tooltip(name)
                            .accessibility_label(name),
                        on,
                    )
                    .aria_selected(on)
                    .on_click(
                        cx.listener(move |this, _, _, _| this.client.send(Command::Speed(rate))),
                    )
                }),
            );
        let speed = row()
            .w_full()
            .gap_2()
            .child(
                row()
                    .size(px(24.))
                    .justify_center()
                    .child(symbol(Glyph::Gauge, 16.).text_color(rgb(MUTED))),
            )
            .child(div().flex_1().min_w_0().child(slider(
                &self.speed,
                "Playback speed, percent",
                ACCENT,
                false,
                window,
                cx,
            )))
            .child(
                div()
                    .w(px(51.))
                    .text_size(px(13.))
                    .text_color(rgb(ACCENT))
                    .text_right()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{:.2}×", self.state.speed as f32 / 100.)),
            );
        let volume = row()
            .w_full()
            .gap_2()
            .child(
                icon_button("mute", label, glyph)
                    .small()
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ToggleMute))),
            )
            .child(div().flex_1().min_w_0().child(slider(
                &self.volume,
                "Volume, percent",
                TEXT,
                false,
                window,
                cx,
            )))
            .child(secondary(format!("{level}%")).w(px(51.)).text_right());
        col()
            .w_full()
            .gap(px(2.))
            .child(presets)
            .child(speed)
            .child(volume)
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let narrow = width < 1000.;
        let side = (width * 0.213).clamp(200., 274.);
        let track = self.state.now_playing();
        let info = row()
            .w(px(side))
            .flex_shrink_0()
            .min_w_0()
            .gap_3()
            .child(cover(
                self.state
                    .artwork(track.and_then(|t| t.cover_art.as_deref())),
                if narrow { 54. } else { 64. },
            ))
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if narrow { 14. } else { 15. }))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(track.is_none(), |el| {
                                el.text_color(rgb(MUTED)).font_weight(FontWeight::MEDIUM)
                            })
                            .child(
                                track
                                    .map_or("Nothing playing", |t| t.title.as_str())
                                    .to_owned(),
                            ),
                    )
                    .when_some(track, |column, t| {
                        column.child(
                            secondary(if self.client.buffering() {
                                "Buffering…".into()
                            } else {
                                t.artist.clone()
                            })
                            .truncate(),
                        )
                    }),
            );
        let length = track.map_or(0, |t| t.duration);
        let elapsed = secondary(duration(self.position / 1000))
            .text_xs()
            .w(px(43.))
            .text_right();
        let total = secondary(duration(length)).text_xs().w(px(43.));
        let progress = row()
            .w_full()
            .gap_3()
            .child(elapsed)
            .child(div().min_w_0().flex_1().child(slider(
                &self.seek,
                "Seek",
                ACCENT,
                length == 0,
                window,
                cx,
            )))
            .child(total);
        row()
            .w_full()
            .flex_shrink_0()
            .h(px(108.))
            .bg(rgb(PANEL))
            .border_t_1()
            .border_color(rgb(LINE))
            .gap(px(if narrow { 16. } else { 28. }))
            .px(px(if narrow { 17. } else { 24. }))
            .child(info)
            .child(
                row().min_w_0().flex_1().justify_center().child(
                    col()
                        .w_full()
                        .max_w(px(700.))
                        .gap(px(7.))
                        .child(self.controls(cx))
                        .child(progress),
                ),
            )
            .child(
                div()
                    .w(px(side))
                    .flex_shrink_0()
                    .child(self.levels(window, cx)),
            )
    }
}
