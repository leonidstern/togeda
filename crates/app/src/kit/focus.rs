//! The keyboard's way through the kit (Vercel's Web Interface Guidelines and UI SDK, Leo 2026-12-02): Tab and
//! Shift+Tab move between controls, Space and Return press the focused one, and a 1 px accent ring shows only when the
//! focus came from the keyboard (CSS `:focus-visible`). As on every Mac app, Tab reaches buttons, pop-ups and
//! segments only with System Settings › Keyboard › Keyboard Navigation on; text fields and lists always. A click
//! never moves the focus to a button, so Space keeps playing after one. Tab stays Session View unless a control,
//! a field or a sheet has the keyboard (the commands' "Editor && !TextField" keys lose to these deeper ones).
use super::theme;
use gpui::{App, BoxShadow, ElementId, FocusHandle, Global, KeyBinding, MouseButton, Stateful, Div, Window, actions, point, prelude::*, px};

actions!(togeda_focus, [FocusNext, FocusPrev, Press]);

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
        KeyBinding::new("tab", FocusNext, Some("TextField")),
        KeyBinding::new("shift-tab", FocusPrev, Some("TextField")),
        KeyBinding::new("tab", FocusNext, Some("Sheet")),
        KeyBinding::new("shift-tab", FocusPrev, Some("Sheet")),
    ]);
}

/// The ring a control shows while the keyboard is on it: 1 px of the accent just outside its edge, drawn as a
/// shadow so nothing moves.
pub fn ring() -> Vec<BoxShadow> {
    vec![BoxShadow { color: theme::c(theme::ACCENT), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.), inset: false }]
}

/// A focus handle a stateless control keeps between frames, under its own id.
pub fn handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state((id.clone(), "kit-focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// Makes a kit control reachable from the keyboard: a Tab stop when Keyboard Navigation is on, the ring while
/// focused from the keyboard, Space and Return run `press`. A mouse press doesn't take the focus.
pub fn control(el: Stateful<Div>, h: &FocusHandle, cx: &App, press: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>) -> Stateful<Div> {
    DRAWN.with(|d| d.borrow_mut().push(h.clone()));
    tabbing(el.track_focus(&h.clone().tab_stop(full_keyboard(cx))))
        .key_context("Control")
        .focus_visible(|s| s.shadow(ring()))
        // Registered after GPUI's own focus-on-press listener, so it runs first (bubble runs last to first): the
        // press and its pressed look stay, the focus stays where it was.
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .when_some(press, |d, f| d.on_action(move |_: &Press, w, cx| f(w, cx)))
}

thread_local! {
    /// The kit controls in the order this frame draws them, and the control that had the keyboard.
    static DRAWN: std::cell::RefCell<Vec<FocusHandle>> = const { std::cell::RefCell::new(Vec::new()) };
    static HAD: std::cell::RefCell<Option<(FocusHandle, Vec<FocusHandle>)>> = const { std::cell::RefCell::new(None) };
}

/// Call once per frame before the window's controls draw: when the control that had the keyboard went away (its row
/// deleted), the keyboard goes to its neighbor (the next one, else the one before), never nowhere.
pub fn keep_focus_near(window: &mut Window, cx: &mut App) {
    let drawn = DRAWN.with(|d| std::mem::take(&mut *d.borrow_mut()));
    let had = HAD.with(|h| h.borrow_mut().take());
    match window.focused(cx) {
        Some(f) if drawn.iter().any(|h| *h == f) => HAD.with(|h| *h.borrow_mut() = Some((f, drawn))),
        Some(_) => {}
        None => if let Some((gone, before)) = had {
            let Some(i) = before.iter().position(|h| *h == gone) else { return };
            // The rows after it, then the ones before it: the first still drawn once this frame is done.
            let near: Vec<FocusHandle> = before[i + 1..].iter().chain(before[..i].iter().rev()).cloned().collect();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_some() { return; }
                let now = DRAWN.with(|d| d.borrow().clone());
                if now.iter().any(|h| *h == gone) { return; }
                if let Some(h) = near.into_iter().find(|h| now.contains(h)) { window.focus(&h, cx); }
            });
        },
    }
}

/// The open sheet's layer: Tab goes round inside it only.
#[derive(Clone)]
pub struct SheetTrap(pub Option<FocusHandle>);
impl Global for SheetTrap {}
pub fn set_trap(cx: &mut App, h: Option<FocusHandle>) { cx.set_global(SheetTrap(h)); }

/// Tab or Shift+Tab from wherever the keyboard is: the next stop, inside the open sheet if there is one.
pub fn go(back: bool, window: &mut Window, cx: &mut App) {
    match cx.try_global::<SheetTrap>().and_then(|t| t.0.clone()) {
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

thread_local! {
    /// The Main (blue) button of the sheet drawn last: Return presses it (the Mac's default button).
    static DEFAULT: std::cell::RefCell<Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>> = const { std::cell::RefCell::new(None) };
}

/// Whether the element being drawn is inside the sheet (`kit::sheet`'s "sheet" id is on the id path).
pub(crate) fn in_sheet(window: &mut Window) -> bool {
    window.with_global_id("probe".into(), |gid, _| format!("{gid:?}").contains("Name(\"sheet\")"))
}
/// A sheet's Main button says what Return does (None while it is dimmed).
pub(crate) fn set_default(f: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>) { DEFAULT.with(|d| *d.borrow_mut() = f); }
/// Return in a sheet with no field or button on it: its Main button. False when it has none.
pub fn press_default(window: &mut Window, cx: &mut App) -> bool {
    let Some(f) = DEFAULT.with(|d| d.borrow().clone()) else { return false };
    f(window, cx);
    true
}
/// A sheet closed: Return presses nothing until the next one draws its button.
pub fn clear_default() { set_default(None); }
