//! Material 3 color roles. A scheme always comes from one source color, so
//! every pairing of a container with its "on" role keeps its contrast.
use super::motion::{lerp, soft};
use gpui::{App, Global, Hsla, Rgba, SharedString, Task, rgb};
use gpui_component::{Theme, ThemeMode};
use material_colors::{
    color::Rgb,
    dynamic_color::{DynamicScheme, Variant},
    quantize::{Quantizer, QuantizerCelebi},
    score::Score,
};
use std::{sync::OnceLock, time::Duration};

/// The color the app is themed from. A scheme keeps the hue and sets its
/// own lightness and strength, so every choice is as readable as the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    /// The red of the application icon.
    #[default]
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Gray,
}

impl Accent {
    pub const ALL: [Self; 9] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Gray,
    ];

    /// Shown to the listener, and how a saved choice is recognized.
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Teal => "Teal",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Gray => "Gray",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.name() == name)
    }

    fn source(self) -> Rgb {
        let [red, green, blue] = match self {
            Self::Red => [0xd1, 0x24, 0x42],
            Self::Orange => [0xe8, 0x71, 0x0a],
            Self::Yellow => [0xf9, 0xab, 0x00],
            Self::Green => [0x1e, 0x8e, 0x3e],
            Self::Teal => [0x12, 0x9e, 0xaf],
            Self::Blue => [0x1a, 0x73, 0xe8],
            Self::Purple => [0x84, 0x30, 0xce],
            Self::Pink => [0xe5, 0x25, 0x92],
            Self::Gray => [0x5f, 0x63, 0x68],
        };
        Rgb::new(red, green, blue)
    }

    /// Built on first use, then shared by every swatch and page.
    pub fn palette(self) -> Palette {
        static BUILT: [OnceLock<Palette>; Accent::ALL.len()] =
            [const { OnceLock::new() }; Accent::ALL.len()];
        *BUILT[self as usize].get_or_init(|| {
            let variant = match self {
                Self::Gray => Variant::Neutral,
                _ => Variant::TonalSpot,
            };
            Palette::new(self.source(), variant)
        })
    }
}

macro_rules! roles {
    ($($role:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Scheme { $(pub $role: Hsla),+ }

        impl Scheme {
            fn from_tones(tones: &DynamicScheme) -> Self {
                Self { $($role: role(tones.$role())),+ }
            }

            /// Every role moves together while one record replaces another.
            pub fn mix(self, next: Self, t: f32) -> Self {
                Self { $($role: mix(self.$role, next.$role, t)),+ }
            }
        }
    };
}

roles! {
    primary, on_primary, primary_container, on_primary_container,
    secondary, on_secondary, secondary_container, on_secondary_container,
    tertiary, on_tertiary, tertiary_container, on_tertiary_container,
    error, on_error, error_container, on_error_container,
    surface, on_surface, on_surface_variant,
    surface_container_lowest, surface_container_low, surface_container,
    surface_container_high, surface_container_highest,
    outline, outline_variant, inverse_surface, inverse_on_surface, inverse_primary,
    scrim,
}

fn role(color: Rgb) -> Hsla {
    rgb(u32::from(color.red) << 16 | u32::from(color.green) << 8 | u32::from(color.blue)).into()
}

pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let at = |a: f32, b: f32| (a + (b - a) * t).clamp(0., 1.);
    Rgba {
        r: at(from.r, to.r),
        g: at(from.g, to.g),
        b: at(from.b, to.b),
        a: at(from.a, to.a),
    }
    .into()
}

/// State layers: the content color at a fixed opacity over its container.
pub const HOVER: f32 = 0.08;
pub const PRESSED: f32 = 0.10;
pub const DISABLED_CONTAINER: f32 = 0.10;
pub const DISABLED: f32 = 0.38;

pub fn layer(container: Hsla, content: Hsla, opacity: f32) -> Hsla {
    container.blend(content.opacity(opacity))
}

/// Light and dark schemes of one source color. Changing the system
/// appearance needs no new color extraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    light: Scheme,
    dark: Scheme,
}

impl Palette {
    fn new(source: Rgb, variant: Variant) -> Self {
        let scheme =
            |dark| Scheme::from_tones(&DynamicScheme::by_variant(source, &variant, dark, None));
        Self {
            light: scheme(false),
            dark: scheme(true),
        }
    }

    /// The color that best represents a cover. Artwork without a usable
    /// hue gets a neutral scheme instead of borrowing an unrelated one.
    pub fn from_pixels(pixels: impl Iterator<Item = [u8; 3]>) -> Self {
        const NONE: Rgb = Rgb {
            red: 119,
            green: 119,
            blue: 119,
        };
        let pixels: Vec<_> = pixels
            .map(|[red, green, blue]| Rgb::new(red, green, blue))
            .collect();
        let clusters = QuantizerCelebi::quantize(&pixels, 128).color_to_count;
        match Score::score(&clusters, Some(1), Some(NONE), None).first() {
            Some(&source) if source != NONE => Self::new(source, Variant::TonalSpot),
            _ => Self::new(NONE, Variant::Monochrome),
        }
    }

