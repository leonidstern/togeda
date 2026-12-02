//! Togeda's own controls for the GPUI editor (web/src/ui/kit.tsx in GPUI). Square and compact like Live: 2 px corners
//! on controls, 1 px on small parts, Regular and Medium only, full-text labels (nothing depends on hover), no native
//! controls. Owners: this kit (panels thread); knob.rs, meter.rs and toggle.rs (M/S boxes) belong to the mixer thread.
pub mod access;
pub mod button;
pub mod check;
pub mod field;
pub mod glyph;
pub mod icon;
pub mod menu;
pub mod row;
pub mod seg;
pub mod select;
pub mod sheet;
pub mod theme;

pub use button::{Push, Tone, Tool};
pub use check::Checkbox;
pub use field::{Breaks, FieldEvent, PastedLines, TextField};
pub use menu::{Menu, MenuItem};
pub use row::{GroupRow, ListRow};
pub use seg::Seg;
pub use select::Select;
pub use theme::{c, ca, Col, Tok};

use gpui::{ClickEvent, App, Window};
use std::rc::Rc;

/// A click handler a control keeps.
pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Call once when the app starts: the text field's keys and the menu's keys.
pub fn init(cx: &mut App) {
    theme::load_fonts(cx);
    field::bind_keys(cx);
}
pub mod knob;
pub mod meter;
pub mod toggle;
