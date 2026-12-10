//! The Theme tuner's controls (Leo 2026-12-04, "lets do 1,2" on quick theme testing; in Settings › Theme since Leo
//! 2026-12-08, "add this to theme in settings"): a theme to start from, its mode, its seeds as drag values (held and
//! moved up or down, Shift finer) and its track colors, each color's L, C and H. Every move writes the custom theme
//! (kit::theme_live) and every window redraws in it. Togeda Settings › Theme and the lab's Theme tuner page draw the
//! same controls; the lab adds its previews, contrast and Save as Theme.
use crate::kit::{self, Seg, Select, theme, theme_derive, theme_live};
use gpui::{AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px};
use serde_json::{Map, Value};

/// Where a seed sits in a theme's JSON: a number, a number in a list, or one of an oklch() string's L, C, H.
#[derive(Clone, Copy)]
enum At { Num(&'static str), Arr(&'static str, usize), Ok(&'static str, usize), Pal(usize, usize) }

/// One drag value: its words, where it sits, its range and how many decimals it shows.
#[derive(Clone, Copy)]
pub struct Seed { pub label: &'static str, at: At, pub lo: f32, pub hi: f32, pub dp: usize }

pub const SEEDS: &[Seed] = &[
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
pub fn seed_at(i: usize) -> Seed {
    if i < SEEDS.len() { return SEEDS[i]; }
    let (c, k) = ((i - SEEDS.len()) / 3, (i - SEEDS.len()) % 3);
    Seed { label: ["L", "C", "H"][k], at: At::Pal(c, k), lo: 0.0, hi: [100.0, 0.37, 360.0][k], dp: [1, 3, 0][k] }
}

/// A view that shows the tuner (the lab, Togeda Settings).
pub trait Tunes: 'static + Sized {
    fn tuner(&self) -> &Tuner;
    fn tuner_mut(&mut self) -> &mut Tuner;
}

/// The tuner's state.
pub struct Tuner {
    /// The seeds being tuned (a tokens.json `themes` entry).
    pub seeds: Map<String, Value>,
    /// The theme they started from ("live": the custom theme's own file).
    pub base: SharedString,
    /// A drag in progress: (seed, pointer y, value then as 0..1).
    pub drag: Option<(usize, f32, f32)>,
    /// The theme whose palette was picked over these seeds ("" none).
    pub pal_from: SharedString,
    pub name: Entity<kit::TextField>,
    /// What the last write or save said ("" nothing).
    pub said: String,
}

/// The themes to start from: the shipped ones (`themes`, Paper only for now), then `theme-starts`, the ones the app
/// had until Leo 2026-12-05 ("keep only paper theme for now"), kept for tuning (the d3 schemes among them).
pub fn seeded() -> Vec<(String, String, Map<String, Value>)> {
    let t = theme_derive::tokens();
    ["themes", "theme-starts"].iter().filter_map(|g| t[g].as_object()).flat_map(|o| o.iter().filter_map(|(k, v)| {
        let m = v.as_object()?;
        m.contains_key("mode").then(|| (k.clone(), m.get("name").and_then(Value::as_str).unwrap_or(k).to_string(), m.clone()))
    })).collect()
}
fn live_seeds() -> Option<Map<String, Value>> { theme_live::read_seeds(&theme_live::path()).ok() }
pub fn slug(s: &str) -> String {
    let k: String = s.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    k.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn ok_parse(s: &str) -> [f32; 3] {
    let n: Vec<f32> = s.trim_start_matches("oklch(").trim_end_matches(')').split_whitespace().map(|p| p.trim_end_matches('%').parse().unwrap_or(0.0)).collect();
    [n.first().copied().unwrap_or(50.0), n.get(1).copied().unwrap_or(0.0), n.get(2).copied().unwrap_or(0.0)]
}
fn ok_write(v: [f32; 3]) -> String { format!("oklch({:.2}% {:.4} {:.1})", v[0], v[1], v[2]) }

impl Tuner {
    /// Starts from the theme in use, the custom theme's file when that is what's in use.
    pub fn new<V: 'static>(cx: &mut Context<V>) -> Self {
        let all = seeded();
        let want = theme::theme_key();
        let named = all.iter().find(|(k, ..)| k == want).map(|(k, _, m)| (k.clone(), m.clone()));
        let (base, seeds) = match (named, live_seeds()) {
            (Some(t), _) if want != theme_live::KEY => t,
            (_, Some(m)) => (theme_live::KEY.to_string(), m),
            (t, None) => t.or_else(|| all.first().map(|(k, _, m)| (k.clone(), m.clone()))).unwrap_or_default(),
        };
        let n = seeds.get("name").and_then(Value::as_str).unwrap_or("My theme").to_string();
        let name = cx.new(|cx| { let mut t = kit::TextField::new("Theme name", cx).sm(); t.set_text(n, cx); t });
        Tuner { seeds, base: base.into(), drag: None, pal_from: SharedString::default(), name, said: String::new() }
    }

    pub fn get(&self, s: &Seed) -> f32 { seed_get(&self.seeds, s) }
    pub fn set(&mut self, s: &Seed, v: f32) { seed_set(&mut self.seeds, s, v) }

    /// Writes the custom theme and puts it in use for this Mac; every window redraws in it.
    pub fn write(&mut self, cx: &mut gpui::App) {
        let name = self.name.read(cx).text().trim().to_string();
        let mut m = self.seeds.clone();
        if !name.is_empty() { m.insert("name".into(), name.clone().into()); }
        let key = slug(if name.is_empty() { theme_live::KEY } else { &name });
        match theme_live::write(&key, &m) {
            Ok(()) => { if self.said.starts_with("Couldn't") { self.said.clear(); } }
            Err(e) => self.said = e,
        }
        cx.refresh_windows();
    }
    /// Starts again from theme `key` (or the custom file, "live"), written at once.
    pub fn start_from(&mut self, key: &str, cx: &mut gpui::App) {
        let pick = if key == theme_live::KEY { live_seeds() } else { seeded().into_iter().find(|(k, ..)| k == key).map(|t| t.2) };
        let Some(m) = pick else { return };
        let n = m.get("name").and_then(Value::as_str).unwrap_or("My theme").to_string();
        self.seeds = m;
        self.base = SharedString::from(key.to_string());
        self.pal_from = SharedString::default();
        self.name.update(cx, |t, cx| t.set_text(n, cx));
        self.write(cx);
    }
    /// Puts theme `key`'s track colors over these seeds.
    pub fn palette_from(&mut self, key: &str, cx: &mut gpui::App) {
        let Some(m) = seeded().into_iter().find(|(k, ..)| k == key).map(|t| t.2) else { return };
        for k in ["palette", "label"] { if let Some(x) = m.get(k) { self.seeds.insert(k.into(), x.clone()); } }
        self.seeds.insert("track".into(), serde_json::json!([0, 1]));
        self.pal_from = SharedString::from(key.to_string());
        self.write(cx);
    }
}

pub fn seed_get(seeds: &Map<String, Value>, s: &Seed) -> f32 {
    let f = |v: Option<&Value>| v.and_then(Value::as_f64).unwrap_or(0.0) as f32;
    match s.at {
        At::Num(k) => f(seeds.get(k)),
        At::Arr(k, i) => f(seeds.get(k).and_then(|a| a.get(i))).max(if k == "track" && i == 1 && seeds.get(k).is_none() { 1.0 } else { f32::MIN }),
        At::Ok(k, i) => ok_parse(seeds.get(k).and_then(Value::as_str).unwrap_or(if k == "label" { "oklch(20% 0 0)" } else { "oklch(60% 0.15 255)" }))[i],
        At::Pal(c, i) => ok_parse(seeds.get("palette").and_then(|p| p.get(c)).and_then(Value::as_str).unwrap_or("oklch(60% 0 0)"))[i],
    }
}
pub fn seed_set(seeds: &mut Map<String, Value>, s: &Seed, v: f32) {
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

/// A drag value: held and moved up or down (Shift finer), the custom theme written on every move.
fn drag_cell<V: Tunes>(v: &V, i: usize, cx: &mut Context<V>) -> gpui::Stateful<gpui::Div> {
    let s = seed_at(i);
    let val = v.tuner().get(&s);
    let held = v.tuner().drag.is_some_and(|d| d.0 == i);
    let w = if i < SEEDS.len() { theme::H_TRACK * 2.0 } else { theme::H_TRACK * 1.1 };
    div().id(("tune-seed", i)).debug_selector(move || format!("tune-seed-{i}")).flex().items_center().justify_between().gap(theme::sp(1.)).w(px(w))
        .cursor(gpui::CursorStyle::ResizeUpDown)
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |me, ev: &gpui::MouseDownEvent, _, cx| {
            let s = seed_at(i);
            let t = me.tuner_mut();
            t.drag = Some((i, f32::from(ev.position.y), (t.get(&s) - s.lo) / (s.hi - s.lo)));
            cx.notify();
        }))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.label))
        .child(kit::value::value_box(format!("{:.*}", s.dp, val)).when(held, |d| d.bg(theme::c(theme::ACCENT)).text_color(theme::c(theme::ON_ACCENT))))
}

