//! Our own menus: a pop-up list at least as wide as its button, same font size, rows 24 px, check marks for picks, a
//! key shown in grey, dividers. The owner keeps `open` and draws `Menu` inside a `deferred(anchored())` next to the
//! button; a click outside closes it. A submenu (`MenuItem::sub`) opens to the right of its row when the pointer is
//! over it, as the Mac's do.
//! Right-click menus are ours too, in every build (Leo 2026-12-05, "make right clicks menu ours too"; they were the
//! Mac's NSMenu): the owner draws `Menu` where the press was, and it takes the keyboard as the drop-downs do.
use super::states::{self, Control, State};
use super::theme;
use gpui::{App, Bounds, ElementId, Pixels, SharedString, Window, canvas, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;

pub enum MenuItem {
    Item { label: SharedString, key: Option<SharedString>, checked: bool, disabled: bool, act: Rc<dyn Fn(&mut Window, &mut App)> },
    Divider,
    Heading(SharedString),
    Sub { label: SharedString, items: Vec<MenuItem> },
    /// A row of color squares, no names (Leo 2026-12-01, "just colors no names"): `label` names the row for VoiceOver.
    Colors { label: SharedString, swatches: Vec<Swatch> },
}

/// One square of a color row: its color (None: the default, drawn hollow, such as Track Color for a clip), whether
/// it is the current one, and what picking it does.
pub struct Swatch { pub rgb: Option<u32>, pub on: bool, pub act: Rc<dyn Fn(&mut Window, &mut App)> }
impl Swatch {
    pub fn new(rgb: Option<u32>, on: bool, act: impl Fn(&mut Window, &mut App) + 'static) -> Self { Swatch { rgb, on, act: Rc::new(act) } }
}

/// The Finder is the Mac's: elsewhere a row says the folder instead ("Show in Finder" is "Show in Folder" on Linux).
/// The command keeps its name (its keys, `command_key`, the guide).
pub fn os_words(label: SharedString) -> SharedString {
    if cfg!(target_os = "macos") || !label.contains("Finder") {
        return label;
    }
    label.replace("in Finder", "in Folder").replace("Finder", "file manager").into()
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        MenuItem::Item { label: os_words(label.into()), key: None, checked: false, disabled: false, act: Rc::new(act) }
    }
    /// A row that opens `items` beside it.
    pub fn sub(label: impl Into<SharedString>, items: Vec<MenuItem>) -> Self { MenuItem::Sub { label: label.into(), items } }
    /// A row of color squares in the menu itself.
    pub fn colors(label: impl Into<SharedString>, swatches: Vec<Swatch>) -> Self { MenuItem::Colors { label: label.into(), swatches } }
    pub fn key(mut self, k: impl Into<SharedString>) -> Self {
        if let MenuItem::Item { key, .. } = &mut self { *key = Some(k.into()) }
        self
    }
    /// The key of the command `name` in this person's key set (`commands::key_label`), as the menu bar shows it: a row
    /// that runs a command never types its key by hand (another key set has another one).
    pub fn command_key(self, name: &str) -> Self {
        match crate::commands::key_label(name) { Some(k) => self.key(k), None => self }
    }
    /// A key the panel under the menu handles itself (the piano roll's Cmd+U, a lane's A), in the Mac's words.
    pub fn local_key(self, k: &'static str) -> Self { self.key(k) }
    pub fn checked(mut self, on: bool) -> Self {
        if let MenuItem::Item { checked, .. } = &mut self { *checked = on }
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if let MenuItem::Item { disabled, .. } = &mut self { *disabled = d }
        self
    }
}

/// The row a path names ("Ask Agent…", or "Timebase › Set All Tracks to Bars" into a submenu), with whether it is
/// greyed and what it does: shots' `pick:` runs a menu's row the way a click on it (ours or the Mac's) does.
pub fn find(items: &[MenuItem], path: &str) -> Option<(bool, Rc<dyn Fn(&mut Window, &mut App)>)> {
    let (head, rest) = match path.split_once('›') { Some((a, b)) => (a.trim(), Some(b.trim())), None => (path.trim(), None) };
    items.iter().find_map(|it| match (it, rest) {
        (MenuItem::Item { label, disabled, act, .. }, None) if label.as_ref() == head => Some((*disabled, act.clone())),
        (MenuItem::Sub { label, items }, Some(r)) if label.as_ref() == head => find(items, r),
        // A color row: "Clip Color › 3" is its third square, "Clip Color" the first that isn't the current one.
        (MenuItem::Colors { label, swatches }, r) if label.as_ref() == head => match r {
            Some(n) => swatches.get(n.parse::<usize>().ok()?.checked_sub(1)?),
            None => swatches.iter().find(|w| !w.on),
        }.map(|w| (false, w.act.clone())),
        _ => None,
    })
}

/// The rows' words, a submenu's as "Sub › Row", a greyed row with " (grey)" after it (shots' `state`).
pub fn labels(items: &[MenuItem]) -> Vec<String> {
    items.iter().flat_map(|it| match it {
        MenuItem::Item { label, disabled, .. } => vec![if *disabled { format!("{label} (grey)") } else { label.to_string() }],
        MenuItem::Sub { label, items } => labels(items).into_iter().map(|l| format!("{label} › {l}")).collect(),
        MenuItem::Colors { label, .. } => vec![label.to_string()],
        _ => vec![],
    }).collect()
}

/// The rules every menu keeps (web menuRules.ts `tidy`): no divider first, last or next to another, in submenus too.
/// `Menu` and `pop` tidy what they're given, so a builder can add a divider before each optional group.
pub fn tidy(items: Vec<MenuItem>) -> Vec<MenuItem> {
    let mut out: Vec<MenuItem> = Vec::with_capacity(items.len());
    for it in items {
        match it {
            MenuItem::Divider => if !matches!(out.last(), None | Some(MenuItem::Divider)) { out.push(MenuItem::Divider) },
            MenuItem::Sub { label, items } => out.push(MenuItem::Sub { label, items: tidy(items) }),
            other => out.push(other),
        }
    }
    while matches!(out.last(), Some(MenuItem::Divider)) { out.pop(); }
    out
}

/// What's wrong with a menu, as sentences (none: it keeps the rules; web menuRules.ts `menuProblems`): a label that
/// names a choice ("Loop On or Off", "A / B": a menu writes the state with a check mark or a label that flips), three
/// dots for an ellipsis, a click written in words in the key column (use the glyphs: "⌘-click"), a label twice in one
/// menu, a heading with nothing under it. Words in quotes may say anything.
pub fn problems(items: &[MenuItem]) -> Vec<String> {
    fn walk(items: &[MenuItem], at: &str, out: &mut Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        for (i, it) in items.iter().enumerate() {
            let (label, key) = match it {
                MenuItem::Item { label, key, .. } => (label.to_string(), key.as_ref().map(|k| k.to_string())),
                MenuItem::Sub { label, .. } | MenuItem::Colors { label, .. } => (label.to_string(), None),
                MenuItem::Heading(h) => {
                    if matches!(items.get(i + 1), None | Some(MenuItem::Divider) | Some(MenuItem::Heading(_))) { out.push(format!("{at}{h}: a heading with nothing under it")); }
                    continue;
                }
                MenuItem::Divider => continue,
            };
            let place = format!("{at}{label}");
            if !seen.insert(label.clone()) { out.push(format!("{place}: twice in one menu")); }
            let mut bare = String::new();
            let mut quoted = None::<char>;
            for c in label.chars() {
                match (quoted, c) {
                    (None, '“') => quoted = Some('”'),
                    (None, '"') => quoted = Some('"'),
                    (Some(q), c) if c == q => quoted = None,
                    (None, c) => bare.push(c),
                    _ => {}
                }
            }
            if bare.contains("On or Off") || bare.contains("Show or Hide") || bare.contains(" / ") {
                out.push(format!("{place}: a label that names a choice; give it a check mark or a label that flips"));
            }
            if label.ends_with("...") { out.push(format!("{place}: three dots instead of an ellipsis (…)")); }
            if key.as_deref().is_some_and(|k| ["Cmd-click", "Ctrl-click", "Control-click", "Option-click", "Alt-click", "Shift-click"].iter().any(|w| k.contains(w))) {
                out.push(format!("{place}: a click written in words; use the key glyphs"));
            }
            if let MenuItem::Sub { items, .. } = it { walk(items, &format!("{place} › "), out); }
        }
    }
    let mut out = vec![];
    walk(items, "", &mut out);
    out
}

/// Greys each row whose words `off` names (a command that can't run now), in submenus too; a row grey already stays.
pub fn grey(items: Vec<MenuItem>, off: &dyn Fn(&str) -> bool) -> Vec<MenuItem> {
    items.into_iter().map(|it| match it {
        MenuItem::Item { label, key, checked, disabled, act } => { let disabled = disabled || off(&label); MenuItem::Item { label, key, checked, disabled, act } }
        MenuItem::Sub { label, items } => MenuItem::Sub { label, items: grey(items, off) },
        other => other,
    }).collect()
}

/// A press outside an open pop-up (a menu, a drop-down, the Audio menu, a list over a card) only closes it, as in Live
/// and on the Mac (Leo 2026-12-07, a mixer strip's Output drop-down): nothing under the pointer acts on it, so a press on
/// the button that opened it closes it and doesn't open it again, and a press on a fader or a clip doesn't move it.
/// Called from the pop-up's `on_mouse_down_out`, which runs in the capture phase before any control's own press.
pub fn swallow(cx: &mut App) { cx.stop_propagation(); }

/// The name `shots` lists an open pop-up under (crate::targets, kind "popup"; state `popups`).
pub fn popup_name(id: &impl std::fmt::Display) -> String { format!("popup:{id}") }

#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    items: Vec<MenuItem>,
    min_w: f32,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    /// A submenu: its parent closes it on a click outside both.
    nested: bool,
    /// The rows' text size: a small Select's menu is as small as its button (web `smallItem`).
    size: f32,
    /// It takes the keyboard when it opens, every menu but a submenu (Leo 2026-12-04 drop-downs, 2026-12-05 right-click
    /// menus): Up and Down move along the rows (from the picked one), Return runs the row, Esc and Tab close, and typed
    /// letters go to the first row that starts with them.
    keys: bool,
    /// The picked row lights as it opens (a drop-down's current choice); a right-click menu opens with none lit, as
    /// the Mac's do (Leo 2026-12-07: a checked Snap to Grid stayed lit beside the row under the pointer).
    lit_pick: bool,
    /// The most it may be tall; past it the rows scroll (a drop-down keeps to the room under its button).
    max_h: Option<f32>,
}

/// A drop-down menu's keyboard (Leo 2026-12-02 option 1 on drop-downs, the kit's own menu): the row the arrows are on,
/// letters typed in the last second (type to select, as the Mac's pop-up buttons), and its focus.
/// The row is kept by its words too (`hi_label`: the words and which of the rows with those words, two takes may share a
/// name): an owner that builds the rows again each frame may put one ahead of it (Takes' greyed Comp row), and Return
/// must still run the row that lit. `back`: who had the keys before it opened.
struct Nav { hi: Option<usize>, hi_label: Option<(SharedString, usize)>, typed: String, at: std::time::Instant, focus: gpui::FocusHandle, focused: bool, back: Option<gpui::FocusHandle> }
impl Nav {
    fn set(&mut self, rows: &[(usize, SharedString, bool)], to: Option<usize>) {
        self.hi = to;
        self.hi_label = to.and_then(|i| row_key(rows, i));
    }
}

/// Row `i` by its words and which of the rows with those words it is (0: the first). Greyed rows don't count: a greyed
/// Comp row can't take a lane named Comp's place (CodeRabbit on PR 733).
fn row_key(rows: &[(usize, SharedString, bool)], i: usize) -> Option<(SharedString, usize)> {
    let label = &rows.iter().find(|r| r.0 == i && !r.2)?.1;
    Some((label.clone(), rows.iter().filter(|r| r.0 < i && !r.2 && &r.1 == label).count()))
}
/// The row a `row_key` names in `rows` now; None when it's gone (nothing lit, so Return runs nothing).
fn row_at(rows: &[(usize, SharedString, bool)], key: &(SharedString, usize)) -> Option<usize> {
    rows.iter().filter(|r| !r.2 && r.1 == key.0).nth(key.1).map(|r| r.0)
}

/// The row `typed` names: the first one that can run whose words start with it (any case), else None.
pub fn typed_row(rows: &[(usize, SharedString, bool)], typed: &str) -> Option<usize> {
    let t = typed.to_lowercase();
    rows.iter().find(|(_, l, off)| !off && l.to_lowercase().starts_with(&t)).map(|r| r.0)
}
/// The next row that can run from `from`, down (`step` 1) or up (-1), stopping at the ends.
pub fn step_row(rows: &[(usize, SharedString, bool)], from: Option<usize>, step: i32) -> Option<usize> {
    let live: Vec<usize> = rows.iter().filter(|r| !r.2).map(|r| r.0).collect();
    if live.is_empty() { return None; }
    let Some(f) = from.and_then(|f| live.iter().position(|&i| i == f)) else { return Some(if step > 0 { live[0] } else { *live.last().unwrap() }) };
    Some(live[(f as i32 + step).clamp(0, live.len() as i32 - 1) as usize])
}

/// The open submenu (by row) and where it was drawn, so a click in it isn't a click outside its parent.
/// `at` and `toward`: where the pointer last was over the menu and whether it was last moving toward the open submenu.
struct SubState { open: Option<usize>, want: Option<usize>, ask: u32, area: Rc<Cell<Option<Bounds<Pixels>>>>, at: Option<gpui::Point<Pixels>>, toward: bool }

/// A submenu opens as soon as the pointer is on its row (Leo 2026-12-07, "menu here lagging af": it waited 100 ms), and
/// another row closes or replaces an open one at once too, unless the pointer is heading for the open submenu (moving
/// right more than up or down, the Mac's diagonal): then it waits 250 ms, so crossing a row on the way in doesn't lose
/// it. Only the newest wish counts: an older timer finds its ask number gone and does nothing.
fn want_sub(o: &gpui::Entity<SubState>, want: Option<usize>, cx: &mut App) {
    if o.read(cx).want == want { return; } // already wished for: its timer is running, or it is open
    let ask = o.update(cx, |s, _| { s.want = want; s.ask = s.ask.wrapping_add(1); s.ask });
    let (open, toward) = { let s = o.read(cx); (s.open, s.toward) };
    if open.is_none() || !toward {
        o.update(cx, |s, cx| if s.open != want { s.open = want; cx.notify(); });
        return;
    }
    let wait = 250;
    let o = o.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
        let _ = o.update(cx, |s, cx| if s.ask == ask && s.open != want { s.open = want; cx.notify(); });
    }).detach();
}

