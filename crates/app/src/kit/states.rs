//! The state contract (Leo 2026-12-04, "do recs" 6 of the gaps list): every kit control shows rest, hover, pressed,
//! focus (from the keyboard only), disabled, selected or on, and mixed where it applies (a checkbox, a value across a
//! multi-selection), and every state draws from the state tokens only. This table is the contract: the controls read
//! their state colors from `look`, the lab's States page draws each control in each state, and the tests fail a
//! control that lacks a state or draws one with anything but these tokens.
use super::theme::{self, Col};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Rest, Hover, Pressed, Focus, Disabled, On, Mixed }
pub const STATES: [State; 7] = [State::Rest, State::Hover, State::Pressed, State::Focus, State::Disabled, State::On, State::Mixed];

impl State {
    pub fn name(self) -> &'static str {
        match self { State::Rest => "Rest", State::Hover => "Hover", State::Pressed => "Pressed", State::Focus => "Focus", State::Disabled => "Disabled", State::On => "Selected / on", State::Mixed => "Mixed" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control { Push, Tool, Seg, Select, Checkbox, Radio, TextField, Knob, Fader, ListRow, MenuRow, Tab }
pub const CONTROLS: [Control; 12] = [Control::Push, Control::Tool, Control::Seg, Control::Select, Control::Checkbox, Control::Radio,
    Control::TextField, Control::Knob, Control::Fader, Control::ListRow, Control::MenuRow, Control::Tab];

/// What a state draws over the control's rest: a layer on its box, its mark's color (a tick, a dot, a knob's pointer, a
/// fader's thumb, a row's bar), its words' color, the focus ring, its opacity.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub layer: Option<Col>, pub mark: Option<Col>, pub word: Option<Col>, pub ring: bool, pub opacity: f32 }
impl Look {
    pub const REST: Look = Look { layer: None, mark: None, word: None, ring: false, opacity: 1.0 };
    const fn layer(c: Col) -> Look { Look { layer: Some(c), ..Look::REST } }
}

/// The state tokens: the only colors a state may draw with (design/tokens.json roles hover, pressed, row-hover, lit,
/// row-picked, mixed, accent-pick; the accent and the words on it).
pub const STATE_COLS: [Col; 9] = [theme::HOVER, theme::PRESSED, theme::ROW_HOVER, theme::LIT, theme::ROW_PICKED, theme::MIXED,
    theme::ACCENT_PICK, theme::ACCENT, theme::ON_ACCENT];
/// The only opacities a state may draw with.
pub const STATE_OPACITY: [f32; 2] = [1.0, theme::O_DISABLED];

impl Control {
    pub fn name(self) -> &'static str {
        match self {
            Control::Push => "Push", Control::Tool => "Tool", Control::Seg => "Seg", Control::Select => "Select", Control::Checkbox => "Checkbox",
            Control::Radio => "Radio", Control::TextField => "Text field", Control::Knob => "Knob", Control::Fader => "Fader",
            Control::ListRow => "List row", Control::MenuRow => "Menu row", Control::Tab => "Tab",
        }
    }
    /// A value that can differ across a multi-selection: the control shows mixed.
    pub fn has_mixed(self) -> bool { matches!(self, Control::Checkbox | Control::Radio | Control::Seg | Control::Select | Control::TextField | Control::Knob | Control::Fader) }
    /// The states the control shows.
    pub fn states(self) -> Vec<State> { STATES.into_iter().filter(|s| *s != State::Mixed || self.has_mixed()).collect() }
    /// The kit file that draws it.
    pub fn file(self) -> &'static str {
        match self {
            Control::Push | Control::Tool => "button", Control::Seg | Control::Tab => "seg", Control::Select => "select",
            Control::Checkbox | Control::Radio => "check", Control::TextField => "field", Control::Knob => "knob", Control::Fader => "fader",
            Control::ListRow => "row", Control::MenuRow => "menu",
        }
    }
    /// The control in state `s`. None: it doesn't show that state (mixed where no value is shared).
    pub fn look(self, s: State) -> Option<Look> {
        use Control as C;
        let rowish = matches!(self, C::ListRow);
        Some(match s {
            State::Rest => Look::REST,
            // A Mac menu's highlight: the row in the accent, its words on it.
            State::Hover | State::Pressed if self == C::MenuRow => Look { layer: Some(theme::ACCENT), word: Some(theme::ON_ACCENT), ..Look::REST },
            State::Hover => Look::layer(if rowish { theme::ROW_HOVER } else { theme::HOVER }),
            // A row being pressed one step darker than a picked row (states audit 9a, Leo 2026-12-05: both were the same
            // grey, PRESSED = ROW_PICKED); every other control's pressed veil.
            State::Pressed => Look::layer(if rowish { theme::LIT } else { theme::PRESSED }),
            // The keyboard's place: the 1 px accent ring (a menu row: its highlight, as arrows move it).
            State::Focus if self == C::MenuRow => Look { layer: Some(theme::ACCENT), word: Some(theme::ON_ACCENT), ..Look::REST },
            State::Focus => Look { ring: true, mark: Some(theme::ACCENT), ..Look::REST },
            State::Disabled => Look { opacity: theme::O_DISABLED, ..Look::REST },
            State::On => match self {
                C::Push | C::Tool | C::Seg | C::Tab | C::Select => Look::layer(theme::LIT),
                C::Checkbox | C::Radio => Look { mark: Some(theme::ACCENT), word: Some(theme::ON_ACCENT), ..Look::REST },
                C::ListRow => Look { layer: Some(theme::ROW_PICKED), mark: Some(theme::ACCENT), ..Look::REST },
                C::MenuRow => Look { word: Some(theme::ACCENT), ..Look::REST },
                // A field's selected words: the accent's pick wash behind them.
                C::TextField => Look { mark: Some(theme::ACCENT_PICK), ..Look::REST },
                C::Knob | C::Fader => Look { mark: Some(theme::ACCENT), ..Look::REST },
            },
            State::Mixed if !self.has_mixed() => return None,
            State::Mixed => match self {
                C::Checkbox | C::Radio => Look { mark: Some(theme::ACCENT), word: Some(theme::ON_ACCENT), ..Look::REST },
                _ => Look { mark: Some(theme::MIXED), word: Some(theme::MIXED), ..Look::REST },
            },
        })
    }
}

