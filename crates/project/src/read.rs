//! The reader: a loaded song doc to a `Song`, doing what web/src/arrange/model.ts, session.ts and
//! collab.ts read, with the same checks and defaults (peer.ts) and the same orders.
use crate::peer::PEER;
use crate::tempo::{read_markers, SigChange, TempoMap, TempoPoint, WarpMap, WarpMarker, PPQ};
use crate::types::*;
use crate::util::*;
use loro::LoroDoc;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const MAX_DEPTH: u32 = 8;
const MAX_RETURNS: usize = 4;
const MACROS: usize = 8;
const NOTE_LEN_MAX: f64 = 1024.0 * 4.0 * 960.0;
const TRACK_ROLES: [&str; 5] = ["drums", "bass", "chords", "lead", "pad"];
const LAUNCH_Q: [&str; 9] = ["none", "1/16", "1/8", "1/4", "1/2", "1", "2", "4", "8"];
pub const MAIN_OUT: &str = "master";

/// Keys of each kind of map the reader models (everything else goes to `extra`). `protect` and `tempoProtect` are
/// Protect Track's marks in older files: known so they are left out, and nothing reads them (Leo 2026-12-03: nobody
/// else edits a project).
pub const TRACK_KEYS: &[&str] = &["kind", "name", "color", "volumeDb", "pan", "mute", "id", "tb", "out", "in", "group", "closed", "vca", "vcaOf", "mix", "safe", "off", "midi", "role", "protect", "deleted", "fx", "kitFrom"];
pub const TRACK_PREFIXES: &[&str] = &["lane:", "comp:", "cmp:", "send:", "fx:", "rack:", "auto:"];
/// `lookFile` was Use Look in Project's look (removed, Leo 2026-12-03): an old project's is ignored here, kept out of
/// `extra`, and dropped by the slot's next Configure write (`set_fx_look`).
pub const FX_KEYS: &[&str] = &["plugin", "name", "vendor", "format", "bypass", "state", "sh", "by", "pos", "rack", "kind", "knobs", "lookFile", "preset", "folded", "inst", "kit", "padMute", "padSolo", "was", "offers", "padOn", "deleted"];
pub const FX_PREFIXES: &[&str] = &["p:"];
pub const RACK_KEYS: &[&str] = &["name", "bypass", "folded", "macros", "devices", "mc", "preset", "deleted"];
pub const RACK_PREFIXES: &[&str] = &["mv:", "mn:", "map:"];
pub const CLIP_KEYS: &[&str] = &["kind", "span", "name", "blob", "ch", "gainDb", "fades", "ct", "lane", "warp", "wb", "gp", "xf", "pv", "spot", "tf", "mute", "lock", "color", "lg", "xs", "midi", "ml", "nl", "alias", "offers", "offerOn", "deleted"];
pub const CLIP_PREFIXES: &[&str] = &["wm:", "n:", "cc:"];
pub const SESSION_CLIP_KEYS: &[&str] = &["kind", "span", "name", "blob", "ch", "gainDb", "ct", "by", "loop", "lq", "warp", "wb", "len", "midi", "ml", "deleted"];
pub const SESSION_CLIP_PREFIXES: &[&str] = &["wm:", "n:"];
pub const MARKER_KEYS: &[&str] = &["tick", "name", "lock", "color", "about", "noAgent"];
pub const THREAD_KEYS: &[&str] = &["author", "at", "body", "anchor", "mentions", "voice", "orig", "reactions", "resolved", "editedAt", "deleted", "replies", "progress", "suggest", "heard", "images"];
pub const META_KEYS: &[&str] = &["bpm", "rate", "sig", "masterId", "grooves", "scale", "scorePlan", "launchQ", "startTc", "tempoProtect", "video", "videoAt", "videoCopy", "videoCuts", "videoGuide", "videoPops", "videoRate", "videoVersions", "videoLock", "name"];
pub const KNOWN_ROOTS: &[&str] = &["meta", "clips", "structure", "markers", "files", "folders", "tempo", "sigs", "autoPts", "autoWr", "mixGroups", "scenes", "sceneData", "notes", "pictureCode", "agentDecisions"];

fn extra_of(d: &V, keys: &[&str], prefixes: &[&str]) -> Extra {
    let mut out = Map::new();
    if let V::Map(m) = d {
        // `Map` is a BTreeMap (no `preserve_order`), so insertion order never matters.
        for (k, v) in m.iter() {
            if keys.contains(&k.as_str()) || prefixes.iter().any(|p| k.starts_with(p)) { continue; }
            out.insert(k.clone(), json(v));
        }
    }
    out
}

// ---------- Plug-ins ----------

pub(crate) fn read_fx(d: &V) -> Vec<FxSlot> {
    let mut out: Vec<FxSlot> = vec![];
    for k in mkeys(d) {
        let Some(key) = k.strip_prefix("fx:") else { continue };
        let m = mget(d, k);
        if !is_map(m) || truthy(mget(m.unwrap(), "deleted")) { continue; }
        let m = m.unwrap();
        let mut params = BTreeMap::new();
        for pk in mkeys(m) {
            if let Some(id) = pk.strip_prefix("p:") {
                if let Some(v) = or_unit(mget(m, pk)) { params.insert(id.to_string(), v); }
            }
        }
        let kit = is_true(mget(m, "kit"));
        out.push(FxSlot {
            key: key.to_string(), plugin: or_str(mget(m, "plugin")).unwrap_or_default(), name: or_str(mget(m, "name")).unwrap_or_default(),
            vendor: or_str(mget(m, "vendor")).unwrap_or_default(), format: or_str(mget(m, "format")).unwrap_or_default(),
            bypass: truthy(mget(m, "bypass")), state: or_str(mget(m, "state")), state_hash: or_sha(mget(m, "sh")),
            by: or_str(mget(m, "by")).unwrap_or_default(), pos: or_num(mget(m, "pos")).unwrap_or(0.0), params,
            info: or(&PEER.param_info, mget(m, "info")), rack: or_str(mget(m, "rack")),
            look: Look {
                kind: or_str(mget(m, "kind")),
                knobs: or(&PEER.knobs, mget(m, "knobs")).map(|v| v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()),
            },
            preset: or(&PEER.preset_ref, mget(m, "preset")), folded: truthy(mget(m, "folded")), inst: is_true(mget(m, "inst")), kit,
            pads: kit.then(|| Pads {
                mute: or(&PEER.keys, mget(m, "padMute")).map(|v| v.as_array().unwrap().iter().filter_map(Value::as_i64).collect()).unwrap_or_default(),
                solo: or(&PEER.keys, mget(m, "padSolo")).map(|v| v.as_array().unwrap().iter().filter_map(Value::as_i64).collect()).unwrap_or_default(),
            }),
            was: or(&PEER.surf_was, mget(m, "was")),
            offers: mget(m, "offers").map(|_| or(&PEER.sound_offers, mget(m, "offers")).unwrap_or(Value::Array(vec![]))),
            pad_on: mget(m, "offers").map(|_| or(&PEER.pad_on, mget(m, "padOn")).unwrap_or(Value::Object(Map::new()))),
            extra: extra_of(m, FX_KEYS, FX_PREFIXES),
        });
    }
    if out.is_empty() {
        if let Some(Value::Array(legacy)) = or(&PEER.legacy_fx, mget(d, "fx")) {
            return legacy.iter().enumerate().map(|(i, s)| {
                let g = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                FxSlot {
                    key: g("key"), plugin: g("plugin"), name: g("name"), vendor: g("vendor"), format: g("format"),
                    bypass: s.get("bypass").and_then(Value::as_bool).unwrap_or(false),
                    state: s.get("state").and_then(Value::as_str).map(str::to_string), by: g("by"), pos: i as f64, ..Default::default()
                }
            }).collect();
        }
    }
    // A slot naming a rack that is gone plays on its own.
    for s in &mut out {
        if let Some(r) = &s.rack {
            let rm = mget(d, &format!("rack:{r}"));
            if !is_map(rm) || truthy(mget(rm.unwrap(), "deleted")) { s.rack = None; }
        }
    }
    out.sort_by(|a, b| sorted_cmp(a.pos, b.pos).then_with(|| a.key.cmp(&b.key)));
    // A rack's slots play together, at its first slot's place.
    let mut chain: Vec<usize> = vec![];
    for i in 0..out.len() {
        if chain.contains(&i) { continue; }
        match &out[i].rack {
            Some(r) => chain.extend((0..out.len()).filter(|&j| out[j].rack.as_ref() == Some(r))),
            None => chain.push(i),
        }
    }
    chain.into_iter().map(|i| out[i].clone()).collect()
}