impl Menu {
    pub fn new(id: impl Into<ElementId>, items: Vec<MenuItem>) -> Self {
        Menu { id: id.into(), items: tidy(items), min_w: 160., on_close: None, nested: false, size: theme::T_BASE, keys: true, lit_pick: true, max_h: None }
    }
    /// At least as wide as the button that opened it.
    pub fn min_w(mut self, w: f32) -> Self { self.min_w = w; self }
    pub fn text_size(mut self, size: f32) -> Self { self.size = size; self }
    /// At most `h` tall: the rows past it scroll, so the menu never has to move over the button that opened it.
    pub fn max_h(mut self, h: f32) -> Self { self.max_h = Some(h); self }
    /// A right-click menu: nothing lit as it opens (the arrows start at the first row), only the row under the pointer.
    pub fn right_click(mut self) -> Self { self.lit_pick = false; self }
    /// Called after an item runs and on a click outside.
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_close = Some(Rc::new(f)); self }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut close = self.on_close.clone();
        // Which submenu is open: the one whose row the pointer last went over.
        let open = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "open".into()), cx, |_, _| SubState { open: None, want: None, ask: 0, area: Rc::new(Cell::new(None)), at: None, toward: false });
        let (shown, area) = { let s = open.read(cx); (s.open, s.area.clone()) };
        if shown.is_none() { area.set(None); }
        let id = self.id.clone();
        let min_w = self.min_w;
        let size = self.size;
        // The feedback trace's pop-up line, once each time it opens (where it went, whether it fits, its rows).
        let traced = (!self.nested).then(|| {
            let once = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "traced".into()), cx, |_, _| Rc::new(Cell::new(false))).read(cx).clone();
            let items: Vec<String> = self.items.iter().filter_map(|it| match it {
                MenuItem::Item { label, .. } | MenuItem::Sub { label, .. } => Some(label.to_string()),
                _ => None,
            }).collect();
            canvas(move |b, window, _| if !once.replace(true) { trace_popup(b, items, window) }, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
        });
        // The menu's keyboard (`keys`).
        let rows: Vec<(usize, SharedString, bool)> = self.items.iter().enumerate().filter_map(|(i, it)| match it { MenuItem::Item { label, disabled, .. } => Some((i, label.clone(), *disabled)), _ => None }).collect();
        let acts: Vec<(usize, Rc<dyn Fn(&mut Window, &mut App)>)> = self.items.iter().enumerate().filter_map(|(i, it)| match it { MenuItem::Item { act, disabled: false, .. } => Some((i, act.clone())), _ => None }).collect();
        let picked = self.items.iter().position(|it| matches!(it, MenuItem::Item { checked: true, .. }));
        let nav = self.keys.then(|| window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "nav".into()), cx, |_, cx| Nav { hi: None, hi_label: None, typed: String::new(), at: std::time::Instant::now(), focus: cx.focus_handle(), focused: false, back: None }));
        if let Some(n) = &nav {
            // Opened: the picked row lights. Later frames find the lit row again by its words.
            let first = !n.read(cx).focused;
            n.update(cx, |n, _| match (first, n.hi_label.clone()) {
                (true, _) => n.set(&rows, if self.lit_pick { picked } else { None }),
                (false, Some(k)) => n.hi = row_at(&rows, &k),
                _ => {}
            });
            if first {
                let back = window.focused(cx);
                let f = n.update(cx, |n, _| { n.focused = true; n.back = back; n.focus.clone() });
                window.focus(&f, cx);
            }
            // Closed by a pick, Esc, Tab or a click outside: the keys go back to whoever had them.
            if let Some(c) = close.take() {
                let n = n.clone();
                close = Some(Rc::new(move |w: &mut Window, cx: &mut App| {
                    let back = n.read(cx).back.clone();
                    c(w, cx);
                    if let Some(b) = back { w.focus(&b, cx); }
                }));
            }
        }
        let hi = nav.as_ref().and_then(|n| n.read(cx).hi);
        let row_keys: Vec<Option<(SharedString, usize)>> = (0..self.items.len()).map(|i| row_key(&rows, i)).collect();
        let keyed = nav.clone().map(|n| {
            let f = n.read(cx).focus.clone();
            // Return (and Space before any typing) runs the row the keys are on and closes; a binding (focus.rs
            // MenuRun in "DropMenu"), since the button's own "Control" binds them too.
            let run = {
                let (close, n) = (close.clone(), n.clone());
                move |_: &super::focus::MenuRun, w: &mut Window, cx: &mut App| {
                    let hi = n.read(cx).hi;
                    if let Some(act) = hi.and_then(|h| acts.iter().find(|a| a.0 == h)).map(|a| a.1.clone()) { act(w, cx); }
                    if let Some(f) = &close { f(w, cx) }
                    cx.stop_propagation();
                }
            };
            let close = close.clone();
            (f, run, move |ev: &gpui::KeyDownEvent, w: &mut Window, cx: &mut App| {
                let k = ev.keystroke.key.as_str();
                let m = &ev.keystroke.modifiers;
                if m.platform || m.control || m.alt { return; }
                let hi = n.read(cx).hi;
                match k {
                    "down" | "up" => { let to = step_row(&rows, hi, if k == "down" { 1 } else { -1 }); n.update(cx, |n, cx| { n.set(&rows, to); cx.notify(); }); }
                    "escape" => { if let Some(f) = &close { f(w, cx) } }
                    _ => {
                        let Some(ch) = ev.keystroke.key_char.as_deref().filter(|c| c.chars().all(|c| !c.is_control())) else { return };
                        n.update(cx, |n, cx| {
                            if n.at.elapsed() > std::time::Duration::from_secs(1) { n.typed.clear(); }
                            n.typed.push_str(ch);
                            n.at = std::time::Instant::now();
                            if let Some(r) = typed_row(&rows, &n.typed) { n.set(&rows, Some(r)); }
                            cx.notify();
                        });
                    }
                }
                cx.stop_propagation();
            })
        });
        div()
            .id(self.id)
            .role(gpui::Role::Menu)
            // Which way the pointer goes (want_sub): toward the open submenu is right more than up or down.
            .on_mouse_move({
                let o = open.clone();
                move |ev: &gpui::MouseMoveEvent, _, cx| o.update(cx, |s, _| {
                    if let Some(p) = s.at { let (dx, dy) = (f32::from(ev.position.x - p.x), f32::from(ev.position.y - p.y)); if dx != 0. || dy != 0. { s.toward = dx > 0. && dy.abs() <= dx * 2.; } }
                    s.at = Some(ev.position);
                })
            })
            .when_some(keyed, |d, (f, run, on)| d.track_focus(&f).key_context("DropMenu").on_action(run).on_key_down(on)
                // Tab and Shift-Tab (focus.rs FocusNext/FocusPrev) would take the keys from the open menu: they close it.
                .when_some(close.clone(), |d, c| { let c2 = c.clone(); d.on_action(move |_: &super::focus::FocusNext, w, cx| { c(w, cx); cx.stop_propagation(); })
                    .on_action(move |_: &super::focus::FocusPrev, w, cx| { c2(w, cx); cx.stop_propagation(); }) }))
            .flex()
            .flex_col()
            .min_w(px(self.min_w))
            .p(px(theme::SPACE_TIGHT))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(crate::kit::line::outline())
            .shadow(theme::shadow_pop())
            .text_size(px(self.size))
            .text_color(theme::c(theme::FG))
            .children(traced)
            .when_some(close.clone().filter(|_| !self.nested), |d, f| {
                let area = area.clone();
                d.on_mouse_down_out(move |ev, w, cx| if !area.get().is_some_and(|b| b.contains(&ev.position)) { f(w, cx); swallow(cx) })
            })
            .map(|d| if self.nested { d } else { crate::targets::mark(d, &popup_name(&id), "popup") })
            // The rows in a box of their own: a drop-down kept to the room under its button scrolls them inside its padding,
            // and a block (not flex) box never squeezes a row to fit (Off ran out past the menu's foot).
            .child(div().id("menu-rows").when_some(self.max_h, |d, h| d.max_h(px(h - 2. * theme::SPACE_TIGHT - 2.)).overflow_y_scroll())
            .children(self.items.into_iter().enumerate().map(move |(i, it)| match it {
                MenuItem::Divider => div().my(px(4.)).h(px(1.)).bg(theme::c(theme::FILL_2)).into_any_element(),
                MenuItem::Colors { label, swatches } => div()
                    .id(i)
                    // Like any row, it closes an open submenu (not its own).
                    .on_hover({ let o = open.clone(); move |over, _, cx| if *over { want_sub(&o, None, cx) } })
                    .role(gpui::Role::Group)
                    .aria_label(label)
                    .flex()
                    .flex_wrap()
                    .gap(px(3.))
                    .pl(px(28.)) // under the labels, past the check column
                    .pr(px(8.))
                    .py(px(theme::SPACE_TIGHT))
                    .children(swatches.into_iter().enumerate().map(|(k, sw)| {
                        let close = close.clone();
                        let act = sw.act.clone();
                        div()
                            .id(ElementId::NamedChild(std::sync::Arc::new(ElementId::from(i)), format!("sw-{k}").into()))
                            .debug_selector(move || format!("menu-swatch-{k}"))
                            .role(gpui::Role::Button)
                            .size(px(14.))
                            .rounded(px(theme::R1))
                            .border_1()
                            .when_some(sw.rgb, |d, c| d.bg(theme::c(c)).border_color(theme::c(c)))
                            .when(sw.rgb.is_none(), |d| d.border_color(theme::c(theme::FG_3)))
                            .when(sw.on, |d| d.border_color(theme::c(theme::WHITE)))
                            .hover(|d| d.border_color(theme::c(theme::WHITE)))
                            .on_click(move |_, w, cx| {
                                act(w, cx);
                                if let Some(f) = &close { f(w, cx) }
                            })
                    }))
                    .into_any_element(),
                MenuItem::Heading(t) => div()
                    .px(px(theme::SPACE_GAP)).pt(px(4.)).pb(px(2.))
                    .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3))
                    .child(t).into_any_element(),
                MenuItem::Sub { label, items } => {
                    let o = open.clone();
                    let mut sub = Menu::new(ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("sub-{i}").into()), items).min_w(min_w).text_size(size);
                    sub.on_close = close.clone();
                    sub.nested = true;
                    sub.keys = false;
                    let area = area.clone();
                    let row_name = format!("menu-row-{label}");
                    div()
                        .id(i)
                        .debug_selector(move || row_name.clone())
                        .role(gpui::Role::MenuItem)
                        .aria_label(label.clone())
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(theme::SPACE_GAP))
                        .h(px(super::seg::SEG_ITEM))
                        .px(px(theme::SPACE_GAP))
                        .rounded(px(theme::R1))
                        .when(shown == Some(i), |d| row_look(d, State::Focus))
                        .on_hover({
                            let (o, nv) = (o.clone(), nav.clone());
                            move |over, _, cx| if *over {
                                want_sub(&o, Some(i), cx);
                                // One row lit: the submenu's, not a row the pointer or the opening lit before.
                                if let Some(n) = nv.as_ref() { n.update(cx, |n, cx| if n.hi.is_some() { n.hi = None; n.hi_label = None; cx.notify(); }); }
                            }
                        })
                        .child(div().w(px(12.)))
                        .child(div().flex_1().child(label))
                        .child(div().child("›"))
                        .when(shown == Some(i), |d| d.child(
                            div().id("sub-area").absolute().left_full().top(px(-4.)).pl(px(2.))
                                .on_hover(move |over, _, cx| if *over { want_sub(&o, Some(i), cx) })
                                .child(canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
                                .child(sub),
                        ))
                        .into_any_element()
                }
                MenuItem::Item { label, key, checked, disabled, act } => {
                    let close = close.clone();
                    let o = open.clone();
                    let (nv, hl) = (nav.clone(), row_keys[i].clone());
                    let row_name = format!("menu-row-{label}");
                    div()
                        .id(i)
                        .debug_selector(move || row_name.clone())
                        .on_hover(move |over, _, cx| if *over {
                            want_sub(&o, None, cx);
                            // The pointer's row is the keys' row too, so one row lights and Return runs it.
                            if let Some(n) = nv.as_ref().filter(|_| !disabled) { n.update(cx, |n, cx| if n.hi != Some(i) { n.hi = Some(i); n.hi_label = hl.clone(); cx.notify(); }); }
                        })
                        .role(if checked { gpui::Role::MenuItemCheckBox } else { gpui::Role::MenuItem })
                        .aria_label(label.clone())
                        .when(checked, |d| d.aria_toggled(gpui::Toggled::True))
                        .when_some(key.clone(), |d, k| d.aria_keyshortcuts(crate::commands::aria_keys(&k)))
                        .flex()
                        .items_center()
                        .gap(px(theme::SPACE_GAP))
                        .h(px(super::seg::SEG_ITEM))
                        .px(px(theme::SPACE_GAP))
                        .rounded(px(theme::R1))
                        .when(disabled, |d| d.opacity(states::look(Control::MenuRow, State::Disabled).opacity))
                        .when(hi == Some(i) && !disabled, |d| row_look(d, State::Focus))
                        .when(!disabled, |d| {
                            d.group("kit-menu-row").hover(|s| row_style(s, State::Hover)).active(|s| row_style(s, State::Pressed))
                                .on_click(move |_, w, cx| {
                                    act(w, cx);
                                    if let Some(f) = &close { f(w, cx) }
                                })
                        })
                        .child(check_mark(checked))
                        .child(div().flex_1().child(label))
                        .when_some(key, |d, k| d.child(div().text_color(theme::c(theme::FG_3)).child(glyphs(&k))))
                        .into_any_element()
                }
            })))
    }
}

