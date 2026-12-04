//! An element over the whole roll that places one child (the lanes' bar) at a height worked out from the roll's own
//! height in the same frame. Placed from the last frame's height the bar lagged a frame whenever the lanes depend on
//! the height (a short roll squeezes them), so dragging the Detail View's edge made it wobble over the notes.
use gpui::{
    point, size, AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId,
    Pixels, Position, Style, Window, px, relative,
};

pub struct PinAt {
    child: AnyElement,
    h: f32,
    top: Box<dyn Fn(f32) -> f32>,
    shown: bool,
}

/// `child`, `h` px tall and the roll's width, with its top at `top(roll height)`; a top of NaN leaves it out this frame
/// (the lane corner's field while the lanes are closed or too short for it).
pub fn pin_at(child: impl IntoElement, h: f32, top: impl Fn(f32) -> f32 + 'static) -> PinAt {
    PinAt { child: child.into_any_element(), h, top: Box::new(top), shown: false }
}

impl Element for PinAt {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.position = Position::Absolute;
        // over the whole roll from its top left (left to auto it lands after the canvas, off the roll)
        style.inset.top = relative(0.).into();
        style.inset.left = relative(0.).into();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, b: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let top = (self.top)(f32::from(b.size.height));
        self.shown = !top.is_nan();
        if !self.shown { return; }
        let space = size(AvailableSpace::Definite(b.size.width), AvailableSpace::Definite(px(self.h)));
        self.child.prepaint_as_root(point(b.origin.x, b.origin.y + px(top)), space, window, cx);
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        if self.shown { self.child.paint(window, cx); }
    }
}
