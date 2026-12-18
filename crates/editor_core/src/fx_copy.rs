//! Copy and Paste of plug-ins with their settings (#930, Leo picked option 1: Cmd+C and Cmd+V as in Live, Copy Plug-in
//! and Paste Plug-in in the right-click menus; Option-drag still copies). A copy keeps each unit (a slot or a whole
//! rack) as it was when copied (`Editor::unit_copy`), so turning the source afterwards changes nothing that pastes;
//! Paste makes new slots of it with fresh keys (`Editor::paste_unit`, Option-drag's own path), any number of times.
use project::edit::{Editor, UnitCopy};
use project::types::{FxSlot, Song, Track};

/// The system clipboard's word for a plug-in copy: whichever was copied last (clips, Finder files, plug-ins) pastes.
pub const MARKER: &str = "togeda-plugins";

/// Plug-ins copied: their units in chain order, as they were, and what Copy said ("Copied Comp").
#[derive(Clone, Debug, PartialEq)]
pub struct FxCopy { pub units: Vec<UnitCopy>, pub line: String }

fn holds(s: &FxSlot, unit: &str) -> bool { match unit.strip_prefix("rack:") { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit } }

/// A track, return or Main by id.
pub fn find<'a>(song: &'a Song, id: &str) -> Option<&'a Track> { song.tracks.iter().chain(&song.returns).chain(&song.main).find(|t| t.id == id) }

/// The units to copy of `units` on `t`, in chain order; a plug-in whose rack is copied too goes with its rack.
pub fn order(t: &Track, units: &[String]) -> Vec<String> {
    let racked = |u: &str| t.fx.iter().find(|s| s.key == u).and_then(|s| s.rack.as_ref()).is_some_and(|r| units.iter().any(|x| x.strip_prefix("rack:") == Some(r.as_str())));
    let mut us: Vec<(usize, String)> = units.iter().filter(|u| !racked(u)).filter_map(|u| t.fx.iter().position(|s| holds(s, u)).map(|i| (i, u.clone()))).collect();
    us.sort();
    us.dedup_by(|a, b| a.1 == b.1);
    us.into_iter().map(|u| u.1).collect()
}

/// A copy of `units` of `t`'s chain as they are now. None when none of them is there.
pub fn of(e: &Editor, t: &Track, units: &[String]) -> Option<FxCopy> {
    let us = order(t, units);
    let copies: Vec<UnitCopy> = us.iter().filter_map(|u| e.unit_copy(&t.id, u)).collect();
    if copies.is_empty() { return None; }
    let line = match us.as_slice() {
        [u] => {
            let name = match u.strip_prefix("rack:") { Some(r) => t.racks.iter().find(|x| x.id == r).map(|x| x.name.clone()), None => t.fx.iter().find(|s| &s.key == u).map(|s| s.name.clone()) };
            format!("Copied {}", name.unwrap_or_else(|| "1 plug-in".into()))
        }
        us => format!("Copied {} plug-ins", us.len()),
    };
    Some(FxCopy { units: copies, line })
}

/// Why `c` can't go onto `to` (the rules of adding an instrument), else None.
pub fn refused(c: &FxCopy, to: &Track) -> Option<String> {
    let insts: Vec<String> = c.units.iter().filter_map(UnitCopy::instrument).collect();
    if insts.len() > 1 { return Some(format!("{} takes one instrument.", to.name)); }
    insts.first().and_then(|n| crate::inserts::refused_instrument(n, to))
}

/// The chain index just after `unit` of `t` (after a rack's last plug-in): where Paste on a card or insert goes. The
/// chain's end when `unit` is None or gone.
pub fn after(t: &Track, unit: Option<&str>) -> usize {
    unit.and_then(|u| t.fx.iter().rposition(|s| holds(s, u))).map_or(t.fx.len(), |i| i + 1)
}

/// Pastes `c` (not `refused`) into `to`'s chain at `index`, in its order; an instrument goes first, as adding one does.
/// Returns the new units, in chain order. Call inside one Undo step.
pub fn paste(e: &mut Editor, c: &FxCopy, to: &str, index: usize) -> Vec<String> {
    let mut made = vec![];
    // Each at the same index from the last back, so they land in their order.
    for u in c.units.iter().rev().filter(|u| u.instrument().is_none()) { if let Some(n) = e.paste_unit(to, u, index) { made.insert(0, n); } }
    for u in c.units.iter().filter(|u| u.instrument().is_some()) { if let Some(n) = e.paste_unit(to, u, 0) { made.insert(0, n); } }
    made
}

/// Paste's Undo step: "Paste Plug-in", "Paste 3 Plug-ins".
pub fn step_name(c: &FxCopy) -> String { if c.units.len() == 1 { "Paste Plug-in".into() } else { format!("Paste {} Plug-ins", c.units.len()) } }

