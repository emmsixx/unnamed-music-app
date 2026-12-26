//! The sleep timer: a moon in the player and the popup behind it.
use super::*;
use music_core::{SLEEP_MINUTES, Sleep};

const WIDTH: f32 = 352.;
const MINUTE: u64 = 60;

/// Rounded up, so a fresh timer shows what was asked for and the last
/// minute never reads as none.
fn minutes(left: Duration) -> u64 {
    left.as_millis().div_ceil(u128::from(MINUTE * 1000)).max(1) as u64
}

/// How long the minute on screen stays right.
fn next_minute(left: Duration) -> Duration {
    left.saturating_sub(Duration::from_secs((minutes(left) - 1) * MINUTE))
}

fn status(sleep: Option<Sleep>) -> String {
    match sleep {
        None => "Off".into(),
        Some(Sleep::EndOfSong) => "Pauses after this song".into(),
        Some(Sleep::EndOfAlbum) => "Pauses after this album".into(),
        Some(Sleep::At(_)) => {
            let left = sleep.and_then(Sleep::remaining).unwrap_or_default();
            format!("Pauses in {} min", minutes(left))
        }
    }
}

/// The song's clock stands still while paused. This one never does.
pub(super) fn countdown(sleep: Sleep, cx: &mut Context<player::Player>) -> Option<Task<()>> {
    sleep.remaining()?;
    Some(cx.spawn(async move |player, cx| {
        while let Some(left) = sleep.remaining().filter(|left| !left.is_zero()) {
            // Just past the boundary, so the new minute is what gets drawn.
            let wait = next_minute(left) + Duration::from_millis(20);
            cx.background_executor().timer(wait).await;
            if player.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    }))
}

/// `s` holds the player's colors.
pub(super) fn sleep_button(
    client: &Arc<Client>,
    focus: &FocusHandle,
    sleep: Option<Sleep>,
    s: Scheme,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let on = sleep.is_some();
    let (icon, label) = if on {
        let label = format!("Sleep timer. {}", status(sleep));
        (Symbol::BedtimeFill, label.into())
    } else {
        (Symbol::Bedtime, SharedString::from("Sleep timer"))
    };
    let button = Button::icon_only("sleep-button", icon, label)
        .scale(Scale::Xs)
        .colors(if on {
            Colors {
                container: s.surface_container,
                content: s.on_surface,
                selected_container: s.surface_container,
                selected_content: s.on_surface,
            }
        } else {
            on_container(s.on_primary_container)
        })
        .square(on);
    let client = client.clone();
    player_popup(
        PlayerPopup {
            name: "sleep",
            button,
            width: 32.,
            focus: focus.clone(),
            color: s.surface_container_high,
        },
        move |focus, _, _| popup(&client, focus, sleep, s),
        window,
        cx,
    )
}

fn popup(
    client: &Arc<Client>,
    focus: Option<FocusHandle>,
    sleep: Option<Sleep>,
    s: Scheme,
) -> Stateful<Div> {
    let tonal = Colors {
        container: s.secondary_container,
        content: s.on_secondary_container,
        selected_container: s.primary,
        selected_content: s.on_primary,
    };
    let choice = |id: ElementId, label: String| {
        Button::new(id, Emphasis::Tonal, label)
            .scale(Scale::Xs)
            .colors(tonal)
            .fill()
    };
    let times = SLEEP_MINUTES.map(|minutes| {
        let client = client.clone();
        choice(
            ("sleep", usize::from(minutes)).into(),
            format!("{minutes} min"),
        )
        .accessibility_label(format!("Pause in {minutes} minutes"))
        .when_some(
            focus.as_ref().filter(|_| minutes == SLEEP_MINUTES[0]),
            |button, focus| button.track_focus(focus),
        )
        .on_click(move |_, _, _| client.send(Command::Sleep(Some(Sleep::after(minutes)))))
    });
    let ends = [
        ("End of song", Sleep::EndOfSong),
        ("End of album", Sleep::EndOfAlbum),
    ]
    .map(|(label, end)| {
        let client = client.clone();
        let on = sleep == Some(end);
        choice(label.into(), label.into())
            .toggled(on)
            .on_click(move |_, _, _| client.send(Command::Sleep((!on).then_some(end))))
    });
    let off = client.clone();
    col()
        .id("sleep-popup")
        .w(px(WIDTH))
        .p(px(20.))
        .gap_3()
        .text_color(s.on_surface)
        .child(
            row()
                .h(px(48.))
                .gap_2()
                .justify_between()
                .child(
                    col()
                        .min_w_0()
                        .child(div().type_style(Type::TitleMedium).child("Sleep timer"))
                        .child(
                            div()
                                .type_style(Type::BodyMedium)
                                .text_color(s.on_surface_variant)
                                .child(status(sleep)),
                        ),
                )
                // It stays in place while off, as losing the focused control
                // would send the next Escape to the page behind.
                .child(
                    Button::new("sleep-off", Emphasis::Plain, "Turn off")
                        .scale(Scale::Xs)
                        .colors(Colors {
                            content: s.primary,
                            container: s.surface_container_high.opacity(0.),
                            ..tonal
                        })
                        .disabled(sleep.is_none())
                        .on_click(move |_, _, _| off.send(Command::Sleep(None))),
                ),
        )
        .child(row().gap_2().children(times))
        .child(row().gap_2().children(ends))
}

#[cfg(test)]
mod tests {
    use super::{minutes, next_minute};
    use std::time::Duration;

    #[test]
    fn the_minute_shown_changes_when_the_countdown_wakes() {
        for (left, shown, wait) in [(900, 15, 60), (899, 15, 59), (61, 2, 1), (59, 1, 59)] {
            let left = Duration::from_secs(left);
            assert_eq!(minutes(left), shown);
            assert_eq!(next_minute(left), Duration::from_secs(wait));
        }
        assert_eq!(minutes(Duration::ZERO), 1);
    }
}
