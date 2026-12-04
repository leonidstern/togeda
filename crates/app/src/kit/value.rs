//! A value readout (roll pick 2, the card system's C2/C3/C5): a dim label and the value in white tabular digits in a
//! near-black box, never blue. Read-only: where a value can be typed or dragged, the control around it does that.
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

#[cfg(test)]
mod tests {
    use super::*;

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
