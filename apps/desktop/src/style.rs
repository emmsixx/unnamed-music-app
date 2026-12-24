use super::*;
use gpui_component::{button::ButtonVariant, dialog::AlertDialog};
use std::borrow::Cow;

// Material 3 roles. The application surface is a step above the surrounding
// navigation and player in the dark scheme, and a step lighter in daylight.
pub(super) struct Scheme {
    pub surface: u32,
    pub container: u32,
    pub high: u32,
    pub on_surface: u32,
    pub on_surface_variant: u32,
    pub outline: u32,
    pub outline_variant: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub secondary_container: u32,
    pub on_secondary_container: u32,
    pub error_container: u32,
    pub on_error_container: u32,
}

const LIGHT: Scheme = Scheme {
    surface: 0xfffbff,
    container: 0xf1edfa,
    high: 0xeae5f3,
    on_surface: 0x1d1a23,
    on_surface_variant: 0x494551,
    outline: 0x797481,
    outline_variant: 0xcbc5d4,
    primary: 0x6641b6,
    on_primary: 0xffffff,
    primary_container: 0xeaddff,
    on_primary_container: 0x4d289c,
    secondary_container: 0xe4dbf6,
    on_secondary_container: 0x443b58,
    error_container: 0xffdad6,
    on_error_container: 0x8c1d18,
};

const DARK: Scheme = Scheme {
    surface: 0x1d1b23,
    container: 0x131119,
    high: 0x2c2934,
    on_surface: 0xe9e4ee,
    on_surface_variant: 0xccc5d4,
    outline: 0x958e9f,
    outline_variant: 0x4b4654,
    primary: 0xcfbaff,
    on_primary: 0x381182,
    primary_container: 0x502c9b,
    on_primary_container: 0xeaddff,
    secondary_container: 0x4b415f,
    on_secondary_container: 0xeadfff,
    error_container: 0x8c1d18,
    on_error_container: 0xffdad6,
};

pub(super) fn colors(cx: &App) -> &'static Scheme {
    if Theme::global(cx).is_dark() {
        &DARK
    } else {
        &LIGHT
    }
}

impl Scheme {
    pub fn hover(&self) -> Hsla {
        Hsla::from(rgb(self.on_surface)).opacity(0.08)
    }

    pub fn selected_hover(&self) -> Hsla {
        Hsla::from(rgb(self.secondary_container)).blend(self.hover())
    }

    pub fn pressed(&self) -> Hsla {
        Hsla::from(rgb(self.on_surface)).opacity(0.12)
    }
}

// Keep changing numbers steady without switching away from Google Sans Flex.
pub(super) fn tabular_numbers() -> FontFeatures {
    static FEATURES: std::sync::LazyLock<FontFeatures> =
        std::sync::LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    FEATURES.clone()
}

pub(super) fn shape_motion(target: f32) -> SpringAnimation<f32> {
    // Material 3 Expressive's fast spatial spring. GPUI takes the damping
    // coefficient, so convert the dimensionless ratio for unit mass.
    let stiffness = 800_f32;
    let damping = 2. * 0.6 * stiffness.sqrt();
    SpringAnimation::new(SpringConfig::new(stiffness, damping, 1.))
        .with_epsilon(0.05)
        .to(target)
}

pub(super) const SHELF_GAP: f32 = 24.;
pub(super) const FOCUS_RING: f32 = 2.;
pub(super) const CLOCK_WIDTH: f32 = 43.;
pub(super) const ALBUM_CAPTION: f32 = 8. + 24. + 20.;
pub(super) const SONG_TIME: f32 = 52.;
pub(super) const SONG_ACTION: f32 = 40.;
pub(super) const SONG_NUMBER: f32 = 42.;
pub(super) const SONG_HEIGHT: f32 = 72.;
pub(super) const INSET: f32 = 12.;
pub(super) const PLAYER_HEIGHT: f32 = 120.;

