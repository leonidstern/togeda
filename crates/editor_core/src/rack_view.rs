//! A rack's view column (web TrackView.tsx Rack, Live's): Macros and Devices show or hide those parts, Map (while the
//! macros show) maps a knob of the rack's plug-ins to the chosen macro with a click. Pure: what the buttons write.
use project::types::FxRack;

/// The parts a view button shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part { Macros, Devices }

/// What a click on Macros or Devices writes: (folded, show_macros, show_devices). On a folded rack it opens with that
/// part; hiding the last part folds the rack, as in Live.
pub fn toggle(r: &FxRack, part: Part) -> (bool, bool, bool) {
    if r.folded {
        return match part { Part::Macros => (false, true, r.show_devices), Part::Devices => (false, r.show_macros, true) };
    }
    let (m, d) = match part { Part::Macros => (!r.show_macros, r.show_devices), Part::Devices => (r.show_macros, !r.show_devices) };
    (!m && !d, m, d)
}

/// Whether Map mode ends with this click (hiding the macros or folding the rack ends it).
pub fn ends_map(r: &FxRack, part: Part) -> bool {
    let (folded, m, _) = toggle(r, part);
    folded || !m
}

/// The macro Map starts on: the first that turns something, else the first.
pub fn map_start(r: &FxRack) -> i64 {
    r.macros.iter().position(|m| !m.maps.is_empty()).unwrap_or(0) as i64
}

/// Whether macro `n` shows: in use (`macro_shown`), or the one being mapped.
pub fn shown(r: &FxRack, n: usize, mapping: Option<i64>) -> bool {
    project::edit::presets::macro_shown(r, n) || mapping == Some(n as i64)
}

/// The name a macro rename keeps: trimmed, None (named after what it turns again) when empty.
pub fn rename(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.chars().take(64).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rack(folded: bool, m: bool, d: bool) -> FxRack {
        FxRack { id: "r".into(), name: "Rack".into(), bypass: false, folded, show_macros: m, show_devices: d, macro_count: 0, macros: vec![], preset: None, extra: Default::default() }
    }

    #[test]
    fn the_view_buttons_show_hide_and_fold_as_in_live() {
        assert_eq!(toggle(&rack(false, false, true), Part::Macros), (false, true, true));
        assert_eq!(toggle(&rack(false, true, true), Part::Devices), (false, true, false));
        assert_eq!(toggle(&rack(false, true, false), Part::Macros), (true, false, false), "hiding the last part folds it");
        assert_eq!(toggle(&rack(true, false, false), Part::Devices), (false, false, true), "a folded rack opens with that part");
        assert!(ends_map(&rack(false, true, true), Part::Macros));
        assert!(!ends_map(&rack(false, true, true), Part::Devices));
    }

    #[test]
    fn map_starts_on_a_macro_in_use_and_names_trim() {
        assert_eq!(map_start(&rack(false, true, true)), 0);
        assert_eq!(rename("  Air  "), Some("Air".into()));
        assert_eq!(rename("   "), None);
    }
}
