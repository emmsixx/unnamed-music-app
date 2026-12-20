use super::*;
use gpui_component::{
    button::ButtonCustomVariant,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
};
use music_core::{DOUBLE, HALF, MAX, MIN, NORMAL, Repeat, Transport};

// Give active modes a solid silhouette even with the pointer elsewhere.
fn mode_button(button: Button, on: bool, cx: &App) -> Button {
    if !on {
        return button.ghost();
    }
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .color(rgb(ACCENT).into())
                .foreground(rgb(GROUND).into())
                .active(rgb(ACCENT).into()),
        )
        .selected(true)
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

    fn action(
        &self,
        id: &'static str,
        icon: Glyph,
        label: &'static str,
        action: Transport,
        cx: &Context<Self>,
    ) -> Button {
        icon_button(id, label, icon)
            .disabled(self.state.current.is_none())
            .on_click(
                cx.listener(move |this, _, _, _| this.client.send(Command::Transport(action))),
            )
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let track = self.state.now_playing();
        let active = self.state.playing;
        let repeat = self.state.repeat;
        let info = row()
            .w(px(220.))
            .min_w_0()
            .gap_3()
            .child(cover(
                self.state
                    .artwork(track.and_then(|t| t.cover_art.as_deref())),
                52.,
            ))
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                track
                                    .map_or("Nothing playing", |t| t.title.as_str())
                                    .to_string(),
                            ),
                    )
                    .child(
                        secondary(if self.client.buffering() {
                            "Buffering…".into()
                        } else {
                            track.map_or(String::new(), |t| t.artist.clone())
                        })
                        .truncate(),
                    ),
            );
        let controls = row()
            .gap_2()
            .justify_center()
            .child(
                mode_button(
                    self.action("shuffle", Glyph::Shuffle, "Shuffle", Transport::Shuffle, cx),
                    self.state.shuffled,
                    cx,
                )
                .toggled(self.state.shuffled)
                .small(),
            )
            .child(self.action(
                "previous",
                Glyph::SkipBack,
                "Previous track",
                Transport::Previous,
                cx,
            ))
            .child(
                self.action(
                    "play",
                    if active { Glyph::Pause } else { Glyph::Play },
                    if active { "Pause" } else { "Play" },
                    Transport::Toggle,
                    cx,
                )
                .primary()
                .large(),
            )
            .child(self.action(
                "next",
                Glyph::SkipForward,
                "Next track",
                Transport::Next,
                cx,
            ))
            .child(
                mode_button(
                    self.action(
                        "repeat",
                        if repeat == Repeat::One {
                            Glyph::Repeat1
                        } else {
                            Glyph::Repeat
                        },
                        match repeat {
                            Repeat::Off => "Repeat",
                            Repeat::All => "Repeat queue",
                            Repeat::One => "Repeat one",
                        },
                        Transport::Repeat,
                        cx,
                    ),
                    repeat != Repeat::Off,
                    cx,
                )
                .toggled(repeat != Repeat::Off)
                .small(),
            );
        let position = row()
            .gap_2()
            .w_full()
            .child(
                secondary(duration(self.position / 1000))
                    .text_xs()
                    .w(px(38.))
                    .text_right(),
            )
            .child(
                div().flex_1().child(
                    Slider::new(&self.seek)
                        .disabled(track.is_none_or(|t| t.duration == 0))
                        .accessibility_label("Seek"),
                ),
            )
            .child(
                secondary(duration(track.map_or(0, |t| t.duration)))
                    .text_xs()
                    .w(px(38.)),
            );
        let rates =
            row()
                .gap_1()
                .children(
                    [(HALF, "HT"), (NORMAL, "1×"), (DOUBLE, "DT")].map(|(rate, label)| {
                        let selected = self.state.speed == rate;
                        mode_button(Button::new(label).small().label(label), selected, cx)
                            .aria_selected(selected)
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.client.send(Command::Speed(rate))
                            }))
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .text_right()
                        .text_color(rgb(ACCENT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{:.2}×", self.state.speed as f32 / 100.)),
                );
        let level = self.state.volume.percent();
        let (label, glyph) = match level {
            0 => ("Unmute", Glyph::VolumeX),
            1..=49 => ("Mute", Glyph::Volume1),
            _ => ("Mute", Glyph::Volume2),
        };
        let volume = row()
            .gap_3()
            .w_full()
            .child(
                icon_button("mute", label, glyph)
                    .small()
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ToggleMute))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Slider::new(&self.volume).accessibility_label("Volume, percent")),
            )
            .child(
                secondary(format!("{level}%"))
                    .text_xs()
                    .w(px(38.))
                    .text_right(),
            );
        row()
            .w_full()
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .border_t_1()
            .border_color(rgb(LINE))
            .gap_6()
            .px_5()
            .py_3()
            .child(info)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(controls)
                    .child(position),
            )
            .child(
                col()
                    .w(px(220.))
                    .gap_1()
                    .child(rates)
                    .child(Slider::new(&self.speed).accessibility_label("Playback speed, percent"))
                    .child(volume),
            )
    }
}
