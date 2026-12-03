//! What a MIDI mapping can move (web arrange/midi/targets.ts; MIDI Map mode, Leo 2026-10-28), by key:
//!
//! ```text
//! vol:<track>  pan:<track>  mute:<track>  solo:<track>      "master" is Main
//! send:<track>:<return>   param:<track>:<slot>:<parameter id>
//! clip:<track>:<scene>  scene:<scene>  stopall
//! play  stop  loop  sel:vol  sel:pan  sel:mute  sel:solo  sel:send:<i>  sel:prev  sel:next
//! ```
//!
//! The last row exists in every project ([`crate::midimap::is_global`]). Every value is 0..1 in the control's own
//! travel: volume follows the fader law, a send is the fader law's quiet part, pan runs left to right. This reads
//! the project and this person's live values and names the targets; the window moves them.
use crate::midimap::{TKind, is_global};
use crate::mixer::values::{db_to_pos, fmt_pan, fmt_vol, knob_to_send, parse_pan, parse_vol, pos_to_db, return_letter, send_to_knob, SEND_OFF_DB};
use project::types::Track;
use project::Song;
use std::collections::{BTreeSet, HashMap};

/// What targets read: the project and what is held or heard now.
pub struct View<'a> {
    pub song: &'a Song,
    /// Values shown while a drag or a controller holds a control: "id" (volume), "pan:id", "send:id:ret".
    pub live: &'a HashMap<String, f64>,
    pub solo: &'a BTreeSet<String>,
    pub selected: Option<&'a str>,
    pub playing: bool,
    pub looping: bool,
    /// A running plug-in's value of a parameter (track, slot, id), else the project's.
    pub param: &'a dyn Fn(&str, &str, &str) -> Option<f64>,
}

fn track<'a>(song: &'a Song, id: &str) -> Option<&'a Track> { song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id) }
fn is_main(id: &str) -> bool { id == "master" }

/// The key of the plug-in parameter `id` of slot `slot` on `track`.
pub fn param_key(track: &str, slot: &str, id: &str) -> String { format!("param:{track}:{slot}:{id}") }

