//! A popup that grows out of the control that opened it, and goes back.
use super::motion::{DEFAULT, FADE, QUICK, channel, fade, lerp, stand};
use gpui::{prelude::*, *};
use gpui_base::motion::transition;
use std::{cell::Cell, rc::Rc};

/// What a closing popup needs to know about the open one.
pub type Place = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The size of the control, and the gap between it and the popup above.
#[derive(Clone, Copy)]
pub struct Origin {
    pub size: Size<f32>,
    pub gap: f32,
}

/// How far open the popup is, and how opaque. It leaves faster than it came.
pub fn unfolding(id: &'static str, open: bool, window: &mut Window, cx: &mut App) -> (f32, f32) {
    let id = ElementId::from(id);
    let key = |name| channel(&id, name);
    let (rise, over) = if open {
        let curve = gpui_base::motion::Transition::new(std::time::Duration::from_millis(480));
        (curve.ease(|t| DEFAULT.at(t * 0.48)), FADE)
    } else {
        (
            gpui_base::motion::Transition::new(FADE).ease(super::motion::soft),
            QUICK,
        )
    };
    let grown = transition(key("grown"), f32::from(open), rise, window, cx);
    let shown = fade(key("shown"), open, over, window, cx);
    (stand(grown, cx), shown)
}

pub struct Unfold {
    child: AnyElement,
    grown: f32,
    shown: f32,
    origin: Origin,
    color: Hsla,
    radius: f32,
    place: Place,
}

/// `content` has no background of its own, as it stays still while the
/// surface around it grows.
pub fn unfold(
    content: Stateful<Div>,
    (grown, shown): (f32, f32),
    origin: Origin,
    (color, radius): (Hsla, f32),
    place: &Place,
) -> Unfold {
    // The surface leads and what is on it follows.
    let ink = shown * ((grown - 0.35) / 0.5).clamp(0., 1.);
    Unfold {
        child: content.opacity(ink).into_any_element(),
        grown,
        shown,
        origin,
        color,
        radius,
        place: place.clone(),
    }
}

/// Keeps a closing popup where it was, out of reach of the pointer.
pub fn leaving(popup: Unfold, place: &Place) -> impl IntoElement {
    let place = place.get();
    canvas(
        move |_, window, cx| {
            let Some(bounds) = place else { return };
            let mut popup = div()
                .relative()
                .child(popup)
                .child(div().absolute().inset_0().occlude())
                .into_any_element();
            popup.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
            window.defer_draw(popup, bounds.origin, 1, None);
        },
        |_, _, _, _| (),
    )
    .absolute()
}

fn surface(rest: Bounds<Pixels>, origin: Origin, grown: f32) -> Bounds<Pixels> {
    let start = Bounds::new(
        point(
            rest.center().x - px(origin.size.width / 2.),
            rest.bottom() + px(origin.gap),
        ),
        origin.size.map(px),
    );
    let at = |a: Pixels, b: Pixels| px(lerp(a.into(), b.into(), grown));
    Bounds::from_corners(
        point(at(start.left(), rest.left()), at(start.top(), rest.top())),
        point(
            at(start.right(), rest.right()),
            at(start.bottom(), rest.bottom()),
        ),
    )
}

impl Element for Unfold {
    type RequestLayoutState = ();
    type PrepaintState = Option<ContentMask<Pixels>>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.place.set(Some(bounds));
        let mask = (self.grown < 1.).then(|| ContentMask {
            bounds: surface(bounds, self.origin, self.grown),
        });
        window.with_content_mask(mask, |window| self.child.prepaint(window, cx));
        mask
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        mask: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let area = surface(bounds, self.origin, self.grown);
        let start = self.origin.size.height / 2.;
        let corners = Corners::all(px(lerp(start, self.radius, self.grown).max(0.)));
        // GPUI fades a surface and its shadow separately, so the shadow waits
        // until the surface covers it.
        let shadow = BoxShadow {
            color: black().opacity(0.24 * self.shown.powi(3)),
            offset: point(px(0.), px(4.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
            inset: false,
        };
        window.paint_drop_shadows(area, corners, &[shadow]);
        window.paint_quad(fill(area, self.color.opacity(self.shown)).corner_radii(corners));
        window.with_content_mask(*mask, |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::{Origin, surface};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn a_popup_starts_on_its_button_and_ends_at_rest() {
        let rest = Bounds::new(point(px(700.), px(400.)), size(px(320.), px(180.)));
        let origin = Origin {
            size: size(84., 32.),
            gap: 52.,
        };
        let button = surface(rest, origin, 0.);
        assert_eq!(button.origin, point(px(818.), px(632.)));
        assert_eq!(button.size, size(px(84.), px(32.)));
        assert_eq!(surface(rest, origin, 1.), rest);
    }
}