pub(super) fn install(cx: &mut App) {
    // The Linux text backend matches faces by weight. Pin the optical size
    // per role so all three backends use the same Google Sans Flex outlines.
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!(
            "../assets/google-sans-flex/GoogleSansFlex-Regular.ttf"
        )),
        Cow::Borrowed(include_bytes!(
            "../assets/google-sans-flex/GoogleSansFlex-Medium.ttf"
        )),
        Cow::Borrowed(include_bytes!(
            "../assets/google-sans-flex/GoogleSansFlex-SemiBold.ttf"
        )),
    ];
    if cx.text_system().add_fonts(fonts).is_err() {
        eprintln!("Could not load the bundled Google Sans Flex fonts.");
    }
}

pub(super) fn apply_appearance(window: &mut Window, cx: &mut App) {
    Theme::change(window.appearance(), None, cx);
    let p = colors(cx);
    Theme::update(cx, |theme| {
        theme.font_family = "Google Sans Flex".into();
        theme.radius = px(20.);
        theme.radius_lg = px(28.);
        theme.shadow = false;
        let c = &mut theme.colors;
        c.primary = rgb(p.primary).into();
        c.primary_foreground = rgb(p.on_primary).into();
        c.primary_hover = c.primary.blend(c.primary_foreground.opacity(0.08));
        c.primary_active = c.primary.blend(c.primary_foreground.opacity(0.12));
        c.button_primary = c.primary;
        c.button_primary_foreground = c.primary_foreground;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_danger = rgb(p.error_container).into();
        c.button_danger_foreground = rgb(p.on_error_container).into();
        c.button_danger_hover = c
            .button_danger
            .blend(c.button_danger_foreground.opacity(0.08));
        c.button_danger_active = c
            .button_danger
            .blend(c.button_danger_foreground.opacity(0.12));
        c.background = rgb(p.surface).into();
        c.foreground = rgb(p.on_surface).into();
        c.muted_foreground = rgb(p.on_surface_variant).into();
        c.muted = rgb(p.high).into();
        c.border = rgb(p.outline_variant).into();
        c.input = rgb(p.outline).into();
        c.button = rgb(p.secondary_container).into();
        c.button_hover = p.selected_hover();
        c.button_active = c.button.blend(p.pressed());
        c.button_foreground = rgb(p.on_secondary_container).into();
        c.secondary = c.button;
        c.secondary_hover = c.button_hover;
        c.secondary_active = c.button_active;
        c.secondary_foreground = c.button_foreground;
        c.button_secondary = c.button;
        c.button_secondary_hover = c.button_hover;
        c.button_secondary_active = c.button_active;
        c.button_secondary_foreground = c.button_foreground;
        c.accent = c.background.blend(p.hover());
        c.accent_foreground = c.foreground;
        c.ring = c.primary;
        c.caret = c.primary;
        c.selection = c.primary.opacity(0.24);
        c.overlay = black().opacity(0.32);
        c.popover = c.muted;
        c.popover_foreground = c.foreground;
        c.slider_bar = c.primary;
        c.slider_thumb = c.primary;
    });
}

pub(super) fn search_input(cx: &App, field: &Entity<InputState>, label: &'static str) -> Input {
    Input::new(field)
        .aria_label(label)
        .cleanable(true)
        .large()
        .min_h(px(56.))
        .rounded(px(28.))
        .bg(rgb(colors(cx).high))
        .border_color(transparent_black())
}

pub(super) fn emblem(cx: &App, size: f32) -> Div {
    let p = colors(cx);
    row()
        .relative()
        .justify_center()
        .size(px(size))
        .flex_shrink_0()
        .child(
            svg()
                .absolute()
                .inset_0()
                .size_full()
                .path("music/bloom.svg")
                .text_color(rgb(p.primary)),
        )
        .child(symbol(Glyph::AudioLines, size * 0.62).text_color(rgb(p.on_primary)))
}