#[cfg(test)]
mod tests {
    use super::*;
    use project::edit::{Env, NewFx};

    fn ed() -> Editor { Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000)) }
    fn fx(e: &mut Editor, t: &str, key: &str, name: &str, inst: bool) {
        let s = NewFx { key: key.into(), plugin: format!("AU:{name}"), name: name.into(), vendor: "Apple".into(), format: "AU".into(), inst };
        e.add_fx(t, &s, true);
    }
    fn track(e: &Editor, id: &str) -> Track { find(&e.song(), id).unwrap().clone() }
    fn names(e: &Editor, id: &str) -> Vec<String> { track(e, id).fx.iter().map(|s| s.name.clone()).collect() }

    #[test]
    fn a_copy_keeps_chain_order_and_pastes_after_a_plug_in_with_its_settings() {
        let mut e = ed();
        let (a, b) = (e.add_track("Vox", None, None), e.add_track("Bass", None, None));
        for (k, n) in [("eq", "EQ"), ("comp", "Comp"), ("lim", "Lim")] { fx(&mut e, &a, k, n, false); }
        fx(&mut e, &b, "dly", "Delay", false);
        fx(&mut e, &b, "verb", "Verb", false);
        e.set_fx_param(&a, "comp", "ratio", 0.25, true);
        assert_eq!(order(&track(&e, &a), &["lim".into(), "comp".into()]), ["comp", "lim"], "chain order, whatever order they were picked in");
        let c = of(&e, &track(&e, &a), &["lim".into(), "comp".into()]).unwrap();
        assert_eq!(c.line, "Copied 2 plug-ins");
        assert_eq!(refused(&c, &track(&e, &b)), None);
        let at = after(&track(&e, &b), Some("dly"));
        let made = e.tx(&step_name(&c), |e| paste(e, &c, &b, at));
        assert_eq!(made.len(), 2);
        assert_eq!(names(&e, &b), ["Delay", "Comp", "Lim", "Verb"]);
        assert_eq!(track(&e, &b).fx[1].params.get("ratio"), Some(&0.25), "the setting came along");
        assert_eq!(names(&e, &a), ["EQ", "Comp", "Lim"], "the source keeps its plug-ins");
        e.undo();
        assert_eq!(names(&e, &b), ["Delay", "Verb"], "one Undo step takes the paste back");
    }

    #[test]
    fn a_copy_is_the_plug_in_as_it_was_when_copied() {
        let mut e = ed();
        let a = e.add_track("Vox", None, None);
        fx(&mut e, &a, "comp", "Comp", false);
        e.set_fx_param(&a, "comp", "ratio", 0.25, true);
        let c = of(&e, &track(&e, &a), &["comp".into()]).unwrap();
        assert_eq!(c.line, "Copied Comp");
        e.set_fx_param(&a, "comp", "ratio", 0.9, true);
        e.remove_units(&a, &["comp".into()]);
        let made = e.tx(&step_name(&c), |e| paste(e, &c, &a, 0));
        let t = track(&e, &a);
        assert_eq!((t.fx.len(), t.fx[0].key == made[0], t.fx[0].params.get("ratio")), (1, true, Some(&0.25)), "pastes even after the source went, at its copied value");
        let again = e.tx(&step_name(&c), |e| paste(e, &c, &a, 1));
        assert_ne!(again, made, "each paste gets fresh keys");
    }

    #[test]
    fn an_instrument_goes_only_where_adding_one_could() {
        let mut e = ed();
        let m = e.add_midi_track("Keys", None, None);
        let a = e.add_track("Vox", None, None);
        fx(&mut e, &m, "syn", "Synth", true);
        let c = of(&e, &track(&e, &m), &["syn".into()]).unwrap();
        assert_eq!(refused(&c, &track(&e, &a)).unwrap(), "Synth is an instrument: put it on a MIDI track.");
        assert!(refused(&c, &track(&e, &m)).unwrap().contains("has an instrument already"));
        let m2 = e.add_midi_track("Keys 2", None, None);
        fx(&mut e, &m2, "dly", "Delay", false);
        e.tx("Paste Plug-in", |e| paste(e, &c, &m2, 1));
        assert_eq!(names(&e, &m2), ["Synth", "Delay"], "an instrument goes first");
    }

    #[test]
    fn paste_goes_after_its_card_or_at_the_end_when_the_card_is_gone() {
        let mut e = ed();
        let a = e.add_track("Vox", None, None);
        fx(&mut e, &a, "eq", "EQ", false);
        assert_eq!(after(&track(&e, &a), Some("gone")), 1);
        assert_eq!(after(&track(&e, &a), None), 1);
        assert_eq!(after(&track(&e, &a), Some("eq")), 1);
    }
}