/// The tuner's controls, for a page to lay out.
pub struct Parts {
    /// Start from: every theme to start from (and the custom file).
    pub from: AnyElement,
    /// Dark | Light.
    pub mode: AnyElement,
    /// The seeds as drag values.
    pub seeds: gpui::Div,
    /// The track palette: a theme's palette to put over these seeds, then each color's L, C and H.
    pub palette: gpui::Div,
    /// A line when the palette moves with Tracks L and C.
    pub palette_note: Option<gpui::Div>,
}

/// The controls of the tuner `v` holds.
pub fn parts<V: Tunes>(v: &V, cx: &mut Context<V>) -> Parts {
    let t = v.tuner();
    let small = |s: &str| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string());
    let mut from = Select::new("tune-from", t.base.clone()).width(theme::H_TRACK * 2.5);
    if theme_live::exists() { from = from.option(theme_live::KEY, "Custom"); }
    for (k, n, _) in seeded() { from = from.option(k, n); }
    let from = from.on_change(cx.listener(|me, v: &SharedString, _, cx| { me.tuner_mut().start_from(v, cx); cx.notify(); })).into_any_element();
    let mode = t.seeds.get("mode").and_then(Value::as_str).unwrap_or("dark").to_string();
    let mode = Seg::new("tune-mode", mode).small().item("dark", "Dark").item("light", "Light")
        .on_change(cx.listener(|me, v: &SharedString, _, cx| { let t = me.tuner_mut(); t.seeds.insert("mode".into(), v.to_string().into()); t.write(cx); cx.notify(); }))
        .into_any_element();

    let mut seeds = div().flex().flex_wrap().gap_x(theme::sp(4.)).gap_y(theme::sp(1.));
    for i in 0..SEEDS.len() { seeds = seeds.child(drag_cell(v, i, cx)); }
    // A held value follows the pointer anywhere in the window (it soon leaves the value's own row), as a knob does.
    if t.drag.is_some() {
        let me = cx.entity();
        seeds = seeds.child(gpui::canvas(|_, _, _| {}, move |_, _, window, _| {
            let (m1, m2) = (me.clone(), me.clone());
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Bubble { return; }
                m1.update(cx, |me, cx| {
                    let t = me.tuner_mut();
                    let Some((k, y0, v0)) = t.drag else { return };
                    if ev.pressed_button != Some(gpui::MouseButton::Left) { t.drag = None; cx.notify(); return; }
                    let s = seed_at(k);
                    let n = kit::knob::drag(v0, y0 - f32::from(ev.position.y), ev.modifiers.shift);
                    t.set(&s, s.lo + n * (s.hi - s.lo));
                    t.write(cx);
                    cx.notify();
                });
            });
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Bubble { return; }
                m2.update(cx, |me, cx| { me.tuner_mut().drag = None; cx.notify(); });
            });
        }).absolute().size_0());
    }

    // The track palette (Leo 2026-12-04, "add in theme picker d3 pallette so i can play with it"): any theme's palette
    // (the d3 schemes too) over this theme's greys, then each color's L, C and H as drag values.
    let mut pick = Select::new("tune-palette", t.pal_from.clone()).width(theme::H_TRACK * 2.5).option("", "This theme's own");
    for (k, n, m) in seeded() { if m.contains_key("palette") { pick = pick.option(k, n); } }
    let pick = pick.on_change(cx.listener(|me, v: &SharedString, _, cx| { me.tuner_mut().palette_from(v, cx); cx.notify(); }));
    let mut palette = div().flex().flex_col().gap(theme::sp(1.)).child(div().flex().items_center().gap(theme::sp(2.)).child(small("Palette")).child(pick));
    let n_pal = t.seeds.get("palette").and_then(Value::as_array).map_or(0, Vec::len);
    if n_pal == 0 { palette = palette.child(small("This theme moves the shipped track colors (Tracks L and C): pick a palette to set each color.")); }
    let mut grid = div().flex().flex_wrap().gap_x(theme::sp(4.)).gap_y(theme::sp(1.));
    for c in 0..n_pal.min(project::KEPT.len()) {
        let raw = theme::TRACK[project::KEPT[c] as usize];
        let mut one = div().flex().items_center().gap(theme::sp(1.)).child(div().w(px(theme::H_CTL_SM)).h(px(theme::H_CTL_SM)).flex_none().bg(theme::c(raw)));
        for k in 0..3 { one = one.child(drag_cell(v, SEEDS.len() + c * 3 + k, cx)); }
        grid = grid.child(one);
    }
    let palette = palette.child(grid);
    let palette_note = t.seeds.contains_key("palette").then(|| small("This theme lists its own track colors (palette): Tracks L and C move them all together."));
    Parts { from, mode, seeds, palette, palette_note }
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

    /// Every drag value reads back what it wrote, oklch strings included, and stays in the seeds the derivation reads.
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

    /// A tuned file makes a theme with no Node: the same number of colors as a shipped one, the page moved.
    #[test]
    fn a_tuned_file_derives_in_the_app() {
        let (_, _, mut m) = seeded().into_iter().find(|(k, ..)| k == "paper").unwrap();
        m.insert("page".into(), 80.into());
        m.insert("key".into(), "tuned".into());
        let f = std::env::temp_dir().join(format!("togeda-tuned-{}.json", std::process::id()));
        std::fs::write(&f, serde_json::to_string(&Value::Object(m)).unwrap()).unwrap();
        let d = theme_live::derive(&f).unwrap();
        let _ = std::fs::remove_file(&f);
        assert!(d.light());
        assert_eq!(d.cols().len(), theme::THEMES[0].cols.len());
        assert_ne!(d.cols(), theme::THEMES[0].cols, "the page moved the greys");
    }
}