pub(super) fn brand(cx: &App) -> Div {
    row().gap_3().child(emblem(cx, 40.)).child(
        div()
            .text_size(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child("Unnamed Music"),
    )
}

/// Keep plain text titles and descriptions on the native alert so screen
/// readers announce the question and the affected item before the actions.
pub(super) fn confirmation(dialog: AlertDialog, cx: &App) -> AlertDialog {
    dialog
        .confirm()
        .centered()
        .width(px(464.))
        .p_6()
        .rounded(px(28.))
        .bg(rgb(colors(cx).high))
        .border_0()
        .cancel_variant(ButtonVariant::Ghost)
}

pub(super) fn action_button(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .secondary()
        .h(px(40.))
        .px_4()
        .rounded(px(20.))
        .active(|button| button.rounded(px(8.)))
        .font_weight(FontWeight::MEDIUM)
}

pub(super) fn primary_button(id: &'static str, disabled: bool) -> Button {
    action_button(id).primary().disabled(disabled)
}

pub(super) fn play_button(id: &'static str, label: &'static str, disabled: bool) -> Button {
    primary_button(id, disabled)
        .with_size(px(28.))
        .h(px(48.))
        .rounded(px(24.))
        .px_5()
        .icon(Icon::new(Glyph::Play))
        .label(label)
}

// Connected button groups keep a narrow joint. Selection rounds the whole
// segment and retains its foreground through pointer departure.
pub(super) fn segment(cx: &App, id: &'static str, selected: bool, first: bool) -> Button {
    let p = colors(cx);
    Button::new(id)
        .when(selected, |button| button.primary())
        .when(!selected, |button| {
            button
                .ghost()
                .bg(rgb(p.high))
                .text_color(rgb(p.on_surface_variant))
        })
        .h(px(40.))
        .flex_1()
        .rounded(px(if selected { 20. } else { 6. }))
        .when(first, |b| b.rounded_l(px(20.)))
        .when(!first, |b| b.rounded_r(px(20.)))
        .font_weight(FontWeight::MEDIUM)
        .aria_selected(selected)
}

// Reserve space for the focus ring in every tile. Focus never resizes a
// virtual row and the ring stays visible against light or dark cover art.
pub(super) fn cover_target(tile: Stateful<Div>, width: f32, cx: &App) -> Stateful<Div> {
    let p = colors(cx);
    tile.w(px(width))
        .flex_shrink_0()
        .cursor_pointer()
        .rounded(px(22.))
        .border(px(FOCUS_RING))
        .border_color(transparent_black())
        .focus_visible(|el| el.border_color(rgb(p.primary)).bg(rgb(p.primary_container)))
        .hover(|el| el.bg(p.hover()).text_color(rgb(p.primary)))
        .active(|el| el.bg(p.pressed()))
}

pub(super) fn empty_message(
    cx: &App,
    icon: Glyph,
    title: &'static str,
    detail: &'static str,
) -> Div {
    let p = colors(cx);
    col()
        .w_full()
        .flex_1()
        .min_h_0()
        .justify_center()
        .pb_4()
        .items_center()
        .text_center()
        .gap_2()
        .child(
            row()
                .relative()
                .justify_center()
                .size(px(96.))
                .flex_shrink_0()
                .mb_3()
                .child(
                    svg()
                        .path("music/bloom.svg")
                        .absolute()
                        .inset_0()
                        .size_full()
                        .text_color(rgb(p.primary_container)),
                )
                .child(symbol(icon, 44.).text_color(rgb(p.on_primary_container))),
        )
        .child(
            div()
                .text_size(px(24.))
                .line_height(px(32.))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(secondary(cx, detail).max_w(px(430.)))
}

pub(super) fn cover(cx: &App, file: Option<&str>, width: f32) -> Div {
    let p = colors(cx);
    let radius = px(if width < 64. {
        8.
    } else if width < 120. {
        16.
    } else {
        20.
    });
    let fallback = move || {
        row()
            .size_full()
            .justify_center()
            .child(symbol(Glyph::Album, width * 0.50).text_color(rgb(p.on_primary_container)))
    };
    row()
        .relative()
        .size(px(width))
        .flex_shrink_0()
        .justify_center()
        .rounded(radius)
        .overflow_hidden()
        .bg(rgb(p.primary_container))
        .child(match file {
            Some(path) => img(PathBuf::from(path))
                .size_full()
                .rounded(radius)
                .with_fallback(move || fallback().into_any_element())
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => fallback().into_any_element(),
        })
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
    pub height: f32,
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
    /// Keep the narrow track pane independent from the full shelf width.
    /// Reserve room for two title lines, metadata and both album actions.
    pub fn collection_side(self) -> Option<f32> {
        if self.content < 912. || self.height < 784. {
            return None;
        }
        Some(
            (self.content * 0.34)
                .clamp(328., 400.)
                .min(self.height - 456.),
        )
    }

    pub fn album_column(self) -> Option<f32> {
        (self.content >= 760.).then(|| (self.content * 0.26).min(370.))
    }

    pub fn new(width: f32, height: f32) -> Self {
        let compact = width < 1280.;
        let (rail, margin, gap) = if compact {
            (96., 24., 16.)
        } else {
            (232., 32., 20.)
        };
        let content = (width - rail - INSET - 2. * margin).max(1.);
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
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CLOCK_WIDTH, DARK, LIGHT, Layout, PlayerLayout};

    fn luminance(color: u32) -> f32 {
        let channel = |shift: u32| {
            let c = ((color >> shift) & 255) as f32 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    #[test]
    fn both_schemes_keep_text_and_control_edges_legible() {
        let check = |ink, paper, minimum| {
            let (a, b) = (luminance(ink), luminance(paper));
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(
                contrast >= minimum,
                "{ink:06x} on {paper:06x} is {contrast:.2}:1"
            );
        };
        for p in [LIGHT, DARK] {
            for bg in [p.surface, p.container, p.high] {
                check(p.on_surface, bg, 4.5);
                check(p.on_surface_variant, bg, 4.5);
                check(p.primary, bg, 4.5);
                check(p.outline, bg, 3.);
            }
            check(p.on_primary, p.primary, 4.5);
            check(p.on_primary_container, p.primary_container, 4.5);
            check(p.on_secondary_container, p.secondary_container, 4.5);
            check(p.on_surface_variant, p.secondary_container, 4.5);
            check(p.on_error_container, p.error_container, 4.5);
            check(p.primary, p.secondary_container, 3.);
        }
    }

    #[test]
    fn player_keeps_room_for_transport_and_seek_at_every_width() {
        for width in 850..=3840 {
            let layout = PlayerLayout::new(width as f32);
            let middle = width as f32 - 2. * (layout.padding + layout.gap + layout.side);
            assert!(layout.side >= 200.);
            assert!(middle >= 2. * (44. + 48.) + 88. + 4. * 8.);
            assert!(layout.seek >= 200.);
            assert!((layout.seek + 2. * (CLOCK_WIDTH + 12.) - middle.min(700.)).abs() < 0.01);
        }
    }

    #[test]
    fn split_collections_reserve_room_for_both_actions_and_the_song_list() {
        assert!(Layout::new(850., 900.).collection_side().is_none());
        assert!(Layout::new(1440., 640.).collection_side().is_none());
        assert!(Layout::new(1190., 800.).collection_side().is_some());
        for width in 850..=3840 {
            for height in [640., 783., 784., 800., 900., 1080.] {
                let layout = Layout::new(width as f32, height);
                if let Some(side) = layout.collection_side() {
                    assert!((328.0..=400.0).contains(&side));
                    assert!(side + 456. <= height);
                    assert!(layout.content - side - 32. >= 552.);
                }
            }
        }
    }

    #[test]
    fn album_grid_fits_the_viewport_without_shrinking_the_last_cover() {
        for width in 850..=3840 {
            let layout = Layout::new(width as f32, 800.);
            let count = layout.columns as f32;
            let used = count * layout.sleeve + (count - 1.) * layout.gap;
            assert!(layout.sleeve >= 172., "cover too small at {width}");
            assert!((used - layout.content).abs() < 0.01, "bad fit at {width}");
        }
        assert_eq!(Layout::new(850., 800.).columns, 3);
        assert_eq!(Layout::new(1190., 800.).columns, 5);
        assert_eq!(Layout::new(1440., 800.).columns, 6);
    }
}
