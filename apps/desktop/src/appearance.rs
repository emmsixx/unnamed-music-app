//! What the listener picked for this device: colors, motion, the output and
//! whether it stays awake.
//! Sign-in uses it before there is an account, so it stays out of the core.
use super::*;
use gpui_base::ReduceMotionPreference;
use std::{fs, io, path::Path, sync::Mutex};

const FILE: &str = "appearance";
/// Where releases before the full Settings page kept the color alone.
const COLOR_FILE: &str = "theme-color";

/// A choice that is saved by name.
macro_rules! choice {
    ($(#[$note:meta])* $name:ident { $first:ident, $($other:ident),+ }) => {
        $(#[$note])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub(super) enum $name { #[default] $first, $($other),+ }

        impl $name {
            pub const ALL: &[Self] = &[Self::$first, $(Self::$other),+];

            pub fn name(self) -> &'static str {
                match self {
                    Self::$first => stringify!($first),
                    $(Self::$other => stringify!($other)),+
                }
            }

            fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|item| item.name() == name)
            }
        }
    };
}

choice!(Mode {
    System,
    Light,
    Dark
});
choice!(Animations {
    System,
    Full,
    Reduced
});
choice!(
    /// Where the player gets its colors.
    PlayerColor { Cover, Theme }
);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Choices {
    pub accent: Accent,
    pub mode: Mode,
    pub animations: Animations,
    pub player: PlayerColor,
    /// None follows the system's default output.
    pub output: Option<sound::OutputDevice>,
    /// Hold off sleep while music plays.
    pub awake: bool,
    /// Older installations and unreadable choices use the system controls.
    pub media_keys_off: bool,
}

impl Global for Choices {}

impl Choices {
    /// Anything unreadable or unknown falls back by itself, so one damaged
    /// line doesn't take the other choices with it.
    fn parse(text: &str) -> Self {
        let mut choices = Self::default();
        let (mut id, mut name) = (None, None);
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "color" => choices.accent = Accent::named(value).unwrap_or_default(),
                "mode" => choices.mode = Mode::named(value).unwrap_or_default(),
                "animations" => {
                    choices.animations = Animations::named(value).unwrap_or_default();
                }
                "player" => choices.player = PlayerColor::named(value).unwrap_or_default(),
                "awake" => choices.awake = value == "on",
                "media-keys" => choices.media_keys_off = value == "off",
                "output" => id = Some(value.to_owned()),
                "output-name" => name = Some(value.to_owned()),
                _ => {}
            }
        }
        choices.output = id
            .zip(name)
            .filter(|(id, name)| !id.is_empty() && !name.is_empty())
            .map(|(id, name)| sound::OutputDevice { id, name });
        choices
    }

    fn text(&self) -> String {
        let mut text = format!(
            "color={}\nmode={}\nanimations={}\nplayer={}\n",
            self.accent.name(),
            self.mode.name(),
            self.animations.name(),
            self.player.name(),
        );
        if self.awake {
            text += "awake=on\n";
        }
        if self.media_keys_off {
            text += "media-keys=off\n";
        }
        if let Some(output) = &self.output {
            // The names come from drivers. Keep each one on its own line.
            let line = |value: &str| value.replace(['\n', '\r'], " ");
            text += &format!(
                "output={}\noutput-name={}\n",
                line(&output.id),
                line(&output.name)
            );
        }
        text
    }

    fn theme(&self, window: WindowAppearance) -> gpui_component::ThemeMode {
        match self.mode {
            Mode::System => window.into(),
            Mode::Light => gpui_component::ThemeMode::Light,
            Mode::Dark => gpui_component::ThemeMode::Dark,
        }
    }
}

pub(super) struct Appearance {
    root: PathBuf,
    save: Option<Task<()>>,
}

/// Read once before the window opens, so the first frame has the right
/// colors.
pub(super) fn load(root: &Path) -> Choices {
    if let Ok(text) = fs::read(root.join(FILE)) {
        return Choices::parse(&String::from_utf8_lossy(&text));
    }
    Choices {
        accent: fs::read_to_string(root.join(COLOR_FILE))
            .ok()
            .and_then(|name| Accent::named(name.trim()))
            .unwrap_or_default(),
        ..Choices::default()
    }
}

/// One write at a time, and none after the last one on quit.
static FINISHED: Mutex<bool> = Mutex::new(false);

fn store(root: &Path, choices: &Choices) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let draft = root.join("appearance.new");
    fs::write(&draft, choices.text())?;
    fs::rename(draft, root.join(FILE))
}

/// Closing the window drops a write that has not begun, and one under way
/// may hold an earlier choice. Call it on quit.
pub(super) fn finish(root: &Path, choices: &Choices) {
    let mut finished = FINISHED.lock().unwrap();
    *finished = true;
    if load(root) != *choices {
        let _ = store(root, choices);
    }
}

/// Before the window exists.
pub(super) fn install(choices: Choices, cx: &mut App) {
    choices.force_chrome(cx);
    material::install(choices.accent, choices.theme(cx.window_appearance()), cx);
    let animations = choices.animations;
    cx.set_global(choices);
    // Without a choice, the platform has already been asked.
    if animations != Animations::System {
        animations.apply(cx);
    }
}

