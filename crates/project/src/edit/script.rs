//! A tiny JSON script of edits, run by tests/golden.rs (the TypeScript harness that ran the same script with the
//! TypeScript model is deleted). A step is `{op, ...args, as?}`; strings like `"$t1"` or `"$ids.0"` name earlier results.
//! `{op:"tx", name, ops:[...]}` is one undo step; `{op:"undo"}` and `{op:"redo"}` run Undo.
use super::*;
use serde_json::json;
use std::collections::HashMap;

pub struct Runner { pub vars: HashMap<String, Value>, nested: bool }

fn sub(v: &Value, vars: &HashMap<String, Value>) -> Value {
    match v {
        Value::String(s) if s.starts_with('$') => {
            let mut parts = s[1..].split('.');
            let mut cur = vars.get(parts.next().unwrap()).cloned().unwrap_or(Value::Null);
            for p in parts { cur = match (&cur, p.parse::<usize>()) { (Value::Array(a), Ok(i)) => a.get(i).cloned().unwrap_or(Value::Null), _ => cur[p].clone() }; }
            cur
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| sub(x, vars)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), sub(x, vars))).collect()),
        x => x.clone(),
    }
}
fn s(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }
fn os(v: &Value, k: &str) -> Option<String> { v[k].as_str().map(str::to_string) }
fn f(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(0.0) }
fn strs(v: &Value, k: &str) -> Vec<String> { v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default() }
fn span(v: &Value) -> Span { Span { t: s(v, "t"), s: f(v, "s"), o: f(v, "o"), n: f(v, "n") } }
fn ids(v: Vec<String>) -> Value { json!(v) }

