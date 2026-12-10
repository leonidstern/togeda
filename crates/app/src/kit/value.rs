//! A value readout (roll pick 2, the card system's C2/C3/C5): a dim label and the value in white tabular digits in a
//! near-black box, never blue; and the one rule for values that are typed, dragged and stepped (`types_on`,
//! `ValueDrag`).
use super::theme;
use gpui::{div, prelude::*, px, Div, SharedString};

/// "Velocity" over nothing, "96" in its box: one line, the label in FG_3, the value in FG on WELL.
pub fn value_row(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS))
        .child(div().text_color(theme::c(theme::FG_3)).child(label.into()))
        .child(value_box(value))
}

/// The value's box alone: WELL, 1 px corners, white words, as tall as the small controls.
pub fn value_box(value: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.)).rounded(px(theme::R1))
        .bg(theme::c(theme::WELL)).text_color(theme::c(theme::FG)).text_size(px(theme::T_XS)).child(value.into())
}

/// Values are typed on double-click only (Leo 2026-12-04, "typing into a value starts only on double-click"): a single
/// click or a drag on a value does what it did (a drag changes it, a click selects or does nothing), never opens a
/// field. Every value that can be typed asks here, so the rule lives in one place: the toolbar's displays, track
/// headers' and Session View strips' boxes, the info bar's selected time, Min and Max in the MIDI Mapping Browser, and
/// every number field (`TextField::digits`: Clip View, the piano roll, sheets), which a single click leaves alone.
pub fn types_on(click_count: usize) -> bool { click_count >= 2 }

/// `types_on` for a finished click: a double-click types, and so do Space or Return on a value tabbed to.
pub fn types_on_click(ev: &gpui::ClickEvent) -> bool { ev.is_keyboard() || types_on(ev.click_count()) }

/// What a press on a value does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValuePress {
    /// Option-click: back to its default (0 dB, center, the plug-in's own). Only Option resets.
    Reset,
    /// A double-click: its value in a field, selected, to type a new one.
    Type,
    /// Anything else: held (a drag changes it, a click selects or does nothing).
    Hold,
}

impl ValuePress {
    /// The press from whether it was a second click (`types_on`) and whether Option was held.
    pub fn of(double: bool, alt: bool) -> ValuePress {
        if alt { ValuePress::Reset } else if double { ValuePress::Type } else { ValuePress::Hold }
    }
}

/// The press from its click count and Option.
pub fn value_press(click_count: usize, alt: bool) -> ValuePress { ValuePress::of(types_on(click_count), alt) }

/// Values drag as in Live (Leo 2026-12-05, "recs" on the number drag options 1-5): a press on a value and a drag up
/// makes it more, down less, Shift for fine (`editor_core::value_drag` has the steps); the scroll wheel never changes
/// one. The pointer hides from the first move and comes back where the press was when it lets go. A double-click still
/// types (`types_on`) and Option-click still resets (`value_press`). A single click picks the value: an accent ring,
/// and ↑/↓ step it until Esc, a click elsewhere or the focus going (`ValuePick`). Every value that drags keeps its
/// press in one of these: the toolbar's tempo, signature, position and loop fields, Clip View's and the sheets'
/// number fields; the header's volume and pan boxes and the roll's fields scrub the same way with their own steps.
#[derive(Clone, Debug, Default)]
pub struct ValueDrag {
    /// Where the press was.
    pub x0: f32,
    pub y0: f32,
    /// It has moved past a click (3 points any way).
    pub moved: bool,
    hidden: bool,
    /// Who hides the pointer (`release_pointer_of`): its view's entity id.
    owner: u64,
}

impl ValueDrag {
    /// A press at (`x`, `y`), in any one frame the moves come in.
    pub fn press(x: f32, y: f32) -> ValueDrag { mark_pointer(); ValueDrag { x0: x, y0: y, moved: false, hidden: false, owner: 0 } }
    /// The same, for the view `owner` (its entity id), so tearing that view down shows the pointer only if it hid it.
    pub fn press_by(owner: u64, x: f32, y: f32) -> ValueDrag { ValueDrag { owner, ..Self::press(x, y) } }
    /// Points up from the press (negative down) once it is a drag; None while it is still a click. The first move
    /// past a click hides the pointer.
    pub fn up(&mut self, x: f32, y: f32) -> Option<f32> {
        if !self.moved && (x - self.x0).abs() < 3.0 && (y - self.y0).abs() < 3.0 { return None; }
        self.moved = true;
        if !self.hidden { self.hidden = true; pointer_hide(self.owner); }
        Some(self.y0 - y)
    }
    /// It let go: the pointer shows again where the press was.
    pub fn end(&mut self) {
        if std::mem::take(&mut self.hidden) { pointer_show(); }
    }
}

gpui::actions!(togeda_value, [PickUp, PickDown, PickUpBig, PickDownBig, PickDone]);

