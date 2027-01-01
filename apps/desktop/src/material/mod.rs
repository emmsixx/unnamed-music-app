//! The app's Material 3 layer: roles, type, symbols, shapes, motion and the
//! components built from them. Screens never use a raw color or duration.
mod button;
mod choices;
mod color;
mod glide;
mod motion;
mod rail;
mod shapes;
mod slider;
mod surfaces;
mod swatches;
mod symbols;
mod touch;
mod type_scale;
mod unfold;

pub use button::{Button, Colors, Emphasis, Scale, connected, focus_ring, group_widths};
pub use choices::{radio_rows, switch};
pub use color::{Accent, Palette, Scheme, Tones, follow_appearance, layer, mix, set_accent};
pub use glide::glide;
pub use motion::{
    DEFAULT, FADE, Moment, Reveal, SLOW, channel, default_spatial, fade, fading, lerp, reveal,
    slow_effects, stand,
};
pub use rail::{COLLAPSED, EXPANDED, RailItem};
pub use shapes::{Shape, loading};
pub use slider::{Bubble, END_PAD, Look, slider};
pub use surfaces::*;
pub use swatches::swatches;
pub use symbols::{DesktopAssets, Symbol};
pub use touch::state_layer;
pub use type_scale::{Type, TypeScale};
pub use unfold::{Origin, Place, leaving, unfold, unfolding};

pub fn install(
    accent: Accent,
    appearance: impl Into<gpui_component::ThemeMode>,
    cx: &mut gpui::App,
) {
    type_scale::install(cx);
    color::install(accent, appearance, cx);
}
