use super::*;
use std::borrow::Cow;

pub(super) const GROUND: u32 = 0x131316;
pub(super) const RAIL: u32 = 0x19191e;
pub(super) const PANEL: u32 = 0x1d1d23;
pub(super) const HOVER: u32 = 0x25252c;
pub(super) const ACTIVE: u32 = 0x34343e;
pub(super) const TINT: u32 = 0x39242c;
pub(super) const TINT_HOVER: u32 = 0x492b34;
pub(super) const NOTICE: u32 = 0x40252b;
pub(super) const NOTICE_TEXT: u32 = 0xffced1;
pub(super) const TEXT: u32 = 0xf7f7f9;
pub(super) const MUTED: u32 = 0xacaeb9;
pub(super) const ACCENT: u32 = 0xff717e;
pub(super) const LINE: u32 = 0x303036;
pub(super) const SHELF_GAP: f32 = 24.;
pub(super) const CLOCK_WIDTH: f32 = 43.;
// Space above the title, title line height, artist line height.
pub(super) const ALBUM_CAPTION: f32 = 9. + 20. + 19.;
pub(super) const SONG_TIME: f32 = 52.;
pub(super) const SONG_ACTION: f32 = 32.;
pub(super) const SONG_NUMBER: f32 = 42.;
pub(super) const SONG_HEIGHT: f32 = 62.;

pub(super) fn install(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    // Some Linux desktops resolve the system family to a face with only two
    // weights. Prefer Inter there when installed. Keep native defaults elsewhere.
    #[cfg(target_os = "linux")]
    let inter = cx
        .text_system()
        .all_font_names()
        .iter()
        .any(|family| family == "Inter");
    Theme::update(cx, |theme| {
        #[cfg(target_os = "linux")]
        if inter {
            theme.font_family = "Inter".into();
        }
        theme.radius = px(8.);
        let c = &mut theme.colors;
        c.primary = rgb(0xd12442).into();
        c.primary_hover = rgb(0xdf2545).into();
        c.primary_active = rgb(0xb31c36).into();
        c.primary_foreground = rgb(0xffffff).into();
        c.button_primary = c.primary;
        c.button_primary_foreground = c.primary_foreground;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_danger = rgb(NOTICE).into();
        c.button_danger_foreground = rgb(NOTICE_TEXT).into();
        c.button_danger_hover = rgb(TINT_HOVER).into();
        c.button_danger_active = rgb(TINT).into();
        c.background = rgb(GROUND).into();
        c.foreground = rgb(TEXT).into();
        c.muted_foreground = rgb(MUTED).into();
        c.muted = rgb(HOVER).into();
        c.border = rgb(LINE).into();
        c.input = rgb(0x393941).into();
        c.button = rgb(HOVER).into();
        c.button_hover = rgb(ACTIVE).into();
        c.button_active = rgb(PANEL).into();
        c.button_foreground = c.foreground;
        c.accent = rgb(ACTIVE).into();
        c.accent_foreground = c.foreground;
        c.ring = rgb(ACCENT).into();
        c.slider_bar = c.ring;
        c.slider_thumb = c.foreground;
    });
}

// Keep the illustrations and solid transport glyphs in the binary, just like
// the rest of the icon set. No file paths relative to the launch directory.
pub(super) struct DesktopAssets;

