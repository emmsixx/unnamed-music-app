//! The popups above the player. Each one grows out of its button.
use super::*;
use gpui_base::Popover;

/// Lifts the popup from the button to just above the player.
const RISE: f32 = (PLAYER_HEIGHT - 32.) / 2. + 8.;

pub(super) struct PlayerPopup {
    pub name: &'static str,
    pub button: Button,
    /// Of the button, where the popup starts.
    pub width: f32,
    /// Belongs to the control that takes the keyboard once the popup is open.
    pub focus: FocusHandle,
    pub color: Hsla,
}

/// `content` gets the focus handle, except for a popup on its way out.
pub(super) fn player_popup<F>(
    popup: PlayerPopup,
    content: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F>
where
    F: Fn(Option<FocusHandle>, &mut Window, &mut App) -> Stateful<Div> + 'static,
{
    let PlayerPopup {
        name,
        button,
        width,
        focus,
        color,
    } = popup;
    let id = ElementId::from(name);
    let open = window.use_keyed_state(channel(&id, "open"), cx, |_, _| false);
    let place = window.use_keyed_state(channel(&id, "place"), cx, |_, _| Place::default());
    let place = place.read(cx).clone();
    let shared = place.clone();
    let is_open = *open.read(cx);
    let at = unfolding(&id, is_open, window, cx);
    let origin = Origin {
        size: size(width, 32.),
        gap: RISE,
    };
    let leaving = (!is_open && at.1 > 0.).then(|| {
        let content = content(None, window, cx);
        leaving(unfold(content, at, origin, (color, 28.), &place), &place)
    });
    let popover = Popover::new(name)
        .anchor(Anchor::BottomCenter)
        .offset(px(RISE))
        .track_focus(&focus)
        .trigger(button)
        .on_open_change(move |is_open, _, cx| {
            open.update(cx, |open, cx| {
                *open = *is_open;
                cx.notify();
            });
        })
        .content(move |_, window, cx| {
            let content = content(Some(focus.clone()), window, cx);
            div().relative().child(backdrop(window)).child(unfold(
                content,
                at,
                origin,
                (color, 28.),
                &shared,
            ))
        });
    div()
        .relative()
        .flex_shrink_0()
        .child(popover)
        .children(leaving)
}