impl Runner {
    pub fn new() -> Runner { Runner { vars: HashMap::new(), nested: false } }
    pub fn run(&mut self, ed: &mut Editor, steps: &[Value]) -> Result<()> {
        let timed = std::env::var("APPLY_TIMES").is_ok();
        let depth0 = !self.nested;
        self.nested = true;
        for st in steps {
            let t = std::time::Instant::now();
            self.step(ed, st)?;
            if timed && depth0 { eprintln!("  {:>8.1} ms  {}", t.elapsed().as_secs_f64() * 1e3, st["name"].as_str().or(st["op"].as_str()).unwrap_or("")); }
        }
        self.nested = !depth0;
        Ok(())
    }
    fn step(&mut self, ed: &mut Editor, raw: &Value) -> Result<()> {
        let a = sub(raw, &self.vars);
        let op = s(&a, "op");
        let out: Value = match op.as_str() {
            "tx" => {
                let ops: Vec<Value> = raw["ops"].as_array().cloned().unwrap_or_default();
                let mut res = Ok(());
                let name = s(&a, "name");
                ed.tx(&name, |ed| { res = self.run(ed, &ops); });
                res?;
                Value::Null
            }
            "undo" | "redo" => {
                let d = if op == "undo" { ed.undo() } else { ed.redo() };
                d.map_or(Value::Null, |d| json!({"name": d.name, "kept": d.kept}))
            }
            "next" => json!(ed.undo.next(a["redo"].as_bool().unwrap_or(false))),
            "steps" => { let (u, r) = ed.undo.steps(); json!([u.len(), r.len()]) }
            "import" => { let p = crate::file::read_parts(std::path::Path::new(&s(&a, "file")))?; ed.import(&p.song)?;
                if let Some(c) = &p.comments { ed.comments_doc().import(c).map_err(|e| anyhow!("comments: {e}"))?; }
                Value::Null }
            "addTrack" => json!(ed.add_track(&s(&a, "name"), a["color"].as_i64(), os(&a, "after").as_deref())),
            "addMidiTrack" => json!(ed.add_midi_track(&s(&a, "name"), a["color"].as_i64(), os(&a, "after").as_deref())),
            "addReturn" => json!(ed.add_return(&s(&a, "name"))),
            "setTrack" => { ed.set_track(&s(&a, "id"), TrackFields { name: os(&a, "name"), volume_db: a["volumeDb"].as_f64(), pan: a["pan"].as_f64(), mute: a["mute"].as_bool(), color: a["color"].as_i64() }); Value::Null }
            "setSend" => { ed.set_send(&s(&a, "track"), &s(&a, "ret"), f(&a, "db"), a["pre"].as_bool().unwrap_or(false)); Value::Null }
            "setAudioTo" => { ed.set_audio_to(&s(&a, "id"), os(&a, "to").as_deref()); Value::Null }
            "setAudioFrom" => { ed.set_audio_from(&s(&a, "id"), os(&a, "from").as_deref()); Value::Null }
            "setInactive" => { ed.set_inactive(&strs(&a, "ids"), a["off"].as_bool().unwrap_or(false)); Value::Null }
            "setSoloSafe" => { ed.set_solo_safe(&strs(&a, "ids"), a["on"].as_bool().unwrap_or(false)); Value::Null }
            "setMasterVolume" => { ed.set_master_volume(f(&a, "db")); Value::Null }
            "setTrackRole" => { ed.set_track_role(&s(&a, "id"), os(&a, "role").as_deref()); Value::Null }
            "setTimebase" => { ed.set_timebase(&strs(&a, "ids"), &s(&a, "tb")); Value::Null }
            "setProtected" => { ed.set_protected(&strs(&a, "ids"), a["on"].as_bool().unwrap_or(false), &s(&a, "name")); Value::Null }
            "deleteTrack" => { ed.delete_track(&s(&a, "id")); Value::Null }
            "moveTrack" => { ed.move_track(&s(&a, "id"), os(&a, "before").as_deref()); Value::Null }
            "moveIntoGroup" => { ed.move_into_group(&s(&a, "id"), os(&a, "group").as_deref()); Value::Null }
            "groupTracks" => json!(ed.group_tracks(&strs(&a, "ids"), a["name"].as_str().unwrap_or("Group"), a["closed"].as_bool().unwrap_or(false))),
            "addVca" => json!(ed.add_vca(&strs(&a, "ids"), a["name"].as_str().unwrap_or("VCA"))),
            "setVca" => { ed.set_vca(&s(&a, "id"), os(&a, "vca").as_deref()); Value::Null }
            "ungroup" => { ed.ungroup(&s(&a, "id")); Value::Null }
            "addMixGroup" => json!(ed.add_mix_group(&strs(&a, "ids"), a["name"].as_str().unwrap_or("Mix"))),
            "setMixGroup" => { ed.set_mix_group(&s(&a, "id"), os(&a, "name").as_deref(), a["on"].as_bool()); Value::Null }
            "setMix" => { ed.set_mix(&s(&a, "id"), os(&a, "group").as_deref()); Value::Null }
            "deleteMixGroup" => { ed.delete_mix_group(&s(&a, "id")); Value::Null }
            "addClip" => json!(ed.add_clip(NewClip { track: s(&a, "track"), tick: f(&a, "tick"), blob: os(&a, "blob"), frames: f(&a, "frames"), name: s(&a, "name"), offset: f(&a, "offset"), lane: os(&a, "lane"), ch: a["ch"].as_i64() }, true)),
            "addMidiClip" => {
                let notes: Vec<(i64, f64, f64, i64)> = a["notes"].as_array().map(|n| n.iter().map(|x| (x[0].as_i64().unwrap(), x[1].as_f64().unwrap(), x[2].as_f64().unwrap(), x[3].as_i64().unwrap())).collect()).unwrap_or_default();
                json!(ed.add_midi_clip(&s(&a, "track"), f(&a, "tick"), f(&a, "ticks"), os(&a, "name").as_deref(), &notes, os(&a, "lane").as_deref(), true))
            }
            "placeClips" => {
                let moves = a["moves"].as_array().unwrap().iter().map(|m| Move { id: s(m, "id"), span: span(&m["span"]), lane: m.get("lane").map(|l| l.as_str().map(str::to_string)) }).collect();
                ids(ed.place_clips(moves, a["copy"].as_bool().unwrap_or(false)))
            }
            "setSpan" => { ed.set_span(&s(&a, "id"), span(&a["span"]), true); Value::Null }
            "setClip" => {
                ed.set_clip(&s(&a, "id"), ClipFields {
                    gain_db: a["gainDb"].as_f64(), name: os(&a, "name"), fades: a.get("fades").cloned(),
                    gp: a["gp"].as_array().map(|g| g.iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect()),
                });
                Value::Null
            }
            "setClipLook" => {
                ed.set_clip_look(&strs(&a, "ids"), a["mute"].as_bool(), a.get("color").map(|c| c.as_i64()), a["lock"].as_bool());
                Value::Null
            }
            "setFades" => {
                let e: Vec<_> = a["edits"].as_array().unwrap().iter().map(|x| (s(x, "id"), x["fades"].clone(), x["xf"].as_f64(), x.get("xs").map(|v| v.as_str().map(str::to_string)))).collect();
                ed.set_fades(&e);
                Value::Null
            }
            "split" => ids(ed.split(&strs(&a, "ids"), f(&a, "tick"))),
            "duplicate" => ids(ed.duplicate(&strs(&a, "ids"))),
            "copyClip" => json!(ed.copy_clip(&s(&a, "id"), span(&a["span"]))),
            "softDelete" => ids(ed.soft_delete(&strs(&a, "ids"))),
            "addFile" => { ed.add_file(&s(&a, "hash"), &s(&a, "name"), f(&a, "frames"), os(&a, "folder").as_deref(), true); Value::Null }
            "addLane" => json!(ed.add_lane(&s(&a, "track"), &s(&a, "name"), &s(&a, "by"), &s(&a, "src"), true)),
            "copyToMain" => { ed.copy_to_main(&s(&a, "track"), f(&a, "s"), f(&a, "e"), &s(&a, "lane"), true); Value::Null }
            "clearTake" => json!(ed.clear_take(&s(&a, "track"), &s(&a, "lane"), f(&a, "s"), f(&a, "e"), true).iter().map(|k| json!({"s": k.0, "e": k.1})).collect::<Vec<_>>()),
            "addMarker" => json!(ed.add_marker(f(&a, "tick"), &s(&a, "name"))),
            "setMarker" => { ed.set_marker(&s(&a, "id"), a["tick"].as_f64(), a["name"].as_str(), a.get("color").map(|c| c.as_f64())); Value::Null }
            "setMarkerLock" => { ed.set_marker_lock(&strs(&a, "ids"), a["lock"].as_bool().unwrap_or(false)); Value::Null }
            "deleteMarker" => { ed.delete_marker(&s(&a, "id")); Value::Null }
            "setTempo" => { ed.set_tempo(f(&a, "bpm"), f(&a, "at")); Value::Null }
            "editTempo" => {
                let put: Vec<TempoPut> = a["put"].as_array().map(|p| p.iter().map(|x| TempoPut { id: os(x, "id"), tick: x["tick"].as_f64(), bpm: x["bpm"].as_f64(), ramp: x["ramp"].as_bool() }).collect()).unwrap_or_default();
                ids(ed.edit_tempo(&put, &strs(&a, "remove"))?)
            }
            "editSigs" => {
                let put: Vec<(Option<String>, f64, f64, u32)> = a["put"].as_array().map(|p| p.iter().map(|x| (os(x, "id"), f(x, "bar"), f(x, "n"), f(x, "d") as u32)).collect()).unwrap_or_default();
                ed.edit_sigs(&put, &strs(&a, "remove"));
                Value::Null
            }
            "setSig" => { ed.set_sig(f(&a, "n") as u32, f(&a, "d") as u32); Value::Null }
            "addComment" => json!(ed.add_comment(&a["anchor"], &s(&a, "body"), &strs(&a, "mentions"), None)),
            "reply" => json!(ed.reply(&s(&a, "id"), &s(&a, "body"), &strs(&a, "mentions"))),
            "resolve" => { ed.resolve_comment(&s(&a, "id")); Value::Null }
            "editComment" => { ed.edit_comment(&s(&a, "thread"), os(&a, "reply").as_deref(), a["body"].as_str(), &strs(&a, "mentions")); Value::Null }
            "fromSections" => json!(ed.scenes_from_sections()),
            "sceneIds" => json!(ed.song().session.scenes.iter().map(|x| x.id.clone()).collect::<Vec<_>>()),
            "sceneToArrangement" => {
                let items: Vec<(String, Option<String>)> = ed.scene_clips(&s(&a, "scene")).into_iter().map(|i| (i, None)).collect();
                ids(ed.to_arrangement(&items, f(&a, "tick")))
            }
            other => return Err(anyhow!("unknown op {other}")),
        };
        if let Some(name) = raw["as"].as_str() { self.vars.insert(name.to_string(), out); }
        Ok(())
    }
}
