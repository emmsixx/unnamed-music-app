// Keep just the Material Symbols used by the app. GPUI's own controls can
// still load their built-in assets, including the password visibility toggle.
use super::*;
use std::borrow::Cow;

macro_rules! symbols {
    ($($variant:ident => $name:literal,)*) => {
        #[derive(Clone, Copy)]
        pub(super) enum Glyph { $($variant,)* }

        impl IconNamed for Glyph {
            fn path(self) -> SharedString {
                match self {
                    $(Self::$variant => concat!("symbols/", $name, ".svg").into(),)*
                }
            }
        }

        const ASSETS: &[(&str, &[u8])] = &[
            ("music/turntable.svg", include_bytes!("../assets/turntable.svg")),
            ("music/bloom.svg", include_bytes!("../assets/bloom.svg")),
            ("music/progress-wave.svg", include_bytes!("../assets/progress-wave.svg")),
            ("licenses/GoogleSansFlex.txt", include_bytes!("../assets/google-sans-flex/OFL.txt")),
            ("licenses/MaterialSymbols.txt", include_bytes!("../assets/symbols/LICENSE")),
            $((concat!("symbols/", $name, ".svg"),
                include_bytes!(concat!("../assets/symbols/", $name, ".svg"))),)*
        ];
    }
}

symbols! {
    ArrowLeft => "arrow_back",
    AudioLines => "graphic_eq",
    BookmarkPlus => "bookmark_add",
    Check => "check",
    ChevronRight => "chevron_right",
    CircleAlert => "error",
    CircleMinus => "do_not_disturb_on",
    Clock => "schedule",
    CloudDownload => "cloud_download",
    Compass => "explore",
    Copy => "content_copy",
    FileText => "description",
    FolderOpen => "folder_open",
    Gauge => "speed",
    Library => "library_music",
    ListMusic => "queue_music",
    ListOrdered => "list_alt",
    ListPlus => "playlist_add",
    Lock => "lock",
    Minus => "remove",
    Plus => "add",
    RefreshCw => "refresh",
    Repeat => "repeat",
    Repeat1 => "repeat_one",
    Search => "search",
    Settings => "settings",
    Shuffle => "shuffle",
    Volume1 => "volume_down",
    Volume2 => "volume_up",
    VolumeX => "volume_off",
    X => "close",
    Album => "album",
    Play => "play_arrow_fill1",
    Pause => "pause_fill1",
    Previous => "skip_previous_fill1",
    Next => "skip_next_fill1",
    LibraryFilled => "library_music_fill1",
    PlaylistsFilled => "queue_music_fill1",
    QueueFilled => "list_alt_fill1",
    DiscoverFilled => "explore_fill1",
    RequestsFilled => "cloud_download_fill1",
    SettingsFilled => "settings_fill1",
    DiagnosticsFilled => "description_fill1",
}

pub(super) struct DesktopAssets;

impl AssetSource for DesktopAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        match ASSETS.iter().find(|(name, _)| *name == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut paths = AllAssets.list(path)?;
        paths.extend(
            ASSETS
                .iter()
                .filter(|(n, _)| n.starts_with(path))
                .map(|(n, _)| SharedString::from(*n)),
        );
        Ok(paths)
    }
}