fn read_racks(d: &V, fx: &[FxSlot]) -> Vec<FxRack> {
    let mut ids: Vec<&String> = vec![];
    for s in fx { if let Some(r) = &s.rack { if !ids.contains(&r) { ids.push(r); } } }
    ids.into_iter().map(|id| {
        let m = mget(d, &format!("rack:{id}")).unwrap();
        let members: HashSet<&str> = fx.iter().filter(|s| s.rack.as_ref() == Some(id)).map(|s| s.key.as_str()).collect();
        let mut macros: Vec<Macro> = (0..MACROS).map(|n| Macro {
            v: or_unit(mget(m, &format!("mv:{n}"))).unwrap_or(0.0), name: or_str(mget(m, &format!("mn:{n}"))), maps: vec![],
        }).collect();
        for k in mkeys(m) {
            if !k.starts_with("map:") { continue; }
            // map:<n>:<slot>:<param id>; a slot that left the rack or is gone keeps no mapping
            let Some(a) = k[4..].find(':').map(|i| i + 4) else { continue };
            let Some(b) = k[a + 1..].find(':').map(|i| i + a + 1) else { continue };
            let n = k[4..a].trim().parse::<f64>().ok();
            let slot = &k[a + 1..b];
            let r = or(&PEER.range, mget(m, k));
            let Some(n) = n.filter(|n| n.fract() == 0.0 && *n >= 0.0 && (*n as usize) < MACROS) else { continue };
            let Some(r) = r else { continue };
            if a <= 4 || !members.contains(slot) { continue; }
            macros[n as usize].maps.push(MacroMap { slot: slot.to_string(), param: k[b + 1..].to_string(), min: r[0].as_f64().unwrap(), max: r[1].as_f64().unwrap() });
        }
        for m in &mut macros { m.maps.sort_by(|a, b| a.slot.cmp(&b.slot).then_with(|| a.param.cmp(&b.param))); }
        FxRack {
            id: id.clone(), name: or_str(mget(m, "name")).unwrap_or_else(|| "Rack".into()), bypass: truthy(mget(m, "bypass")),
            folded: truthy(mget(m, "folded")),
            show_macros: !matches!(mget(m, "macros"), Some(V::Bool(false))), show_devices: !matches!(mget(m, "devices"), Some(V::Bool(false))),
            macro_count: js_round(or_num(mget(m, "mc")).unwrap_or(0.0)).clamp(0.0, MACROS as f64) as i64,
            macros, preset: or(&PEER.preset_ref, mget(m, "preset")), extra: extra_of(m, RACK_KEYS, RACK_PREFIXES),
        }
    }).collect()
}

// ---------- Reading context ----------

struct Ctx {
    rate: f64, sig: (u32, u32),
    shifts: HashMap<String, f64>,
    video: Option<Value>, guide: Option<Value>,
    tempo: TempoMap,
}
impl Ctx {
    fn shift(&self, id: &str) -> f64 { self.shifts.get(id).copied().unwrap_or(0.0) }
    fn is_warped(warp: &Option<Warp>, wb: Option<f64>) -> bool { warp.as_ref().is_some_and(|w| w.on) && wb.is_some_and(|b| b != 0.0) }
    fn src_per_tick(&self, warped: bool, wb: Option<f64>, at: f64) -> f64 {
        let bpm = if warped { wb.unwrap() } else { self.tempo.bpm_at(at) };
        60.0 / bpm / PPQ * self.rate
    }
    /// model.ts srcToTicks.
    fn src_to_ticks(&self, warp: &Option<Warp>, wb: Option<f64>, wm: &[WarpMarker], span: Option<&Span>, frames: f64, from: f64) -> f64 {
        let warped = Self::is_warped(warp, wb);
        if warped {
            let w = WarpMap::new(wm, wb.unwrap(), self.rate);
            return (w.beat(from + frames) - w.beat(from)) * PPQ;
        }
        match span {
            Some(sp) if !self.tempo.steady() => {
                let f = self.tempo.frame_at(sp.s) + from - sp.o;
                self.tempo.tick_at(f + frames) - self.tempo.tick_at(f)
            }
            _ => frames / self.src_per_tick(false, wb, span.map_or(0.0, |s| s.s)),
        }
    }
}

// ---------- Notes ----------

fn read_ops(v: Option<&Value>) -> Option<Value> {
    let o = v?.as_object()?;
    let mut out = Map::new();
    if let Some(rp) = o.get("rp").and_then(Value::as_f64) { if rp >= 2.0 { out.insert("rp".into(), Value::from(js_round(rp).min(16.0))); } }
    if let Some(rc) = o.get("rc").and_then(Value::as_f64) { out.insert("rc".into(), Value::from(rc.clamp(-1.0, 1.0))); }
    if let Some(oc) = o.get("oc").and_then(Value::as_str) { if oc == "first" || oc == "later" { out.insert("oc".into(), Value::from(oc)); } }
    if let Some(rec) = o.get("rec").and_then(Value::as_array) {
        if rec.len() == 2 {
            if let (Some(a), Some(b)) = (rec[0].as_f64(), rec[1].as_f64()) {
                if a >= 1.0 { out.insert("rec".into(), Value::from(vec![Value::from(js_round(a).min(16.0)), Value::from(((b.trunc() as i64) & 0xffff) as f64)])); }
            }
        }
    }
    (!out.is_empty()).then(|| Value::Object(out))
}

pub fn read_note(id: &str, v: &Value) -> Option<Note> {
    let a = v.as_array()?;
    if a.len() < 4 { return None; }
    let n: Vec<f64> = a[..4].iter().map(|x| x.as_f64().filter(|f| f.is_finite())).collect::<Option<_>>()?;
    let (p, t, d, vel) = (n[0], n[1], n[2], n[3]);
    if !(0.0..=127.0).contains(&p) || t < 0.0 || d <= 0.0 { return None; }
    let lk = a.get(4).and_then(Value::as_f64) == Some(1.0);
    let c = a.get(5).and_then(Value::as_f64).filter(|c| *c >= 0.0 && *c < 1.0).map(|c| js_round(c * 100.0) / 100.0);
    let r = a.get(6).and_then(Value::as_f64).filter(|r| *r > 0.0).map(|r| js_round(r).min(126.0));
    let off = a.get(7).and_then(Value::as_f64) == Some(1.0);
    Some(Note {
        id: id.to_string(), p: js_round(p) as i64, t, d: d.min(NOTE_LEN_MAX), v: js_round(vel).clamp(1.0, 127.0) as i64,
        lk, c, r: r.map(|x| x), off, op: read_ops(a.get(8)),
    })
}

fn sort_notes(notes: &mut [Note]) {
    notes.sort_by(|a, b| sorted_cmp(a.t, b.t).then(a.p.cmp(&b.p)).then_with(|| a.id.cmp(&b.id)));
}

fn read_ml(c: &V) -> Option<(f64, f64)> {
    let V::List(l) = mget(c, "ml")? else { return None };
    let v: Vec<&V> = l.iter().collect();
    if v.len() != 2 { return None; }
    let (a, b) = (num(Some(v[0]))?, num(Some(v[1]))?);
    (a >= 0.0 && b > 0.0).then_some((a, b))
}

