//! Material Symbols Rounded at weight 400. The filled form marks a selection
//! or a transport control.
use gpui::{AssetSource, SharedString, Styled, Svg, px, svg};
use gpui_kit_assets::AllAssets;
use std::borrow::Cow;

macro_rules! symbols {
    ($($name:ident = $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Symbol { $($name),+ }

        impl Symbol {
            pub fn path(self) -> &'static str {
                match self { $(Self::$name => concat!("symbols/", $file, ".svg")),+ }
            }
        }

        const FILES: &[(&str, &[u8])] = &[$((
            concat!("symbols/", $file, ".svg"),
            include_bytes!(concat!("../../assets/symbols/", $file, ".svg")),
        )),+];
    };
}

symbols! {
    Add = "add",
    Back = "arrow_back",
    BookmarkAdd = "bookmark_add",
    Check = "check",
    ChevronRight = "chevron_right",
    Close = "close",
    Copy = "content_copy",
    Diagnostics = "monitor_heart",
    DiagnosticsFill = "monitor_heart.fill",
    Discover = "explore",
    DiscoverFill = "explore.fill",
    Download = "cloud_download",
    DownloadFill = "cloud_download.fill",
    Equalizer = "graphic_eq",
    Error = "error.fill",
    Folder = "folder_open",
    Hide = "visibility_off",
    Library = "library_music",
    LibraryFill = "library_music.fill",
    Lock = "lock",
    Menu = "menu",
    MenuOpen = "menu_open",
    Minus = "remove",
    Mute = "volume_off.fill",
    Next = "skip_next.fill",
    Note = "music_note",
    Palette = "palette",
    Pause = "pause.fill",
    Play = "play_arrow.fill",
    PlaylistAdd = "playlist_add",
    Playlists = "playlist_play",
    PlaylistsFill = "playlist_play.fill",
    Previous = "skip_previous.fill",
    Queue = "queue_music",
    QueueFill = "queue_music.fill",
    Refresh = "refresh",
    Remove = "do_not_disturb_on",
    Repeat = "repeat",
    RepeatOne = "repeat_one",
    Schedule = "schedule",
    Search = "search",
    SearchOnline = "travel_explore",
    Settings = "settings",
    SettingsFill = "settings.fill",
    Show = "visibility",
    Shuffle = "shuffle",
    Speed = "speed",
    Sync = "sync",
    VolumeDown = "volume_down.fill",
    VolumeUp = "volume_up.fill",
}

impl Symbol {
    pub fn el(self, size: f32) -> Svg {
        svg().path(self.path()).size(px(size)).flex_shrink_0()
    }
}

/// Everything stays in the binary, with no paths relative to the launch
/// directory.
pub struct DesktopAssets;

const MARK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><path d="M4 16v6m7-14v18m7-22v28m7-22v17m7-14v6" fill="none" stroke="black" stroke-width="4.8" stroke-linecap="round" transform="rotate(14 18 18)"/></svg>"#;

fn embedded(path: &str) -> Option<&'static [u8]> {
    if path == "music/mark.svg" {
        return Some(MARK);
    }
    FILES
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, bytes)| *bytes)
}

impl AssetSource for DesktopAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        match embedded(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut paths = AllAssets.list(path)?;
        paths.extend(
            FILES
                .iter()
                .map(|(name, _)| *name)
                .filter(|name| name.starts_with(path))
                .map(SharedString::from),
        );
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::{FILES, embedded};

    #[test]
    fn every_symbol_is_a_drawable_embedded_file() {
        for (name, bytes) in FILES {
            let svg = std::str::from_utf8(bytes).unwrap();
            assert!(svg.starts_with("<svg") && svg.contains("<path"), "{name}");
        }
        assert!(embedded("music/mark.svg").is_some());
    }
}
