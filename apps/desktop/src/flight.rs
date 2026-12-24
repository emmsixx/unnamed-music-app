//! The cover of an album or a playlist travels between the row or tile it was
//! opened from and its own page.
use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// By then the spring has carried the cover to within a pixel of its place.
const ARRIVAL: f32 = 0.6;

pub(super) fn album(id: &str) -> SharedString {
    format!("album:{id}").into()
}

pub(super) fn playlist(id: &str) -> SharedString {
    format!("playlist:{id}").into()
}

#[derive(Default)]
struct Stage {
    /// Covers of the frame on screen, then of the one being drawn.
    last: HashMap<SharedString, Perched>,
    seen: HashMap<SharedString, Perched>,
    flight: Option<Flight>,
    /// The page being built is on its way out.
    behind: bool,
}

#[derive(Clone, Copy)]
struct Perched {
    bounds: Bounds<Pixels>,
    radius: f32,
}

struct Flight {
    key: SharedString,
    from: Perched,
    since: Moment,
}

#[derive(Clone, Default)]
pub(super) struct Flights(Rc<RefCell<Stage>>);

impl Flights {
    /// Called once per frame, before any page is built.
    pub fn begin_frame(&self) {
        let stage = &mut *self.0.borrow_mut();
        stage.last = std::mem::take(&mut stage.seen);
    }

    /// Sends a cover off from where it was last drawn. Without such a place,
    /// or with reduced motion, there is nothing to carry over.
    pub fn depart(&self, key: SharedString, cx: &App) -> bool {
        if cx.reduce_motion() {
            self.land();
            return false;
        }
        self.send(key, Moment::now(cx))
    }

    fn send(&self, key: SharedString, since: Moment) -> bool {
        let stage = &mut *self.0.borrow_mut();
        let from = stage.last.get(&key).copied();
        stage.flight = from.map(|from| Flight { key, from, since });
        stage.flight.is_some()
    }

    pub fn land(&self) {
        self.0.borrow_mut().flight = None;
    }

    /// The opacity of anything that sits on top of a cover. It waits for the
    /// cover to arrive.
    pub fn landed(&self, key: &SharedString, cx: &App) -> f32 {
        let stage = self.0.borrow();
        let flight = stage.flight.as_ref().filter(|flight| flight.key == *key);
        flight.map_or(1., |flight| flight.since.fade(ARRIVAL, cx))
    }

    /// Whether what is being laid out belongs to the page that is leaving. It
    /// neither asks for artwork nor receives a cover.
    pub fn behind(&self) -> bool {
        self.0.borrow().behind
    }

    /// Builds a page that is on its way out.
    pub fn while_behind<R>(&self, build: impl FnOnce() -> R) -> R {
        self.0.borrow_mut().behind = true;
        let result = build();
        self.0.borrow_mut().behind = false;
        result
    }

    /// Fades the last page out behind the next one, out of reach.
    pub fn backstage(&self, page: impl IntoElement, shown: f32) -> Backstage {
        let page = div()
            .absolute()
            .inset_0()
            .opacity(shown)
            .child(page)
            .child(div().absolute().inset_0().occlude());
        Backstage {
            page: page.into_any_element(),
            flights: self.clone(),
        }
    }

    /// Marks where a cover is, and where it lands. `cover` is what is drawn
    /// here at rest.
    pub fn perch(
        &self,
        key: SharedString,
        file: Option<String>,
        radius: f32,
        cover: impl IntoElement,
    ) -> Perch {
        Perch {
            key,
            file,
            radius,
            cover: cover.into_any_element(),
            flights: self.clone(),
        }
    }
}

pub(super) struct Perch {
    key: SharedString,
    file: Option<String>,
    radius: f32,
    cover: AnyElement,
    flights: Flights,
}