/// The system changed, or the listener did.
pub(super) fn follow(window: &Window, cx: &mut App) {
    let theme = cx.global::<Choices>().theme(window.appearance());
    follow_appearance(theme, cx);
    #[cfg(windows)]
    darken_title_bar(window, theme == gpui_component::ThemeMode::Dark);
}

/// GPUI gives the title bar the system's appearance. Windows has no setting
/// for one app, so match the page below it by hand.
#[cfg(windows)]
fn darken_title_bar(window: &Window, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::Win32(handle) = handle.as_raw() {
        let dark = i32::from(dark);
        // SAFETY: the window is alive while it is borrowed, and the
        // attribute reads one BOOL that outlives the call.
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            );
        }
    }
}

impl Choices {
    /// Only macOS lets an app choose the look of its own window frame.
    fn force_chrome(&self, cx: &App) {
        cx.set_window_appearance(match self.mode {
            Mode::System => None,
            Mode::Light => Some(WindowAppearance::Light),
            Mode::Dark => Some(WindowAppearance::Dark),
        });
    }
}

impl Animations {
    fn apply(self, cx: &mut App) {
        let preference = match self {
            Self::System => ReduceMotionPreference::System,
            Self::Full => ReduceMotionPreference::Allow,
            Self::Reduced => ReduceMotionPreference::Reduce,
        };
        gpui_base::set_reduce_motion_preference(preference, cx);
    }
}

impl Appearance {
    pub fn new(root: PathBuf) -> Self {
        Self { root, save: None }
    }

    /// Quick changes are written in order, so the last one stays.
    fn save(&mut self, cx: &App) {
        let earlier = self.save.take();
        let root = self.root.clone();
        let choices = cx.global::<Choices>().clone();
        self.save = Some(cx.background_spawn(async move {
            if let Some(earlier) = earlier {
                earlier.await;
            }
            // The choice is already on screen. If the disk refuses it, the
            // next launch starts with the previous one.
            let finished = FINISHED.lock().unwrap();
            if !*finished {
                let _ = store(&root, &choices);
            }
        }));
    }
}

impl Shell {
    /// Change one thing, show it at once and save it.
    pub(super) fn choose(
        &mut self,
        change: impl FnOnce(&mut Choices),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = cx.global::<Choices>().clone();
        let mut after = before.clone();
        change(&mut after);
        if after == before {
            return;
        }
        cx.set_global(after.clone());
        if after.accent != before.accent {
            set_accent(after.accent, cx);
        }
        if after.mode != before.mode {
            after.force_chrome(cx);
            follow(window, cx);
        }
        if after.animations != before.animations {
            after.animations.apply(cx);
        }
        if after.output != before.output {
            self.sound
                .choose(after.output.as_ref().map(|output| output.id.clone()));
        }
        if (after.accent, after.player) != (before.accent, before.player) {
            self.player
                .update(cx, |player, cx| player.follow_accent(cx));
        }
        self.keep_awake(cx);
        if after.media_keys_off != before.media_keys_off {
            self.sync_media(window, cx);
        }
        self.appearance.save(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Accent, Animations, COLOR_FILE, Choices, FILE, Mode, PlayerColor, load, sound, store,
    };
    use std::fs;

    #[test]
    fn choices_survive_a_restart_and_the_old_color_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        assert_eq!(load(&root), Choices::default());
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(COLOR_FILE), "Blue\n").unwrap();
        let upgraded = load(&root);
        assert_eq!(upgraded.accent, Accent::named("Blue").unwrap());
        assert_eq!(upgraded.mode, Mode::System);
        for accent in Accent::ALL {
            for &mode in Mode::ALL {
                let choices = Choices {
                    accent,
                    mode,
                    animations: Animations::Full,
                    player: PlayerColor::Theme,
                    output: Some(sound::OutputDevice {
                        id: "wasapi:{0.0.0}=x".into(),
                        name: "Speakers = Desk".into(),
                    }),
                    awake: true,
                    media_keys_off: true,
                };
                store(&root, &choices).unwrap();
                assert_eq!(load(&root), choices);
            }
        }
    }

    #[test]
    fn a_damaged_line_only_loses_its_own_choice() {
        let choices = Choices::parse(
            "color=Chartreuse\nmode=Dark\nanimations\nplayer=Theme\nawake=maybe\noutput=alsa:x\nfuture=1",
        );
        assert_eq!(choices.accent, Accent::default());
        assert_eq!(choices.mode, Mode::Dark);
        assert_eq!(choices.animations, Animations::System);
        assert_eq!(choices.player, PlayerColor::Theme);
        assert_eq!(choices.output, None);
        assert!(!choices.awake);
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), [0xff, 0x00, b'\n', 0xfe]).unwrap();
        assert_eq!(load(dir.path()), Choices::default());
        // A driver can't write a second setting through its own name.
        let choices = Choices {
            output: Some(sound::OutputDevice {
                id: "alsa:x".into(),
                name: "DAC\nmode=Dark".into(),
            }),
            ..Choices::default()
        };
        assert_eq!(Choices::parse(&choices.text()).mode, Mode::System);
    }
}
