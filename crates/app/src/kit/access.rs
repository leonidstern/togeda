//! Accessible elements for controls that are painted (track headers, Session View strips and slots, plug-in knobs):
//! an invisible, absolutely placed div over the control's rectangle that carries the role, the name VoiceOver reads and
//! the value, as the old page's `role=slider`, `aria-pressed` and `aria-valuetext` did (Knob.tsx, Headers.tsx,
//! Session.tsx). The owner adds the actions (`AccessibleAction::Click`, `Increment`, `Decrement`) and, on a slider,
//! the arrow keys (`nudge`); a `Spot` is plain data, so what a view offers is tested without a screen.
use gpui::{AccessibleAction, Div, KeyDownEvent, Role, Stateful, Toggled, div, prelude::*, px};

/// What kind of control a spot is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A button that does one thing (launch, open a menu).
    Button,
    /// A switch: Mute, Solo, Record Enable (on or off).
    Toggle(bool),
    /// A value the arrow keys step: `text` is what it reads out ("-6.0 dB"), `now` within `min..=max`.
    Slider { text: String, now: f64, min: f64, max: f64 },
    /// A level meter: `text` is what it reads out; it takes no action.
    Meter(String),
}

/// One accessible control: a stable id, the name read out and where it sits (x, y, w, h) in its parent.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot { pub id: String, pub label: String, pub kind: Kind, pub r: (f32, f32, f32, f32) }

impl Spot {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: Kind, r: (f32, f32, f32, f32)) -> Spot {
        Spot { id: id.into(), label: label.into(), kind, r }
    }
    /// The invisible element: positioned, with its role, name and value. A slider can take the keyboard.
    pub fn element(&self) -> Stateful<Div> {
        let (x, y, w, h) = self.r;
        let el = div().id(gpui::SharedString::from(self.id.clone())).absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
            .aria_label(gpui::SharedString::from(self.label.clone()));
        let kind = match &self.kind { Kind::Button => "button", Kind::Toggle(_) => "switch", Kind::Slider { .. } => "slider", Kind::Meter(_) => "meter" };
        let el = crate::targets::mark(el, &self.label, kind);
        match &self.kind {
            Kind::Button => el.role(Role::Button),
            Kind::Toggle(on) => el.role(Role::Switch).aria_toggled(if *on { Toggled::True } else { Toggled::False }),
            Kind::Slider { text, now, min, max } => el.role(Role::Slider).focusable()
                .aria_value(gpui::SharedString::from(text.clone())).aria_numeric_value(*now).aria_min_numeric_value(*min).aria_max_numeric_value(*max),
            Kind::Meter(text) => el.role(Role::Meter).aria_value(gpui::SharedString::from(text.clone())),
        }
    }
}

/// What a screen reader says for a volume ("-6.0 dB", "off") and a pan ("Center", "Left 25").
pub fn vol_words(db: f64) -> String { if db <= -60.0 { "off".into() } else { format!("{} dB", crate::mixer::values::fmt_vol(db)) } }
pub fn pan_words(p: f64) -> String {
    if p.abs() < 0.005 { "Center".into() } else { format!("{} {}", if p < 0.0 { "Left" } else { "Right" }, (p.abs() * 50.0).round()) }
}

/// A step a key asks of a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nudge { Up, Down, Home, End, PageUp, PageDown }

/// The arrow keys step (Up and Right raise, Down and Left lower), Page Up and Page Down ten steps, Home and End go to
/// the ends; Shift makes it fine
/// (the old React Aria sliders). None for any other key or one with Cmd or Control (those are commands).
pub fn nudge(ev: &KeyDownEvent) -> Option<(Nudge, bool)> {
    let m = ev.keystroke.modifiers;
    if m.platform || m.control || m.alt { return None; }
    let n = match ev.keystroke.key.as_str() { "up" | "right" => Nudge::Up, "down" | "left" => Nudge::Down, "home" => Nudge::Home, "end" => Nudge::End,
        "pageup" => Nudge::PageUp, "pagedown" => Nudge::PageDown, _ => return None };
    Some((n, m.shift))
}

/// The accessible `Click` for a handler.
pub fn on_click<E: StatefulInteractiveElement>(el: E, f: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static) -> E {
    el.on_a11y_action(AccessibleAction::Click, move |_, w, cx| f(w, cx))
}
/// The accessible `Increment` and `Decrement` (VoiceOver's up and down on a slider) for a stepper.
pub fn on_step<E: StatefulInteractiveElement>(el: E, f: impl Fn(Nudge, &mut gpui::Window, &mut gpui::App) + Clone + 'static) -> E {
    let g = f.clone();
    el.on_a11y_action(AccessibleAction::Increment, move |_, w, cx| f(Nudge::Up, w, cx))
        .on_a11y_action(AccessibleAction::Decrement, move |_, w, cx| g(Nudge::Down, w, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(k: &str, shift: bool) -> KeyDownEvent {
        KeyDownEvent { keystroke: gpui::Keystroke { modifiers: gpui::Modifiers { shift, ..Default::default() }, key: k.into(), key_char: None }, is_held: false, prefer_character_input: false }
    }
    #[test]
    fn arrows_step_and_shift_is_fine() {
        assert_eq!(nudge(&key("up", false)), Some((Nudge::Up, false)));
        assert_eq!(nudge(&key("left", true)), Some((Nudge::Down, true)));
        assert_eq!(nudge(&key("home", false)), Some((Nudge::Home, false)));
        assert_eq!(nudge(&key("a", false)), None);
    }
}
