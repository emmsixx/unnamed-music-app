//! Window measurements shared by the shell, the lists and the player, plus
//! the one way to draw a cover.
use super::*;

/// Space around the content pane and the player.
pub(super) const EDGE: f32 = 12.;
/// Padding inside the content pane.
pub(super) const MARGIN: f32 = 24.;
pub(super) const PLAYER_HEIGHT: f32 = 120.;
pub(super) const CLOCK_WIDTH: f32 = 44.;
const COLUMN_GAP: f32 = 16.;
const MIN_COVER: f32 = 160.;

/// An album tile's hover container extends this far past its cover.
pub(super) const TILE_PAD: f32 = COLUMN_GAP / 2.;
/// Space above the title, title line, artist line.
pub(super) const ALBUM_CAPTION: f32 = 8. + 20. + 20.;
/// The item and the gap of its segmented list.
pub(super) const SONG_HEIGHT: f32 = 62. + SEGMENT_GAP;
pub(super) const ALBUM_SONG_HEIGHT: f32 = 54. + SEGMENT_GAP;
pub(super) const SONG_TIME: f32 = 48.;
/// Keep the scrollbar clear of trailing row actions.
pub(super) const SCROLL_GUTTER: f32 = 14.;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    /// The rail shows labels beside its icons.
    pub expanded: bool,
    pub rail: f32,
    pub content: f32,
    /// What `content` will be once the rail is at rest. Decisions between two
    /// arrangements use this one, so nothing flips back and forth on the way.
    target: f32,
    pub columns: usize,
    pub sleeve: f32,
    /// Room between the top and the bottom of the content pane.
    pub height: f32,
}

impl Layout {
    /// `expanded` is the listener's choice. Without one, a large window
    /// opens with the expanded rail.
    pub fn new(window: Size<Pixels>, expanded: Option<bool>) -> Self {
        let (width, height) = (f32::from(window.width), f32::from(window.height));
        let expanded = expanded.unwrap_or(width >= 1200.);
        let rail = if expanded { EXPANDED } else { COLLAPSED };
        Self::within(width - rail - EDGE, height, expanded, rail)
    }

    /// Before sign-in there is no rail.
    pub fn without_rail(window: Size<Pixels>) -> Self {
        let (width, height) = (f32::from(window.width), f32::from(window.height));
        Self::within(width - 2. * EDGE, height, false, 0.)
    }

    fn within(pane: f32, height: f32, expanded: bool, rail: f32) -> Self {
        let content = (pane - 2. * MARGIN).max(1.);
        let columns = ((content + COLUMN_GAP) / (MIN_COVER + COLUMN_GAP))
            .floor()
            .max(1.) as usize;
        Self {
            expanded,
            rail,
            content,
            target: content,
            columns,
            sleeve: sleeve(content, columns),
            height: height - PLAYER_HEIGHT - 3. * EDGE,
        }
    }

    /// The same arrangement in the room a moving rail leaves it.
    pub fn with_rail(self, rail: f32) -> Self {
        let content = (self.target + self.rail - rail).max(1.);
        Self {
            rail,
            content,
            sleeve: sleeve(content, self.columns),
            ..self
        }
    }

    /// Room for a collection's cover beside its songs.
    pub fn two_pane(self) -> bool {
        self.target >= 860.
    }

    /// Width of the cover pane in the two-pane form.
    pub fn supporting_pane(self) -> f32 {
        (self.target * 0.3).clamp(264., 340.)
    }

    /// Width of the songs beside or below a collection's cover.
    pub fn album_column(self, two_pane: bool) -> Option<f32> {
        let width = if two_pane {
            self.target - self.supporting_pane() - MARGIN
        } else {
            self.target
        };
        (width >= 720.).then(|| (width * 0.26).min(340.))
    }
}

fn sleeve(content: f32, columns: usize) -> f32 {
    (content - (columns - 1) as f32 * COLUMN_GAP) / columns as f32
}

pub(super) struct PlayerLayout {
    pub side: f32,
    pub padding: f32,
    pub gap: f32,
    pub center: f32,
    pub seek: f32,
    pub narrow: bool,
}

