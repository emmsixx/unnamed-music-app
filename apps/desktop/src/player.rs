use super::*;
use gpui_base::{LogicalStyledExt, Slider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_component::tooltip::Tooltip;
use music_core::{MAX, MIN, Repeat, Transport};

mod play_icon;
mod speed;

// Include the ends of the thumb in the hit target. The indicator's measured
// bounds stay unchanged, so dragging and keyboard steps keep their precision.
const END_PAD: f32 = 12.;

fn slider_slot() -> Div {
    div().flex_1().min_w_0().mx(px(-END_PAD))
}

enum RangeKind {
    Position { disabled: bool, wave: f32 },
    Volume,
    Speed(FocusHandle),
}

// The played part of the seek track clips a single repeating vector. GPUI's
// compositor translates it by one wavelength without ticking the playback
// clock or laying out a view. Keep the source longer than the widest rail.
const WAVELENGTH: f32 = 32.;
const WAVE_WIDTH: f32 = 640.;

fn played_track(fraction: f32, color: u32, wave: f32, cx: &App) -> Div {
    div()
        .absolute()
        .h_full()
        .inset_s(px(0.), cx)
        .w(relative(fraction))
        .overflow_hidden()
        .rounded_full()
        .bg(Hsla::from(rgb(color)).opacity(1. - wave))
        .when(wave > 0. && fraction > 0., |el| {
            el.child(
                svg()
                    .path("music/progress-wave.svg")
                    .absolute()
                    .left(px(-4.))
                    .top_0()
                    .w(px(WAVE_WIDTH))
                    .h(px(16.))
                    .text_color(rgb(color))
                    .opacity(wave)
                    .with_timed_transformation(
                        TimedTransformation::new(Duration::from_millis(1200))
                            .to(Transformation::translate(point(px(-WAVELENGTH), px(0.))))
                            .with_max_fps(30.),
                    ),
            )
        })
}

// Shared paint for the live controls and the speed popover's inert exit.
fn rail_fill(fraction: f32, height: f32, wave: f32, inactive: u32, cx: &App) -> Div {
    let p = colors(cx);
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .absolute()
                .h_full()
                .rounded_full()
                .inset_e(px(0.), cx)
                .w(relative(1. - fraction))
                .bg(rgb(inactive)),
        )
        .child(played_track(fraction, p.primary, wave, cx))
        .when(fraction < 0.95, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_e(px(4.), cx)
                    .top(px(height / 2. - 2.))
                    .size(px(4.))
                    .rounded_full()
                    .bg(rgb(p.on_secondary_container)),
            )
        })
}

fn thumb_mark(handle: f32, background: u32, primary: u32) -> Div {
    row()
        .w(px(12.))
        .h(px(handle))
        .justify_center()
        .bg(rgb(background))
        .rounded_full()
        .child(div().w(px(4.)).h_full().rounded_full().bg(rgb(primary)))
}