/// A controller lane's id: "pb" (pitch bend), "at" (pressure) or a CC number 0-119 (model.ts isCcLane).
pub fn is_cc_lane(id: &str) -> bool {
    id == "pb" || id == "at" || (!id.is_empty() && id.len() <= 3 && id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u32>().is_ok_and(|n| n <= 119))
}
fn read_cc_pts(v: &V) -> Option<Vec<(f64, f64)>> {
    let V::List(l) = v else { return None };
    let mut pts: Vec<(f64, f64)> = vec![];
    for p in l.iter() {
        let V::List(pl) = p else { continue };
        let q: Vec<&V> = pl.iter().collect();
        if q.len() < 2 { continue; }
        let (Some(a), Some(b)) = (num(Some(q[0])), num(Some(q[1]))) else { continue };
        if a < 0.0 { continue; }
        pts.push((a, b.clamp(0.0, 1.0)));
        if pts.len() >= 4000 { break; }
    }
    pts.sort_by(|a, b| sorted_cmp(a.0, b.0));
    (!pts.is_empty()).then_some(pts)
}

// ---------- Clips ----------

fn read_warp(v: Option<&V>) -> Option<Warp> {
    let w = or(&PEER.warp, v)?;
    let a = w.as_array()?;
    let mode = a[1].as_str().unwrap();
    Some(Warp {
        on: a[0].as_bool().unwrap(),
        mode: if matches!(mode, "beats" | "repitch" | "complex") { mode.to_string() } else { "complex".into() },
        transpose: a[2].as_f64().unwrap(), formants: a[3].as_bool().unwrap(),
    })
}

fn markers_of(c: &V) -> Vec<WarpMarker> {
    let entries: Vec<(&str, f64)> = if let V::Map(m) = c {
        m.iter().filter_map(|(k, v)| num(Some(v)).map(|n| (k.as_str(), n))).collect()
    } else { vec![] };
    read_markers(entries.into_iter())
}

fn read_clip(id: &str, c: &V, ctx: &Ctx) -> Option<Clip> {
    if !matches!(mget(c, "kind"), Some(V::String(k)) if k.as_str() == "audio") || truthy(mget(c, "deleted")) { return None; }
    let sp = or(&PEER.span, mget(c, "span"))?;
    let span = Span { t: sp["t"].as_str()?.to_string(), s: sp["s"].as_f64()? + ctx.shift(id), o: sp["o"].as_f64()?, n: sp["n"].as_f64()? };
    let warp = read_warp(mget(c, "warp"));
    let wb = or_bpm(mget(c, "wb"));
    let wm = markers_of(c);
    let mut gp: Vec<(f64, f64)> = or(&PEER.gain_pts, mget(c, "gp")).map(|v| v.as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect()).unwrap_or_default();
    gp.sort_by(|a, b| sorted_cmp(a.0, b.0));
    let midi = is_true(mget(c, "midi"));
    let ml = read_ml(c); // a MIDI clip's loop in ticks, a looping audio clip's [start, length] in source frames
    let (mut notes, mut nl, mut alias, mut cc) = (None, false, None, None);
    if midi {
        let mut ns: Vec<Note> = vec![];
        let mut lanes: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        if let V::Map(m) = c {
            for (k, v) in m.iter() {
                if let Some(lane) = k.strip_prefix("cc:") {
                    if is_cc_lane(lane) { if let Some(p) = read_cc_pts(v) { lanes.insert(lane.to_string(), p); } }
                } else if let Some(nid) = k.strip_prefix("n:") {
                    if let Some(n) = read_note(nid, &json(v)) { ns.push(n); }
                }
            }
        }
        sort_notes(&mut ns);
        notes = Some(ns);
        nl = is_true(mget(c, "nl"));
        alias = text(mget(c, "alias"));
        cc = (!lanes.is_empty()).then_some(lanes);
    }
    let offers_list = mget(c, "offers").map(|_| or(&PEER.sound_offers, mget(c, "offers")).unwrap_or(Value::Array(vec![])));
    let (mut offers, mut offer_on) = (None, None);
    if let Some(Value::Array(l)) = &offers_list {
        if !l.is_empty() {
            let on = text(mget(c, "offerOn")).filter(|o| l.iter().any(|x| x["id"].as_str() == Some(o)));
            offer_on = Some(on.unwrap_or_else(|| l[0]["id"].as_str().unwrap_or("").to_string()));
            offers = offers_list.clone();
        }
    }
    let pv = or(&PEER.proc_, mget(c, "pv")).filter(|p| p["on"].as_f64().unwrap_or(0.0) <= p["steps"].as_array().map_or(0.0, |s| s.len() as f64));
    let tf = or(&PEER.time_anchor, mget(c, "tf")).map(|v| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_str().unwrap().to_string()));
    let color = num(mget(c, "color")).filter(|f| f.fract() == 0.0 && (0.0..12.0).contains(f)).map(|f| f as i64);
    let mut clip = Clip {
        id: id.to_string(), span, name: or_str(mget(c, "name")).unwrap_or_default(), blob: or_str(mget(c, "blob")), ch: or_int(mget(c, "ch")),
        gain_db: or_num(mget(c, "gainDb")).unwrap_or(0.0), fades: or(&PEER.fades, mget(c, "fades")), ct: or_num(mget(c, "ct")).unwrap_or(0.0),
        lane: or_str(mget(c, "lane")), warp, wb, wm, gp,
        xf: or(&PEER.frames, mget(c, "xf")).and_then(|v| v.as_f64()), pv,
        spot: is_true(mget(c, "spot")), tf, mute: is_true(mget(c, "mute")), lock: is_true(mget(c, "lock")), color,
        lg: text(mget(c, "lg")), xs: text(mget(c, "xs")).filter(|x| x == "eqp" || x == "lin").or_else(|| num(mget(c, "xs")).filter(|b| (-1.0..=1.0).contains(b)).map(|b| format!("{b}"))),
        midi, notes, ml, nl, alias, cc, offers, offer_on, end_tick: 0.0, extra: extra_of(c, CLIP_KEYS, CLIP_PREFIXES),
    };
    clip.end_tick = clip.span.s + ctx.src_to_ticks(&clip.warp, clip.wb, &clip.wm, Some(&clip.span), clip.span.n, clip.span.o);
    Some(clip)
}

/// A clip as the reader keeps it between reads: an arrangement clip as read, or the value of anything else in
/// `clips` (Session View clips, deleted and unreadable ones).
enum Kept { Clip(Arc<Clip>), Other(V) }

fn keep(id: &str, c: V, ctx: &Ctx) -> Kept { match read_clip(id, &c, ctx) { Some(x) => Kept::Clip(Arc::new(x)), None => Kept::Other(c) } }

/// Creation order, then Clip Aliases: every clip of a group plays the notes and loop of its first by id.
fn order_clips(mut out: Vec<Arc<Clip>>) -> Vec<Arc<Clip>> {
    out.sort_by(|a, b| sorted_cmp(a.ct, b.ct).then_with(|| a.id.cmp(&b.id)));
    let mut lead: HashMap<&str, usize> = HashMap::new();
    for (i, c) in out.iter().enumerate() {
        if let (Some(a), Some(_)) = (&c.alias, &c.notes) {
            match lead.get(a.as_str()) { Some(&l) if out[l].id <= c.id => {} _ => { lead.insert(a, i); } }
        }
    }
    let follow: Vec<(usize, usize)> = out.iter().enumerate().filter_map(|(i, c)| {
        let l = *lead.get(c.alias.as_deref().filter(|_| c.notes.is_some())?)?;
        (l != i).then_some((i, l))
    }).collect();
    for (i, l) in follow {
        let (notes, ml, cc) = (out[l].notes.clone(), out[l].ml, out[l].cc.clone());
        let c = Arc::make_mut(&mut out[i]);
        c.notes = notes;
        c.ml = ml;
        c.cc = cc;
    }
    out
}