/// A menu row's highlight in state `s` (hover, pressed, the keyboard's row): the contract's accent with its words.
fn row_style(s: gpui::StyleRefinement, st: State) -> gpui::StyleRefinement {
    let l = states::look(Control::MenuRow, st);
    let s = match l.layer { Some(c) => s.bg(theme::c(c)), None => s };
    match l.word { Some(c) => s.text_color(theme::c(c)), None => s }
}
fn row_look<E: Styled + gpui::prelude::FluentBuilder>(d: E, st: State) -> E {
    let l = states::look(Control::MenuRow, st);
    d.when_some(l.layer, |d, c| d.bg(theme::c(c))).when_some(l.word, |d, c| d.text_color(theme::c(c)))
}
/// The check of a picked row: in the accent at rest, in the highlight's words under the pointer.
fn check_mark(checked: bool) -> gpui::Div {
    let on = states::look(Control::MenuRow, State::On).word.unwrap_or(theme::FG);
    let lit = states::look(Control::MenuRow, State::Hover).word.unwrap_or(theme::FG);
    div().w(px(12.)).text_color(theme::c(on)).group_hover("kit-menu-row", move |s| s.text_color(theme::c(lit)))
        .child(if checked { "✓" } else { "" })
}

/// One menu row drawn still in state `s` (the lab's States page): the same looks a live row takes.
pub fn sample_row(label: &str, key: Option<&str>, checked: bool, s: State) -> impl IntoElement {
    let on = s == State::On || checked;
    div().flex().items_center().gap(px(theme::SPACE_GAP)).h(px(super::seg::SEG_ITEM)).px(px(theme::SPACE_GAP)).rounded(px(theme::R1))
        .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG))
        .map(|d| if matches!(s, State::Hover | State::Pressed | State::Focus) { row_look(d, s) } else { d })
        .when(s == State::Disabled, |d| d.opacity(states::look(Control::MenuRow, State::Disabled).opacity))
        .child(if matches!(s, State::Hover | State::Pressed | State::Focus) {
            div().w(px(12.)).child(if on { "✓" } else { "" })
        } else { check_mark(on) })
        .child(div().flex_1().child(label.to_string()))
        .when_some(key.map(str::to_string), |d, k| d.child(div().text_color(theme::c(theme::FG_3)).child(k)))
}