    /// With nothing playing there is no record to take a color from.
    pub fn at_rest(self) -> Self {
        let rest = |s: Scheme| Scheme {
            primary_container: s.surface_container_highest,
            on_primary_container: s.on_surface,
            ..s
        };
        Self {
            light: rest(self.light),
            dark: rest(self.dark),
        }
    }

    pub fn mix(self, next: Self, t: f32) -> Self {
        Self {
            light: self.light.mix(next.light, t),
            dark: self.dark.mix(next.dark, t),
        }
    }

    pub fn scheme(&self, dark: bool) -> Scheme {
        if dark { self.dark } else { self.light }
    }

    /// Between the light scheme at zero and the dark one at one, for as long
    /// as the window changes over.
    pub fn shaded(&self, shade: f32) -> Scheme {
        if shade <= 0. || shade >= 1. {
            self.scheme(shade >= 1.)
        } else {
            self.light.mix(self.dark, shade)
        }
    }
}

struct Material {
    accent: Accent,
    dark: bool,
    /// What is on screen. It differs from the choice above during a fade.
    shown: Look,
    fade: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    scheme: Scheme,
    /// Zero in the light, one in the dark.
    shade: f32,
}

impl Look {
    fn of(accent: Accent, dark: bool) -> Self {
        Self {
            scheme: accent.palette().scheme(dark),
            shade: f32::from(dark),
        }
    }

    fn toward(self, to: Self, t: f32) -> Self {
        let t = soft(t);
        if t <= 0. {
            self
        } else if t >= 1. {
            to
        } else {
            Self {
                scheme: self.scheme.mix(to.scheme, t),
                shade: lerp(self.shade, to.shade, t),
            }
        }
    }
}

impl Global for Material {}

pub trait Tones {
    fn accent(&self) -> Accent;
    fn scheme(&self) -> Scheme;
    fn is_dark(&self) -> bool;
    /// How dark the window is right now, from zero to one.
    fn shade(&self) -> f32;
}

impl Tones for App {
    fn accent(&self) -> Accent {
        self.global::<Material>().accent
    }

    fn scheme(&self) -> Scheme {
        self.global::<Material>().shown.scheme
    }

    fn is_dark(&self) -> bool {
        self.global::<Material>().dark
    }

    fn shade(&self) -> f32 {
        self.global::<Material>().shown.shade
    }
}

pub fn install(accent: Accent, mode: impl Into<ThemeMode>, cx: &mut App) {
    let dark = mode.into() == ThemeMode::Dark;
    cx.set_global(Material {
        accent,
        dark,
        shown: Look::of(accent, dark),
        fade: None,
    });
    share_roles(cx);
}

pub fn follow_appearance(mode: impl Into<ThemeMode>, cx: &mut App) {
    let dark = mode.into() == ThemeMode::Dark;
    if cx.is_dark() != dark {
        cx.global_mut::<Material>().dark = dark;
        fade_over(cx);
    }
}

pub fn set_accent(accent: Accent, cx: &mut App) {
    cx.global_mut::<Material>().accent = accent;
    fade_over(cx);
}

/// Every role moves together, from the colors on screen to the new ones. A
/// change during a fade starts from wherever that one had got to.
fn fade_over(cx: &mut App) {
    const LENGTH: f32 = 0.32;
    let material = cx.global::<Material>();
    let from = material.shown;
    let to = Look::of(material.accent, material.dark);
    let start = cx.background_executor().now();
    let fade = cx.spawn(async move |cx| {
        loop {
            let timer = cx.background_executor().timer(Duration::from_millis(16));
            timer.await;
            let t = (cx.background_executor().now() - start).as_secs_f32() / LENGTH;
            cx.update(|cx| {
                cx.global_mut::<Material>().shown = from.toward(to, t);
                share_roles(cx);
            });
            if t >= 1. {
                break;
            }
        }
    });
    cx.global_mut::<Material>().fade = Some(fade);
}