fn read_clips(clips_root: &V, ctx: &Ctx) -> Vec<Arc<Clip>> {
    let mut out = vec![];
    if let V::Map(m) = clips_root { for (id, c) in m.iter() { if let Some(c) = read_clip(id, c, ctx) { out.push(Arc::new(c)); } } }
    order_clips(out)
}

// ---------- Tracks ----------

struct Walked<'a> { n: &'a V, parent: Option<String>, depth: u32 }

fn node_key(n: &V) -> String {
    or_str(mget(mget(n, "meta").unwrap_or(&V::Null), "id")).or_else(|| text(mget(n, "id"))).unwrap_or_default()
}

fn walk<'a>(nodes: &'a V, parent: Option<String>, depth: u32, out: &mut Vec<Walked<'a>>) {
    let V::List(l) = nodes else { return };
    for n in l.iter() {
        let d = mget(n, "meta");
        if truthy(d.and_then(|d| mget(d, "deleted"))) { continue; }
        out.push(Walked { n, parent: parent.clone(), depth });
        if is_true(d.and_then(|d| mget(d, "group"))) && depth < MAX_DEPTH {
            if let Some(c) = mget(n, "children") { walk(c, Some(node_key(n)), depth + 1, out); }
        }
    }
}

/// The plug-in settings (`sh`) the song's tracks, returns and Main name, read from the track tree alone: what
/// `read_song` would give in `fx[].state_hash`, without reading clips, automation and the rest (opening a big project
/// read it all just for these, Leo 2026-12-04 120 fps rec 2).
pub(crate) fn slot_settings(doc: &loro::LoroDoc) -> std::collections::BTreeSet<String> {
    let tree = doc.get_tree("structure").get_value_with_meta();
    let meta = doc.get_map("meta").get_value();
    let master = or_str(mget(&meta, "masterId"));
    let mut walked = vec![];
    walk(&tree, None, 0, &mut walked);
    let kind = |w: &Walked| text(mget(w.n, "meta").and_then(|d| mget(d, "kind")));
    let mut out = std::collections::BTreeSet::new();
    let mut take = |n: &V| {
        let d = mget(n, "meta").cloned().unwrap_or(V::Null);
        out.extend(read_fx(&d).into_iter().filter_map(|s| s.state_hash));
    };
    for w in walked.iter().filter(|w| kind(w).as_deref() == Some("audio")) { take(w.n); }
    for w in walked.iter().filter(|w| kind(w).as_deref() == Some("return")).take(MAX_RETURNS) { take(w.n); }
    if let Some(m) = master {
        fn all<'a>(nodes: &'a V, out: &mut Vec<&'a V>) {
            if let V::List(l) = nodes { for n in l.iter() { out.push(n); if let Some(c) = mget(n, "children") { all(c, out); } } }
        }
        let mut nodes = vec![];
        all(&tree, &mut nodes);
        let hit = nodes.iter().copied().find(|n| text(mget(n, "id")).as_deref() == Some(m.as_str()))
            .or_else(|| nodes.iter().copied().find(|n| or_str(mget(n, "meta").and_then(|d| mget(d, "id"))).as_deref() == Some(m.as_str())));
        if let Some(n) = hit { take(n); }
    }
    out
}

fn read_node(n: &V, kind: &str, parent: Option<String>, depth: u32, ctx: &Ctx) -> Track {
    let empty = V::Null;
    let d = mget(n, "meta").unwrap_or(&empty);
    let audio = kind == "audio";
    let id = node_key(n);
    let (mut lanes, mut comp, mut comps, mut sends) = (vec![], BTreeMap::new(), vec![], BTreeMap::new());
    for k in mkeys(d) {
        if let Some(lid) = k.strip_prefix("lane:") {
            if let Some(l) = or(&PEER.lane, mget(d, k)) {
                lanes.push(Lane { id: lid.to_string(), name: l["name"].as_str().unwrap().into(), by: l["by"].as_str().unwrap().into(), src: l["src"].as_str().unwrap().into(), n: l["n"].as_f64().unwrap() });
            }
        } else if let Some(s) = k.strip_prefix("comp:") {
            if let Some(v) = or_str(mget(d, k)) { comp.insert(s.to_string(), v); }
        } else if let Some(cid) = k.strip_prefix("cmp:") {
            if let Some(c) = or(&PEER.comp, mget(d, k)) {
                let (s, e) = (c["s"].as_f64().unwrap(), c["e"].as_f64().unwrap());
                if e > s { comps.push(Comp { id: cid.to_string(), s, e, lane: c["lane"].as_str().unwrap().into(), at: c["at"].as_f64().unwrap() }); }
            }
        } else if let (Some(r), true) = (k.strip_prefix("send:"), audio) {
            if let Some(v) = or(&PEER.send, mget(d, k)) {
                let a = v.as_array().unwrap();
                let pre = a.get(1).map_or(false, |x| match x { Value::Null => false, Value::Bool(b) => *b, Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0), Value::String(s) => !s.is_empty(), _ => true });
                sends.insert(r.to_string(), (a[0].as_f64().unwrap(), pre));
            }
        }
    }
    lanes.sort_by(|a: &Lane, b| sorted_cmp(a.n, b.n).then_with(|| a.id.cmp(&b.id)));
    comps.sort_by(|a: &Comp, b| sorted_cmp(a.at, b.at).then_with(|| a.id.cmp(&b.id)));
    let fx = read_fx(d);
    let racks = read_racks(d, &fx);
    let group = audio && is_true(mget(d, "group"));
    let tb = text(mget(d, "tb"));
    let timebase = if audio {
        let guided = ctx.video.is_some() && ctx.guide.as_ref().is_some_and(|g| g["id"] == ctx.video.as_ref().unwrap()["id"] && g["track"].as_str() == Some(&id));
        if guided { "time".to_string() } else {
            match tb.as_deref() { Some("bars") => "bars".into(), Some("time") => "time".into(), _ => if ctx.video.is_some() { "time".into() } else { "bars".into() } }
        }
    } else { "bars".into() };
    let kit_from = or_kit_from(mget(d, "kitFrom"));
    Track {
        id, kind: kind.to_string(), name: or_str(mget(d, "name")).unwrap_or_else(|| if kind == "return" { "Return".into() } else { "Track".into() }),
        color: or_int(mget(d, "color")).unwrap_or(0), volume_db: or_num(mget(d, "volumeDb")).unwrap_or(0.0), pan: or_pan(mget(d, "pan")).unwrap_or(0.0),
        mute: truthy(mget(d, "mute")), lanes, comp, comps, fx, racks, sends,
        out: if audio { or_str(mget(d, "out")) } else { None }, input: if audio { or_str(mget(d, "in")) } else { None }, timebase,
        group, closed: group && is_true(mget(d, "closed")), parent, depth,
        vca: audio && is_true(mget(d, "vca")), vca_of: if audio { or_str(mget(d, "vcaOf")) } else { None },
        mix: if audio { or_str(mget(d, "mix")) } else { None },
        safe: is_true(mget(d, "safe")), off: is_true(mget(d, "off")), midi: audio && is_true(mget(d, "midi")),
        role: if audio { text(mget(d, "role")).filter(|r| TRACK_ROLES.contains(&r.as_str())) } else { None },
        kit_from, extra: extra_of(d, TRACK_KEYS, TRACK_PREFIXES),
    }
}

/// model.ts kitSources: [key, track, tick, frames, gain dB, name, file hash] a pad.
fn or_kit_from(v: Option<&V>) -> Vec<Value> {
    let Some(V::List(l)) = v else { return vec![] };
    l.iter().filter_map(|x| {
        let V::List(a) = x else { return None };
        let a: Vec<&V> = a.iter().collect();
        if a.len() < 7 { return None; }
        let key = num(Some(a[0])).filter(|f| f.fract() == 0.0)?;
        let track = text(Some(a[1]))?;
        let name = text(Some(a[5]))?;
        let hash = text(Some(a[6])).filter(|h| crate::schema::is_sha(h))?;
        let (tick, frames, gain) = (num(Some(a[2]))?, num(Some(a[3]))?, num(Some(a[4]))?);
        Some(serde_json::json!({ "key": key, "track": track, "tick": tick, "frames": frames, "gainDb": gain, "name": utf16_prefix(&name, 64), "hash": hash }))
    }).collect()
}

