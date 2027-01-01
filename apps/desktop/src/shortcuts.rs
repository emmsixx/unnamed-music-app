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

struct Held {
    key: String,
    until: Instant,
    activation: bool,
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
    held: Option<Held>,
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
        if !self.enabled {
            return;
        }
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        let menu = event
            .context_stack
            .iter()
            .any(|c| c.contains(super::menu::CONTEXT));
        // A menu or button can disappear on the first release that X11
        // synthesizes. Don't let the repeats activate the new focus, even
        // if it is a dialog or the playlist name field. Modifiers can
        // change while the same key is down.
        let now = cx.background_executor().now();
        if let Some(held) = &mut self.held
            && held.key == key
            && now < held.until
        {
            held.until = now + HOLD;
            cx.stop_propagation();
            return;
        }
        let focused = window.focused(cx);
        if matches!(
            key,
            "tab" | "up" | "down" | "left" | "right" | "home" | "end"
        ) {
            let before = focused.clone();
            cx.defer_in(window, move |this, window, cx| {
                // The menu moves one focus handle between its items.
                if menu || window.focused(cx) != before {
                    this.clicked = false;
                }
            });
        }
        if window.has_focused_input(cx) {
            return;
        }
        let shortcut = Shortcut::of(stroke, stroke.modifiers.secondary(cx));
        let for_control = focused.as_ref().is_some_and(|focus| {
            !self.clicked
                && *focus != self.home
                && !event.context_stack.iter().any(|c| c.contains(IDLE))
        });
        // Dialog bindings run on key-down. Even without X11's synthetic
        // releases, repeats can reach the restored row before key-up.
        let dialog = window.has_active_dialog(cx);
        if dialog && matches!(key, "enter" | "escape")
            || menu && matches!(key, "escape" | "tab")
            || self.x11 && (key == "enter" || shortcut.is_some_and(|s| !s.repeats()))
        {
            self.held = Some(Held {
                key: stroke.key.clone(),
                until: now + HOLD,
                activation: dialog || key == "enter" || key == "space" && (menu || for_control),
            });
        }
        if menu || dialog {
            return;
        }
        let Some(shortcut) = shortcut else {
            return;
        };
        if shortcut == Shortcut::PlayPause && for_control {
            return;
        }
        cx.stop_propagation();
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

    fn released(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.held.as_mut().filter(|h| h.key == event.keystroke.key) else {
            return;
        };
        let now = cx.background_executor().now();
        if !self.x11 {
            self.held = None;
        } else if !held.activation {
            held.until = now + REPEAT;
        } else {
            // GPUI can redraw the whole window between an X11 release and
            // its paired repeat. Let the new focus paint before starting
            // the repeat interval. A newer event supersedes this release.
            let release = now + HOLD;
            held.until = release;
            cx.on_next_frame(window, move |_, window, cx| {
                cx.on_next_frame(window, move |this, _, cx| {
                    if let Some(held) = &mut this.held
                        && held.until == release
                    {
                        held.until = cx.background_executor().now() + REPEAT;
                    }
                });
            });
        }
    }

    /// The dialog layer is a sibling of the content. If a button opened
    /// one, the final release goes to its focused Cancel or Confirm button.
    pub(super) fn dialog_release(event: &KeyUpEvent, window: &mut Window, cx: &mut App) {
        let root = gpui_component::Root::read(window, cx);
        if let Ok(app) = root.view().clone().downcast::<super::MusicWindow>() {
            let keys = app.read(cx).0.read(cx).shortcuts.clone();
            keys.update(cx, |this, cx| this.released(event, window, cx));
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
            .capture_key_up(move |event, window, cx| {
                up.update(cx, |this, cx| this.released(event, window, cx));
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
