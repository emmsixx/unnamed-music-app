use super::*;
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use music_core::{Favorite, MAX, MIN, Repeat, Transport};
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

/// What the player's colors come from. A cover that is still loading keeps
/// the previous colors, so quick skips don't flash the app's own.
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
    fn new(rest: Palette) -> Self {
        Self {
            source: Source::Nothing,
            from: rest,
            to: rest,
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
        // Every change moves the fade by one, so a skip in the middle of it
        // continues from the colors on screen.
        let reached = slow_effects("tint".into(), self.changes as f32, window, cx);
        self.shown = (reached + 1. - self.changes as f32).clamp(0., 1.);
        let shade = cx.shade();
        if self.shown >= 1. {
            self.to.shaded(shade)
        } else {
            let from = self.from.shaded(shade);
            from.mix(self.to.shaded(shade), self.shown)
        }
    }
}

/// One song giving way to the next. A skip pushes the old one out ahead of
/// the new one, in the direction of the skip.
struct Handover {
    since: Moment,
    /// Where the new song comes from: 1 for the right, -1 for the left.
    side: f32,
    title: String,
    artist: String,
    cover: Option<String>,
    /// Two songs of one album leave the cover alone.
    same_cover: bool,
}

impl Handover {
    fn between(old: &Snapshot, new: &Snapshot, cx: &App) -> Option<Self> {
        let (before, after) = (old.now_playing(), new.now_playing());
        if before.map(|song| &song.id) == after.map(|song| &song.id) {
            return None;
        }
        let art = |song: Option<&music_core::Track>| song.and_then(|song| song.cover_art.clone());
        Some(Self {
            since: Moment::now(cx),
            // A new queue always comes from the front.
            side: if Arc::ptr_eq(&old.queue, &new.queue) && new.current < old.current {
                -1.
            } else {
                1.
            },
            title: before.map_or_else(String::new, |song| song.title.clone()),
            artist: before.map_or_else(String::new, |song| song.artist.clone()),
            cover: old
                .artwork(before.and_then(|song| song.cover_art.as_deref()))
                .map(str::to_owned),
            same_cover: before.is_some() && art(before) == art(after),
        })
    }
}

pub(super) fn favorite_label(status: Favorite) -> (&'static str, Symbol) {
    match status {
        Favorite::Ready(true) => ("Remove from favorites", Symbol::FavoriteFill),
        Favorite::Ready(false) => ("Add to favorites", Symbol::Favorite),
        Favorite::Unavailable => ("Refresh favorite status", Symbol::Refresh),
        Favorite::Loading => ("Checking favorite status…", Symbol::Favorite),
        Favorite::Saving(_) => ("Saving favorite…", Symbol::Favorite),
    }
}

pub(super) fn change_favorite(client: &Client, track_revision: u64, status: Favorite) {
    client.send(match status {
        Favorite::Ready(on) => Command::SetFavorite {
            track_revision,
            favorite: !on,
        },
        Favorite::Unavailable => Command::RefreshFavorite { track_revision },
        Favorite::Loading | Favorite::Saving(_) => return,
    });
}

