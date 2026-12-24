//! Playback speed: one quiet button in the player and the popup behind it.
use super::*;
use gpui_base::Popover;
use gpui_component::slider::SliderState;
use music_core::{DOUBLE, HALF, MAX, MIN, NORMAL};

const PRESETS: [u16; 4] = [HALF, NORMAL, 125, DOUBLE];
/// The slider reaches every hundredth. The buttons beside the value land on
/// round numbers.
const STEP: u16 = 5;
const WIDTH: f32 = 320.;
/// Lifts the popup from the button to just above the player.
const RISE: f32 = (PLAYER_HEIGHT - 32.) / 2. + 8.;

/// As short as the value allows: 1×, 1.5×, 1.23×.
fn short(speed: u16) -> String {
    let digits = format!("{:.2}", f32::from(speed) / 100.);
    format!("{}×", digits.trim_end_matches('0').trim_end_matches('.'))
}

fn faster(speed: u16) -> u16 {
    ((speed / STEP + 1) * STEP).min(MAX)
}

fn slower(speed: u16) -> u16 {
    (speed.saturating_sub(1) / STEP * STEP).max(MIN)
}

/// `s` holds the player's colors. The popup belongs to the player.
pub(super) fn speed_button(
    client: &Arc<Client>,
    slider: &Entity<SliderState>,
    focus: &FocusHandle,
    speed: u16,
    narrow: bool,
    s: Scheme,
) -> impl IntoElement + use<> {
    let changed = speed != NORMAL;
    let ink = s.on_primary_container;
    let mut button = Button::new("speed-button", Emphasis::Plain, short(speed))
        .scale(Scale::Xs)
        .colors(if changed {
            Colors {
                container: s.surface_container,
                content: s.on_surface,
                selected_container: s.surface_container,
                selected_content: s.on_surface,
            }
        } else {
            on_container(ink)
        })
        .square(changed)
        .tooltip("Playback speed")
        .accessibility_label(format!("Playback speed, {}", short(speed)))
        .width(if narrow { 60. } else { 84. });
    if !narrow {
        button = button.icon(Symbol::Speed);
    }
    let (client, slider, first) = (client.clone(), slider.clone(), focus.clone());
    Popover::new("speed")
        .flex_shrink_0()
        .anchor(Anchor::BottomCenter)
        .offset(px(RISE))
        // Arrow keys change the speed as soon as the popup is open.
        .track_focus(focus)
        .trigger(button)
        .content(move |_, window, cx| popup(client, slider, first, speed, s, window, cx))
}

fn popup(
    client: Arc<Client>,
    state: Entity<SliderState>,
    focus: FocusHandle,
    speed: u16,
    s: Scheme,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let tonal = Colors {
        container: s.secondary_container,
        content: s.on_secondary_container,
        selected_container: s.primary,
        selected_content: s.on_primary,
    };
    let send = |rate: u16| {
        let client = client.clone();
        move |_: &ClickEvent, _: &mut Window, _: &mut App| client.send(Command::Speed(rate))
    };
    let step = |id, icon, name, rate| {
        Button::icon_only(id, icon, name)
            .colors(tonal)
            .disabled(rate == speed)
            .on_click(send(rate))
    };
    let presets = PRESETS.map(|rate| {
        Button::new(("preset", usize::from(rate)), Emphasis::Tonal, short(rate))
            .scale(Scale::Xs)
            .colors(tonal)
            .fill()
            .toggled(rate == speed)
            .on_click(send(rate))
    });
    let look = Look {
        active: s.primary,
        inactive: s.secondary_container,
        focus: s.on_surface,
        track: 16.,
        handle: 36.,
        wave: 0.,
        bubble: None,
    };
    let (hover, press) = (client.clone(), client.clone());
    let surface = col()
        .id("speed-popup")
        .on_hover(move |inside, _, _| {
            if *inside {
                hover.prepare_adjustment();
            }
        })
        .capture_any_mouse_down(move |_, _, _| press.prepare_adjustment())
        .relative()
        .w(px(WIDTH))
        .p(px(20.))
        .gap_4()
        .rounded(px(28.))
        .bg(s.surface_container_high)
        .text_color(s.on_surface)
        .child(
            row()
                .justify_between()
                .child(step("slower", Symbol::Minus, "Slower", slower(speed)))
                .child(
                    div()
                        .type_style(Type::HeadlineMedium)
                        .tabular()
                        .child(format!("{:.2}×", f32::from(speed) / 100.)),
                )
                .child(step("faster", Symbol::Add, "Faster", faster(speed))),
        )
        .child(div().mx(px(-END_PAD)).child(slider(
            &state,
            "Playback speed, percent",
            look,
            Some(focus),
            false,
            window,
            cx,
        )))
        .child(row().gap_2().children(presets));
    div()
        .relative()
        .child(backdrop(window))
        .child(rise("speed-enter", surface))
}

#[cfg(test)]
mod tests {
    use super::{PRESETS, faster, short, slower};
    use music_core::{MAX, MIN};

    #[test]
    fn labels_drop_digits_that_say_nothing() {
        let labels = [50, 75, 100, 110, 123, 150, 200].map(short);
        assert_eq!(
            labels,
            ["0.5×", "0.75×", "1×", "1.1×", "1.23×", "1.5×", "2×"]
        );
    }

    #[test]
    fn steps_land_on_round_values_and_stop_at_the_ends() {
        assert_eq!((faster(100), slower(100)), (105, 95));
        assert_eq!((faster(123), slower(123)), (125, 120));
        assert_eq!((faster(MAX), slower(MIN)), (MAX, MIN));
        assert_eq!((faster(198), slower(52)), (MAX, MIN));
        assert!(PRESETS.iter().all(|rate| (MIN..=MAX).contains(rate)));
    }
}
