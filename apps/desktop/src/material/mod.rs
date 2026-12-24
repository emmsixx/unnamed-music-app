//! The app's Material 3 layer: roles, type, symbols, shapes, motion and the
//! components built from them. Screens never use a raw colour or duration.
mod button;
mod color;
mod motion;
mod rail;
mod shapes;
mod slider;
mod surfaces;
mod symbols;
mod type_scale;

pub use button::{Button, Colors, Emphasis, Scale, connected, group_widths};
pub use color::{HOVER, Palette, Scheme, Tones, follow_appearance, layer};
pub use motion::{default_spatial, slow_effects};
pub use rail::RailItem;
pub use shapes::{Shape, loading};
pub use slider::{END_PAD, Look, slider};
pub use surfaces::*;
pub use symbols::{DesktopAssets, Symbol};
pub use type_scale::{Type, TypeScale};

pub fn install(cx: &mut gpui::App) {
    type_scale::install(cx);
    let appearance = cx.window_appearance();
    follow_appearance(appearance, cx);
}
