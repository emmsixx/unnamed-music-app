// Tonal palettes sampled offline with Material Color Utilities 0.4.0.
// Violet is the original desktop scheme. The other four keep the error
// roles and use HCT chromas of 18 (secondary), 7 (neutral) and 10 (variant).
use super::{DARK, LIGHT, Palette, Scheme};

pub(super) static PALETTES: &[Palette] = &[
    Palette {
        name: "Violet",
        light: LIGHT,
        dark: DARK,
    },
    // Primary HCT hue 258, chroma 58.
    Palette {
        name: "Blue",
        light: Scheme {
            surface: 0xfdfcff,
            container: 0xeceef5,
            high: 0xe6e8f0,
            on_surface: 0x181c21,
            on_surface_variant: 0x424751,
            outline: 0x6d727d,
            outline_variant: 0xbfc4cf,
            primary: 0x005ba4,
            on_primary: 0xffffff,
            primary_container: 0xd4e3ff,
            on_primary_container: 0x004883,
            secondary_container: 0xd3e0f8,
            on_secondary_container: 0x323e51,
            ..LIGHT
        },
        dark: Scheme {
            surface: 0x1a1e23,
            container: 0x101419,
            high: 0x272a30,
            on_surface: 0xe3e5ed,
            on_surface_variant: 0xbcc1cd,
            outline: 0x8c919c,
            outline_variant: 0x424751,
            primary: 0xa4c9ff,
            on_primary: 0x00315d,
            primary_container: 0x004883,
            on_primary_container: 0xd4e3ff,
            secondary_container: 0x384558,
            on_secondary_container: 0xd6e3fb,
            ..DARK
        },
    },
    // Primary HCT hue 184, chroma 38.
    Palette {
        name: "Teal",
        light: Scheme {
            surface: 0xf6fefb,
            container: 0xe7f0ec,
            high: 0xe2eae7,
            on_surface: 0x151d1b,
            on_surface_variant: 0x3c4946,
            outline: 0x677571,
            outline_variant: 0xb8c7c3,
            primary: 0x00655a,
            on_primary: 0xffffff,
            primary_container: 0x99f3e3,
            on_primary_container: 0x005047,
            secondary_container: 0xc6e6df,
            on_secondary_container: 0x26433e,
            ..LIGHT
        },
        dark: Scheme {
            surface: 0x171f1d,
            container: 0x0d1513,
            high: 0x242c2a,
            on_surface: 0xdfe7e4,
            on_surface_variant: 0xb6c4c0,
            outline: 0x869490,
            outline_variant: 0x3c4946,
            primary: 0x7cd6c7,
            on_primary: 0x003731,
            primary_container: 0x005047,
            on_primary_container: 0x99f3e3,
            secondary_container: 0x2d4a44,
            on_secondary_container: 0xc9e9e2,
            ..DARK
        },
    },
    // Primary HCT hue 72, chroma 54.
    Palette {
        name: "Amber",
        light: Scheme {
            surface: 0xfffbff,
            container: 0xfbebdd,
            high: 0xf5e6d8,
            on_surface: 0x211a12,
            on_surface_variant: 0x514536,
            outline: 0x7f705f,
            outline_variant: 0xd3c1ad,
            primary: 0x7d5000,
            on_primary: 0xffffff,
            primary_container: 0xffddb6,
            on_primary_container: 0x643f00,
            secondary_container: 0xfbdab5,
            on_secondary_container: 0x4f3a1f,
            ..LIGHT
        },
        dark: Scheme {
            surface: 0x241c14,
            container: 0x19120a,
            high: 0x31291f,
            on_surface: 0xf2e3d5,
            on_surface_variant: 0xd1beab,
            outline: 0x9f8e7c,
            outline_variant: 0x514536,
            primary: 0xffb95a,
            on_primary: 0x462a00,
            primary_container: 0x643f00,
            on_primary_container: 0xffddb6,
            secondary_container: 0x564125,
            on_secondary_container: 0xfeddb7,
            ..DARK
        },
    },
    // Primary HCT hue 357, chroma 56.
    Palette {
        name: "Rose",
        light: Scheme {
            surface: 0xfffbff,
            container: 0xfce9ed,
            high: 0xf6e4e8,
            on_surface: 0x22191c,
            on_surface_variant: 0x534247,
            outline: 0x806d73,
            outline_variant: 0xd5bec4,
            primary: 0x993462,
            on_primary: 0xffffff,
            primary_container: 0xffd9e4,
            on_primary_container: 0x81204f,
            secondary_container: 0xffd5e1,
            on_secondary_container: 0x523540,
            ..LIGHT
        },
        dark: Scheme {
            surface: 0x251b1e,
            container: 0x1a1114,
            high: 0x32272a,
            on_surface: 0xf3e1e5,
            on_surface_variant: 0xd2bbc1,
            outline: 0xa08b91,
            outline_variant: 0x534247,
            primary: 0xffb0cc,
            on_primary: 0x630338,
            primary_container: 0x81204f,
            on_primary_container: 0xffd9e4,
            secondary_container: 0x5a3c46,
            on_secondary_container: 0xffd9e4,
            ..DARK
        },
    },
];