fn resolve_routes(tracks: &[Track], returns: &[Track]) -> Vec<(String, Route)> {
    let ids: HashSet<&str> = tracks.iter().chain(returns).map(|t| t.id.as_str()).collect();
    let vcas: HashSet<&str> = tracks.iter().filter(|t| t.vca).map(|t| t.id.as_str()).collect();
    let mut out: Vec<(String, Route)> = vec![];
    let mut at: HashMap<String, Option<String>> = HashMap::new();
    for t in tracks {
        let main = t.out.as_deref() == Some(MAIN_OUT) && !t.vca;
        let wanted = t.out.clone().filter(|o| o != MAIN_OUT && *o != t.id && !t.vca);
        let mut problem = None;
        let mut to = if main { None } else { wanted.clone().or_else(|| t.parent.clone().filter(|p| ids.contains(p.as_str()))) };
        if let Some(x) = &to { if !ids.contains(x.as_str()) || vcas.contains(x.as_str()) { problem = Some("missing".to_string()); to = None; } }
        let mut x = to.clone();
        let mut k = 0;
        while let Some(cur) = x {
            if k > tracks.len() { break; }
            if cur == t.id { problem = Some("loop".into()); to = None; break; }
            x = at.get(&cur).cloned().flatten();
            k += 1;
        }
        at.insert(t.id.clone(), to.clone());
        out.push((t.id.clone(), Route { to, wanted, problem }));
    }
    out
}

// ---------- Automation, markers, the rest ----------

/// An automation value kept in its lane's range: pan -1..1, volume -60..6 dB, the rest 0..1.
pub fn auto_clamp(target: &str, v: f64) -> f64 {
    match target { "pan" => v.clamp(-1.0, 1.0), "vol" => v.clamp(-60.0, 6.0), _ => v.clamp(0.0, 1.0) }
}

fn read_auto(roots: &Roots, nodes: &[(String, &V)], ctx: &Ctx) -> Vec<AutoLane> {
    let mut out: BTreeMap<String, AutoLane> = BTreeMap::new();
    fn lane<'a>(out: &'a mut BTreeMap<String, AutoLane>, node: &str, target: &str) -> &'a mut AutoLane {
        out.entry(format!("{node}/{target}")).or_insert_with(|| AutoLane { node: node.into(), target: target.into(), read: true, pts: vec![], keyed: false, steps: None })
    }
    let live: HashSet<&str> = nodes.iter().map(|(id, _)| id.as_str()).collect();
    for (id, n) in nodes {
        let Some(d) = mget(n, "meta") else { continue };
        for k in mkeys(d) {
            let Some(target) = k.strip_prefix("auto:") else { continue };
            let m = or(&PEER.auto_meta, mget(d, k));
            let read = m.as_ref().and_then(|m| m.get("read")).and_then(Value::as_bool) != Some(false);
            let l = lane(&mut out, id, target);
            l.read = read;
            l.keyed = true;
            l.steps = mget(d, k).and_then(|raw| json(raw).get("steps").cloned());
        }
    }
    struct Range { id: String, s: f64, e: f64, keep: HashSet<String> }
    let mut ranges: HashMap<String, Vec<Range>> = HashMap::new();
    if let Some(V::Map(wr)) = roots.get("autoWr") {
        for (id, v) in wr.iter() {
            if let Some(r) = or(&PEER.auto_wr, Some(v)) {
                let keep = r[3].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
                ranges.entry(r[0].as_str().unwrap().to_string()).or_default().push(Range { id: id.clone(), s: r[1].as_f64().unwrap(), e: r[2].as_f64().unwrap(), keep });
            }
        }
    }
    if let Some(V::Map(pts)) = roots.get("autoPts") {
        for (id, v) in pts.iter() {
            let Some(p) = or(&PEER.auto_pt, Some(v)) else { continue };
            let r = p[0].as_str().unwrap();
            let Some(cut) = r.rfind('/') else { continue };
            let (node, target) = (&r[..cut], &r[cut + 1..]);
            if !live.contains(node) { continue; }
            let at = p[1].as_f64().unwrap() + ctx.shift(id);
            if let Some(rs) = ranges.get(r) {
                if rs.iter().any(|x| at >= x.s && at <= x.e && !x.keep.contains(id) && !rs.iter().any(|o| o.id > x.id && o.keep.contains(id))) { continue; }
            }
            lane(&mut out, node, target).pts.push(AutoPt {
                id: id.clone(), tick: at.max(0.0), v: auto_clamp(target, p[2].as_f64().unwrap()), sub: p.get(3).and_then(Value::as_i64).unwrap_or(0),
            });
        }
    }
    let mut lanes: Vec<AutoLane> = out.into_values().collect();
    for l in &mut lanes { l.pts.sort_by(|a, b| sorted_cmp(a.tick, b.tick).then(a.sub.cmp(&b.sub)).then_with(|| a.id.cmp(&b.id))); }
    lanes
}

fn read_markers_root(roots: &Roots, ctx: &Ctx) -> Vec<Marker> {
    let mut out: Vec<Marker> = vec![];
    if let Some(V::Map(m)) = roots.get("markers") {
        for (id, v) in m.iter() {
            let Some(p) = or(&PEER.marker, Some(v)) else { continue };
            let lock = p.get("lock").and_then(Value::as_bool);
            out.push(Marker {
                id: id.clone(), tick: (p["tick"].as_f64().unwrap() + ctx.shift(id)).max(0.0), name: p["name"].as_str().unwrap().to_string(),
                time: lock.unwrap_or(ctx.video.is_some()), color: p.get("color").and_then(Value::as_f64),
                about: p.get("about").and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(String::from),
                no_agent: p.get("noAgent").and_then(Value::as_bool).unwrap_or(false), extra: extra_of(v, MARKER_KEYS, &[]),
            });
        }
    }
    out.sort_by(|a, b| sorted_cmp(a.tick, b.tick).then_with(|| a.id.cmp(&b.id)));
    out
}

fn sections_of(ms: &[Marker]) -> Vec<Section> {
    if ms.is_empty() { return vec![Section { key: "all".into(), start: 0.0, end: None, name: "Whole Project".into() }]; }
    let mut out = vec![];
    if ms[0].tick > 0.0 { out.push(Section { key: "start".into(), start: 0.0, end: Some(ms[0].tick), name: "Start".into() }); }
    for (i, m) in ms.iter().enumerate() {
        out.push(Section { key: m.id.clone(), start: m.tick, end: ms.get(i + 1).map(|n| n.tick), name: m.name.clone() });
    }
    out
}

fn read_notes_session(c: &V) -> (Vec<Note>, Option<(f64, f64)>) {
    let mut ns = vec![];
    if let V::Map(m) = c { for (k, v) in m.iter() { if let Some(id) = k.strip_prefix("n:") { if let Some(n) = read_note(id, &json(v)) { ns.push(n); } } } }
    sort_notes(&mut ns);
    (ns, read_ml(c))
}