/// A menu that opened, for the feedback trace: where the press that opened it was, its top and height, the window's
/// height, its rows and whether it reaches past the window's edge.
fn trace_popup(b: Bounds<Pixels>, items: Vec<String>, window: &Window) {
    use editor_core::trace;
    let vp = window.viewport_size();
    let (top, h, left, w) = (f32::from(b.origin.y), f32::from(b.size.height), f32::from(b.origin.x), f32::from(b.size.width));
    let press = trace::pointer().filter(|p| trace::now_ms() - p.at < 1500);
    trace::popup(&trace::Popup {
        role: "menu".into(),
        at: press.as_ref().map(|p| p.y.round() as i64),
        top: Some(top.round() as i64),
        h: Some(h.round() as i64),
        win: Some(f32::from(vp.height).round() as i64),
        rows: items.len(),
        cut: top < -1.0 || left < -1.0 || top + h > f32::from(vp.height) + 1.0 || left + w > f32::from(vp.width) + 1.0,
        on: press.map(|p| p.on).unwrap_or_default(),
        items,
        ..Default::default()
    });
}

/// A shown key ("Cmd+Option+S", in the Mac's words) as a Mac menu writes it beside a row: the modifier glyphs in the
/// Mac's order (⌃⌥⇧⌘) with no plus signs, then the key ("⌥⇧N", "⌘⌫"). Leo 2026-12-05, "use icons for cmd/opt/shift".
/// VoiceOver keeps the words (`aria_keys`). A label that isn't a key in those words is shown as it is.
pub fn glyphs(shown: &str) -> String {
    // Linux menus write keys in words ("Ctrl+Shift+S"), as its own apps do.
    if cfg!(any(target_os = "linux", target_os = "freebsd")) { return shown.to_string(); }
    let (mods, key) = match shown.strip_suffix("++") { Some(m) => (m, "+"), None => shown.rsplit_once('+').unwrap_or(("", shown)) };
    let mut on = [false; 4];
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        match m { "Control" => on[0] = true, "Option" => on[1] = true, "Shift" => on[2] = true, "Cmd" => on[3] = true, _ => return shown.to_string() }
    }
    let mut out: String = ["⌃", "⌥", "⇧", "⌘"].iter().zip(on).filter(|(_, o)| *o).map(|(g, _)| *g).collect();
    out.push_str(match key { "Delete" => "⌫", "Forward Delete" => "⌦", "Return" => "↩", "Esc" => "⎋", "Tab" => "⇥", k => k });
    out
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "macos")]
    fn keys_beside_a_row_are_mac_glyphs() {
        use super::glyphs;
        assert_eq!(glyphs("Option+Shift+N"), "⌥⇧N");
        assert_eq!(glyphs("Cmd+Shift+Option+S"), "⌥⇧⌘S", "the Mac's order");
        assert_eq!(glyphs("Control+Cmd+F"), "⌃⌘F");
        assert_eq!(glyphs("Cmd+Delete"), "⌘⌫");
        assert_eq!(glyphs("Cmd++"), "⌘+");
        assert_eq!(glyphs("A"), "A");
        assert_eq!(glyphs("Space"), "Space");
        assert_eq!(glyphs("⌘-click S"), "⌘-click S", "not a key in words: as it is");
    }

    use super::*;
    #[test]
    fn a_path_finds_a_row_in_a_submenu_and_labels_name_every_row() {
        let items = vec![
            MenuItem::new("Rename Track…", |_, _| {}),
            MenuItem::sub("Timebase", vec![MenuItem::new("Set All Tracks to Bars", |_, _| {}).disabled(true)]),
            MenuItem::Divider,
            MenuItem::new("Ask Agent…", |_, _| {}),
        ];
        assert!(find(&items, "Ask Agent…").is_some_and(|(grey, _)| !grey));
        assert!(find(&items, "Timebase › Set All Tracks to Bars").is_some_and(|(grey, _)| grey));
        assert!(find(&items, "Set All Tracks to Bars").is_none(), "a submenu's row needs its path");
        assert!(find(&items, "Timebase").is_none(), "a submenu is not a row to run");
        assert_eq!(labels(&items), ["Rename Track…", "Timebase › Set All Tracks to Bars (grey)", "Ask Agent…"]);
    }

    fn ids(items: &[MenuItem]) -> Vec<String> {
        items.iter().map(|it| match it {
            MenuItem::Divider => "-".into(),
            MenuItem::Item { label, .. } | MenuItem::Sub { label, .. } => label.to_string(),
            _ => "?".into(),
        }).collect()
    }

    #[test]
    fn tidy_leaves_no_divider_first_last_or_next_to_another_in_submenus_too() {
        let n = |l: &str| MenuItem::new(l.to_string(), |_, _| {});
        let out = tidy(vec![MenuItem::Divider, n("A"), MenuItem::Divider, MenuItem::Divider,
            MenuItem::sub("S", vec![MenuItem::Divider, n("B"), MenuItem::Divider]), MenuItem::Divider]);
        assert_eq!(ids(&out), ["A", "-", "S"]);
        let MenuItem::Sub { items, .. } = &out[2] else { panic!("a submenu") };
        assert_eq!(ids(items), ["B"]);
        assert!(tidy(vec![MenuItem::Divider, MenuItem::Divider]).is_empty());
    }

    #[test]
    fn labels_name_no_choice_use_an_ellipsis_and_write_clicks_as_glyphs() {
        let n = |l: &str| MenuItem::new(l.to_string(), |_, _| {});
        let one = |it: MenuItem| problems(&[it]).len();
        assert_eq!(one(n("Loop Selection / Loop On or Off")), 1);
        assert_eq!(one(n("Show or Hide Clip View")), 1);
        assert_eq!(one(n("As Markers for Pro Tools, Cubase or Logic (.mid)")), 0, "an or that isn't a choice");
        assert_eq!(one(n("Play from “Verse / Chorus”")), 0, "a quoted name may say anything");
        assert_eq!(one(n("Rename...")), 1);
        assert_eq!(one(n("Rename…")), 0);
        assert_eq!(one(n("Solo Safe").key("Cmd-click S")), 1);
        assert_eq!(problems(&[n("X"), n("X")]).len(), 1, "a label twice in one menu");
        assert_eq!(problems(&[n("A"), MenuItem::Divider, MenuItem::Heading("Heading".into())]).len(), 1, "a heading with nothing under it");
        assert_eq!(problems(&[MenuItem::sub("S", vec![n("Rename...")])]), ["S › Rename...: three dots instead of an ellipsis (…)"]);
    }

    /// Menu rows take a command's key from the key set (`command_key`), never typed by hand: a typed key shows the wrong
    /// one in another key set (Show Picture Window is Cmd+9 in Logic, not ⌥V). A key the panel handles itself is a
    /// `local_key`, in the Mac's words as `key_label` writes them ("Option+Shift+.", not "⌥⇧.").
    #[test]
    fn menu_keys_come_from_the_key_set_in_the_macs_words() {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let mut files = vec![];
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut bad = vec![];
        for f in files.iter().filter(|f| !f.ends_with("kit/menu.rs")) {
            let s = std::fs::read_to_string(f).unwrap();
            for (i, line) in s.lines().enumerate() {
                for (local, part) in line.split(").key(\"").skip(1).map(|p| (false, p)).chain(line.split(").local_key(\"").skip(1).map(|p| (true, p))) {
                    let k = part.split('"').next().unwrap_or("");
                    let at = format!("{}:{} {k}", f.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap_or(f).display(), i + 1);
                    if k.chars().any(|c| "⌘⌥⇧⌃⌫".contains(c)) { bad.push(format!("{at}: glyphs, not the Mac's words")); }
                    else if !local { bad.push(format!("{at}: typed by hand: a command's key comes from `command_key`, the panel's own from `local_key`")); }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// A drop-down's keys: arrows skip greyed rows and stop at the ends; typed letters find the first row that starts
    /// with them, any case.
    #[test]
    fn drop_down_keys_step_and_type_to_a_row() {
        let rows: Vec<(usize, SharedString, bool)> = vec![(0, "1/4".into(), false), (1, "1/8".into(), true), (2, "1/16".into(), false), (4, "Bar".into(), false)];
        assert_eq!(step_row(&rows, Some(0), 1), Some(2), "past the greyed 1/8");
        assert_eq!(step_row(&rows, Some(4), 1), Some(4), "stays at the end");
        assert_eq!(step_row(&rows, None, -1), Some(4), "up with nothing picked: the last");
        assert_eq!(typed_row(&rows, "b"), Some(4));
        assert_eq!(typed_row(&rows, "1/1"), Some(2));
        assert_eq!(typed_row(&rows, "1/8"), None, "a greyed row isn't picked");
    }

    /// Every menu is ours, right-click menus too (Leo 2026-12-05, "make right clicks menu ours too"): nothing hands
    /// rows to the Mac's NSMenu.
    #[test]
    fn no_menu_is_the_macs_own() {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let mut files = vec![];
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let gone = ["menu::native(", "menu::pop(", "pop_after(", "pop_wide(", "NativePopup", "mac::popup("];
        let bad: Vec<String> = files.iter().filter(|f| !f.ends_with("kit/menu.rs")).filter_map(|f| {
            let s = std::fs::read_to_string(f).ok()?;
            gone.iter().find(|g| s.contains(*g)).map(|g| format!("{}: {g}", f.display()))
        }).collect();
        assert!(bad.is_empty(), "the Mac's menus are gone: {bad:?}");
    }

    /// Leo 2026-12-07 (a mixer strip's Output drop-down): a press outside any pop-up only closes it, as in Live and on
    /// the Mac. Every pop-up that closes on a press outside (`on_mouse_down_out`) calls `swallow` there, and every layer
    /// that closes one on a press (`-away`) occludes, so the press reaches nothing under it: not the button that opened
    /// it (no opening again) and not a fader, clip or button elsewhere.
    #[test]
    fn every_press_outside_a_pop_up_only_closes_it() {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let mut files = vec![];
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut bad = vec![];
        let mut seen = 0;
        for f in &files {
            let Ok(s) = std::fs::read_to_string(f) else { continue };
            for (n, line) in s.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if code.contains("code.contains(") { continue; } // this test's own lines
                if code.contains(".on_mouse_down_out(") {
                    seen += 1;
                    if !code.contains("swallow(cx)") { bad.push(format!("{}:{}: on_mouse_down_out without swallow", f.display(), n + 1)); }
                }
                if code.contains("-away\")") {
                    seen += 1;
                    if !code.contains(".occlude()") { bad.push(format!("{}:{}: a layer that closes a pop-up without occlude", f.display(), n + 1)); }
                }
            }
        }
        assert!(seen >= 4, "the menus, the Audio and MIDI menus and the preset list: {seen}");
        assert!(bad.is_empty(), "a press outside a pop-up must only close it: {bad:#?}");
    }
}
