//! The keyboard's way through the kit (Vercel's Web Interface Guidelines and UI SDK, Leo 2026-12-02): Tab and
//! Shift+Tab move between controls, Space and Return press the focused one, and a 1 px accent ring shows only when the
//! focus came from the keyboard (CSS `:focus-visible`). As on every Mac app, Tab reaches buttons, pop-ups and
//! segments only with System Settings › Keyboard › Keyboard Navigation on; text fields and lists always. A click
//! never moves the focus to a button, so Space keeps playing after one. Tab stays Session View unless a control,
//! a field or a sheet has the keyboard (the commands' "Editor && !TextField" keys lose to these deeper ones).
use super::theme;
use gpui::{App, BoxShadow, ElementId, FocusHandle, Global, KeyBinding, MouseButton, Stateful, Div, Window, actions, point, prelude::*, px};

actions!(togeda_focus, [FocusNext, FocusPrev, Press, MenuRun]);

/// Keyboard Navigation, as the Mac's settings say (the Swift shell tells it at start and when Togeda comes to front).
#[derive(Clone, Copy, Default)]
pub struct FullKeyboard(pub bool);
impl Global for FullKeyboard {}

pub fn full_keyboard(cx: &App) -> bool { cx.try_global::<FullKeyboard>().is_some_and(|g| g.0) }
pub fn set_full_keyboard(cx: &mut App, on: bool) { cx.set_global(FullKeyboard(on)); }

/// `TOGEDA_REDUCED_MOTION` still stills motion where the Mac's setting can't be read (Linux, tests).
pub fn reduce_motion_env() -> bool { std::env::var_os("TOGEDA_REDUCED_MOTION").is_some() }

/// Call once at start (and after a key set change clears the bindings).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, Some("Control")),
        KeyBinding::new("shift-tab", FocusPrev, Some("Control")),
        KeyBinding::new("space", Press, Some("Control")),
        KeyBinding::new("enter", Press, Some("Control")),
        // An open drop-down's menu (menu.rs `Menu` keys) sits inside its button's "Control": its own context is
        // deeper, so Return and Space run its row instead of pressing the button again.
        KeyBinding::new("enter", MenuRun, Some("DropMenu")),
        KeyBinding::new("space", MenuRun, Some("DropMenu")),
        // Tab closes an open drop-down's menu (menu.rs), a timeline header's too, which has no "Control" round it.
        KeyBinding::new("tab", FocusNext, Some("DropMenu")),
        KeyBinding::new("shift-tab", FocusPrev, Some("DropMenu")),
        KeyBinding::new("tab", FocusNext, Some("TextField")),
        KeyBinding::new("shift-tab", FocusPrev, Some("TextField")),
        KeyBinding::new("tab", FocusNext, Some("Sheet")),
        KeyBinding::new("shift-tab", FocusPrev, Some("Sheet")),
    ]);
    // An open menu's own keys (menu.rs): the arrows, Esc and typed letters reach its key handler, not the bindings of what
    // it opened over (the timeline's Up and Down pick tracks, its letters are tools): a NoAction in "DropMenu" hides them.
    const OWN: &[&str] = &["up", "down", "escape", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o",
        "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    cx.bind_keys(OWN.iter().map(|k| KeyBinding::new(k, gpui::NoAction, Some("DropMenu"))).collect::<Vec<_>>());
    super::value::bind_keys(cx);
}

/// The ring a control shows while the keyboard is on it: a 1 px accent rim on its edge, drawn as an inset shadow so
/// nothing moves. Inset (the States page, 2026-12-04): a shadow outside the edge sits behind the control, and a
/// translucent control (a Push's grey, a Seg, a list row) showed it as a blue fill instead of a ring.
pub fn ring() -> Vec<BoxShadow> {
    vec![BoxShadow { color: theme::c(theme::ACCENT), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.), inset: true }]
}