/// Hand the same roles to the text fields, scrollbars and dialog scrim that
/// GPUI's component layer paints.
fn share_roles(cx: &mut App) {
    let s = cx.scheme();
    let mode = if cx.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = SharedString::from(super::type_scale::TEXT);
        // Dialogs are the one surface that component layer still moves.
        theme.motion.duration_normal = Duration::from_millis(260);
        if let Ok(curve) = gpui_base::motion::Easing::cubic_bezier(0.2, 0., 0., 1.) {
            theme.motion.easing_enter = curve;
        }
        let c = &mut theme.colors;
        c.background = s.surface_container_high;
        c.foreground = s.on_surface;
        c.muted = s.surface_container_highest;
        c.muted_foreground = s.on_surface_variant;
        c.border = s.outline_variant;
        c.input = s.outline;
        c.ring = s.secondary;
        c.caret = s.primary;
        c.selection = s.primary.opacity(0.28);
        c.accent = s.secondary_container;
        c.accent_foreground = s.on_secondary_container;
        c.primary = s.primary;
        c.primary_foreground = s.on_primary;
        c.popover = s.surface_container;
        c.popover_foreground = s.on_surface;
        c.overlay = s.scrim.opacity(0.32);
        c.scrollbar = s.surface.opacity(0.);
        c.scrollbar_thumb = s.on_surface_variant.opacity(0.38);
        c.scrollbar_thumb_hover = s.on_surface_variant.opacity(0.62);
    });
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Hsla) -> f32 {
        let c = Rgba::from(color);
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn flat(color: [u8; 3]) -> Palette {
        Palette::from_pixels(std::iter::repeat_n(color, 2_000))
    }

    #[test]
    fn text_stays_readable_for_every_cover_and_theme_color() {
        let covers = [
            [0xff, 0xff, 0x00],
            [0x12, 0x0a, 0x33],
            [0xe7, 0xcb, 0x83],
            [0x00, 0xff, 0x88],
            [0xfa, 0xfa, 0xfa],
            [0x02, 0x02, 0x02],
            [0x80, 0x80, 0x80],
        ];
        let accents = Accent::ALL.map(Accent::palette);
        let palettes = covers.map(flat).into_iter().chain(accents);
        for scheme in palettes.flat_map(|p| [p.light, p.dark]) {
            for (container, content) in [
                (scheme.primary, scheme.on_primary),
                (scheme.primary_container, scheme.on_primary_container),
                (scheme.secondary_container, scheme.on_secondary_container),
                (scheme.tertiary_container, scheme.on_tertiary_container),
                (scheme.error_container, scheme.on_error_container),
                (scheme.surface, scheme.primary),
                (scheme.surface, scheme.on_surface),
                (scheme.surface_container_high, scheme.on_surface),
                (scheme.surface_container_highest, scheme.on_surface_variant),
                (scheme.inverse_surface, scheme.inverse_on_surface),
            ] {
                let ratio = contrast(container, content);
                assert!(ratio >= 4.5, "{ratio:.2} for {content:?} on {container:?}");
            }
        }
    }

    #[test]
    fn gray_and_missing_pixels_do_not_invent_a_hue() {
        for palette in [flat([90, 90, 90]), Palette::from_pixels(std::iter::empty())] {
            let c = Rgba::from(palette.light.primary_container);
            assert!((c.r - c.g).abs() < 0.02 && (c.g - c.b).abs() < 0.02);
        }
        assert_ne!(flat([20, 60, 200]), flat([200, 60, 20]));
    }

    #[test]
    fn theme_colors_are_distinct_and_known_by_name() {
        for (index, accent) in Accent::ALL.into_iter().enumerate() {
            assert_eq!(accent as usize, index);
            assert_eq!(Accent::named(accent.name()), Some(accent));
            for other in &Accent::ALL[index + 1..] {
                assert_ne!(
                    accent.palette().light.primary,
                    other.palette().light.primary
                );
                assert_ne!(accent.palette().dark.primary, other.palette().dark.primary);
            }
        }
        assert_eq!(Accent::named("red"), None);
    }

    #[test]
    fn a_crossfade_starts_and_ends_on_the_exact_schemes() {
        let (from, to) = (flat([20, 60, 200]).light, Accent::Red.palette().light);
        let close = |a: Hsla, b: Hsla| {
            let (a, b) = (Rgba::from(a), Rgba::from(b));
            (a.r - b.r).abs() < 0.001 && (a.g - b.g).abs() < 0.001 && (a.b - b.b).abs() < 0.001
        };
        assert!(close(from.mix(to, 0.).primary, from.primary));
        assert!(close(
            from.mix(to, 1.).surface_container,
            to.surface_container
        ));
    }

    #[test]
    fn a_theme_change_crosses_over_and_lands_exactly() {
        let light = Look::of(Accent::Red, false);
        let dark = Look::of(Accent::Blue, true);
        assert_eq!(light.toward(dark, 0.), light);
        assert_eq!(light.toward(dark, 1.), dark);
        let half = light.toward(dark, 0.5);
        assert!(half.shade > 0. && half.shade < 1.);
        assert!(half.scheme != light.scheme && half.scheme != dark.scheme);
        // A second change starts from what is on screen.
        assert_eq!(half.toward(light, 0.), half);
    }
}
