//! Material 3 colour roles. A scheme always comes from one source colour, so
//! every pairing of a container with its "on" role keeps its contrast.
use gpui::{App, Global, Hsla, Rgba, SharedString, rgb};
use gpui_component::{Theme, ThemeMode};
use material_colors::{
    color::Rgb,
    dynamic_color::{DynamicScheme, Variant},
    quantize::{Quantizer, QuantizerCelebi},
    score::Score,
};

/// The red of the application icon.
const BRAND: Rgb = Rgb {
    red: 0xd1,
    green: 0x24,
    blue: 0x42,
};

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

fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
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

/// State layers: the content colour at a fixed opacity over its container.
pub const HOVER: f32 = 0.08;
pub const PRESSED: f32 = 0.10;
pub const DISABLED_CONTAINER: f32 = 0.10;
pub const DISABLED: f32 = 0.38;

pub fn layer(container: Hsla, content: Hsla, opacity: f32) -> Hsla {
    container.blend(content.opacity(opacity))
}

/// Light and dark schemes of one source colour. Changing the system
/// appearance needs no new colour extraction.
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

    pub fn brand() -> Self {
        Self::new(BRAND, Variant::TonalSpot)
    }

    /// The colour that best represents a cover. Artwork without a usable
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

    /// With nothing playing there is no record to take a colour from.
    pub fn quiet() -> Self {
        let brand = Self::brand();
        let rest = |s: Scheme| Scheme {
            primary_container: s.surface_container_highest,
            on_primary_container: s.on_surface,
            ..s
        };
        Self {
            light: rest(brand.light),
            dark: rest(brand.dark),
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
}

struct Material {
    brand: Palette,
    dark: bool,
}

impl Global for Material {}

pub trait Tones {
    fn scheme(&self) -> Scheme;
    fn is_dark(&self) -> bool;
}

impl Tones for App {
    fn scheme(&self) -> Scheme {
        let material = self.global::<Material>();
        material.brand.scheme(material.dark)
    }

    fn is_dark(&self) -> bool {
        self.global::<Material>().dark
    }
}

/// Follow the system appearance, and hand the same roles to the text fields,
/// scrollbars and dialog scrim that GPUI's component layer paints.
pub fn follow_appearance(mode: impl Into<ThemeMode>, cx: &mut App) {
    let mode = mode.into();
    let dark = mode == ThemeMode::Dark;
    if cx.has_global::<Material>() {
        cx.global_mut::<Material>().dark = dark;
    } else {
        cx.set_global(Material {
            brand: Palette::brand(),
            dark,
        });
    }
    let s = cx.scheme();
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = SharedString::from(super::type_scale::TEXT);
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
    fn text_stays_readable_for_every_kind_of_cover() {
        let covers = [
            [0xff, 0xff, 0x00],
            [0x12, 0x0a, 0x33],
            [0xe7, 0xcb, 0x83],
            [0x00, 0xff, 0x88],
            [0xfa, 0xfa, 0xfa],
            [0x02, 0x02, 0x02],
            [0x80, 0x80, 0x80],
        ];
        let palettes = covers.map(flat).into_iter().chain([Palette::brand()]);
        for scheme in palettes.flat_map(|p| [p.light, p.dark]) {
            for (container, content) in [
                (scheme.primary, scheme.on_primary),
                (scheme.primary_container, scheme.on_primary_container),
                (scheme.secondary_container, scheme.on_secondary_container),
                (scheme.tertiary_container, scheme.on_tertiary_container),
                (scheme.error_container, scheme.on_error_container),
                (scheme.surface, scheme.primary),
                (scheme.surface, scheme.on_surface),
                (scheme.surface_container_highest, scheme.on_surface_variant),
                (scheme.inverse_surface, scheme.inverse_on_surface),
            ] {
                let ratio = contrast(container, content);
                assert!(ratio >= 4.5, "{ratio:.2} for {content:?} on {container:?}");
            }
        }
    }

    #[test]
    fn grey_and_missing_pixels_do_not_invent_a_hue() {
        for palette in [flat([90, 90, 90]), Palette::from_pixels(std::iter::empty())] {
            let c = Rgba::from(palette.light.primary_container);
            assert!((c.r - c.g).abs() < 0.02 && (c.g - c.b).abs() < 0.02);
        }
        assert_ne!(flat([20, 60, 200]), flat([200, 60, 20]));
    }

    #[test]
    fn a_crossfade_starts_and_ends_on_the_exact_schemes() {
        let (from, to) = (flat([20, 60, 200]).light, Palette::brand().light);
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
}