const ASSETS: &[(&str, &[u8])] = &[
    ("music/sleeve.svg", include_bytes!("../assets/sleeve.svg")),
    ("music/record.svg", include_bytes!("../assets/record.svg")),
    ("music/mark.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><path d="M4 16v6m7-14v18m7-22v28m7-22v17m7-14v6" fill="none" stroke="black" stroke-width="4.8" stroke-linecap="round" transform="rotate(14 18 18)"/></svg>"#),
    ("music/play.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 4.5Q6 1.9 8.4 3.3L21 10.6Q23 12 21 13.4L8.4 20.7Q6 22.1 6 19.5Z"/></svg>"#),
    ("music/pause.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="5" y="3.5" width="5" height="17" rx="1.4"/><rect x="14" y="3.5" width="5" height="17" rx="1.4"/></svg>"#),
    ("music/previous.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3" y="4" width="3" height="16" rx="1.2"/><path d="M20.5 5.2Q20.5 3.2 18.6 4.3L7 10.9Q5.4 12 7 13.1L18.6 19.7Q20.5 20.8 20.5 18.8Z"/></svg>"#),
    ("music/next.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="18" y="4" width="3" height="16" rx="1.2"/><path d="M3.5 5.2Q3.5 3.2 5.4 4.3L17 10.9Q18.6 12 17 13.1L5.4 19.7Q3.5 20.8 3.5 18.8Z"/></svg>"#),
];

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

pub(super) fn brand() -> Div {
    row()
        .gap_2p5()
        .child(
            svg()
                .path("music/mark.svg")
                .size(px(30.))
                .flex_shrink_0()
                .text_color(rgb(ACCENT)),
        )
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child("Unnamed Music"),
        )
}

pub(super) fn primary_button(id: &'static str, disabled: bool) -> Button {
    Button::new(id)
        .primary()
        .disabled(disabled)
        .when(disabled, |b| {
            b.bg(rgb(HOVER))
                .text_color(rgb(MUTED))
                .border_color(rgb(LINE))
        })
}

pub(super) fn play_button(id: &'static str, label: &'static str, disabled: bool) -> Button {
    primary_button(id, disabled)
        .h(px(38.))
        .px_4()
        .rounded(px(20.))
        .icon(Icon::default().path("music/play.svg").size(px(16.)))
        .label(label)
        .font_weight(FontWeight::SEMIBOLD)
}

pub(super) fn empty_message(icon: Glyph, title: &'static str, detail: &'static str) -> Div {
    col()
        .w_full()
        .flex_1()
        .min_h_0()
        .justify_center()
        .pb(px(38.))
        .items_center()
        .text_center()
        .gap_2()
        .child(
            row()
                .relative()
                .justify_center()
                .size(px(112.))
                .flex_shrink_0()
                .mb_3()
                .child(img("music/record.svg").absolute().inset_0().size_full())
                .child(
                    row()
                        .relative()
                        .justify_center()
                        .size(px(40.))
                        .rounded_full()
                        .bg(rgb(ACCENT))
                        .child(symbol(icon, 20.).text_color(rgb(GROUND))),
                ),
        )
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(secondary(detail).max_w(px(430.)))
}

pub(super) fn cover(file: Option<&str>, width: f32) -> Div {
    let radius = px((width * 0.065).clamp(5., 12.));
    row()
        .relative()
        .size(px(width))
        .flex_shrink_0()
        .justify_center()
        .rounded(radius)
        .overflow_hidden()
        .bg(rgb(0x28282f))
        .child(match file {
            Some(path) => img(PathBuf::from(path))
                .size_full()
                .rounded(radius)
                .with_fallback(move || {
                    row()
                        .size_full()
                        .justify_center()
                        .child(img("music/record.svg").size(px(width * 0.76)))
                        .into_any_element()
                })
                .object_fit(ObjectFit::Cover),
            None => img("music/record.svg").size(px(width * 0.76)),
        })
}

/// Echo the sleeve at sign-in. The jacket keeps the same width while
/// the cover loads so the album title and Play button don't jump.
pub(super) fn album_sleeve(file: Option<&str>, compact: bool) -> Div {
    let side: f32 = if compact { 154. } else { 186. };
    let show = (side * 0.39).round();
    row()
        .relative()
        .flex_shrink_0()
        .w(px(side + show))
        .h(px(side))
        .child(
            img("music/record.svg")
                .absolute()
                .right_0()
                .size(px(side * 0.96)),
        )
        .child(
            row()
                .size(px(side))
                .justify_center()
                .bg(rgb(HOVER))
                .rounded(px(10.))
                .shadow_lg()
                .overflow_hidden()
                .child(match file {
                    Some(path) => cover(Some(path), side),
                    None => div().child(
                        svg()
                            .path("music/mark.svg")
                            .size(px(side * 0.35))
                            .text_color(rgb(ACCENT)),
                    ),
                }),
        )
}

/// Share the same measurements between the scroll viewport and its contents.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub rail: f32,
    pub margin: f32,
    pub content: f32,
    pub gap: f32,
    pub columns: usize,
    pub sleeve: f32,
    pub compact: bool,
}

pub(super) struct PlayerLayout {
    pub side: f32,
    pub padding: f32,
    pub gap: f32,
    pub seek: f32,
}

impl PlayerLayout {
    pub fn new(width: f32) -> Self {
        let side = (width * 0.213).clamp(200., 274.);
        let (padding, gap) = if width < 1_000. {
            (17., 16.)
        } else {
            (24., 28.)
        };
        let center = (width - 2. * (padding + side + gap)).min(700.);
        let seek = (center - 2. * (CLOCK_WIDTH + 12.)).max(1.);
        Self {
            side,
            padding,
            gap,
            seek,
        }
    }
}

impl Layout {
    pub fn album_column(self) -> Option<f32> {
        (self.content >= 760.).then(|| (self.content * 0.26).min(370.))
    }

    pub fn new(width: f32) -> Self {
        let compact = width < 1000.;
        let (rail, margin, gap) = if compact {
            (190., 20., 16.)
        } else {
            (214., 32., 22.)
        };
        let content = (width - rail - 2. * margin).max(1.);
        let columns = ((content + gap) / (172. + gap)).floor().max(1.) as usize;
        let sleeve = (content - (columns - 1) as f32 * gap) / columns as f32;
        Self {
            rail,
            margin,
            content,
            gap,
            columns,
            sleeve,
            compact,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;

    #[test]
    fn album_grid_fits_the_viewport_without_shrinking_the_last_cover() {
        for width in 850..=3840 {
            let layout = Layout::new(width as f32);
            let count = layout.columns as f32;
            let used = count * layout.sleeve + (count - 1.) * layout.gap;
            assert!(layout.sleeve >= 172., "cover too small at {width}");
            assert!((used - layout.content).abs() < 0.01, "bad fit at {width}");
        }
        assert_eq!(Layout::new(850.).columns, 3);
        assert_eq!(Layout::new(1190.).columns, 4);
        assert_eq!(Layout::new(1440.).columns, 6);
    }
}