impl Element for Perch {
    type RequestLayoutState = ();
    /// Whether the cover is somewhere else right now.
    type PrepaintState = bool;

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
        (self.cover.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        self.cover.prepaint(window, cx);
        let here = Perched {
            bounds,
            radius: self.radius,
        };
        let mask = window.content_mask();
        let mut stage = self.flights.0.borrow_mut();
        if stage.behind {
            // The one cover that left ahead of its page.
            return stage
                .flight
                .as_ref()
                .is_some_and(|flight| flight.key == self.key);
        }
        // The first of two rows for the same album keeps the cover.
        if bounds.intersects(&mask.bounds) && !stage.seen.contains_key(&self.key) {
            stage.seen.insert(self.key.clone(), here);
        } else {
            return false;
        }
        let Some(flight) = stage
            .flight
            .as_ref()
            .filter(|flight| flight.key == self.key && flight.since.fade(ARRIVAL, cx) == 0.)
        else {
            return false;
        };
        let at = between(flight.from, here, flight.since.travel(0., SLOW, cx));
        drop(stage);
        let side = f32::from(at.bounds.size.width);
        let mut cover = cover(self.file.as_deref(), side, at.radius, cx).into_any_element();
        cover.layout_as_root(at.bounds.size.map(AvailableSpace::Definite), window, cx);
        let pane = pane(window);
        window.defer_draw(
            cover,
            at.bounds.origin,
            0,
            Some(ContentMask { bounds: pane }),
        );
        true
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        away: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !*away {
            self.cover.paint(window, cx);
        }
    }
}

pub(super) struct Backstage {
    page: AnyElement,
    flights: Flights,
}

impl Element for Backstage {
    type RequestLayoutState = ();
    type PrepaintState = ();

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
        (
            self.flights
                .while_behind(|| self.page.request_layout(window, cx)),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.flights.while_behind(|| {
            self.page.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.flights.while_behind(|| self.page.paint(window, cx));
    }
}

/// The player stays in front of a cover that comes from the lower edge.
fn pane(window: &Window) -> Bounds<Pixels> {
    let size = window.viewport_size();
    let bottom = size.height - px(PLAYER_HEIGHT + 2. * EDGE);
    Bounds::from_corners(point(px(0.), px(EDGE)), point(size.width, bottom))
}

fn between(from: Perched, to: Perched, t: f32) -> Perched {
    let at = |a: Pixels, b: Pixels| px(lerp(a.into(), b.into(), t));
    let (a, b) = (from.bounds, to.bounds);
    Perched {
        bounds: Bounds::new(
            point(at(a.left(), b.left()), at(a.top(), b.top())),
            size(
                at(a.size.width, b.size.width),
                at(a.size.height, b.size.height),
            ),
        ),
        radius: lerp(from.radius, to.radius, t),
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Flights, Moment, Perched, SharedString, between, point, px, size};

    fn at(x: f32, side: f32, radius: f32) -> Perched {
        Perched {
            bounds: Bounds::new(point(px(x), px(100.)), size(px(side), px(side))),
            radius,
        }
    }

    #[test]
    fn a_cover_leaves_from_its_tile_and_lands_on_its_page() {
        let (tile, page) = (at(600., 180., 16.), at(140., 330., 28.));
        assert_eq!(between(tile, page, 0.).bounds, tile.bounds);
        assert_eq!(between(tile, page, 1.).bounds, page.bounds);
        let half = between(tile, page, 0.5);
        assert_eq!(half.bounds.size.width, half.bounds.size.height);
        assert_eq!((half.bounds.left(), half.radius), (px(370.), 22.));
    }

    #[test]
    fn only_a_cover_that_was_on_screen_can_fly() {
        let flights = Flights::default();
        let key = SharedString::from("album:a");
        flights
            .0
            .borrow_mut()
            .seen
            .insert(key.clone(), at(0., 180., 16.));
        flights.begin_frame();
        assert!(!flights.send("album:b".into(), Moment::default()));
        assert!(flights.0.borrow().flight.is_none());
        assert!(flights.send(key.clone(), Moment::default()));
        // The next frame starts without the page it left.
        flights.begin_frame();
        assert!(!flights.send(key, Moment::default()));
    }
}