fn read_session<'a>(roots: &Roots, all: impl Iterator<Item = (&'a String, &'a V)>, ctx: &Ctx, meta: &V) -> SessionView {
    let sspan = crate::schema::S::Obj(vec![("t", crate::schema::str_()), ("sc", crate::schema::str_()), ("o", crate::schema::num_r(Some(0.0), None)), ("n", crate::schema::num_gt(0.0))]);
    let mut scenes: Vec<SceneRow> = vec![];
    let mut seen = HashSet::new();
    if let Some(V::List(l)) = roots.get("scenes") {
        for v in l.iter() {
            let V::String(s) = v else { continue };
            let s = s.to_string();
            if !seen.insert(s.clone()) { continue; }
            let name = roots.get("sceneData").and_then(|d| mget(d, &s)).and_then(|x| {
                let j = json(x);
                let o = crate::schema::S::Obj(vec![("name", crate::schema::str_())]).parse(Some(&j)).ok().flatten()?;
                o["name"].as_str().map(str::to_string)
            }).unwrap_or_default();
            scenes.push(SceneRow { id: s, name });
        }
    }
    let launch_q = or_str(mget(meta, "launchQ")).filter(|q| LAUNCH_Q.contains(&q.as_str())).unwrap_or_else(|| "1".into());
    let mut clips: Vec<SessionClip> = vec![];
    {
        for (id, c) in all {
            if !matches!(mget(c, "kind"), Some(V::String(k)) if k.as_str() == "session") || truthy(mget(c, "deleted")) { continue; }
            let Some(sp) = or(&sspan, mget(c, "span")) else { continue };
            let warp = read_warp(mget(c, "warp"));
            let wb = or_bpm(mget(c, "wb"));
            let wm = markers_of(c);
            let lq = or_str(mget(c, "lq")).unwrap_or_else(|| "global".into());
            let lq = if lq == "global" || LAUNCH_Q.contains(&lq.as_str()) { lq } else { "global".into() };
            let midi = is_true(mget(c, "midi"));
            let (notes, ml) = if midi { let (n, m) = read_notes_session(c); (Some(n), m) } else { (None, None) };
            let (o, n) = (sp["o"].as_f64().unwrap(), sp["n"].as_f64().unwrap());
            let mut x = SessionClip {
                id: id.clone(), track: sp["t"].as_str().unwrap().into(), scene: sp["sc"].as_str().unwrap().into(), o, n,
                name: or_str(mget(c, "name")).unwrap_or_default(), blob: or_str(mget(c, "blob")), ch: or_int(mget(c, "ch")),
                gain_db: or_num(mget(c, "gainDb")).unwrap_or(0.0), ct: or_num(mget(c, "ct")).unwrap_or(0.0), by: or_str(mget(c, "by")).unwrap_or_default(),
                len: 0.0, r#loop: or_bool(mget(c, "loop")).unwrap_or(true), lq, warp, wb, wm, midi, notes, ml, extra: extra_of(c, SESSION_CLIP_KEYS, SESSION_CLIP_PREFIXES),
            };
            let len = or_num(mget(c, "len")).filter(|l| *l > 0.0).unwrap_or(0.0);
            x.len = if len != 0.0 { len } else { loop_length(ctx, &x, n, o) };
            clips.push(x);
        }
    }
    clips.sort_by(|a, b| sorted_cmp(a.ct, b.ct).then_with(|| a.id.cmp(&b.id)));
    let scene_ids: HashSet<&str> = scenes.iter().map(|s| s.id.as_str()).collect();
    let mut slots = BTreeMap::new();
    for c in &clips {
        let k = format!("{}/{}", c.track, c.scene);
        if scene_ids.contains(c.scene.as_str()) { slots.entry(k).or_insert_with(|| c.id.clone()); }
    }
    SessionView { scenes, clips, launch_q, slots }
}

fn loop_length(ctx: &Ctx, x: &SessionClip, frames: f64, from: f64) -> f64 {
    let t = ctx.src_to_ticks(&x.warp, x.wb, &x.wm, None, frames, from);
    let bar = PPQ * 4.0 * ctx.sig.0 as f64 / ctx.sig.1 as f64;
    let beat = PPQ * 4.0 / ctx.sig.1 as f64;
    if t >= bar * 0.75 { js_round(t / bar).max(1.0) * bar } else { js_round(t / beat).max(1.0) * beat }
}

// ---------- The song ----------

static VERIFY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Tests: every read from what changed is checked against a whole read (also with `TOGEDA_VERIFY_READ=1`).
pub fn verify(on: bool) { VERIFY.store(on, std::sync::atomic::Ordering::Relaxed); }
pub fn verifying() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    VERIFY.load(std::sync::atomic::Ordering::Relaxed) || *ENV.get_or_init(|| std::env::var_os("TOGEDA_VERIFY_READ").is_some())
}

pub struct Roots { map: HashMap<String, V> }

/// What changed in the doc since the song was last read (filled from the doc's events by the `Editor`).
#[derive(Default, Debug)]
pub struct Dirty {
    /// Root containers that changed, by name (`clips` here means the whole map: every clip is read again).
    pub roots: HashSet<String>,
    /// Clips that changed, were added or went.
    pub clips: HashSet<String>,
}
impl Dirty {
    /// Takes a doc event in. A change inside one clip marks that clip; anything else marks its root.
    pub fn note(&mut self, ev: &loro::event::DiffEvent) {
        use loro::{event::Diff, Index};
        for e in &ev.events {
            let Some(Index::Key(root)) = e.path.first().map(|p| &p.1) else { self.roots.insert(e.target.name().to_string()); continue };
            if root.as_str() != "clips" { self.roots.insert(root.to_string()); continue; }
            match (e.path.get(1).map(|p| &p.1), &e.diff) {
                (Some(Index::Key(id)), _) => { self.clips.insert(id.to_string()); }
                (None, Diff::Map(m)) => { for k in m.updated.keys() { self.clips.insert(k.to_string()); } }
                _ => { self.roots.insert("clips".into()); }
            }
        }
    }
}

/// What the last read left behind, so the next one reads only what `Dirty` names: each root's value, the tracks'
/// tree, and every clip as read. A clip is read again when it changed, or all of them when what they are read
/// against changed (tempo, rate, the picture's guide, Delete Time counters).
#[derive(Default)]
pub struct ReadCache {
    roots: HashMap<String, V>,
    tree: Option<V>,
    key: Option<CtxKey>,
    clips: HashMap<String, Kept>,
    names: Vec<String>,
}
#[derive(PartialEq)]
struct CtxKey { rate: f64, bpm: f64, sig: (u32, u32), shifts: BTreeMap<String, f64>, video: Option<Value>, guide: Option<Value>, points: Vec<TempoPoint>, sigs: Vec<SigChange> }

fn root_value(doc: &LoroDoc, n: &str) -> Option<V> {
    Some(match n {
        "meta" | "clips" | "markers" | "files" | "folders" | "tempo" | "sigs" | "autoPts" | "autoWr" | "mixGroups" | "sceneData" | "pictureCode" => doc.get_map(n).get_deep_value(),
        "scenes" => doc.get_movable_list("scenes").get_deep_value(),
        "agentDecisions" => doc.get_list("agentDecisions").get_deep_value(),
        _ => return None,
    })
}
impl Roots { pub fn get(&self, k: &str) -> Option<&V> { self.map.get(k) } }

pub struct Inputs<'a> {
    pub doc: &'a LoroDoc,
    pub project_id: Option<String>,
    pub name_hint: String,
    pub comments: Option<&'a LoroDoc>,
    pub versions: Vec<LocalVersion>,
    pub plugins: BTreeMap<String, usize>,
}

pub fn read_song(inp: Inputs) -> Song { count_whole(); read_song_with(inp, None) }