/// A focus handle a stateless control keeps between frames, under its own id.
pub fn handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state((id.clone(), "kit-focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// Makes a kit control reachable from the keyboard: a Tab stop when Keyboard Navigation is on, the ring while
/// focused from the keyboard, Space and Return run `press`. A mouse press doesn't take the focus.
pub fn control(el: Stateful<Div>, h: &FocusHandle, window: &Window, cx: &App, press: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>) -> Stateful<Div> {
    let id = wid(window);
    let sheet = STATE.with(|s| { let mut s = s.borrow_mut(); let w = s.entry(id).or_default(); w.drawn.push(h.clone()); w.trap.is_some() });
    tabbing(el.track_focus(&h.clone().tab_stop(stops(full_keyboard(cx), sheet))))
        .key_context("Control")
        .focus_visible(|s| s.shadow(ring()))
        // Registered after GPUI's own focus-on-press listener, so it runs first (bubble runs last to first): the
        // press and its pressed look stay, the focus stays where it was.
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .when_some(press, |d, f| d.on_action(move |_: &Press, w, cx| f(w, cx)))
}

/// Whether a kit control is a Tab stop: with Keyboard Navigation on, and always while a sheet is open, so Tab walks
/// every control of the sheet in reading order (inputs audit 18a, Leo 2026-12-05: in Export, Tab reached only File
/// name). Controls behind the sheet stay out of reach (`next_inside`).
pub fn stops(full_keyboard: bool, sheet_open: bool) -> bool { full_keyboard || sheet_open }

/// What the keyboard needs of one window: each window keeps its own, so a sheet or a Return in one project's window
/// never reaches another's.
#[derive(Default)]
struct PerWindow {
    /// The kit controls in the order this frame draws them, and the ones of the frame before (two buffers swapped
    /// each frame, so nothing allocates once they have grown).
    drawn: Vec<FocusHandle>,
    before: Vec<FocusHandle>,
    /// The control that had the keyboard last frame.
    had: Option<FocusHandle>,
    /// The open sheet's layer: Tab goes round inside it only.
    trap: Option<FocusHandle>,
    /// The Main (blue) button of the sheet drawn last: Return presses it (the Mac's default button).
    default: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>,
}

thread_local! {
    static STATE: std::cell::RefCell<std::collections::HashMap<gpui::WindowId, PerWindow>> = std::cell::RefCell::new(Default::default());
}

fn wid(window: &Window) -> gpui::WindowId { window.window_handle().window_id() }

/// Call once per frame before the window's controls draw: when the control that had the keyboard went away (its row
/// deleted), the keyboard goes to its neighbor (the next one, else the one before), never nowhere.
pub fn keep_focus_near(window: &mut Window, cx: &mut App) {
    let id = wid(window);
    let focused = window.focused(cx);
    // Last frame's list becomes `before`; this frame draws into the emptied other buffer.
    let lost = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let w = s.entry(id).or_default();
        std::mem::swap(&mut w.drawn, &mut w.before);
        w.drawn.clear();
        let had = w.had.take();
        match &focused {
            Some(f) if w.before.contains(f) => { w.had = Some(f.clone()); None }
            Some(_) => None,
            None => had.and_then(|gone| {
                let i = w.before.iter().position(|h| *h == gone)?;
                // The rows after it, then the ones before it: the first still drawn once this frame is done.
                let near: Vec<FocusHandle> = w.before[i + 1..].iter().chain(w.before[..i].iter().rev()).cloned().collect();
                Some((gone, near))
            }),
        }
    });
    let Some((gone, near)) = lost else { return };
    window.defer(cx, move |window, cx| {
        if window.focused(cx).is_some() { return; }
        let id = wid(window);
        let pick = STATE.with(|s| {
            let s = s.borrow();
            let now = s.get(&id).map(|w| &w.drawn[..]).unwrap_or(&[]);
            if now.contains(&gone) { return None; }
            near.into_iter().find(|h| now.contains(h))
        });
        if let Some(h) = pick { window.focus(&h, cx); }
    });
}

/// This window's open sheet (None once it closes): Tab goes round inside it only.
pub fn set_trap(window: &Window, h: Option<FocusHandle>) { STATE.with(|s| s.borrow_mut().entry(wid(window)).or_default().trap = h); }

/// Tab or Shift+Tab from wherever the keyboard is: the next stop, inside this window's open sheet if there is one.
pub fn go(back: bool, window: &mut Window, cx: &mut App) {
    let id = wid(window);
    match STATE.with(|s| s.borrow().get(&id).and_then(|w| w.trap.clone())) {
        Some(sheet) => next_inside(&sheet, back, window, cx),
        None => if back { window.focus_prev(cx) } else { window.focus_next(cx) },
    }
}

/// The actions every keyboard stop answers.
pub fn tabbing<E: InteractiveElement>(el: E) -> E {
    el.on_action(|_: &FocusNext, w, cx| go(false, w, cx)).on_action(|_: &FocusPrev, w, cx| go(true, w, cx))
}

/// Tab inside a sheet: the next control or field of the sheet, never one behind it (the dialog's focus trap). With
/// none inside, the sheet itself keeps the keyboard.
pub fn next_inside(sheet: &FocusHandle, back: bool, window: &mut Window, cx: &mut App) {
    for _ in 0..256 {
        if back { window.focus_prev(cx) } else { window.focus_next(cx) }
        if sheet.contains_focused(window, cx) && !sheet.is_focused(window) { return; }
        if window.focused(cx).is_none() { break; }
    }
    window.focus(sheet, cx);
}

/// Whether the element being drawn is inside the sheet (`kit::sheet`'s "sheet" id is on the id path).
pub(crate) fn in_sheet(window: &mut Window) -> bool {
    window.with_global_id("probe".into(), |gid, _| gid.iter().any(|e| matches!(e, ElementId::Name(n) if n.as_ref() == "sheet")))
}
/// A sheet's Main button says what Return does in its window (None while it is dimmed).
pub(crate) fn set_default(window: &Window, f: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>) {
    STATE.with(|s| s.borrow_mut().entry(wid(window)).or_default().default = f);
}
/// Return in a sheet with no field or button on it: its Main button, in this window only. False when it has none.
pub fn press_default(window: &mut Window, cx: &mut App) -> bool {
    let id = wid(window);
    let Some(f) = STATE.with(|s| s.borrow().get(&id).and_then(|w| w.default.clone())) else { return false };
    f(window, cx);
    true
}
/// This window's sheet closed: Return presses nothing until the next one draws its button.
pub fn clear_default(window: &Window) { set_default(window, None); }

#[cfg(test)]
mod tests {
    /// 18a: every kit control is a Tab stop while a sheet is open, Keyboard Navigation on or off.
    #[test]
    fn a_sheet_makes_every_control_a_tab_stop() {
        assert!(super::stops(false, true));
        assert!(super::stops(true, false));
        assert!(!super::stops(false, false), "outside a sheet the Mac's setting decides");
    }
}