impl PlayerLayout {
    pub fn new(width: f32) -> Self {
        let narrow = width < 1000.;
        let bar = width - 2. * EDGE;
        let side = (bar * 0.23).clamp(196., 300.);
        let (padding, gap) = if narrow { (16., 16.) } else { (24., 24.) };
        let center = (bar - 2. * (padding + side + gap)).min(680.);
        Self {
            side,
            padding,
            gap,
            center,
            seek: (center - 2. * (CLOCK_WIDTH + 8.)).max(1.),
            narrow,
        }
    }
}

/// A cover, or a quiet shape where the library has none. One that has just
/// been decoded fades in.
pub(super) fn cover(file: Option<&str>, width: f32, radius: f32, cx: &App) -> Div {
    let s = cx.scheme();
    let (container, shape, ink) = (
        s.surface_container_highest,
        s.secondary_container,
        s.on_secondary_container,
    );
    let missing = move || {
        row()
            .relative()
            .size_full()
            .justify_center()
            .when(width >= 96., |el| {
                let side = width * 0.62;
                el.child(
                    div()
                        .absolute()
                        .top(px((width - side) / 2.))
                        .left(px((width - side) / 2.))
                        .child(Shape::Cookie9.el(side, shape)),
                )
            })
            .child(Symbol::Note.el((width * 0.24).max(22.)).text_color(ink))
    };
    row()
        .relative()
        .size(px(width))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(container)
        .child(match file {
            Some(path) => artwork::Covers::image(path, cx)
                .size_full()
                .rounded(px(radius))
                .with_fallback(move || missing().into_any_element())
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => missing().into_any_element(),
        })
}

/// The app's mark and name.
pub(super) fn brand(ink: Hsla) -> Div {
    row()
        .gap_3()
        .text_color(ink)
        .child(
            svg()
                .path("music/mark.svg")
                .size(px(32.))
                .flex_shrink_0()
                .text_color(ink),
        )
        .child(
            div()
                .type_style(Type::TitleLarge)
                .whitespace_nowrap()
                .child("Unnamed Music"),
        )
}

#[cfg(test)]
mod tests {
    use super::{Layout, PLAYER_HEIGHT, PlayerLayout};
    use gpui::{px, size};

    fn at(width: f32) -> Layout {
        Layout::new(size(px(width), px(800.)), None)
    }

    #[test]
    fn album_grid_fits_the_viewport_without_shrinking_the_last_cover() {
        for width in 850..=3840 {
            for expanded in [None, Some(false), Some(true)] {
                let layout = Layout::new(size(px(width as f32), px(800.)), expanded);
                let count = layout.columns as f32;
                let used = count * layout.sleeve + (count - 1.) * super::COLUMN_GAP;
                assert!(layout.sleeve >= super::MIN_COVER, "small cover at {width}");
                assert!((used - layout.content).abs() < 0.01, "bad fit at {width}");
            }
        }
        assert_eq!(at(850.).columns, 4);
        assert_eq!(at(1190.).columns, 5);
        assert_eq!(at(1440.).columns, 6);
    }

    #[test]
    fn a_moving_rail_stretches_the_covers_without_moving_them_to_other_rows() {
        let window = size(px(1190.), px(800.));
        let open = Layout::new(window, Some(true));
        let closed = Layout::new(window, Some(false));
        assert_eq!(open.with_rail(open.rail).sleeve, open.sleeve);
        for rail in [96., 130., 180., 222.] {
            let layout = open.with_rail(rail);
            let count = layout.columns as f32;
            let used = count * layout.sleeve + (count - 1.) * super::COLUMN_GAP;
            assert_eq!(layout.columns, open.columns);
            assert!((used - layout.content).abs() < 0.01);
            assert!((layout.content + rail - closed.content - closed.rail).abs() < 0.01);
            assert_eq!(layout.two_pane(), open.two_pane());
        }
    }

    #[test]
    fn a_large_window_opens_the_rail_until_the_listener_decides() {
        assert!(!at(1190.).expanded && at(1200.).expanded);
        let small = size(px(850.), px(640.));
        assert!(Layout::new(small, Some(true)).expanded);
        assert!(!at(850.).two_pane() && at(1190.).two_pane());
        assert!(Layout::new(small, None).height > 640. - PLAYER_HEIGHT - 40.);
    }

    #[test]
    fn the_transport_keeps_its_room_in_the_smallest_window() {
        // Five buttons with their gaps.
        assert!(PlayerLayout::new(850.).center >= 280.);
        assert!(PlayerLayout::new(850.).seek >= 200.);
    }
}