impl View<'_> {
    /// `sel:…` keys name whatever track is selected when they move: the concrete key then, None with nothing to move.
    pub fn resolve(&self, key: &str) -> Option<String> {
        let Some(rest) = key.strip_prefix("sel:") else { return Some(key.to_string()) };
        let sel = self.selected.filter(|s| !is_main(s) && track(self.song, s).is_some());
        match rest {
            "vol" => Some(format!("vol:{}", self.selected.filter(|s| is_main(s) || track(self.song, s).is_some()).unwrap_or("master"))),
            "pan" | "mute" | "solo" => sel.map(|t| format!("{rest}:{t}")),
            "prev" | "next" => Some(key.to_string()),
            s => {
                let i: usize = s.strip_prefix("send:")?.parse().ok()?;
                Some(format!("send:{}:{}", sel?, self.song.returns.get(i)?.id))
            }
        }
    }

    pub fn kind(&self, key: &str) -> Option<TKind> {
        if key.starts_with("sel:") {
            return match key { "sel:prev" | "sel:next" => Some(TKind::Trigger), _ => Some(if key == "sel:mute" || key == "sel:solo" { TKind::Toggle } else { TKind::Cont }) }
                .filter(|_| matches!(key, "sel:vol" | "sel:pan" | "sel:mute" | "sel:solo" | "sel:prev" | "sel:next") || key.strip_prefix("sel:send:").is_some_and(|i| i.parse::<usize>().is_ok()));
        }
        let mut p = key.splitn(4, ':');
        let (k, a, b, c) = (p.next()?, p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
        let song = self.song;
        match k {
            "vol" => (is_main(a) || track(song, a).is_some()).then_some(TKind::Cont),
            "pan" => track(song, a).map(|_| TKind::Cont),
            "send" => (track(song, a).is_some() && song.returns.iter().any(|r| r.id == b)).then_some(TKind::Cont),
            "mute" | "solo" => track(song, a).map(|_| TKind::Toggle),
            "param" => {
                let t = track(song, a)?;
                (t.fx.iter().any(|s| s.key == b) && !c.is_empty()).then_some(TKind::Cont)
            }
            "clip" => (track(song, a).is_some() && song.session.scenes.iter().any(|s| s.id == b)).then_some(TKind::Trigger),
            "scene" => song.session.scenes.iter().any(|s| s.id == a).then_some(TKind::Trigger),
            "stopall" | "play" | "stop" => (p.next().is_none() && a.is_empty()).then_some(if k == "stopall" || k == "play" || k == "stop" { TKind::Trigger } else { TKind::Cont }),
            "loop" => a.is_empty().then_some(TKind::Toggle),
            _ => None,
        }
    }

    /// 0..1 now.
    pub fn get(&self, key: &str) -> f64 {
        let Some(key) = self.resolve(key) else { return 0.0 };
        let mut p = key.splitn(4, ':');
        let (k, a, b, c) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
        let song = self.song;
        match k {
            "vol" => db_to_pos(self.live.get(a).copied().unwrap_or_else(|| if is_main(a) { song.main.as_ref().map_or(0.0, |m| m.volume_db) } else { track(song, a).map_or(0.0, |t| t.volume_db) })),
            "pan" => (self.live.get(&format!("pan:{a}")).copied().unwrap_or_else(|| track(song, a).map_or(0.0, |t| t.pan)) + 1.0) / 2.0,
            "send" => send_to_knob(self.live.get(&format!("send:{a}:{b}")).copied().unwrap_or_else(|| track(song, a).and_then(|t| t.sends.get(b)).map_or(SEND_OFF_DB, |s| s.0))),
            "mute" => track(song, a).is_some_and(|t| t.mute) as u8 as f64,
            "solo" => self.solo.contains(a) as u8 as f64,
            "loop" => self.looping as u8 as f64,
            "play" => self.playing as u8 as f64,
            "param" => (self.param)(a, b, c).or_else(|| track(song, a).and_then(|t| t.fx.iter().find(|s| s.key == b)).and_then(|s| s.params.get(c).copied())).unwrap_or(0.0),
            _ => 0.0,
        }
    }

    /// What the mapping list says it moves: "Bass · Volume". None for a target that's gone.
    pub fn label(&self, key: &str) -> Option<String> {
        let song = self.song;
        let name = |id: &str| if is_main(id) { "Main".to_string() } else { track(song, id).map(|t| t.name.clone()).unwrap_or_default() };
        let mut p = key.splitn(4, ':');
        let (k, a, b, c) = (p.next()?, p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
        if k == "sel" {
            let s = match a {
                "vol" => "Volume".to_string(), "pan" => "Pan".into(), "mute" => "Mute".into(), "solo" => "Solo".into(),
                "prev" => return Some("Select previous track".into()), "next" => return Some("Select next track".into()),
                "send" => format!("Send {}", return_letter(b.parse().ok()?)),
                _ => return None,
            };
            return Some(format!("Selected track · {s}"));
        }
        self.kind(key)?;
        Some(match k {
            "vol" => format!("{} · Volume", name(a)),
            "pan" => format!("{} · Pan", name(a)),
            "send" => format!("{} · Send {}", name(a), return_letter(song.returns.iter().position(|r| r.id == b)?)),
            "mute" => format!("{} · Mute", name(a)),
            "solo" => format!("{} · Solo", name(a)),
            "param" => {
                let slot = track(song, a)?.fx.iter().find(|s| s.key == b)?;
                let pn = slot.info.as_ref().and_then(|v| v.as_array()).and_then(|l| l.iter().find(|x| x.get("id").and_then(|i| i.as_str()) == Some(c))).and_then(|x| x.get("name")).and_then(|n| n.as_str()).map_or_else(|| format!("Parameter {c}"), str::to_string);
                format!("{} · {} · {pn}", name(a), slot.name)
            }
            "clip" => format!("{} · {} slot", name(a), song.session.scenes.iter().find(|s| s.id == b).map(|s| if s.name.is_empty() { "Scene".to_string() } else { s.name.clone() })?),
            "scene" => { let i = song.session.scenes.iter().position(|s| s.id == a)?; let n = &song.session.scenes[i].name; format!("Launch scene {}{}", i + 1, if n.is_empty() { String::new() } else { format!(" ({n})") }) }
            "stopall" => "Stop all clips".into(),
            "play" => "Play".into(),
            "stop" => "Stop".into(),
            "loop" => "Loop".into(),
            _ => return None,
        })
    }

    /// The Mapping Browser's Path and Name (Live's columns): "Drums" and "Pan", "Bass › EQ" and "Gain", "Transport" and
    /// "Play". None for a target that's gone.
    pub fn path_name(&self, key: &str) -> Option<(String, String)> {
        let label = self.label(key)?;
        let mut parts: Vec<&str> = label.split(" · ").collect();
        if parts.len() == 1 {
            let path = match key { "play" | "stop" | "loop" => "Transport", "sel:prev" | "sel:next" => "Tracks", _ => "Session" };
            return Some((path.to_string(), label));
        }
        let name = parts.pop().unwrap_or_default().to_string();
        let path = parts.join(" › ");
        Some((if path == "Selected track" { "Selected Track".to_string() } else { path }, name))
    }

    /// What a knob or fader's kind of value is, for Min and Max: "vol", "pan", "send" or "param" (None: no travel).
    fn travel(&self, key: &str) -> Option<&'static str> {
        if self.kind(key) != Some(TKind::Cont) { return None; }
        let k = key.strip_prefix("sel:").unwrap_or(key);
        Some(match k.split(':').next().unwrap_or("") { "vol" => "vol", "pan" => "pan", "send" => "send", _ => "param" })
    }

    /// Min or Max (`v`, 0..1 of the control's travel) in the target's own words: "−∞", "+6.0", "L50", "50 %". Empty for
    /// a button (toggles and triggers switch, they have no travel).
    pub fn end_text(&self, key: &str, v: f64) -> String {
        match self.travel(key) {
            Some("vol") => fmt_vol(pos_to_db(v)),
            Some("pan") => fmt_pan(v * 2.0 - 1.0),
            Some("send") => fmt_vol(knob_to_send(v).max(-60.0)),
            Some(_) => format!("{:.0} %", v * 100.0),
            None => String::new(),
        }
    }

    /// A typed Min or Max in the target's own words ("-12", "L25", "40 %"), as 0..1 of its travel.
    pub fn parse_end(&self, key: &str, s: &str) -> Option<f64> {
        let v = match self.travel(key)? {
            "vol" => db_to_pos(parse_vol(s)?),
            "pan" => (parse_pan(s)? + 1.0) / 2.0,
            "send" => send_to_knob(parse_vol(s)?),
            _ => s.trim().trim_end_matches('%').trim().parse::<f64>().ok().filter(|n| n.is_finite())? / 100.0,
        };
        Some(v.clamp(0.0, 1.0))
    }

    /// Whether a mapping of `key` belongs to every project.
    pub fn global(&self, key: &str) -> bool { is_global(key) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> std::rc::Rc<Song> {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut ed = project::edit::Editor::new(doc, None, "u1", project::edit::Env::fixed(1_700_000_000_000.0));
        ed.add_track("Bass", None, None);
        ed.add_track("Keys", None, None);
        ed.add_return("Verb");
        ed.add_return("Delay");
        ed.song()
    }

    #[test]
    fn targets_have_kinds_labels_and_values() {
        let s = song();
        let t = s.tracks[0].clone();
        assert_eq!(s.returns.len(), 2);
        let (live, solo) = (HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let v = View { song: &s, live: &live, solo: &solo, selected: Some(&t.id), playing: false, looping: true, param: &none };
        assert_eq!(v.kind(&format!("vol:{}", t.id)), Some(TKind::Cont));
        assert_eq!(v.kind("vol:master"), Some(TKind::Cont));
        assert_eq!(v.kind("vol:nope"), None);
        assert_eq!(v.kind("mute:nope"), None);
        assert_eq!(v.kind("loop"), Some(TKind::Toggle));
        assert_eq!(v.kind("play"), Some(TKind::Trigger));
        assert_eq!(v.kind("sel:send:x"), None);
        assert_eq!(v.label(&format!("pan:{}", t.id)), Some(format!("{} · Pan", t.name)));
        assert_eq!(v.label("vol:master").as_deref(), Some("Main · Volume"));
        assert_eq!(v.label("sel:send:1").as_deref(), Some("Selected track · Send B"));
        assert!((v.get(&format!("vol:{}", t.id)) - db_to_pos(t.volume_db)).abs() < 1e-9);
        assert_eq!(v.get("loop"), 1.0);
    }

    #[test]
    fn the_mapping_browser_names_targets_and_their_ends_in_their_own_words() {
        let s = song();
        let t = s.tracks[0].clone();
        let (live, solo) = (HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let v = View { song: &s, live: &live, solo: &solo, selected: Some(&t.id), playing: false, looping: false, param: &none };
        assert_eq!(v.path_name("play"), Some(("Transport".into(), "Play".into())));
        assert_eq!(v.path_name("vol:master"), Some(("Main".into(), "Volume".into())));
        assert_eq!(v.path_name(&format!("pan:{}", t.id)), Some((t.name.clone(), "Pan".into())));
        assert_eq!(v.path_name("sel:mute"), Some(("Selected Track".into(), "Mute".into())));
        assert_eq!(v.path_name("stopall"), Some(("Session".into(), "Stop all clips".into())));
        assert_eq!(v.path_name("vol:nope"), None);
        let vol = format!("vol:{}", t.id);
        assert_eq!(v.end_text(&vol, 0.0), "−∞");
        assert_eq!(v.end_text(&vol, 1.0), "+6.0");
        assert_eq!(v.end_text(&format!("pan:{}", t.id), 0.0), "L50");
        assert_eq!(v.end_text("play", 1.0), "", "a button has no travel");
        assert_eq!(v.parse_end(&vol, "-inf"), Some(0.0));
        assert!((v.parse_end(&vol, "0").unwrap() - 0.8).abs() < 1e-9, "0 dB sits at 80 % of the fader");
        assert_eq!(v.parse_end(&format!("pan:{}", t.id), "R50"), Some(1.0));
        assert_eq!(v.parse_end(&vol, "loud"), None);
        assert_eq!(v.parse_end("loop", "1"), None);
    }

    #[test]
    fn the_selected_tracks_controls_follow_the_selection() {
        let s = song();
        let (a, b) = (s.tracks[0].id.clone(), s.tracks[1].id.clone());
        let (live, solo) = (HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let mut v = View { song: &s, live: &live, solo: &solo, selected: Some(&a), playing: false, looping: false, param: &none };
        assert_eq!(v.resolve("sel:pan"), Some(format!("pan:{a}")));
        v.selected = Some(&b);
        assert_eq!(v.resolve("sel:pan"), Some(format!("pan:{b}")));
        v.selected = None;
        assert_eq!(v.resolve("sel:vol").as_deref(), Some("vol:master"), "nothing selected: Main");
        assert_eq!(v.resolve("sel:pan"), None);
        v.selected = Some("master");
        assert_eq!(v.resolve("sel:mute"), None, "Main has no mute");
    }

    #[test]
    fn live_values_win_while_a_control_is_held() {
        let s = song();
        let id = s.tracks[0].id.clone();
        let mut live = HashMap::new();
        live.insert(id.clone(), -6.0);
        live.insert(format!("pan:{id}"), -1.0);
        let solo: BTreeSet<String> = [id.clone()].into();
        let none = |_: &str, _: &str, _: &str| None;
        let v = View { song: &s, live: &live, solo: &solo, selected: None, playing: true, looping: false, param: &none };
        assert!((v.get(&format!("vol:{id}")) - db_to_pos(-6.0)).abs() < 1e-9);
        assert_eq!(v.get(&format!("pan:{id}")), 0.0);
        assert_eq!(v.get(&format!("solo:{id}")), 1.0);
        assert_eq!(v.get("play"), 1.0);
    }
}
