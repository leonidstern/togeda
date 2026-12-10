//! Togeda's own controls for the GPUI editor (web/src/ui/kit.tsx in GPUI). Square and compact like Live: 2 px corners
//! on controls, 1 px on small parts, Regular and Medium only, full-text labels (nothing depends on hover), no native
//! controls. Owners: this kit (panels thread); knob.rs, meter.rs and toggle.rs (M/S boxes) belong to the mixer thread.
pub mod access;
pub mod button;
pub mod check;
pub mod field;
pub mod focus;
pub mod glyph;
pub mod hot;
pub mod line;
/// The debossed lines by their older name.
pub mod icon;
pub mod menu;
pub mod row;
pub mod scroll;
pub mod seg;
pub mod select;
pub mod sheet;
pub mod states;
pub mod fader;
pub mod theme;
pub mod theme_derive;
pub mod theme_live;
pub mod value;
pub mod wait;

pub use button::{Push, Tone, Tool};
pub use check::{Checkbox, Radio};
pub use field::{Breaks, FieldEvent, PastedLines, TextField};
pub use menu::{Menu, MenuItem};
pub use row::{GroupRow, ListRow};
pub use scroll::ScrollBar;
pub use seg::Seg;
pub use select::Select;
pub use theme::{c, ca, Col, Tok};
pub use value::{types_on, types_on_click, value_box, value_press, value_row, ValueDrag, ValuePress};

use gpui::{ClickEvent, App, Window};
use std::rc::Rc;

/// Gives a control its info-bar words while the pointer is over it: its own `info` words, else its label (the web's
/// `data-info`, else the control's accessible name). Every kit control does this, so no panel needs to wire it.
/// While `shots` records, the control is also noted under its label (else its info words) for steps by name
/// (crate::targets).
pub(crate) fn said(d: gpui::Stateful<gpui::Div>, info: Option<gpui::SharedString>, label: &gpui::SharedString) -> gpui::Stateful<gpui::Div> {
    let d = crate::targets::mark(d, if label.is_empty() { info.as_deref().unwrap_or("") } else { label }, "control");
    let w = info.unwrap_or_else(|| label.clone());
    if w.is_empty() { d } else { crate::info::tip(d, w.to_string()) }
}

/// The box at (x, y), w wide and h tall, in pixels: the one rectangle builder the painters share.
pub fn bounds(x: f32, y: f32, w: f32, h: f32) -> gpui::Bounds<gpui::Pixels> {
    gpui::Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(w), gpui::px(h)))
}
/// `bounds` from a (x, y, w, h) tuple.
pub fn bounds4(r: (f32, f32, f32, f32)) -> gpui::Bounds<gpui::Pixels> { bounds(r.0, r.1, r.2, r.3) }

/// A click handler a control keeps.
pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Call once when the app starts: the text field's keys and the menu's keys.
pub fn init(cx: &mut App) {
    theme::load_fonts(cx);
    field::bind_keys(cx);
    focus::bind_keys(cx);
    // Where the Mac's Reduce Motion can't be read (Linux, tests), the env var stills every motion.
    if focus::reduce_motion_env() { cx.set_reduce_motion(true); }
    // The live theme file: a save redraws every window (quick theme testing, kit::theme_live).
    if !cfg!(test) { theme_live::watch(cx); }
}
pub mod knob;
pub mod meter;
pub mod toggle;
