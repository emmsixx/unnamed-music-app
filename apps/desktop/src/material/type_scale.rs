//! The M3 type scale in Google Sans Flex. GPUI has no letter spacing, so the
//! scale's tracking is left to each optical size of the font.
use gpui::{App, FontFeatures, FontWeight, Styled, px};
use std::{borrow::Cow, sync::Arc};

pub const TEXT: &str = "Google Sans Flex";
/// Cut at the 32pt optical size with fully rounded terminals.
const HEADLINE: &str = "Google Sans Flex 32pt";

pub(super) fn install(cx: &mut App) {
    let faces: [&'static [u8]; 4] = [
        include_bytes!("../../assets/fonts/text-regular.ttf"),
        include_bytes!("../../assets/fonts/text-medium.ttf"),
        include_bytes!("../../assets/fonts/text-bold.ttf"),
        include_bytes!("../../assets/fonts/headline-medium.ttf"),
    ];
    // Text still renders in the system face if a platform rejects one.
    let _ = cx
        .text_system()
        .add_fonts(faces.map(Cow::Borrowed).to_vec());
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Type {
    DisplaySmall,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

impl Type {
    /// Size, line height and weight.
    fn metrics(self) -> (f32, f32, FontWeight) {
        const REGULAR: FontWeight = FontWeight::NORMAL;
        const MEDIUM: FontWeight = FontWeight::MEDIUM;
        match self {
            Self::DisplaySmall => (36., 44., MEDIUM),
            Self::HeadlineMedium => (28., 36., MEDIUM),
            Self::HeadlineSmall => (24., 32., MEDIUM),
            Self::TitleLarge => (22., 28., MEDIUM),
            Self::TitleMedium => (16., 24., MEDIUM),
            Self::TitleSmall => (14., 20., MEDIUM),
            Self::BodyLarge => (16., 24., REGULAR),
            Self::BodyMedium => (14., 20., REGULAR),
            Self::BodySmall => (12., 16., REGULAR),
            Self::LabelLarge => (14., 20., MEDIUM),
            Self::LabelMedium => (12., 16., MEDIUM),
            Self::LabelSmall => (11., 16., MEDIUM),
        }
    }
}

pub trait TypeScale: Styled + Sized {
    fn type_style(self, style: Type) -> Self {
        let (size, line, weight) = style.metrics();
        let headline = size >= 22.;
        self.font_family(if headline { HEADLINE } else { TEXT })
            .text_size(px(size))
            .line_height(px(line))
            .font_weight(weight)
    }

    /// The emphasized styles use the next heavier face.
    fn emphasized(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }

    /// Equal digit widths keep a running clock and a column of times still.
    fn tabular(self) -> Self {
        self.font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
    }
}

impl<T: Styled> TypeScale for T {}
