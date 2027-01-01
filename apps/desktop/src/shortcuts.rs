//! Playback keys that work anywhere in the window. GPUI keeps focus on a
//! button after a click and lets Space press it, so this decides which of
//! the two a key is meant for before any control sees it.
use gpui::{prelude::*, *};
use gpui_component::WindowExt;
use std::time::{Duration, Instant};

/// Set on what has no use for Space: sliders, rows that can't be opened and
/// buttons that were turned off while they had focus.
pub(super) const IDLE: &str = "SpaceIdle";

/// X11 never says that a key is held. It repeats the press, either without a
/// release or right after one, faster than anyone lets go and presses again.
const REPEAT: Duration = Duration::from_millis(40);
/// Longer than the wait before a held key starts to repeat. A release that
/// went to another window is forgotten after this.
const HOLD: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    PlayPause,
    Next,
    Previous,
    Louder,
    Quieter,
    Mute,
}

impl Shortcut {
    /// `command` is Ctrl, or Cmd on a Mac.
    fn of(stroke: &Keystroke, command: bool) -> Option<Self> {
        let modifiers = stroke.modifiers.number_of_modifiers();
        Some(match stroke.key.as_str() {
            "space" if modifiers == 0 => Self::PlayPause,
            "right" if command && modifiers == 1 => Self::Next,
            "left" if command && modifiers == 1 => Self::Previous,
            "up" if command && modifiers == 1 => Self::Louder,
            "down" if command && modifiers == 1 => Self::Quieter,
            "down" if command && modifiers == 2 && stroke.modifiers.shift => Self::Mute,
            _ => return None,
        })
    }

    fn repeats(self) -> bool {
        matches!(self, Self::Louder | Self::Quieter)
    }
}

pub(super) struct Shortcuts {
    x11: bool,
    /// Off until someone is signed in.
    pub enabled: bool,
    /// Holds focus when nothing else does. GPUI only says that a key is
    /// held, or was let go, to what has focus.
    home: FocusHandle,
    /// The pointer chose what has focus, so Space is not meant for it.
    clicked: bool,
    claimed: Option<Shortcut>,
    /// Another of these from the same key before then is still the same press.
    held: Option<(Shortcut, String, Instant)>,
    _keys: Subscription,
}

impl EventEmitter<Shortcut> for Shortcuts {}

impl Shortcuts {
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let owner = window.window_handle();
        let this = cx.weak_entity();
        // Before key bindings, as those of Tab and the speed button end the
        // press before any key listener hears of it.
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == owner {
                let _ = this.update(cx, |this, cx| this.pressed(event, window, cx));
            }
        });
        Self {
            x11: cx.compositor_name() == "X11",
            enabled: false,
            home: cx.focus_handle(),
            clicked: false,
            claimed: None,
            held: None,
            _keys: keys,
        }
    }

    fn pressed(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.claimed = None;
        if !self.enabled
            || window.has_active_dialog(cx)
            || event
                .context_stack
                .iter()
                .any(|c| c.contains(super::menu::CONTEXT))
        {
            return;
        }
        let stroke = &event.keystroke;
        let focused = window.focused(cx);
        if matches!(
            stroke.key.as_str(),
            "tab" | "up" | "down" | "left" | "right" | "home" | "end"
        ) {
            let before = focused.clone();
            cx.defer_in(window, move |this, window, cx| {
                if window.focused(cx) != before {
                    this.clicked = false;
                }
            });
        }
        if window.has_focused_input(cx) {
            return;
        }
        let Some(shortcut) = Shortcut::of(stroke, stroke.modifiers.secondary(cx)) else {
            return;
        };
        let for_control = focused.as_ref().is_some_and(|focus| {
            !self.clicked
                && *focus != self.home
                && !event.context_stack.iter().any(|c| c.contains(IDLE))
        });
        // Even for a control, as holding Space on it can turn it off.
        let mut repeated = false;
        if self.x11 && !shortcut.repeats() {
            let now = cx.background_executor().now();
            repeated = self
                .held
                .as_ref()
                .is_some_and(|(held, _, until)| *held == shortcut && now < *until);
            self.held = Some((shortcut, stroke.key.clone(), now + HOLD));
        }
        if shortcut == Shortcut::PlayPause && for_control {
            return;
        }
        cx.stop_propagation();
        if repeated {
            return;
        }
        if self.home.contains_focused(window, cx) {
            // The event itself follows and says whether the key is held.
            self.claimed = Some(shortcut);
        } else {
            if focused.is_none() {
                self.home.focus(window, cx);
            }
            cx.emit(shortcut);
        }
    }

    /// GPUI still hands the event of a stopped keystroke to the first
    /// listener on the way to the focus. That has to stay this one.
    fn key_down(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(shortcut) = self.claimed.take() else {
            return;
        };
        // Wayland keeps repeating Ctrl+Up after Ctrl was let go.
        let intact = window.modifiers().secondary(cx);
        if !event.is_held || (shortcut.repeats() && intact) {
            cx.emit(shortcut);
        }
    }

    /// Goes around everything the shortcuts work in. Dialogs stay outside.
    pub fn listen(this: &Entity<Self>, content: Div, cx: &App) -> Div {
        let (down, up, pointer) = (this.clone(), this.clone(), this.clone());
        content
            .track_focus(&this.read(cx).home)
            .capture_key_down(move |event, window, cx| {
                down.update(cx, |this, cx| this.key_down(event, window, cx));
            })
            .capture_key_up(move |event, _, cx| {
                let now = cx.background_executor().now();
                up.update(cx, |this, _| {
                    if let Some((_, key, until)) = &mut this.held
                        && *key == event.keystroke.key
                    {
                        *until = now + REPEAT;
                    }
                });
            })
            // A popup hides presses from the elements below it, but not from
            // the window.
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                pointer.update(cx, |this, _| this.clicked = true);
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Shortcut;
    use gpui::Keystroke;

    #[test]
    fn only_exact_combinations_control_playback() {
        let pick = |keys: &'static str| {
            let stroke = Keystroke::parse(keys).unwrap();
            Shortcut::of(&stroke, stroke.modifiers.control)
        };
        assert_eq!(pick("space"), Some(Shortcut::PlayPause));
        assert_eq!(pick("ctrl-right"), Some(Shortcut::Next));
        assert_eq!(pick("ctrl-down"), Some(Shortcut::Quieter));
        assert_eq!(pick("ctrl-shift-down"), Some(Shortcut::Mute));
        for other in [
            "ctrl-space",
            "shift-space",
            "ctrl-alt-down",
            "ctrl-shift-right",
            "alt-right",
            // Without Ctrl or Cmd, arrows belong to lists and sliders.
            "down",
        ] {
            assert_eq!(pick(other), None, "{other}");
        }
    }
}
