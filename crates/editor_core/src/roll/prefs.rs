//! The roll's view settings per person (web arrange/rollPrefs.ts, localStorage `togeda.roll`): row height, lane height,
//! Fold, the grid, the lane and Snap to Key, kept in a small JSON file in the person's config folder, never in the
//! project. A missing or broken file gives the defaults.
use super::layout::{clamp_row, Fold, LANE_DEFAULT, LANE_MIN, ROW_DEFAULT};
use super::ops::{Lane, QSet, Shown};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The grids the roll's control offers (note values; a `t` is a triplet).
pub const GRIDS: [&str; 4] = ["4", "8", "16", "32"];

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub row: f32,
    pub lane_h: f32,
    pub fold: Fold,
    pub grid: String,
    /// The lane under the roll (one at a time since 2026-12-02; kept as a list for older prefs).
    pub lanes: Vec<Shown>,
    pub snap_key: bool,
    /// Preview (Live's switch, Bitwig's Audition): clicks on keys and notes are heard. On by default.
    pub preview: bool,
    /// The Quantize panel's settings.
    pub q: QSet,
}

impl Default for Prefs {
    fn default() -> Self { Prefs { row: ROW_DEFAULT, lane_h: LANE_DEFAULT, fold: Fold::All, grid: "16".into(), lanes: vec![Shown::Note(Lane::Velocity)], snap_key: false, preview: true, q: QSet::default() } }
}

fn fold_name(f: Fold) -> &'static str { match f { Fold::All => "all", Fold::Notes => "notes", Fold::Scale => "scale" } }

impl Prefs {
    pub fn parse(text: &str) -> Prefs {
        let d = Prefs::default();
        let Ok(v) = serde_json::from_str::<Value>(text) else { return d };
        let num = |k: &str, lo: f64, hi: f64, dv: f64| v.get(k).and_then(Value::as_f64).filter(|x| *x >= lo && *x <= hi).unwrap_or(dv);
        Prefs {
            // A file from before rows doubled (no `rowScale`) shows its rows twice as tall, as the new default is.
            row: {
                let old = v.get("rowScale").is_none();
                let saved = v.get("row").and_then(Value::as_f64).filter(|x| *x >= 6.0 && *x <= if old { 24.0 } else { 48.0 });
                saved.map_or(d.row, |r| clamp_row(if old { r * 2.0 } else { r } as f32))
            },
            lane_h: num("laneH", LANE_MIN as f64, 2000.0, d.lane_h as f64).round() as f32,
            fold: match v.get("fold").and_then(Value::as_str) { Some("notes") => Fold::Notes, Some("scale") => Fold::Scale, _ => Fold::All },
            grid: v.get("grid").and_then(Value::as_str).filter(|g| GRIDS.contains(g)).map_or(d.grid, str::to_string),
            lanes: match v.get("lanes").and_then(Value::as_array) {
                Some(a) => { let mut l: Vec<Shown> = a.iter().filter_map(|x| x.as_str().and_then(Shown::parse)).collect(); l.truncate(1); l }
                // the older single lane
                None if v.get("lane").and_then(Value::as_str) == Some("chance") => vec![Shown::Note(Lane::Chance)],
                None => d.lanes,
            },
            snap_key: v.get("snapKey").and_then(Value::as_bool).unwrap_or(false),
            preview: v.get("preview").and_then(Value::as_bool).unwrap_or(true),
            q: {
                let q = v.get("quantize").cloned().unwrap_or(Value::Null);
                let u = |k: &str, dv: f64| q.get(k).and_then(Value::as_f64).filter(|x| (0.0..=1.0).contains(x)).unwrap_or(dv);
                let dq = QSet::default();
                QSet { strength: u("strength", dq.strength), swing: u("swing", dq.swing), feel: u("feel", dq.feel),
                       ends: q.get("ends").and_then(Value::as_bool).unwrap_or(false),
                       groove: q.get("groove").and_then(Value::as_str).map(str::to_string) }
            },
        }
    }
    pub fn to_json(&self) -> String {
        json!({ "row": self.row, "rowScale": 2, "laneH": self.lane_h, "fold": fold_name(self.fold), "grid": self.grid,
                "lanes": self.lanes.iter().map(Shown::id).collect::<Vec<_>>(), "snapKey": self.snap_key, "preview": self.preview,
                "quantize": { "strength": self.q.strength, "swing": self.q.swing, "ends": self.q.ends, "groove": self.q.groove, "feel": self.q.feel } })
        .to_string()
    }
    /// `roll.json` in the app's data folder, beside editor-prefs.json (the old `…/Togeda/` copy moves there once).
    pub fn path() -> Option<PathBuf> { Some(crate::prefs::own_file("roll.json")) }
    pub fn load() -> Prefs { Self::path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Prefs::parse(&t)).unwrap_or_default() }
    pub fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(p, self.to_json());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_web() {
        let d = Prefs::default();
        assert_eq!((d.row, d.lane_h, d.fold, d.grid.as_str(), d.lanes.clone()), (18.0, 52.0, Fold::All, "16", vec![Shown::Note(Lane::Velocity)]));
    }

    #[test]
    fn round_trips_and_clamps() {
        let p = Prefs { row: 18.0, lane_h: 80.0, fold: Fold::Notes, grid: "8".into(), lanes: vec![Shown::Cc("pb".into())], snap_key: true, preview: false, q: QSet { strength: 0.5, swing: 0.25, ends: true, groove: Some("Push".into()), feel: 0.75 } };
        assert_eq!(Prefs::parse(&p.to_json()), p);
        // out of range values fall back to the defaults, a row height to the range
        let bad = Prefs::parse(r#"{"row": 99, "laneH": 3, "fold": "x", "grid": "7", "lane": 4}"#);
        assert_eq!(bad, Prefs::default());
        assert_eq!(Prefs::parse("not json"), Prefs::default());
        assert_eq!(Prefs::parse(r#"{"row": 7.4, "rowScale": 2}"#).row, 7.0);
        assert_eq!(Prefs::parse(r#"{"row": 7.4}"#).row, 15.0, "an older file's rows doubled");
        assert_eq!(Prefs::parse(r#"{"lane": "chance"}"#).lanes, vec![Shown::Note(Lane::Chance)], "the older single lane");
        assert!(Prefs::parse(r#"{"lanes": []}"#).lanes.is_empty(), "no lanes is a choice");
    }
}