/// The keys of a picked value (a single click on it, `ValueDrag`'s rule): ↑/↓ step it, Shift a bigger step, Esc gives
/// the arrows back. Deeper than the timeline's own (its ↑/↓ pick tracks), so they win while a value is picked.
pub fn bind_keys(cx: &mut gpui::App) {
    use gpui::KeyBinding;
    cx.bind_keys([
        KeyBinding::new("up", PickUp, Some("ValuePick")),
        KeyBinding::new("down", PickDown, Some("ValuePick")),
        KeyBinding::new("shift-up", PickUpBig, Some("ValuePick")),
        KeyBinding::new("shift-down", PickDownBig, Some("ValuePick")),
        KeyBinding::new("escape", PickDone, Some("ValuePick")),
    ]);
}

/// While a value is held, the pointer anywhere in the window drags it (a move over another view still counts) and a
/// let-go anywhere ends it: `moved(x, y, shift)` on each move with the button down (no one else gets the move),
/// `up()` once. Paints nothing.
pub fn follow(
    moved: impl Fn(f32, f32, bool, &mut gpui::Window, &mut gpui::App) + 'static,
    up: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::AnyElement {
    let moved = std::rc::Rc::new(moved);
    let up = std::rc::Rc::new(up);
    gpui::canvas(|_, _, _| (), move |_, _, window, _| {
        let m = moved.clone();
        window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, cx| {
            if phase != gpui::DispatchPhase::Capture || ev.pressed_button != Some(gpui::MouseButton::Left) { return; }
            m(f32::from(ev.position.x), f32::from(ev.position.y), ev.modifiers.shift, window, cx);
            // The move is the value's: nothing under the pointer takes it too (a title bar would move the window).
            cx.stop_propagation();
        });
        let u = up.clone();
        window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, window, cx| {
            if phase != gpui::DispatchPhase::Capture || ev.button != gpui::MouseButton::Left { return; }
            u(window, cx);
        });
    }).absolute().size_0().into_any_element()
}

/// The person's real pointer may be hidden and moved: only the app says so at start (never shots or tests, which run
/// on the same Mac).
static REAL_POINTER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn use_real_pointer() { REAL_POINTER.store(true, std::sync::atomic::Ordering::Relaxed); }
thread_local! {
    /// Which view's value drag holds the pointer hidden, if one does (what tests and shots check, the real one
    /// untouched): its entity id, 0 when it didn't say.
    static HIDDEN: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}
/// Whether a value drag has the pointer hidden now.
pub fn pointer_hidden() -> bool { HIDDEN.with(|h| h.get()).is_some() }
/// The view `owner` is going away (closed, its window shut): the pointer comes back only if that view hid it
/// (CodeRabbit on #737), not when another's drag holds it.
pub fn release_pointer_of(owner: u64) { if HIDDEN.with(|h| h.get()) == Some(owner) { pointer_show(); } }
/// A press that may become a drag: the pointer comes back exactly here when it ends.
pub fn mark_pointer() {
    #[cfg(feature = "native")]
    if REAL_POINTER.load(std::sync::atomic::Ordering::Relaxed) && !pointer_hidden() { macshell::mac::pointer_mark(); }
}
/// A scrub that keeps its own press (the header's volume and pan boxes, the roll's field names): `true` once it is a
/// drag hides the pointer, `false` as it ends shows it again where the press was. Either again does nothing.
pub fn scrub_pointer(on: bool) { scrub_pointer_by(0, on) }
/// The same, for the view `owner` (its entity id).
pub fn scrub_pointer_by(owner: u64, on: bool) {
    if on && !pointer_hidden() { pointer_hide(owner) } else if !on && pointer_hidden() { pointer_show() }
}
fn pointer_hide(owner: u64) {
    HIDDEN.with(|h| h.set(Some(owner)));
    #[cfg(feature = "native")]
    if REAL_POINTER.load(std::sync::atomic::Ordering::Relaxed) { macshell::mac::pointer_hide(); }
}
fn pointer_show() {
    HIDDEN.with(|h| h.set(None));
    #[cfg(feature = "native")]
    if REAL_POINTER.load(std::sync::atomic::Ordering::Relaxed) { macshell::mac::pointer_show(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tearing_down_a_view_shows_the_pointer_only_if_it_hid_it() {
        scrub_pointer_by(7, true);
        release_pointer_of(8);
        assert!(pointer_hidden(), "another view's teardown leaves a drag's hidden pointer alone");
        release_pointer_of(7);
        assert!(!pointer_hidden(), "its own teardown shows it");
    }

    #[test]
    fn a_single_click_never_types_a_double_click_does() {
        assert!(!types_on(0));
        assert!(!types_on(1));
        assert!(types_on(2));
        assert!(types_on(3));
    }

    #[test]
    fn only_option_resets_and_a_double_click_types() {
        assert_eq!(value_press(1, false), ValuePress::Hold);
        assert_eq!(value_press(2, false), ValuePress::Type);
        assert_eq!(value_press(1, true), ValuePress::Reset);
        assert_eq!(value_press(2, true), ValuePress::Reset);
    }
}