thread_local! { static WHOLE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
/// A whole song read on this thread (`whole_reads`).
pub(crate) fn count_whole() { WHOLE_READS.with(|c| c.set(c.get() + 1)); }
/// How many times this thread read a whole song (not only what changed): tests check that an edit or an open that
/// shouldn't read the project again doesn't.
pub fn whole_reads() -> usize { WHOLE_READS.with(std::cell::Cell::get) }

/// `read_song`, reading only what changed since `cache` was filled (`None`, or an empty cache: everything).
/// The doc must have nothing pending: events (and so `Dirty`) come at a commit.
pub fn read_song_with(inp: Inputs, mut inc: Option<(&mut ReadCache, Dirty)>) -> Song {
    let doc = inp.doc;
    // A root's name is new only when an event named it.
    let names: Vec<String> = match inc.as_mut() {
        Some((c, d)) if !c.names.is_empty() && d.roots.iter().all(|r| c.names.contains(r)) => c.names.clone(),
        _ => if let V::Map(m) = doc.get_value() { m.iter().map(|(k, _)| k.clone()).collect() } else { vec![] },
    };
    // With a cache the clips are kept one by one (below), not as the root's value.
    let whole_clips = match inc.as_mut() {
        Some((c, d)) => c.names.is_empty() || d.roots.contains("clips") || !names.iter().any(|n| n == "clips"),
        None => true,
    };
    let mut map: HashMap<String, V> = HashMap::new();
    for n in &names {
        if n == "clips" && !whole_clips { continue; }
        let kept = inc.as_mut().and_then(|(c, d)| if d.roots.contains(n) || n == "clips" { None } else { c.roots.get(n) });
        let v = match kept { Some(v) => v.clone(), None => { let Some(v) = root_value(doc, n) else { continue }; v } };
        map.insert(n.clone(), v);
    }
    if let Some((c, _)) = inc.as_mut() {
        c.roots = map.iter().filter(|(k, _)| k.as_str() != "clips").map(|(k, v)| (k.clone(), v.clone())).collect();
        c.names = names.clone();
    }
    let roots = Roots { map };
    let empty_map = V::Map(Default::default());
    let meta = roots.get("meta").unwrap_or(&empty_map);

    // Delete Time counters.
    let mut shifts = HashMap::new();
    let mut shift_out = BTreeMap::new();
    for n in names.iter().filter(|n| n.starts_with("dt:")) {
        let v = doc.get_counter(n.as_str()).get_value();
        shifts.insert(n[3..].to_string(), v);
        shift_out.insert(n[3..].to_string(), v);
    }

    // Tempo map.
    let bpm = or_bpm(mget(meta, "bpm")).unwrap_or(120.0);
    let rate = or(&PEER.rate, mget(meta, "rate")).and_then(|v| v.as_f64()).unwrap_or(48000.0);
    let sig = or(&PEER.sig, mget(meta, "sig")).map(|v| (v[0].as_f64().unwrap() as u32, v[1].as_f64().unwrap() as u32)).unwrap_or((4, 4));
    let mut points: Vec<TempoPoint> = vec![];
    if let Some(V::Map(m)) = roots.get("tempo") {
        for (id, v) in m.iter() {
            if let Some(p) = or(&PEER.tempo_pt, Some(v)) {
                points.push(TempoPoint { id: id.clone(), tick: p[0].as_f64().unwrap(), bpm: p[1].as_f64().unwrap(), ramp: p.get(2).and_then(Value::as_f64) == Some(1.0) });
            }
        }
    }
    let mut sigs: Vec<SigChange> = vec![];
    if let Some(V::Map(m)) = roots.get("sigs") {
        for (id, v) in m.iter() {
            if let Some(p) = or(&PEER.sig_change, Some(v)) {
                sigs.push(SigChange { id: id.clone(), bar: p[0].as_f64().unwrap(), n: p[1].as_f64().unwrap() as u32, d: p[2].as_f64().unwrap() as u32 });
            }
        }
    }
    points.sort_by(|a, b| a.id.cmp(&b.id));
    sigs.sort_by(|a, b| a.id.cmp(&b.id));
    let tempo = TempoMap::new(bpm, &points, rate, sig, &sigs);

    let video = or(&PEER.video, mget(meta, "video"));
    let guide = or(&PEER.video_guide, mget(meta, "videoGuide"));
    let ctx = Ctx { rate, sig, shifts, video: video.clone(), guide: guide.clone(), tempo };

    // Tracks.
    let tree = match inc.as_mut() {
        Some((c, d)) => {
            if d.roots.contains("structure") || c.tree.is_none() { c.tree = Some(doc.get_tree("structure").get_value_with_meta()); }
            c.tree.clone().unwrap()
        }
        None => doc.get_tree("structure").get_value_with_meta(),
    };
    let mut walked = vec![];
    walk(&tree, None, 0, &mut walked);
    let by_kind = |kind: &str| -> Vec<Track> {
        walked.iter().filter(|w| text(mget(w.n, "meta").and_then(|d| mget(d, "kind"))).as_deref() == Some(kind))
            .map(|w| read_node(w.n, kind, w.parent.clone(), w.depth, &ctx)).collect()
    };
    let tracks = by_kind("audio");
    let mut returns = by_kind("return");
    returns.truncate(MAX_RETURNS);
    let routes = resolve_routes(&tracks, &returns);

    // All nodes, for finding one by its id (model.ts node()).
    fn collect<'a>(nodes: &'a V, out: &mut Vec<&'a V>) {
        if let V::List(l) = nodes { for n in l.iter() { out.push(n); if let Some(c) = mget(n, "children") { collect(c, out); } } }
    }
    let mut all_nodes: Vec<&V> = vec![];
    collect(&tree, &mut all_nodes);
    let find_node = |id: &str| -> Option<&V> {
        all_nodes.iter().copied().find(|n| text(mget(n, "id")).as_deref() == Some(id))
            .or_else(|| all_nodes.iter().copied().find(|n| or_str(mget(n, "meta").and_then(|d| mget(d, "id"))).as_deref() == Some(id)))
    };
    let master_id = or_str(mget(meta, "masterId"));
    let mut main = None;
    let mut auto_nodes: Vec<(String, &V)> = vec![];
    for t in tracks.iter().chain(returns.iter()) { if let Some(n) = find_node(&t.id) { auto_nodes.push((t.id.clone(), n)); } }
    if let Some(mid) = &master_id {
        if let Some(n) = find_node(mid) {
            auto_nodes.push((mid.clone(), n));
            let d = mget(n, "meta").cloned().unwrap_or(V::Null);
            let fx = read_fx(&d);
            let racks = read_racks(&d, &fx);
            main = Some(Track {
                id: mid.clone(), kind: "master".into(), name: "Main".into(), volume_db: or_num(mget(&d, "volumeDb")).unwrap_or(0.0),
                fx, racks, timebase: "bars".into(), extra: extra_of(&d, TRACK_KEYS, TRACK_PREFIXES), ..Default::default()
            });
        }
    }
    let auto_lanes = read_auto(&roots, &auto_nodes, &ctx);

    let (clips, session) = match inc.as_mut() {
        Some((c, d)) => {
            let key = CtxKey { rate, bpm, sig, shifts: shift_out.clone(), video: video.clone(), guide: guide.clone(), points: ctx.tempo.points.clone(), sigs: ctx.tempo.sigs.clone() };
            let same = c.key.as_ref() == Some(&key);
            // Only the tempo map changed: of what a clip's read gives, only its end depends on it.
            let retimed = !same && c.key.as_ref().is_some_and(|k| k.rate == key.rate && k.shifts == key.shifts && k.video == key.video && k.guide == key.guide);
            c.key = Some(key);
            let handle = doc.get_map("clips");
            if let Some(V::Map(m)) = roots.get("clips") {
                c.clips = m.iter().map(|(id, v)| (id.clone(), keep(id, v.clone(), &ctx))).collect();
            } else if retimed {
                for k in c.clips.values_mut() {
                    let Kept::Clip(x) = k else { continue };
                    let end = x.span.s + ctx.src_to_ticks(&x.warp, x.wb, &x.wm, Some(&x.span), x.span.n, x.span.o);
                    if end != x.end_tick { Arc::make_mut(x).end_tick = end; }
                }
                for id in &d.clips {
                    match handle.get(id) { Some(x) => { c.clips.insert(id.clone(), keep(id, x.get_deep_value(), &ctx)); } None => { c.clips.remove(id); } }
                }
            } else if !same {
                // What every clip is read against changed: all of them again.
                c.clips = match handle.get_deep_value() { V::Map(m) => m.iter().map(|(id, v)| (id.clone(), keep(id, v.clone(), &ctx))).collect(), _ => HashMap::new() };
            } else {
                for id in &d.clips {
                    match handle.get(id) { Some(x) => { c.clips.insert(id.clone(), keep(id, x.get_deep_value(), &ctx)); } None => { c.clips.remove(id); } }
                }
            }
            let clips = order_clips(c.clips.values().filter_map(|k| if let Kept::Clip(x) = k { Some(x.clone()) } else { None }).collect());
            let others = c.clips.iter().filter_map(|(id, k)| if let Kept::Other(v) = k { Some((id, v)) } else { None });
            (clips, read_session(&roots, others, &ctx, meta))
        }
        None => {
            let clips_root = roots.get("clips").unwrap_or(&empty_map);
            let all = if let V::Map(m) = clips_root { Some(m.iter()) } else { None };
            (read_clips(clips_root, &ctx), read_session(&roots, all.into_iter().flatten(), &ctx, meta))
        }
    };
    let markers = read_markers_root(&roots, &ctx);
    let sections = sections_of(&markers);

    // Mix groups, files, folders.
    let mut mix_groups: Vec<MixGroup> = vec![];
    if let Some(V::Map(m)) = roots.get("mixGroups") {
        for (id, g) in m.iter() {
            if !matches!(g, V::Map(_) | V::List(_)) || truthy(mget(g, "deleted")) { continue; }
            mix_groups.push(MixGroup { id: id.clone(), name: or_str(mget(g, "name")).unwrap_or_else(|| "Mix".into()), color: or_int(mget(g, "color")).unwrap_or(0), on: !matches!(mget(g, "on"), Some(V::Bool(false))) });
        }
    }
    mix_groups.sort_by(|a, b| a.id.cmp(&b.id));
    let mut files: Vec<ProjectFile> = vec![];
    if let Some(V::Map(m)) = roots.get("files") {
        for (hash, v) in m.iter() {
            if let Some(f) = or(&PEER.file, Some(v)) {
                files.push(ProjectFile {
                    hash: hash.clone(), name: f["name"].as_str().unwrap().into(), frames: f["frames"].as_f64().unwrap(),
                    folder: f["folder"].as_str().map(str::to_string), by: f["by"].as_str().unwrap().into(), at: f["at"].as_f64().unwrap(),
                    deleted: f.get("deleted").and_then(Value::as_bool).unwrap_or(false), stamp: f.get("stamp").and_then(Value::as_f64),
                });
            }
        }
    }
    files.sort_by(|a, b| a.hash.cmp(&b.hash));
    let mut folders: Vec<ProjectFolder> = vec![];
    if let Some(V::Map(m)) = roots.get("folders") {
        for (id, v) in m.iter() {
            if let Some(f) = or(&PEER.folder, Some(v)) { folders.push(ProjectFolder { id: id.clone(), name: f["name"].as_str().unwrap().into(), pos: f["pos"].as_f64().unwrap() }); }
        }
    }
    folders.sort_by(|a, b| sorted_cmp(a.pos, b.pos).then_with(|| a.name.cmp(&b.name)));

    // Meta.
    let scale = mget(meta, "scale").and_then(|v| {
        let r = num(mget(v, "root"))?;
        let m = text(mget(v, "mode"))?;
        (r >= 0.0 && r < 12.0).then(|| Scale { root: r, mode: m })
    });
    let grooves: Vec<Value> = match mget(meta, "grooves") {
        Some(V::List(l)) => l.iter().filter(|g| text(mget(g, "name")).is_some() && matches!(mget(g, "offsets"), Some(V::List(_))) && matches!(mget(g, "accents"), Some(V::List(_)))).map(json).collect(),
        _ => vec![],
    };
    let picture = read_picture(&roots, meta, &tracks, &video, &guide);
    let notes = doc.get_text("notes").to_string();
    let agent_decisions = match roots.get("agentDecisions") { Some(V::List(l)) => l.iter().map(json).collect(), _ => vec![] };
    let mut meta_extra = Map::new();
    if let V::Map(m) = meta {
        let mut ks: Vec<_> = m.iter().collect();
        ks.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in ks { if !META_KEYS.contains(&k.as_str()) { meta_extra.insert(k.clone(), json(v)); } }
    }
    let mut roots_extra = Map::new();
    let unknown: Vec<&String> = names.iter().filter(|n| !KNOWN_ROOTS.contains(&n.as_str()) && !n.starts_with("dt:")).collect();
    if !unknown.is_empty() {
        let all = doc.get_deep_value();
        for n in unknown { if let Some(v) = mget(&all, n) { roots_extra.insert(n.clone(), json(v)); } }
    }
    let name = or_str(mget(meta, "name")).filter(|s| !s.is_empty()).unwrap_or(inp.name_hint);
    let comments = inp.comments.map(crate::comments::read_comments).unwrap_or_default();
    let tempo_points = ctx.tempo.points.clone();
    let sig_changes = ctx.tempo.sigs.clone();
    Song {
        project_id: inp.project_id, name, bpm, rate, sig, master_id, tempo_points, sig_changes, tracks, returns, main, routes, clips,
        auto_lanes, markers, sections, mix_groups, files, folders, scale, grooves,
        score_plan: mget(meta, "scorePlan").map(json),
        picture, session, notes, agent_decisions, shifts: shift_out, comments, versions: inp.versions, plugins: inp.plugins, meta_extra, roots_extra,
        tempo: Some(ctx.tempo),
    }
}