pub struct Player {
    client: Arc<Client>,
    shell: WeakEntity<Shell>,
    pub(super) song_focus: FocusHandle,
    state: Arc<Snapshot>,
    favorite_focus: FocusHandle,
    speed: Entity<SliderState>,
    speed_focus: FocusHandle,
    sleep_focus: FocusHandle,
    volume: Entity<SliderState>,
    seek: Entity<SliderState>,
    scrub: Scrub,
    tint: Tint,
    handover: Option<Handover>,
    position: u32,
    clock: Option<Task<()>>,
    /// Repaints as the sleep timer passes each minute.
    countdown: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Player {
    pub fn new(
        client: Arc<Client>,
        shell: WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
            favorite_focus: cx.focus_handle(),
            shell,
            song_focus: cx.focus_handle().tab_stop(true),
            speed,
            speed_focus: cx.focus_handle(),
            sleep_focus: cx.focus_handle(),
            volume,
            seek,
            scrub: Scrub::Idle,
            tint: Tint::new(cx.accent().palette().at_rest()),
            handover: None,
            position: 0,
            clock: None,
            countdown: None,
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
        if let Some(handover) = Handover::between(&self.state, &state, cx) {
            self.handover = Some(handover);
        }
        if self.state.sleep != state.sleep {
            self.countdown = state.sleep.and_then(|sleep| sleep::countdown(sleep, cx));
        }
        self.state = state;
        self.follow_cover(cx);
        self.sync_clock(window, cx);
        cx.notify();
    }

    /// Without a cover to follow, the player wears the theme color.
    pub fn follow_accent(&mut self, cx: &mut Context<Self>) {
        self.tint.source = Source::Loading;
        self.follow_cover(cx);
        cx.notify();
    }

    fn follow_cover(&mut self, cx: &mut Context<Self>) {
        let mut source = Source::of(&self.state);
        if cx.global::<appearance::Choices>().player == appearance::PlayerColor::Theme
            && source != Source::Nothing
        {
            source = Source::Plain;
        }
        if source == self.tint.source {
            return;
        }
        self.tint.source = source.clone();
        self.tint.read = None;
        match source {
            Source::Nothing => self.tint.show(cx.accent().palette().at_rest()),
            Source::Plain => self.tint.show(cx.accent().palette()),
            Source::Loading => {}
            Source::Cover(path) => {
                let palette = cx.background_spawn(artwork::read_palette(path));
                self.tint.read = Some(cx.spawn(async move |player, cx| {
                    let palette = palette.await;
                    let _ = player.update(cx, |player, cx| {
                        let palette = palette.unwrap_or_else(|| cx.accent().palette());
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
    /// neighbors and the group itself stays put.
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
        narrow: bool,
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
        let look = Look {
            active: s.primary,
            inactive: layer(s.primary_container, ink, 0.18),
            focus: ink,
            track: 12.,
            handle: 28.,
            wave: 0.,
            flowing: false,
            bubble: Some(Bubble {
                unit: "%",
                container: s.inverse_surface,
                content: s.inverse_on_surface,
            }),
        };
        let speed = speed::speed_button(
            (&self.client, &self.speed, &self.speed_focus),
            self.state.speed,
            narrow,
            *s,
            window,
            cx,
        );
        let sleep = sleep::sleep_button(
            &self.client,
            &self.sleep_focus,
            self.state.sleep,
            *s,
            window,
            cx,
        );
        row()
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
            .gap_1()
            .child(speed)
            .child(sleep)
            .child(
                Button::icon_only("mute", icon, label)
                    .scale(Scale::Xs)
                    .colors(on_container(ink))
                    .on_click(cx.listener(|this, _, _, _| this.client.send(Command::ToggleMute))),
            )
            .child(slider_slot().ml_0().child(slider(
                &self.volume,
                "Volume, percent",
                look,
                None,
                false,
                window,
                cx,
            )))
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
            // Nobody is looking at it behind another window.
            flowing: wave > 0.05 && window.is_window_active() && window.is_visible(),
            bubble: None,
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
                        None,
                        length == 0,
                        window,
                        cx,
                    )),
            )
            .child(clock(length))
    }

    fn favorite(&self, status: Favorite, s: &Scheme, cx: &Context<Self>) -> Button {
        let track_revision = self.state.track_revision;
        let id = ("favorite", track_revision);
        let (label, icon) = favorite_label(status);
        let button = Button::icon_only(id, icon, label);
        let button = if let Favorite::Ready(on) = status {
            button.toggled(on)
        } else {
            button
        };
        let button = match status {
            Favorite::Ready(_) | Favorite::Unavailable => {
                button.on_click(cx.listener(move |this, _, _, _| {
                    change_favorite(&this.client, track_revision, status);
                }))
            }
            Favorite::Loading | Favorite::Saving(_) => button.busy(true),
        };
        // A new song retires the press target but keeps keyboard focus.
        button.track_focus(&self.favorite_focus).colors(Colors {
            container: s.primary_container.opacity(0.),
            content: s.on_primary_container,
            selected_container: s.primary,
            selected_content: s.on_primary,
        })
    }

    fn song(
        &self,
        layout: &PlayerLayout,
        s: &Scheme,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let track = self.state.now_playing();
        let side = if layout.narrow { 64. } else { 80. };
        let handover = self
            .handover
            .as_ref()
            .filter(|handover| handover.since.running(cx));
        let since = handover.map_or_else(Moment::default, |handover| handover.since);
        let from = handover.map_or(0., |handover| handover.side);
        // The words of the last song are gone before the next ones are legible.
        let leaving = (since.fade(0., cx) * 1.8).min(1.);
        let words = |title: String, artist: String| {
            (
                div()
                    .line_clamp(2)
                    .text_ellipsis()
                    .type_style(Type::TitleMedium)
                    .child(title),
                div().truncate().child(artist),
            )
        };
        let line = |line: Div, delay: f32| {
            let left = 1. - since.travel(delay, DEFAULT, cx);
            let shown = since.fade(delay, cx);
            // With nothing sliding, the two would lie on top of each other.
            let shown = if cx.reduce_motion() {
                (shown * 2.25 - 1.25).max(0.)
            } else {
                shown
            };
            line.relative().left(px(36. * from * left)).opacity(shown)
        };
        let (title, artist) = match track {
            Some(song) => words(
                song.title.clone(),
                if self.state.show_buffering {
                    "Buffering…".into()
                } else {
                    song.artist.clone()
                },
            ),
            None => words("Nothing playing".into(), "Pick an album to start".into()),
        };
        let place = |file: Option<&str>, scale: f32, shift: f32| {
            let width = side * scale;
            cover(file, width, 16. * scale, cx)
                .absolute()
                .top(px((side - width) / 2.))
                .left(px((side - width) / 2. + shift))
        };
        let sleeve = div().relative().size(px(side)).flex_shrink_0();
        let file = self
            .state
            .artwork(track.and_then(|song| song.cover_art.as_deref()));
        let sleeve = match handover.filter(|handover| !handover.same_cover) {
            Some(old) => {
                let gone = since.fade(0., cx);
                let left = if cx.reduce_motion() { 0. } else { gone };
                let grown = since.travel(0., DEFAULT, cx);
                sleeve
                    .when(gone < 1. && !old.title.is_empty(), |el| {
                        el.child(
                            place(old.cover.as_deref(), 1. - 0.3 * left, -20. * from * left)
                                .opacity(1. - gone),
                        )
                    })
                    .child(place(file, 0.6 + 0.4 * grown, 20. * from * (1. - grown)).opacity(gone))
            }
            None => sleeve.child(place(file, 1., 0.)),
        };
        row()
            .id(("playing-song", self.state.track_revision))
            .when_some(track, |info, song| {
                // Capture the shared track, and only format the full title
                // on hover. The position clock repaints this row regularly.
                let song = song.clone();
                let info = menu::attach(
                    info,
                    menu::Target::NowPlaying(self.state.track_revision),
                    self.shell.clone(),
                );
                info.relative()
                    .track_focus(&self.song_focus)
                    .role(Role::Group)
                    .aria_label(format!("Now Playing, {}, {}", song.title, song.artist))
                    .key_context(shortcuts::IDLE)
                    .when(
                        self.song_focus.is_focused(window) && window.last_input_was_keyboard(),
                        |el| el.child(focus_ring(16., s.on_primary_container)),
                    )
                    .tooltip(move |window, cx| {
                        let label = if song.artist.is_empty() {
                            song.title.clone()
                        } else {
                            format!("{} — {}", song.title, song.artist)
                        };
                        tip(label)(window, cx)
                    })
            })
            .flex_1()
            .min_w_0()
            .gap(px(if layout.narrow { 12. } else { 16. }))
            .when(track.is_some(), |el| el.child(sleeve))
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .flex_1()
                    .when_some(handover.filter(|_| leaving < 1.), |el, old| {
                        let (title, artist) = words(old.title.clone(), old.artist.clone());
                        let left = if cx.reduce_motion() { 0. } else { leaving };
                        el.child(
                            col()
                                .absolute()
                                .inset_0()
                                .justify_center()
                                .left(px(-24. * from * left))
                                .opacity(1. - leaving)
                                .child(title.flex_shrink_0())
                                .child(artist.flex_shrink_0()),
                        )
                    })
                    .child(col().child(line(title, 0.05)).child(line(artist, 0.09))),
            )
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = PlayerLayout::new(window.viewport_size().width.into());
        let s = self.tint.scheme(window, cx);
        if let Some(handover) = &self.handover {
            if handover.since.running(cx) {
                window.request_animation_frame();
            } else {
                self.handover = None;
            }
        }
        let song = self.song(&layout, &s, window, cx);
        row()
            .w_full()
            .h(px(PLAYER_HEIGHT))
            .rounded(px(28.))
            .bg(s.primary_container)
            .text_color(s.on_primary_container)
            .gap(px(layout.gap))
            .px(px(layout.padding))
            .child(
                row()
                    .w(px(layout.side))
                    .flex_shrink_0()
                    .gap_1()
                    .child(song)
                    .when_some(self.state.current_favorite(), |el, status| {
                        el.child(self.favorite(status, &s, cx))
                    }),
            )
            .child(
                row().min_w_0().flex_1().justify_center().child(
                    col()
                        .w(px(layout.center))
                        .gap(px(4.))
                        .child(self.controls(&s, window, cx))
                        .child(self.progress(&s, window, cx)),
                ),
            )
            .child(div().w(px(layout.side)).flex_shrink_0().child(self.levels(
                &s,
                layout.narrow,
                window,
                cx,
            )))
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