/// The look of `c` in `s` (Rest where it doesn't show `s`).
pub fn look(c: Control, s: State) -> Look { c.look(s).unwrap_or(Look::REST) }
/// The layer `c` draws in `s` (hover and pressed veils, a lit fill), as a color.
pub fn layer(c: Control, s: State) -> gpui::Hsla { look(c, s).layer.map(theme::c).unwrap_or_else(gpui::transparent_black) }
/// What a mixed value reads as: an en dash.
pub const MIXED_WORD: &str = "–";

#[cfg(test)]
mod tests {
    use super::*;

    /// 9a: pressed never reads as selected: a row being pressed is a step darker than a picked row, and no control's
    /// pressed layer is its on layer.
    #[test]
    fn pressed_is_a_step_past_selected() {
        theme::set_theme("paper");
        let alpha = |c: Control, s: State| look(c, s).layer.map(|t| t.now().a).unwrap_or(0.0);
        assert!(alpha(Control::ListRow, State::Pressed) > alpha(Control::ListRow, State::On), "row: pressed darker than picked");
        for c in CONTROLS {
            let (p, on) = (look(c, State::Pressed).layer, look(c, State::On).layer);
            if let (Some(p), Some(on)) = (p, on) { assert!(!same(&p.now(), &on.now()), "{c:?}: pressed = on"); }
        }
    }

    fn same(a: &Col, b: &Col) -> bool { a.rgb == b.rgb && a.a == b.a }

    /// Every kit control shows every state it must (mixed where a value can differ across a selection), and every state
    /// draws only with the state tokens.
    #[test]
    fn every_control_shows_every_state_from_state_tokens_only() {
        let mut gaps = vec![];
        for c in CONTROLS {
            for s in c.states() {
                let Some(l) = c.look(s) else { gaps.push(format!("{} has no {}", c.name(), s.name())); continue };
                if s != State::Rest && l == Look::REST { gaps.push(format!("{} draws {} like Rest", c.name(), s.name())); }
                for col in [l.layer, l.mark, l.word].into_iter().flatten() {
                    if !STATE_COLS.iter().any(|t| same(t, &col)) { gaps.push(format!("{} {} draws with a color outside the state tokens", c.name(), s.name())); }
                }
                if !STATE_OPACITY.contains(&l.opacity) { gaps.push(format!("{} {} has opacity {}", c.name(), s.name(), l.opacity)); }
            }
        }
        assert!(gaps.is_empty(), "the state contract's gaps: {gaps:#?}");
    }

    /// The source side of the contract: in each control's kit file, a hover, a press, a lit fill or a dimmed look is
    /// drawn through this table (`states::`), never with a token of its own; and each file draws each state.
    #[test]
    fn controls_draw_their_states_through_the_contract() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/kit");
        let mut gaps = vec![];
        let mut files: Vec<&str> = CONTROLS.iter().map(|c| c.file()).collect();
        files.sort();
        files.dedup();
        for f in files {
            let src = std::fs::read_to_string(dir.join(format!("{f}.rs"))).unwrap_or_default();
            let code: String = src.split("#[cfg(test)]").next().unwrap_or("").to_string();
            for (n, l) in code.lines().enumerate() {
                let l = l.split("//").next().unwrap_or("");
                // A state drawn with a token of its own.
                for bad in ["theme::HOVER", "theme::PRESSED", "theme::ROW_HOVER", "theme::O_DISABLED", "theme::LIT", "theme::ROW_PICKED", "theme::MIXED"] {
                    if l.contains(bad) { gaps.push(format!("kit/{f}.rs:{}: {bad} outside the state contract (use states::look)", n + 1)); }
                }
            }
            for c in CONTROLS.iter().filter(|c| c.file() == f) {
                for s in c.states() {
                    if s == State::Rest { continue; }
                    let needle = format!("State::{s:?}");
                    // Hover, Pressed and Focus come from GPUI's own hover/active/focus_visible styles; each still names
                    // its state in the file, so the forced look of the lab and the live one are the same line.
                    if !code.contains(&needle) { gaps.push(format!("kit/{f}.rs draws no {} for {}", s.name(), c.name())); }
                }
            }
        }
        assert!(gaps.is_empty(), "controls drawing states outside the contract: {gaps:#?}");
    }
}