fn read_picture(roots: &Roots, meta: &V, tracks: &[Track], video: &Option<Value>, guide: &Option<Value>) -> Picture {
    let cuts_raw = or(&PEER.video_cuts, mget(meta, "videoCuts"));
    let cuts: Vec<f64> = match (video, &cuts_raw) {
        (Some(v), Some(c)) if c["id"] == v["id"] => c["at"].as_array().unwrap().iter().filter_map(Value::as_f64).collect(),
        _ => vec![],
    };
    let copy = match (video, or(&PEER.video_copy, mget(meta, "videoCopy"))) { (Some(v), Some(c)) if c["id"] == v["id"] => Some(c), _ => None };
    let mut versions: Vec<Value> = vec![];
    if let Some(v) = video {
        let all = or(&PEER.video_versions, mget(meta, "videoVersions")).map(|a| a.as_array().unwrap().clone()).unwrap_or_default();
        let now = serde_json::json!({ "v": v, "cuts": if cuts.is_empty() { Value::Null } else { Value::from(cuts.clone()) }, "copy": copy });
        versions = if all.iter().any(|x| x["v"]["id"] == v["id"]) { all.into_iter().map(|x| if x["v"]["id"] == v["id"] { now.clone() } else { x }).collect() } else { all.into_iter().chain([now]).collect() };
    }
    let guide_track = match (video, guide) { (Some(v), Some(g)) if g["id"] == v["id"] && tracks.iter().any(|t| Some(t.id.as_str()) == g["track"].as_str()) => g["track"].as_str().map(str::to_string), _ => None };
    let pops = or(&PEER.video_pops, mget(meta, "videoPops")).filter(|p| video.is_some() && tracks.iter().any(|t| Some(t.id.as_str()) == p["track"].as_str())).and_then(|p| p["track"].as_str().map(str::to_string));
    let mut code_text = BTreeMap::new();
    if let Some(V::Map(m)) = roots.get("pictureCode") { for (k, v) in m.iter() { if let V::String(s) = v { code_text.insert(k.clone(), s.to_string()); } } }
    Picture {
        video: video.clone(), rate: or(&PEER.video_rate, mget(meta, "videoRate")), at: or_num(mget(meta, "videoAt")).unwrap_or(0.0).max(0.0), cuts, copy,
        versions, guide: guide_track, pops, start_tc: or(&PEER.start_tc, mget(meta, "startTc")), locked: or_bool(mget(meta, "videoLock")).unwrap_or(false), code_text,
    }
}
