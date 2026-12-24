use super::*;
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use music_core::{DOUBLE, HALF, MAX, MIN, NORMAL, Repeat, Transport};
use std::path::Path;

fn slider_slot() -> Div {
    div().flex_1().min_w_0().mx(px(-END_PAD))
}

fn seek_limit(duration_ms: u32) -> f32 {
    if duration_ms == 0 {
        1.
    } else {
        duration_ms as f32 / 1000.
    }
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

/// What the player's colours come from. A cover that is still loading keeps
/// the previous colours, so quick skips don't flash the app's own.
#[derive(Clone, PartialEq, Eq)]
enum Source {
    Nothing,
    Plain,
    Loading,
    Cover(Arc<Path>),
}

impl Source {
    fn of(state: &Snapshot) -> Self {
        let Some(track) = state.now_playing() else {
            return Self::Nothing;
        };
        match track.cover_art.as_deref().filter(|id| !id.is_empty()) {
            None => Self::Plain,
            Some(id) => state
                .artwork(Some(id))
                .map_or(Self::Loading, |file| Self::Cover(Path::new(file).into())),
        }
    }
}

struct Tint {
    source: Source,
    from: Palette,
    to: Palette,
    /// Progress of the crossfade when it was last drawn.
    shown: f32,
    changes: usize,
    read: Option<Task<()>>,
}

impl Tint {
    fn new() -> Self {
        Self {
            source: Source::Nothing,
            from: Palette::quiet(),
            to: Palette::quiet(),
            shown: 1.,
            changes: 0,
            read: None,
        }
    }

    fn show(&mut self, next: Palette) {
        if next == self.to {
            return;
        }
        self.from = self.from.mix(self.to, self.shown);
        self.to = next;
        self.shown = 0.;
        self.changes += 1;
    }

    fn scheme(&mut self, window: &mut Window, cx: &mut App) -> Scheme {
        // Every change moves the spring by one, so a skip during a fade
        // continues from the colours on screen.
        let spring = slow_effects("tint".into(), self.changes as f32, window, cx);
        self.shown = (spring + 1. - self.changes as f32).clamp(0., 1.);
        let dark = cx.is_dark();
        if self.shown >= 1. {
            self.to.scheme(dark)
        } else {
            self.from.scheme(dark).mix(self.to.scheme(dark), self.shown)
        }
    }
}

pub struct Player {
    client: Arc<Client>,
    state: Arc<Snapshot>,
    speed: Entity<SliderState>,
    volume: Entity<SliderState>,
    seek: Entity<SliderState>,
    scrub: Scrub,
    tint: Tint,
    position: u32,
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
        });
        let focus = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_seek(window, cx);
            } else {
                this.scrub.release_pointer();
            }
            this.sync_clock(window, cx);
        });
        let mut player = Self {
            state,
            client,
            speed,
            volume,
            seek,
            scrub: Scrub::Idle,
            tint: Tint::new(),
            position: 0,
            clock: None,
            _subscriptions: vec![s1, s2, s3, visibility, focus],
        };
        player.follow_cover(cx);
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
        self.follow_cover(cx);
        self.sync_clock(window, cx);
        cx.notify();
    }

    fn follow_cover(&mut self, cx: &mut Context<Self>) {
        let source = Source::of(&self.state);
        if source == self.tint.source {
            return;
        }
        self.tint.source = source.clone();
        self.tint.read = None;
        match source {
            Source::Nothing => self.tint.show(Palette::quiet()),
            Source::Plain => self.tint.show(Palette::brand()),
            Source::Loading => {}
            Source::Cover(path) => {
                let palette = cx.background_spawn(artwork::read_palette(path));
                self.tint.read = Some(cx.spawn(async move |player, cx| {
                    let palette = palette.await.unwrap_or_else(Palette::brand);
                    let _ = player.update(cx, |player, cx| {
                        player.tint.show(palette);
                        cx.notify();
                    });
                }));
            }
        }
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
        icon: Symbol,
        action: Transport,
        cx: &Context<Self>,
    ) -> Button {
        Button::icon_only(id, icon, label)
            .disabled(
                self.state.current.is_none()
                    || (matches!(action, Transport::Next) && !self.state.can_skip_next),
            )
            .on_click(
                cx.listener(move |this, _, _, _| this.client.send(Command::Transport(action))),
            )
    }

    /// A standard button group: a pressed button borrows width from its
    /// neighbours and the group itself stays put.
    fn controls(&self, s: &Scheme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let repeat = self.state.repeat;
        let playing = self.state.playing;
        let clear = s.primary_container.opacity(0.);
        let toggle = Colors {
            container: clear,
            content: s.on_primary_container,
            selected_container: s.surface_container,
            selected_content: s.on_surface,
        };
        let step = Colors {
            container: layer(s.primary_container, s.on_primary_container, 0.1),
            ..toggle
        };
        let idle = self.state.current.is_none();
        let main = if idle {
            step
        } else {
            Colors {
                container: s.primary,
                content: s.on_primary,
                selected_container: s.primary,
                selected_content: s.on_primary,
            }
        };
        let pressed = window.use_keyed_state("transport", cx, |_, _| None);
        let widths = group_widths([40., 52., 76., 52., 40.], *pressed.read(cx));
        let buttons = [
            self.transport(
                "shuffle",
                "Shuffle",
                Symbol::Shuffle,
                Transport::Shuffle,
                cx,
            )
            .colors(toggle)
            .icon_size(20.)
            .toggled(self.state.shuffled && !idle),
            self.transport(
                "previous",
                "Previous track",
                Symbol::Previous,
                Transport::Previous,
                cx,
            )
            .colors(step),
            self.transport(
                "play",
                if playing { "Pause" } else { "Play" },
                if playing { Symbol::Pause } else { Symbol::Play },
                Transport::Toggle,
                cx,
            )
            .scale(Scale::M)
            .icon_size(32.)
            .colors(main)
            .square(playing),
            self.transport("next", "Next track", Symbol::Next, Transport::Next, cx)
                .colors(step),
            self.transport(
                "repeat",
                match repeat {
                    Repeat::Off => "Repeat",
                    Repeat::All => "Repeat queue",
                    Repeat::One => "Repeat one",
                },
                if repeat == Repeat::One {
                    Symbol::RepeatOne
                } else {
                    Symbol::Repeat
                },
                Transport::Repeat,
                cx,
            )
            .colors(toggle)
            .icon_size(20.)
            .toggled(repeat != Repeat::Off && !idle),
        ];
        row().justify_center().gap_2().children(
            buttons
                .into_iter()
                .zip(widths)
                .enumerate()
                .map(|(index, (button, width))| button.width(width).pressed_in(&pressed, index)),
        )
    }

    fn levels(
        &self,
        s: &Scheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let level = self.state.volume.percent();
        let (label, icon) = match level {
            0 => ("Unmute", Symbol::Mute),
            1..=49 => ("Mute", Symbol::VolumeDown),
            _ => ("Mute", Symbol::VolumeUp),
        };
        let ink = s.on_primary_container;
        let tonal = layer(s.primary_container, ink, 0.1);
        let colors = Colors {
            container: tonal,
            content: ink,
            selected_container: s.surface_container,
            selected_content: s.on_surface,
        };
        let presets = connected(
            [
                (HALF, "HT", "Half Time"),
                (NORMAL, "1×", "Normal speed"),
                (DOUBLE, "DT", "Double Time"),
            ]
            .map(|(rate, label, name)| {
                let button = Button::new(label, Emphasis::Tonal, label)
                    .scale(Scale::Xs)
                    .colors(colors)
                    .fill()
                    .tooltip(name)
                    .accessibility_label(name)
                    .on_click(
                        cx.listener(move |this, _, _, _| this.client.send(Command::Speed(rate))),
                    );
                (button, self.state.speed == rate)
            }),
        );
        let look = Look {
            active: s.primary,
            inactive: layer(s.primary_container, ink, 0.18),
            focus: ink,
            track: 12.,
            handle: 28.,
            wave: 0.,
        };
        let value = |text: String| {
            div()
                .w(px(44.))
                .flex_shrink_0()
                .text_right()
                .type_style(Type::LabelLarge)
                .tabular()
                .child(text)
        };
        let speed = row()
            .w_full()
            .gap_2()
            .child(
                row()
                    .size(px(32.))
                    .flex_shrink_0()
                    .justify_center()
                    .child(Symbol::Speed.el(20.).text_color(ink)),
            )
            .child(slider_slot().child(slider(
                &self.speed,
                "Playback speed, percent",
                look,
                false,
                window,
                cx,
            )))
            .child(value(format!("{:.2}×", self.state.speed as f32 / 100.)));
        let volume = row()
            .w_full()
            .gap_2()
            .child(
                Button::icon_only("mute", icon, label)
                    .scale(Scale::Xs)
                    .colors(on_container(ink))
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ToggleMute))),
            )
            .child(slider_slot().child(slider(
                &self.volume,
                "Volume, percent",
                look,
                false,
                window,
                cx,
            )))
            .child(value(format!("{level}%")));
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
            .child(presets.mb(px(4.)))
            .child(speed)
            .child(volume)
    }

    fn progress(&self, s: &Scheme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let length = self.state.duration();
        let displayed = match self.scrub {
            Scrub::Preview(ms) => ms,
            _ => self.position,
        };
        // The played part ripples while there is sound, and lies flat while
        // the song is paused or being moved.
        let rippling = self.state.playing && !self.scrub.active();
        let wave = default_spatial("ripple".into(), if rippling { 3. } else { 0. }, window, cx);
        let clock = |seconds: u32| {
            div()
                .w(px(CLOCK_WIDTH))
                .flex_shrink_0()
                .type_style(Type::LabelMedium)
                .tabular()
                .child(duration(seconds))
        };
        let release =
            |this: &mut Self, event: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>| {
                if event.button == MouseButton::Left {
                    this.scrub.release_pointer();
                }
            };
        let look = Look {
            active: s.primary,
            inactive: layer(s.primary_container, s.on_primary_container, 0.24),
            focus: s.on_primary_container,
            track: 4.,
            handle: 24.,
            wave: wave.max(0.001),
        };
        row()
            .w_full()
            .gap_2()
            .child(clock(displayed / 1000).text_right())
            .child(
                slider_slot()
                    .capture_any_mouse_down(cx.listener(
                        move |this, event: &MouseDownEvent, _, _| {
                            if event.button == MouseButton::Left && length > 0 {
                                this.scrub = Scrub::Pressed;
                            }
                        },
                    ))
                    .capture_any_mouse_up(cx.listener(release))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(release))
                    .child(slider(
                        &self.seek,
                        "Playback position, seconds",
                        look,
                        length == 0,
                        window,
                        cx,
                    )),
            )
            .child(clock(length))
    }

    fn song(&self, layout: &PlayerLayout, cx: &Context<Self>) -> impl IntoElement + use<> {
        let track = self.state.now_playing();
        row()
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
                    tip(label)(window, cx)
                })
            })
            .w(px(layout.side))
            .flex_shrink_0()
            .min_w_0()
            .gap(px(if layout.narrow { 12. } else { 16. }))
            .when(track.is_some(), |el| {
                el.child(cover(
                    self.state
                        .artwork(track.and_then(|t| t.cover_art.as_deref())),
                    if layout.narrow { 64. } else { 80. },
                    16.,
                    cx,
                ))
            })
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_ellipsis()
                            .type_style(Type::TitleMedium)
                            .child(
                                track
                                    .map_or("Nothing playing", |t| t.title.as_str())
                                    .to_owned(),
                            ),
                    )
                    .child(match track {
                        Some(t) => div().truncate().child(if self.state.show_buffering {
                            "Buffering…".into()
                        } else {
                            t.artist.clone()
                        }),
                        None => div().child("Pick an album to start"),
                    }),
            )
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = PlayerLayout::new(window.viewport_size().width.into());
        let s = self.tint.scheme(window, cx);
        let song = self.song(&layout, cx);
        row()
            .w_full()
            .h(px(PLAYER_HEIGHT))
            .rounded(px(28.))
            .bg(s.primary_container)
            .text_color(s.on_primary_container)
            .gap(px(layout.gap))
            .px(px(layout.padding))
            .child(song)
            .child(
                row().min_w_0().flex_1().justify_center().child(
                    col()
                        .w(px(layout.center))
                        .gap(px(4.))
                        .child(self.controls(&s, window, cx))
                        .child(self.progress(&s, window, cx)),
                ),
            )
            .child(
                div()
                    .w(px(layout.side))
                    .flex_shrink_0()
                    .child(self.levels(&s, window, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{PlayerLayout, Scrub, seek_limit, tick_interval};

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
        assert_eq!(delay(181, 100), 211);
        assert_eq!(delay(181, 200), 105);
        assert_eq!(delay(0, 100), 250);
        assert_eq!(tick_interval(width, 20, 150, false).as_millis(), 500);
    }
}
