//! The theme color the listener picked. It belongs to this device, as the
//! sign-in page uses it before there is an account.
use super::*;
use std::{fs, io, path::Path};

const FILE: &str = "theme-color";

pub(super) struct Appearance {
    root: PathBuf,
    save: Option<Task<()>>,
}

/// Read once before the window opens, so the first frame has the right
/// colors. Anything unreadable falls back to the default.
pub(super) fn load(root: &Path) -> Accent {
    fs::read_to_string(root.join(FILE))
        .ok()
        .and_then(|name| Accent::named(name.trim()))
        .unwrap_or_default()
}

fn store(root: &Path, accent: Accent) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let draft = root.join("theme-color.new");
    fs::write(&draft, accent.name())?;
    fs::rename(draft, root.join(FILE))
}

impl Appearance {
    pub fn new(root: PathBuf) -> Self {
        Self { root, save: None }
    }

    /// Quick changes are written in order, so the last one stays.
    fn save(&mut self, accent: Accent, cx: &App) {
        let earlier = self.save.take();
        let root = self.root.clone();
        self.save = Some(cx.background_spawn(async move {
            if let Some(earlier) = earlier {
                earlier.await;
            }
            // The color is already on screen. If the disk refuses it, the
            // next launch starts with the previous choice.
            let _ = store(&root, accent);
        }));
    }
}

impl Shell {
    pub(super) fn choose_accent(&mut self, accent: Accent, cx: &mut Context<Self>) {
        if accent == cx.accent() {
            return;
        }
        set_accent(accent, cx);
        self.appearance.save(accent, cx);
        self.player
            .update(cx, |player, cx| player.follow_accent(cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Accent, FILE, load, store};

    #[test]
    fn a_choice_survives_a_restart_and_damage_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        assert_eq!(load(&root), Accent::default());
        for accent in Accent::ALL {
            store(&root, accent).unwrap();
            assert_eq!(load(&root), accent);
        }
        std::fs::write(root.join(FILE), [0xff, 0x00]).unwrap();
        assert_eq!(load(&root), Accent::default());
        std::fs::write(root.join(FILE), "Chartreuse").unwrap();
        assert_eq!(load(&root), Accent::default());
    }
}