// Split the painted track at the handle. GPUI still owns keyboard, touch,
// dragging and accessibility. The thumb and fill share the same measured bounds.
fn slider(
    state: &Entity<SliderState>,
    kind: RangeKind,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let p = colors(cx);
    let (label, height, handle, target, background) = match kind {
        RangeKind::Position { .. } => ("Playback position, seconds", 16., 44., 48., p.container),
        RangeKind::Volume => ("Volume, percent", 8., 24., 32., p.container),
        RangeKind::Speed(_) => ("Playback speed, percent", 8., 24., 32., p.high),
    };
    let disabled = matches!(kind, RangeKind::Position { disabled: true, .. });
    let wave = match kind {
        RangeKind::Position { wave, .. } => wave,
        _ => 0.,
    };
    let inactive = match kind {
        RangeKind::Position { disabled: true, .. } => p.high,
        // The elevated panel and secondary container are only two tones apart.
        RangeKind::Speed(_) => p.outline_variant,
        _ => p.secondary_container,
    };
    let focus = match kind {
        RangeKind::Speed(focus) => focus,
        _ => window
            .use_keyed_state(("range-focus", state.entity_id()), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone(),
    };
    let focused = focus.is_focused(window) && window.last_input_was_keyboard();
    let fraction = state.read(cx).percentage().end;
    let rail = SliderIndicator::new(state)
        .relative()
        .w_full()
        .h(px(height))
        .rounded_full()
        .when(disabled, |rail| rail.bg(rgb(inactive)))
        .when(!disabled, |rail| {
            rail.child(rail_fill(fraction, height, wave, inactive, cx))
                .child(
                    SliderThumb::new(state)
                        .inset_s(relative(fraction), cx)
                        .ms(px(-12.), cx)
                        .absolute()
                        .top(px((height - target) / 2.))
                        .w(px(24.))
                        .h(px(target))
                        .rounded_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .cursor_pointer()
                        .when(focused, |el| el.border_2().border_color(rgb(p.primary)))
                        .hover(|el| el.bg(p.hover()))
                        .child(thumb_mark(handle, background, p.primary)),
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
                .px(px(END_PAD))
                .w_full()
                .h(px(target))
                .when(!disabled, |el| el.cursor_pointer())
                .child(rail),
        )
}

fn seek_limit(duration_ms: u32) -> f32 {
    if duration_ms == 0 {
        1.
    } else {
        duration_ms as f32 / 1000.
    }
}

fn mode_button(button: Button, selected: bool) -> Button {
    button.when(selected, |b| b.secondary()).toggled(selected)
}

// Roughly half a physical pixel per tick. The device advances source time
// independently. Changes to playback state arrive on their own subscription.
fn tick_interval(width: f32, seconds: u32, speed: u16, active: bool) -> Duration {
    let ms = if !active {
        500.
    } else if seconds == 0 {
        250.
    } else {
        (seconds as f32 * 50_000. / (width * f32::from(speed))).clamp(80., 250.)
    };
    Duration::from_millis(ms.round() as u64)
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Scrub {
    #[default]
    Idle,
    Pressed,
    Preview(u32),
    // Escape can arrive between a press and GPUI starting its drag. Ignore
    // the remaining movement from this press, even outside the slider.
    Cancelled,
}

impl Scrub {
    fn active(self) -> bool {
        matches!(self, Self::Pressed | Self::Preview(_))
    }

    fn change(&mut self, seconds: f32) -> bool {
        if *self == Self::Cancelled {
            return false;
        }
        *self = Self::Preview((seconds * 1000.).round() as u32);
        true
    }

    fn cancel(&mut self) -> bool {
        if !self.active() {
            return false;
        }
        *self = Self::Cancelled;
        true
    }

    fn commit(&mut self) -> Option<u32> {
        match std::mem::take(self) {
            Self::Preview(ms) => Some(ms),
            _ => None,
        }
    }

    fn release_pointer(&mut self) {
        // A real drag still needs GPUI's slider release, which is delivered
        // after mouse-up. A thumb press without movement ends here.
        if !matches!(self, Self::Preview(_)) {
            *self = Self::Idle;
        }
    }
}

pub struct Player {
    client: Arc<Client>,
    state: Arc<Snapshot>,
    speed: Entity<SliderState>,
    speed_focus: FocusHandle,
    speed_open: bool,
    speed_reveal: f32,
    play_pressed: bool,
    volume: Entity<SliderState>,
    seek: Entity<SliderState>,
    scrub: Scrub,
    position: u32,
    caption_offset: f32,
    clock: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Player {
    pub fn new(client: Arc<Client>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = client.snapshot();
        let speed = cx.new(|_| {
            SliderState::new()
                .min(MIN.into())
                .max(MAX.into())
                .step(1.)
                .default_value(state.speed as f32)
        });
        // Real seconds for accessibility. A continuous slider keeps pointer
        // precision and GPUI gives arrow keys 1% steps (10% for Page Up/Down).
        let seek = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(seek_limit(state.duration_ms()))
                .step(0.)
        });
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
        let s2 = cx.subscribe_in(
            &seek,
            window,
            |this: &mut Self, _, ev: &SliderEvent, window, cx| {
                if this.state.duration_ms() == 0 {
                    this.scrub = Scrub::Idle;
                    return;
                }
                match ev {
                    SliderEvent::Change(SliderValue::Single(seconds)) => {
                        if !this.scrub.change(*seconds) {
                            this.tick(window, cx);
                        }
                        cx.notify();
                    }
                    SliderEvent::Release(_) => {
                        // A duration can be corrected during a drag.
                        // Commit exactly the time shown in the preview.
                        if let Some(target) = this.scrub.commit() {
                            this.position = target;
                            this.client.send(this.state.seek(target));
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            },
        );
        let s3 = cx.subscribe(&volume, |this: &mut Self, _, ev: &SliderEvent, _| {
            if let SliderEvent::Change(SliderValue::Single(level)) = ev {
                this.client.send(Command::Volume(level.round() as u8));
            }
        });
        let visibility = cx.observe_window_visibility(window, |this, _, window, cx| {
            this.sync_clock(window, cx);
            cx.notify();
        });
        let focus = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.play_pressed = false;
                this.cancel_seek(window, cx);
            } else {
                // Base follows Linux portal changes live. Refresh the native
                // preference on return from Windows or macOS Settings.
                gpui_base::apply_system_reduce_motion(cx);
                this.scrub.release_pointer();
            }
            this.sync_clock(window, cx);
            cx.notify();
        });
        let mut player = Self {
            state,
            client,
            speed,
            speed_focus: cx.focus_handle(),
            speed_open: false,
            speed_reveal: 0.,
            play_pressed: false,
            volume,
            seek,
            scrub: Scrub::Idle,
            position: 0,
            caption_offset: 0.,
            clock: None,
            _subscriptions: vec![s1, s2, s3, visibility, focus],
        };
        player.sync_clock(window, cx);
        player
    }

    pub(super) fn cancel_seek(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.scrub.cancel() {
            return false;
        }
        cx.stop_active_drag(window);
        self.tick(window, cx);
        cx.notify();
        true
    }

    pub fn update(&mut self, state: Arc<Snapshot>, window: &mut Window, cx: &mut Context<Self>) {
        if !state.connected {
            self.speed_open = false;
            self.speed_reveal = 0.;
            self.play_pressed = false;
        }
        if self.state.track_revision != state.track_revision {
            self.caption_offset = match (self.state.current, state.current) {
                (Some(old), Some(new)) if state.connected && window.is_visible() => {
                    if !Arc::ptr_eq(&self.state.queue, &state.queue) {
                        24.
                    } else {
                        match new.cmp(&old) {
                            std::cmp::Ordering::Less => -24.,
                            std::cmp::Ordering::Equal => 0.,
                            std::cmp::Ordering::Greater => 24.,
                        }
                    }
                }
                _ => 0.,
            };
        }
        if !window.is_window_active() || self.state.track_revision != state.track_revision {
            self.cancel_seek(window, cx);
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
        self.state = state;
        self.sync_clock(window, cx);
        cx.notify();
    }

    fn sync_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tick(window, cx);
        if !self.state.playing || self.state.buffering || !window.is_visible() {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn_in(window, async move |player, cx| {
                let mut delay = Duration::from_millis(80);
                loop {
                    cx.background_executor().timer(delay).await;
                    let Ok(next) = player.update_in(cx, |this, window, cx| {
                        this.tick(window, cx);
                        let layout = PlayerLayout::new(window.viewport_size().width.into());
                        tick_interval(
                            layout.seek * window.scale_factor(),
                            this.state.duration(),
                            this.state.speed,
                            window.is_window_active(),
                        )
                    }) else {
                        break;
                    };
                    delay = next;
                }
            }));
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.scrub.active() {
            let position = self.client.position_ms();
            let length = seek_limit(self.state.duration_ms());
            let seconds = (position as f32 / 1000.).min(length);
            let slider = self.seek.read(cx);
            if slider.max_value() != length || slider.value().end() != seconds {
                self.seek.update(cx, |s, cx| {
                    if s.max_value() != length {
                        s.set_max(length, window, cx);
                    }
                    s.set_value(seconds, window, cx);
                });
                cx.notify();
            }
            if self.position / 1_000 != position / 1_000 {
                cx.notify();
            }
            self.position = position;
        }
    }

    fn transport(
        &self,
        id: &'static str,
        label: &'static str,
        action: Transport,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .with_size(px(32.))
            .size(px(44.))
            .rounded(px(22.))
            .accessibility_label(label)
            .tooltip(label)
            .disabled(
                self.state.current.is_none()
                    || (matches!(action, Transport::Next) && !self.state.can_skip_next),
            )
            .on_click(
                cx.listener(move |this, _, _, _| this.client.send(Command::Transport(action))),
            )
    }

    fn controls(&self, progress: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let repeat = self.state.repeat;
        let title = if self.state.playing { "Pause" } else { "Play" };
        // Press takes effect immediately. Let the spring remember that pose so
        // a release continues straight to the new shape, including on cancel.
        let radius = gpui_base::spring(
            "play-radius",
            if self.play_pressed {
                12_f32
            } else if self.state.playing {
                16.
            } else {
                28.
            },
            motion::FAST
                .spring()
                .with_travel(!self.play_pressed)
                .with_epsilon(0.05),
            window,
            cx,
        );
        let release =
            |this: &mut Self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
                if this.play_pressed && event.button == MouseButton::Left {
                    this.play_pressed = false;
                    cx.notify();
                }
            };
        let play = self
            .transport("play", title, Transport::Toggle, cx)
            .primary()
            .with_size(px(44.))
            .w(px(88.))
            .h(px(56.))
            .rounded(px(radius.min(28.)))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if this.state.current.is_some() && event.button == MouseButton::Left {
                    this.play_pressed = true;
                    cx.notify();
                }
            }))
            .capture_any_mouse_up(cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
            .child(play_icon::glyph(progress));
        let prev = self
            .transport("previous", "Previous track", Transport::Previous, cx)
            .icon(Icon::new(Glyph::Previous));
        let next = self
            .transport("next", "Next track", Transport::Next, cx)
            .icon(Icon::new(Glyph::Next));
        let shuffle = self
            .transport("shuffle", "Shuffle", Transport::Shuffle, cx)
            .icon(Icon::new(Glyph::Shuffle));
        let repeat_button = self
            .transport(
                "repeat",
                match repeat {
                    Repeat::Off => "Repeat",
                    Repeat::All => "Repeat queue",
                    Repeat::One => "Repeat one",
                },
                Transport::Repeat,
                cx,
            )
            .icon(Icon::new(if repeat == Repeat::One {
                Glyph::Repeat1
            } else {
                Glyph::Repeat
            }));
        row()
            .justify_center()
            .gap_2()
            .child(mode_button(shuffle, self.state.shuffled))
            .child(prev.with_size(px(40.)).size(px(48.)).rounded(px(24.)))
            .child(play)
            .child(next.with_size(px(40.)).size(px(48.)).rounded(px(24.)))
            .child(mode_button(repeat_button, repeat != Repeat::Off))
    }

    fn levels(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let level = self.state.volume.percent();
        let (label, glyph) = match level {
            0 => ("Unmute", Glyph::VolumeX),
            1..=49 => ("Mute", Glyph::Volume1),
            _ => ("Mute", Glyph::Volume2),
        };
        let volume = row()
            .w_full()
            .gap_2()
            .child(
                icon_button("mute", label, glyph)
                    .with_size(px(28.))
                    .size(px(32.))
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ToggleMute))),
            )
            .child(slider_slot().child(slider(&self.volume, RangeKind::Volume, window, cx)))
            .child(secondary(cx, format!("{level}%")).w(px(51.)).text_right());
        col()
            .id("playback-levels")
            .when(self.state.playing, |levels| {
                levels
                    .on_hover(cx.listener(|this, inside, _, _| {
                        if *inside {
                            this.client.prepare_adjustment();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.client.prepare_adjustment()),
                    )
            })
            .w_full()
            .items_end()
            .gap_2()
            .font_features(tabular_numbers())
            .child(self.speed_control(window, cx))
            .child(volume)
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let narrow = width < 1000.;
        let layout = PlayerLayout::new(width);
        let side = layout.side;
        let playing = gpui_base::spring(
            "transport-shape",
            if self.state.playing { 1_f32 } else { 0. },
            motion::FAST.spring(),
            window,
            cx,
        );
        let sleeve = if narrow { 64. } else { 80. };
        let track_offset = self.caption_offset;
        let track = self.state.now_playing();
        let info = row()
            .id(("playing-song", self.state.track_revision))
            .when_some(track, |info, song| {
                // Capture the shared track, and only format the full title
                // on hover. The position clock repaints this row regularly.
                let song = song.clone();
                info.tooltip(move |window, cx| {
                    let label = if song.artist.is_empty() {
                        song.title.clone()
                    } else {
                        format!("{} — {}", song.title, song.artist)
                    };
                    Tooltip::new(label).build(window, cx)
                })
            })
            .w(px(side))
            .flex_shrink_0()
            .min_w_0()
            .gap_3()
            .child(
                row()
                    .size(px(sleeve))
                    .flex_shrink_0()
                    .justify_center()
                    .child(cover(
                        cx,
                        self.state
                            .artwork(track.and_then(|t| t.cover_art.as_deref())),
                        if track.is_none() || cx.reduce_motion() {
                            sleeve
                        } else {
                            sleeve * (0.9 + 0.1 * playing)
                        },
                    )),
            )
            .child(
                div().min_w_0().flex_1().overflow_hidden().child(
                    col()
                        .min_w_0()
                        .w_full()
                        .gap_1()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(if narrow { 14. } else { 16. }))
                                .line_height(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .when(track.is_none(), |el| {
                                    el.text_color(rgb(colors(cx).on_surface_variant))
                                        .font_weight(FontWeight::MEDIUM)
                                })
                                .child(
                                    track
                                        .map_or("Nothing playing", |t| t.title.as_str())
                                        .to_owned(),
                                ),
                        )
                        .when_some(track, |column, t| {
                            column.child(
                                secondary(
                                    cx,
                                    if self.state.show_buffering {
                                        "Buffering…".into()
                                    } else {
                                        t.artist.clone()
                                    },
                                )
                                .truncate(),
                            )
                        })
                        .with_spring(
                            "track-caption",
                            motion::STANDARD.toward(1.).from(if track_offset == 0. {
                                1.
                            } else {
                                0.
                            }),
                            move |el, t| {
                                el.relative()
                                    .left(px(track_offset * (1. - t)))
                                    .opacity(0.45 + 0.55 * t.clamp(0., 1.))
                            },
                        ),
                ),
            );
        let length = self.state.duration();
        let wave = self.state.playing
            && !self.state.buffering
            && !self.scrub.active()
            && window.is_visible()
            && window.is_window_active()
            && !cx.reduce_motion();
        let wave = gpui_base::spring(
            "playing-wave",
            if wave { 1_f32 } else { 0. },
            motion::EFFECTS.spring(),
            window,
            cx,
        )
        .clamp(0., 1.);
        let displayed = match self.scrub {
            Scrub::Preview(ms) => ms,
            _ => self.position,
        };
        let elapsed = secondary(cx, duration(displayed / 1000))
            .text_xs()
            .w(px(CLOCK_WIDTH))
            .text_right();
        let total = secondary(cx, duration(length)).text_xs().w(px(CLOCK_WIDTH));
        let release =
            |this: &mut Self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
                if event.button == MouseButton::Left {
                    let pressed = this.scrub == Scrub::Pressed;
                    this.scrub.release_pointer();
                    if pressed {
                        cx.notify();
                    }
                }
            };
        let progress = row()
            .w_full()
            .font_features(tabular_numbers())
            .gap_3()
            .child(elapsed)
            .child(
                slider_slot()
                    .capture_any_mouse_down(cx.listener(
                        move |this, event: &MouseDownEvent, _, cx| {
                            if event.button == MouseButton::Left && length > 0 {
                                this.scrub = Scrub::Pressed;
                                cx.notify();
                            }
                        },
                    ))
                    .capture_any_mouse_up(cx.listener(release))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(release))
                    .child(slider(
                        &self.seek,
                        RangeKind::Position {
                            disabled: length == 0,
                            wave,
                        },
                        window,
                        cx,
                    )),
            )
            .child(total);
        row()
            .w_full()
            .flex_shrink_0()
            .h(px(PLAYER_HEIGHT))
            .bg(rgb(colors(cx).container))
            .gap(px(layout.gap))
            .px(px(layout.padding))
            .child(info)
            .child(
                row().min_w_0().flex_1().justify_center().child(
                    col()
                        .w_full()
                        .max_w(px(700.))
                        .gap(px(4.))
                        .child(self.controls(playing, window, cx))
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

#[cfg(test)]
mod tests {
    use super::{PlayerLayout, Scrub, seek_limit, tick_interval};

    #[test]
    fn progress_wave_covers_the_entire_rail_at_the_end_of_each_cycle() {
        for width in [850., 1000., 1190., 1440., 3840.] {
            let layout = PlayerLayout::new(width);
            assert!(layout.seek + 4. + super::WAVELENGTH <= super::WAVE_WIDTH);
        }
    }

    #[test]
    fn escape_or_blur_discards_every_remaining_movement_in_a_press() {
        for mut scrub in [Scrub::Pressed, Scrub::Preview(50_000)] {
            assert!(scrub.cancel());
            assert!(!scrub.active());
            assert!(!scrub.change(60.));
            scrub.release_pointer();
            assert_eq!(scrub.commit(), None);
            // Keyboard and accessibility changes need no pointer press.
            assert!(scrub.change(1.81));
            assert_eq!(scrub.commit(), Some(1_810));
        }
    }

    #[test]
    fn a_drag_only_commits_the_last_preview_once() {
        let mut scrub = Scrub::Pressed;
        assert!(scrub.change(106.678));
        assert!(scrub.change(45.830));
        scrub.release_pointer();
        assert_eq!(scrub.commit(), Some(45_830));
        assert_eq!(scrub.commit(), None);
        assert!(!scrub.active());
        let mut held = Scrub::Pressed;
        held.release_pointer();
        assert!(!held.active());
        assert_eq!(held.commit(), None);
    }

    #[test]
    fn seek_slider_maps_fractional_endpoints_to_source_milliseconds() {
        for ms in [1, 379, 1_750, 8_855, 351_897] {
            let mut scrub = Scrub::Pressed;
            assert!(scrub.change(seek_limit(ms)));
            assert_eq!(scrub.commit(), Some(ms));
        }
        assert!(seek_limit(0).is_finite() && seek_limit(0) > 0.);
    }

    #[test]
    fn clock_frequency_tracks_the_visible_motion_of_the_thumb() {
        let width = PlayerLayout::new(1190.).seek;
        let delay = |seconds, speed| tick_interval(width, seconds, speed, true).as_millis();
        assert_eq!(delay(20, 200), 80);
        assert_eq!(delay(181, 50), 250);
        assert_eq!(delay(181, 100), 193);
        assert_eq!(delay(181, 200), 96);
        assert_eq!(delay(0, 100), 250);
        assert_eq!(tick_interval(width, 20, 150, false).as_millis(), 500);
    }
}
