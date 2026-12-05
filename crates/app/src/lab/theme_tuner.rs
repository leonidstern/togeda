//! The Theme tuner (Leo 2026-12-04, "lets do 1,2" on quick theme testing): a theme's seeds as drag values, Live's way
//! (held and moved up or down, Shift finer), written to the live theme file (kit::theme_live) on every move, so the
//! lab and a running app redraw in it within a second. Under the seeds: every kept track color on a clip and a track
//! head, and the WCAG contrast of the theme in use, low ones marked. Save as Theme puts the seeds into
//! design/tokens.json `themes` (tokens.mjs `--save`), which a build then ships.
use super::{Lab, say, section, waves};
use crate::kit::{self, Push, Seg, Select, Tone, theme, theme::Col, theme_live};
use gpui::{AnyElement, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::FluentBuilder, px};
use serde_json::{Map, Value};

/// Where a seed sits in a theme's JSON: a number, a number in a list, or one of an oklch() string's L, C, H.
#[derive(Clone, Copy)]
enum At { Num(&'static str), Arr(&'static str, usize), Ok(&'static str, usize), Pal(usize, usize) }

/// One drag value: its words, where it sits, its range and how many decimals it shows.
#[derive(Clone, Copy)]
struct Seed { label: &'static str, at: At, lo: f32, hi: f32, dp: usize }

const SEEDS: &[Seed] = &[
    Seed { label: "Hue", at: At::Num("hue"), lo: 0.0, hi: 360.0, dp: 0 },
    Seed { label: "Tint", at: At::Num("tint"), lo: 0.0, hi: 0.04, dp: 3 },
    Seed { label: "Page L", at: At::Num("page"), lo: 0.0, hi: 100.0, dp: 1 },
    Seed { label: "Float L", at: At::Num("float"), lo: 0.0, hi: 100.0, dp: 1 },
    Seed { label: "Fill steps", at: At::Num("steps"), lo: 0.3, hi: 3.0, dp: 2 },
    Seed { label: "Text", at: At::Arr("fg", 0), lo: 0.0, hi: 1.0, dp: 2 },
    Seed { label: "Text 2", at: At::Arr("fg", 1), lo: 0.0, hi: 1.0, dp: 2 },
    Seed { label: "Text 3", at: At::Arr("fg", 2), lo: 0.0, hi: 1.0, dp: 2 },
    Seed { label: "Accent L", at: At::Ok("accent", 0), lo: 0.0, hi: 100.0, dp: 1 },
    Seed { label: "Accent C", at: At::Ok("accent", 1), lo: 0.0, hi: 0.37, dp: 3 },
    Seed { label: "Accent H", at: At::Ok("accent", 2), lo: 0.0, hi: 360.0, dp: 0 },
    Seed { label: "Selection L", at: At::Ok("sel", 0), lo: 0.0, hi: 100.0, dp: 1 },
    Seed { label: "Selection C", at: At::Ok("sel", 1), lo: 0.0, hi: 0.37, dp: 3 },
    Seed { label: "Selection H", at: At::Ok("sel", 2), lo: 0.0, hi: 360.0, dp: 0 },
    Seed { label: "Tracks L ±", at: At::Arr("track", 0), lo: -30.0, hi: 30.0, dp: 1 },
    Seed { label: "Tracks C ×", at: At::Arr("track", 1), lo: 0.0, hi: 2.0, dp: 2 },
    Seed { label: "Label L", at: At::Ok("label", 0), lo: 0.0, hi: 100.0, dp: 1 },
];

/// Drag value `i`: a theme seed, or past them each track color's L, C and H (the palette, in slot order).
fn seed_at(i: usize) -> Seed {
    if i < SEEDS.len() { return SEEDS[i]; }
    let (c, k) = ((i - SEEDS.len()) / 3, (i - SEEDS.len()) % 3);
    Seed { label: ["L", "C", "H"][k], at: At::Pal(c, k), lo: 0.0, hi: [100.0, 0.37, 360.0][k], dp: [1, 3, 0][k] }
}

/// The tuner's state, kept in the Lab.
pub struct Tuner {
    /// The seeds being tuned (a tokens.json `themes` entry).
    seeds: Map<String, Value>,
    /// The theme they started from.
    base: SharedString,
    /// A drag in progress: (seed, pointer y, value then as 0..1).
    drag: Option<(usize, f32, f32)>,
    /// The theme whose palette was picked over these seeds ("" none).
    pal_from: SharedString,
    name: Entity<kit::TextField>,
    said: String,
}

fn tokens() -> Value {
    std::fs::read_to_string(theme_live::repo().join("design/tokens.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}
/// The themes to start from: the shipped ones (`themes`, Paper only for now), then `theme-starts`, the ones the app
/// had until Leo 2026-12-05 ("keep only paper theme for now"), kept for tuning (the d3 schemes among them).
fn seeded() -> Vec<(String, String, Map<String, Value>)> {
    let t = tokens();
    ["themes", "theme-starts"].iter().filter_map(|g| t[g].as_object()).flat_map(|o| o.iter().filter_map(|(k, v)| {
        let m = v.as_object()?;
        m.contains_key("mode").then(|| (k.clone(), m.get("name").and_then(Value::as_str).unwrap_or(k).to_string(), m.clone()))
    })).collect()
}
fn live_seeds() -> Option<Map<String, Value>> {
    let mut m = serde_json::from_str::<Value>(&std::fs::read_to_string(theme_live::path()).ok()?).ok()?.as_object()?.clone();
    m.remove("key");
    m.contains_key("mode").then_some(m)
}
fn slug(s: &str) -> String {
    let k: String = s.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    k.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn ok_parse(s: &str) -> [f32; 3] {
    let n: Vec<f32> = s.trim_start_matches("oklch(").trim_end_matches(')').split_whitespace().map(|p| p.trim_end_matches('%').parse().unwrap_or(0.0)).collect();
    [n.first().copied().unwrap_or(50.0), n.get(1).copied().unwrap_or(0.0), n.get(2).copied().unwrap_or(0.0)]
}
fn ok_write(v: [f32; 3]) -> String { format!("oklch({:.2}% {:.4} {:.1})", v[0], v[1], v[2]) }

impl Tuner {
    pub fn new(cx: &mut Context<Lab>) -> Self {
        // Starts from the theme in use (`--theme`), the live file when that is what's in use.
        let all = seeded();
        let want = theme::theme_key();
        let named = all.iter().find(|(k, ..)| k == want).map(|(k, _, m)| (k.clone(), m.clone()));
        let (base, seeds) = match (named, live_seeds()) {
            (Some(t), _) if want != theme_live::KEY => t,
            (_, Some(m)) => ("live".to_string(), m),
            (t, None) => t.or_else(|| all.first().map(|(k, _, m)| (k.clone(), m.clone())))
                .unwrap_or_default(),
        };
        let n = seeds.get("name").and_then(Value::as_str).unwrap_or("My theme").to_string();
        let name = cx.new(|cx| { let mut t = kit::TextField::new("Theme name", cx).sm(); t.set_text(n, cx); t });
        Tuner { seeds, base: base.into(), drag: None, pal_from: SharedString::default(), name, said: String::new() }
    }

    fn get(&self, s: &Seed) -> f32 { seed_get(&self.seeds, s) }
    fn set(&mut self, s: &Seed, v: f32) { seed_set(&mut self.seeds, s, v) }

    /// Writes the live file and makes it the theme in use; the watcher reads it a moment later.
    fn write(&mut self, cx: &mut gpui::App) {
        let name = self.name.read(cx).text().trim().to_string();
        let mut m = self.seeds.clone();
        if !name.is_empty() { m.insert("name".into(), name.clone().into()); }
        let mut out = Map::new();
        out.insert("key".into(), slug(if name.is_empty() { "live" } else { &name }).into());
        out.extend(m);
        let text = serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default() + "\n";
        match std::fs::write(theme_live::path(), text) {
            Ok(()) => { if theme::theme_key() != theme_live::KEY { theme::set_theme(theme_live::KEY); } }
            Err(e) => self.said = format!("Couldn't write {}: {e}", theme_live::path().display()),
        }
    }
}

fn seed_get(seeds: &Map<String, Value>, s: &Seed) -> f32 {
    let f = |v: Option<&Value>| v.and_then(Value::as_f64).unwrap_or(0.0) as f32;
    match s.at {
        At::Num(k) => f(seeds.get(k)),
        At::Arr(k, i) => f(seeds.get(k).and_then(|a| a.get(i))).max(if k == "track" && i == 1 && seeds.get(k).is_none() { 1.0 } else { f32::MIN }),
        At::Ok(k, i) => ok_parse(seeds.get(k).and_then(Value::as_str).unwrap_or(if k == "label" { "oklch(20% 0 0)" } else { "oklch(60% 0.15 255)" }))[i],
        At::Pal(c, i) => ok_parse(seeds.get("palette").and_then(|p| p.get(c)).and_then(Value::as_str).unwrap_or("oklch(60% 0 0)"))[i],
    }
}
fn seed_set(seeds: &mut Map<String, Value>, s: &Seed, v: f32) {
    let r = |x: f32| (x as f64 * 10f64.powi(s.dp as i32 + 1)).round() / 10f64.powi(s.dp as i32 + 1);
    match s.at {
        At::Num(k) => { seeds.insert(k.into(), r(v).into()); }
        At::Arr(k, i) => {
            let dflt: Vec<Value> = if k == "track" { vec![0.into(), 1.into()] } else { vec![1.into(), 0.7.into(), 0.5.into()] };
            let a = seeds.entry(k).or_insert(Value::Array(dflt));
            if let Some(a) = a.as_array_mut() && i < a.len() { a[i] = r(v).into(); }
        }
        At::Ok(k, i) => { let mut o = ok_parse(seeds.get(k).and_then(Value::as_str).unwrap_or("oklch(50% 0 0)")); o[i] = v; seeds.insert(k.into(), ok_write(o).into()); }
        At::Pal(c, i) => {
            if let Some(p) = seeds.get_mut("palette").and_then(Value::as_array_mut) && let Some(e) = p.get_mut(c) {
                let mut o = ok_parse(e.as_str().unwrap_or("oklch(60% 0 0)"));
                o[i] = v;
                *e = ok_write(o).into();
            }
        }
    }
}

/// WCAG relative luminance of an sRGB color.
fn lum(c: [f32; 3]) -> f32 {
    let f = |v: f32| { let v = v / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
fn ratio(a: [f32; 3], b: [f32; 3]) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
fn rgb(x: u32) -> [f32; 3] { [((x >> 16) & 255) as f32, ((x >> 8) & 255) as f32, (x & 255) as f32] } // ds-ok: contrast maths on the theme's own rgb
/// A token (soft ones laid over `under`) as sRGB.
fn over(t: Col, under: [f32; 3]) -> [f32; 3] {
    let c = t.now();
    let s = rgb(c.rgb); // ds-ok: contrast maths on the theme's own rgb
    [0, 1, 2].map(|i| s[i] * c.a + under[i] * (1.0 - c.a))
}
fn hexish(c: [f32; 3]) -> Hsla { theme::c(((c[0].round() as u32) << 16) | ((c[1].round() as u32) << 8) | c[2].round() as u32) }

/// A drag value: held and moved up or down (Shift finer), the live file written on every move.
fn drag_cell(lab: &Lab, i: usize, cx: &mut Context<Lab>) -> gpui::Stateful<gpui::Div> {
    let s = seed_at(i);
    let v = lab.tuner.get(&s);
    let held = lab.tuner.drag.is_some_and(|d| d.0 == i);
    let w = if i < SEEDS.len() { theme::H_TRACK * 2.0 } else { theme::H_TRACK * 1.1 };
    div().id(("tune-seed", i)).debug_selector(move || format!("tune-seed-{i}")).flex().items_center().justify_between().gap(theme::sp(1.)).w(px(w))
        .cursor(gpui::CursorStyle::ResizeUpDown)
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |me, ev: &gpui::MouseDownEvent, _, cx| {
            let s = seed_at(i);
            me.tuner.drag = Some((i, f32::from(ev.position.y), (me.tuner.get(&s) - s.lo) / (s.hi - s.lo)));
            cx.notify();
        }))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.label))
        .child(kit::value::value_box(format!("{:.*}", s.dp, v)).when(held, |d| d.bg(theme::c(theme::ACCENT)).text_color(theme::c(theme::ON_ACCENT))))
}

/// The tuner page.
pub fn page(lab: &mut Lab, _: &mut Window, cx: &mut Context<Lab>) -> AnyElement {
    let reads = theme_live::GENERATION.load(std::sync::atomic::Ordering::Relaxed);
    let small = |s: String| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s);

    // ---- what it starts from, the mode, the name, Save
    let themes = seeded();
    let mut from = Select::new("tune-from", lab.tuner.base.clone()).width(theme::H_TRACK * 2.5);
    if theme_live::exists() { from = from.option("live", "Live file"); }
    for (k, n, _) in &themes { from = from.option(k.clone(), n.clone()); }
    let from = from.on_change(cx.listener(|me, v: &SharedString, _, cx| {
        let pick = if v == "live" { live_seeds() } else { seeded().into_iter().find(|(k, ..)| k == v.as_ref()).map(|t| t.2) };
        if let Some(m) = pick {
            let n = m.get("name").and_then(Value::as_str).unwrap_or("My theme").to_string();
            me.tuner.seeds = m;
            me.tuner.base = v.clone();
            me.tuner.pal_from = SharedString::default();
            me.tuner.name.update(cx, |t, cx| t.set_text(n, cx));
            me.tuner.write(cx);
            cx.notify();
        }
    }));
    let mode = lab.tuner.seeds.get("mode").and_then(Value::as_str).unwrap_or("dark").to_string();
    let mode = Seg::new("tune-mode", mode).small().item("dark", "Dark").item("light", "Light")
        .on_change(cx.listener(|me, v: &SharedString, _, cx| { me.tuner.seeds.insert("mode".into(), v.to_string().into()); me.tuner.write(cx); cx.notify(); }));
    let name_now = lab.tuner.name.read(cx).text().trim().to_string();
    let key = slug(&name_now);
    let save = Push::new("tune-save", format!("Save as Theme “{}”", if name_now.is_empty() { "…" } else { &name_now })).tone(Tone::Main).small()
        .disabled(key.is_empty() || key == theme_live::KEY)
        .on_click(cx.listener(|me, _, _, cx| {
            me.tuner.write(cx);
            me.tuner.said = match theme_live::save_to_tokens() {
                Ok(_) => "Saved into design/tokens.json themes; theme.rs and theme.css are written: build to ship it.".into(),
                Err(e) => format!("Not saved: {e}"),
            };
            cx.notify();
        }));
    let use_it = Push::new("tune-use", "Show in Live file").small().text().disabled(theme::theme_key() == theme_live::KEY)
        .on_click(cx.listener(|me, _, _, cx| { me.tuner.write(cx); cx.notify(); }));
    say(lab, "Theme tuner · Start from");
    say(lab, "Theme tuner · Mode");
    say(lab, "Theme tuner · Name");
    say(lab, "Theme tuner · Save as Theme");
    let err = theme_live::LAST_ERROR.lock().unwrap().clone();
    let status = match (&err, lab.tuner.said.as_str()) {
        (Some(e), _) => format!("The live file didn't read: {e}"),
        (None, "") => format!("In use: {} · {} · read {reads} times", theme::theme().name, theme_live::path().strip_prefix(theme_live::repo()).map(|p| p.display().to_string()).unwrap_or_else(|_| theme_live::path().display().to_string())),
        (None, s) => s.to_string(),
    };
    let top = div().flex().flex_col().gap(theme::sp(2.))
        .child(div().flex().items_center().gap(theme::sp(3.)).flex_wrap()
            .child(small("Start from".into())).child(from)
            .child(small("Mode".into())).child(mode)
            .child(small("Name".into())).child(div().w(px(theme::H_TRACK * 2.0)).child(lab.tuner.name.clone()))
            .child(save).child(use_it))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if err.is_some() { theme::DANGER } else { theme::FG_3 })).child(status));

    // ---- the seeds, as drag values
    let mut grid = div().flex().flex_wrap().gap_x(theme::sp(4.)).gap_y(theme::sp(1.));
    for (i, s) in SEEDS.iter().enumerate() {
        say(lab, format!("Theme tuner · Seeds · {} · {:.*}", s.label, s.dp, lab.tuner.get(s)));
        grid = grid.child(drag_cell(lab, i, cx));
    }
    // A held value follows the pointer anywhere in the window (it soon leaves the value's own row), as a knob does.
    if lab.tuner.drag.is_some() {
        let me = cx.entity();
        grid = grid.child(gpui::canvas(|_, _, _| {}, move |_, _, window, _| {
            let (m1, m2) = (me.clone(), me.clone());
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Bubble { return; }
                m1.update(cx, |me, cx| {
                    let Some((k, y0, v0)) = me.tuner.drag else { return };
                    if ev.pressed_button != Some(gpui::MouseButton::Left) { me.tuner.drag = None; cx.notify(); return; }
                    let s = seed_at(k);
                    let n = kit::knob::drag(v0, y0 - f32::from(ev.position.y), ev.modifiers.shift);
                    me.tuner.set(&s, s.lo + n * (s.hi - s.lo));
                    me.tuner.write(cx);
                    cx.notify();
                });
            });
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Bubble { return; }
                m2.update(cx, |me, cx| { me.tuner.drag = None; cx.notify(); });
            });
        }).absolute().size_0());
    }
    // ---- the track palette (Leo 2026-12-04, "add in theme picker d3 pallette so i can play with it"): any theme's
    // palette (the d3 schemes too) over this theme's greys, then each color's L, C and H as drag values.
    let pals: Vec<(String, String)> = seeded().into_iter().filter(|(_, _, m)| m.contains_key("palette")).map(|(k, n, _)| (k, n)).collect();
    let mut pick = Select::new("tune-palette", lab.tuner.pal_from.clone()).width(theme::H_TRACK * 2.5);
    pick = pick.option("", "This theme's own");
    for (k, n) in &pals { pick = pick.option(k.clone(), n.clone()); }
    let pick = pick.on_change(cx.listener(|me, v: &SharedString, _, cx| {
        let from = seeded().into_iter().find(|(k, ..)| k == v.as_ref()).map(|t| t.2);
        if let Some(m) = from {
            for k in ["palette", "label"] { if let Some(x) = m.get(k) { me.tuner.seeds.insert(k.into(), x.clone()); } }
            me.tuner.seeds.insert("track".into(), serde_json::json!([0, 1]));
            me.tuner.pal_from = v.clone();
            me.tuner.write(cx);
        }
        cx.notify();
    }));
    say(lab, "Theme tuner · Track palette");
    let mut pal_rows = div().flex().flex_col().gap(theme::sp(1.)).child(div().flex().items_center().gap(theme::sp(2.)).child(small("Palette".into())).child(pick));
    let n_pal = lab.tuner.seeds.get("palette").and_then(Value::as_array).map_or(0, Vec::len);
    if n_pal == 0 { pal_rows = pal_rows.child(small("This theme moves the shipped track colors (Tracks L and C): pick a palette to set each color.".into())); }
    let mut pal_grid = div().flex().flex_wrap().gap_x(theme::sp(4.)).gap_y(theme::sp(1.));
    for c in 0..n_pal.min(project::KEPT.len()) {
        let raw = theme::TRACK[project::KEPT[c] as usize];
        let mut one = div().flex().items_center().gap(theme::sp(1.)).child(div().w(px(theme::H_CTL_SM)).h(px(theme::H_CTL_SM)).flex_none().bg(theme::c(raw)));
        for k in 0..3 { one = one.child(drag_cell(lab, SEEDS.len() + c * 3 + k, cx)); }
        pal_grid = pal_grid.child(one);
    }
    let pal_rows = pal_rows.child(pal_grid);
    let palette_note = lab.tuner.seeds.contains_key("palette").then(|| small("This theme lists its own track colors (palette): Tracks L and C move them all together.".into()));

    // ---- the track colors: a head and a clip each
    let page_rgb = over(theme::PAGE, [0.0; 3]);
    let mut tracks = div().flex().flex_col().gap(theme::sp(0.5));
    let sounds = [waves::Sound::Drums, waves::Sound::Bass, waves::Sound::Keys, waves::Sound::Vocal, waves::Sound::Pad];
    let names = ["Drums", "Bass", "Keys", "Vocal", "Pad", "Gtr", "Synth", "Strings", "FX", "Room"];
    let mut contrast_tracks = vec![];
    for (k, slot) in project::KEPT.iter().enumerate() {
        let raw = theme::TRACK[*slot as usize];
        let fill = rgb(theme::track_now(raw)); // ds-ok: contrast maths on the theme's own rgb
        let label = over(theme::LABEL.alpha(crate::app::draw::clip_name_a()), fill); // the clip's name as drawn: faint
        // The waveform as app/draw.rs draws it: the track color toward the edge black by the theme's ink.
        let e = rgb(theme::track_ink_to()); // ds-ok: contrast maths on the theme's own rgb
        let ink = { let r = rgb(raw); [0, 1, 2].map(|i| (r[i] * (1.0 - theme::track_ink()) + e[i] * theme::track_ink()).floor()) }; // ds-ok: contrast maths on the theme's own rgb
        contrast_tracks.push((names[k], ratio(label, fill), ratio(ink, fill)));
        say(lab, format!("Theme tuner · Tracks · {}", names[k]));
        let head = div().flex().items_center().gap(theme::sp(1.)).w(px(theme::H_TRACK * 2.5)).h(px(theme::H_TRACK - 2.0)).flex_none()
            .bg(theme::c(theme::FILL_2))
            .child(div().flex().items_center().justify_center().w(px(theme::H_CTL_SM)).h(px(theme::H_CTL_SM)).flex_none().bg(theme::c(raw))
                .text_size(px(theme::T_XS)).text_color(theme::c(theme::LABEL)).child((k + 1).to_string()))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(names[k]));
        let shown = waves::shown(waves::clip(&format!("tune{k}"), names[k], Some(sounds[k % sounds.len()])), raw, Some(sounds[k % sounds.len()]));
        tracks = tracks.child(div().flex().items_center().gap(theme::sp(0.5)).child(head)
            .child(waves::draw_look(shown, theme::H_TRACK * 7.0, theme::H_TRACK - 2.0, theme::track_ink(), 1.0)));
    }

    // ---- audio clips with waveforms (Leo 2026-12-04, "show waveforms"): a drum loop, a bass and a vocal in every track
    // color, at a track's default height and a tall one, painted as the app paints a clip; they follow every drag.
    let audio = [(waves::Sound::Drums, "Drums"), (waves::Sound::Bass, "Bass"), (waves::Sound::Vocal, "Vocal")];
    let strip = |h: f32, tag: &str| {
        let mut row = div().flex().flex_wrap().gap(theme::sp(1.));
        for (k, slot) in project::KEPT.iter().enumerate() {
            let raw = theme::TRACK[*slot as usize];
            let (snd, n) = audio[k % audio.len()];
            let c = waves::shown(waves::clip(&format!("tune-{tag}{k}"), n, Some(snd)), raw, Some(snd));
            row = row.child(waves::draw_look(c, theme::H_TRACK * 3.5, h, theme::track_ink(), 1.0));
        }
        row
    };
    say(lab, "Theme tuner · Audio clips · default height and tall");
    let audio_clips = div().flex().flex_col().gap(theme::sp(2.)).child(strip(theme::H_TRACK - 2.0, "n")).child(strip(theme::H_TRACK * 2.5, "t"));

    // ---- contrast: WCAG ratios, low ones marked (text 4.5, Text 3 and graphics 3)
    let float_rgb = over(theme::FLOAT, [0.0; 3]);
    let well = over(theme::WELL, page_rgb);
    let surfaces = [("Page", page_rgb), ("Float", float_rgb), ("Well", well), ("Fill 2", over(theme::FILL_2, page_rgb)),
        ("Fill 3", over(theme::FILL_3, page_rgb)), ("Fill 4", over(theme::FILL_4, page_rgb))];
    let cell = |r: f32, min: f32, bg: [f32; 3], fg: [f32; 3]| {
        let low = r < min;
        div().w(px(theme::H_TRACK * 1.1)).flex_none().flex().items_center().gap(theme::sp(1.))
            .child(div().px(theme::sp(1.)).bg(hexish(bg)).text_color(hexish(fg)).text_size(px(theme::T_XS)).child("Aa"))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if low { theme::DANGER } else { theme::FG_2 }))
                .when(low, |d| d.font_weight(FontWeight::MEDIUM)).child(format!("{r:.1}{}", if low { " low" } else { "" })))
            .into_any_element()
    };
    let head_row = |cols: &[&str]| {
        let mut r = div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none());
        for c in cols { r = r.child(div().w(px(theme::H_TRACK * 1.1)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(c.to_string())); }
        r
    };
    let mut table = div().flex().flex_col().gap(theme::sp(1.)).child(head_row(&surfaces.map(|s| s.0)));
    let mut lows = 0;
    for (name, tok, min) in [("Text", theme::FG, 4.5), ("Text 2", theme::FG_2, 4.5), ("Text 3", theme::FG_3, 3.0)] {
        let mut r = div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("{name} (needs {min})")));
        for (sn, bg) in surfaces {
            let fg = over(tok, bg);
            let x = ratio(fg, bg);
            if x < min { lows += 1; }
            say(lab, format!("Theme tuner · Contrast · {name} on {sn} · {x:.1}"));
            r = r.child(cell(x, min, bg, fg));
        }
        table = table.child(r);
    }
    let mut tr = div().flex().flex_col().gap(theme::sp(1.)).child(head_row(&["Clip name (4.5)", "Waveform (3)"]));
    for (k, (n, l, w)) in contrast_tracks.iter().enumerate() {
        if *l < 4.5 { lows += 1; }
        if *w < 3.0 { lows += 1; }
        let raw = theme::TRACK[project::KEPT[k] as usize];
        let fill = rgb(theme::track_now(raw)); // ds-ok: contrast maths on the theme's own rgb
        let e = rgb(theme::track_ink_to()); // ds-ok: contrast maths on the theme's own rgb
        let ink = { let r = rgb(raw); [0, 1, 2].map(|i| (r[i] * (1.0 - theme::track_ink()) + e[i] * theme::track_ink()).floor()) }; // ds-ok: contrast maths on the theme's own rgb
        say(lab, format!("Theme tuner · Contrast · {n} · label {l:.1} · waveform {w:.1}"));
        tr = tr.child(div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(n.to_string()))
            .child(cell(*l, 4.5, fill, over(theme::LABEL.alpha(crate::app::draw::clip_name_a()), fill))).child(cell(*w, 3.0, fill, ink)));
    }
    let acc = over(theme::ACCENT, page_rgb);
    let on = over(theme::ON_ACCENT, acc);
    let a = ratio(on, acc);
    if a < 4.5 { lows += 1; }
    say(lab, format!("Theme tuner · Contrast · On accent · {a:.1}"));
    let accent = div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("On accent (4.5)")).child(cell(a, 4.5, acc, on));
    let sum = if lows == 0 { "Every pair passes.".to_string() } else { format!("{lows} pairs low (marked).") };

    div().flex().flex_col()
        .child(section("Theme", top))
        .child(section("Seeds: hold one and move up or down, Shift finer; each move writes the live file", div().flex().flex_col().gap(theme::sp(1.)).child(grid).children(palette_note)))
        .child(section("Track palette: any theme's (the d3 schemes too) over this theme's greys; each color's L, C and H", pal_rows))
        .child(section("Track colors: the head's number and the clip's name in Label, the waveform in the theme's ink", tracks))
        .child(section("Audio clips: drums, bass and vocal in each track color, a track's height and tall", audio_clips))
        .child(section(&format!("Contrast (WCAG): text on the surfaces · {sum}"), table))
        .child(section("Contrast: on each track color", tr))
        .child(section("Contrast: on the accent", accent))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track color's L, C and H are drag values past the seeds: moving one rewrites that palette entry only.
    #[test]
    fn a_palette_color_drags_by_its_own_l_c_h() {
        let mut m = Map::new();
        m.insert("palette".into(), serde_json::json!(["oklch(60.00% 0.1500 30.0)", "oklch(70.00% 0.1000 140.0)"]));
        let h = seed_at(SEEDS.len() + 3 + 2); // the second color's H
        assert_eq!(h.label, "H");
        assert!((seed_get(&m, &h) - 140.0).abs() < 1e-3);
        seed_set(&mut m, &h, 200.0);
        assert_eq!(m["palette"][1], "oklch(70.00% 0.1000 200.0)");
        assert_eq!(m["palette"][0], "oklch(60.00% 0.1500 30.0)");
    }

    /// The d3 schemes are in the Start from list, on Paper and on Graphite, each with its ten track colors.
    #[test]
    fn the_d3_schemes_are_themes_to_start_from() {
        let all = seeded();
        for k in ["paper-d3-tableau10", "graphite-d3-tableau10", "paper-d3-category10", "graphite-d3-observable10", "paper-d3-set1", "paper-d3-paired", "graphite-d3-accent"] {
            let (_, name, m) = all.iter().find(|(key, ..)| key == k).unwrap_or_else(|| panic!("{k}"));
            assert!(name.contains("d3"), "{name}");
            assert_eq!(m["palette"].as_array().map(Vec::len), Some(10), "{k}");
        }
    }

    /// Black on white is 21:1 and a color on itself 1:1 (WCAG's own ends).
    #[test]
    fn contrast_is_wcag() {
        assert!((ratio([0.0; 3], [255.0; 3]) - 21.0).abs() < 0.01);
        assert!((ratio([120.0, 30.0, 200.0], [120.0, 30.0, 200.0]) - 1.0).abs() < 1e-6);
    }

    /// Every drag value reads back what it wrote, oklch strings included, and stays in the seeds tokens.mjs reads.
    #[test]
    fn seeds_round_trip() {
        let (_, _, m) = seeded().into_iter().find(|(k, ..)| k == "paper").expect("paper in tokens.json");
        let mut t = m;
        for s in SEEDS {
            let v = s.lo + (s.hi - s.lo) * 0.37;
            seed_set(&mut t, s, v);
            assert!((seed_get(&t, s) - v).abs() <= 10f32.powi(-(s.dp as i32)), "{}: wrote {v}, read {}", s.label, seed_get(&t, s));
        }
        assert!(t["accent"].as_str().unwrap().starts_with("oklch("));
    }

    /// The tuner's file makes a theme through the same derivation as tokens.json's (kit::theme_live).
    #[test]
    fn a_tuned_file_derives() {
        if std::process::Command::new("node").arg("--version").output().is_err() { return; }
        let (_, _, mut m) = seeded().into_iter().find(|(k, ..)| k == "paper").unwrap();
        m.insert("hue".into(), 30.into());
        m.insert("key".into(), "tuned".into());
        let f = std::env::temp_dir().join(format!("togeda-tuned-{}.json", std::process::id()));
        std::fs::write(&f, serde_json::to_string(&Value::Object(m)).unwrap()).unwrap();
        let d = theme_live::derive(&f).unwrap();
        let _ = std::fs::remove_file(&f);
        assert!(d.light());
        assert_eq!(d.cols().len(), theme::THEMES[0].cols.len());
    }

}
