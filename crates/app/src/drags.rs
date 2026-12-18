//! The drag in progress, wherever it runs (web drags.ts): the timeline's clips, edges, fades, selected time, loop,
//! sections, tempo and Plan points, automation, the volume and pan boxes; the piano roll's notes; a plug-in's knobs;
//! the Clip View's warp markers and gain; the Session View's clips and faders. While one runs no command runs, from a
//! key or a menu (N4: no Undo in the middle of a drag), and Esc cancels it, leaving things as they were before (F3).
//! Each view that drags says once how to tell and how to cancel (`watch`); the keys check here before anything else.
use gpui::{App, Context, Global, Window};
use std::rc::Rc;

/// Whether the view's drag runs (None: the view is gone), its cancel (Esc), and optional end (the window went behind).
type On = Rc<dyn Fn(&App) -> Option<bool>>;
type Cancel = Rc<dyn Fn(&mut App)>;
struct Probe { on: On, cancel: Cancel, end: Option<Cancel> }

#[derive(Default)]
struct Drags(Vec<Probe>);
impl Global for Drags {}

/// A view that drags: `on` tells whether a drag of it runs now, `cancel` puts things back and ends it.
pub fn watch<T: 'static>(cx: &mut Context<T>, on: fn(&T, &App) -> bool, cancel: fn(&mut T, &mut Context<T>)) {
    register(cx, on, cancel, None);
}

/// A view whose drag can end where it is when the window goes behind: `cancel` puts it back (Esc), `end` keeps it.
pub fn watch_end<T: 'static>(cx: &mut Context<T>, on: fn(&T, &App) -> bool, cancel: fn(&mut T, &mut Context<T>), end: fn(&mut T, &mut Context<T>)) {
    register(cx, on, cancel, Some(end));
}

fn register<T: 'static>(cx: &mut Context<T>, on: fn(&T, &App) -> bool, cancel: fn(&mut T, &mut Context<T>), end: Option<fn(&mut T, &mut Context<T>)>) {
    let me = cx.entity().downgrade();
    let (m1, m2) = (me.clone(), me.clone());
    let probe = Probe {
        on: Rc::new(move |cx: &App| m1.upgrade().map(|e| on(e.read(cx), cx))),
        cancel: Rc::new(move |cx: &mut App| { m2.update(cx, |v, cx| { cancel(v, cx); cx.notify(); }).ok(); }),
        end: end.map(|end| {
            let f: Cancel = Rc::new(move |cx: &mut App| { me.update(cx, |v, cx| { end(v, cx); cx.notify(); }).ok(); });
            f
        }),
    };
    cx.default_global::<Drags>().0.push(probe);
}

/// Views gone with their window or tab no longer answer: their probes go (after a cancel, when no view is busy).
fn prune(cx: &mut App) {
    let Some(g) = cx.try_global::<Drags>() else { return };
    let alive: Vec<bool> = g.0.iter().map(|p| (p.on)(cx).is_some()).collect();
    let mut i = 0;
    cx.global_mut::<Drags>().0.retain(|_| { i += 1; alive[i - 1] });
}

/// A drag runs somewhere (a view's own, or one of GPUI's: a plug-in card, a file from the browser).
pub fn active(cx: &App) -> bool {
    cx.has_active_drag() || cx.try_global::<Drags>().is_some_and(|g| g.0.iter().any(|p| (p.on)(cx) == Some(true)))
}

/// Esc: every drag that runs is cancelled. True when there was one.
pub fn cancel(window: &mut Window, cx: &mut App) -> bool {
    let gpui_drag = cx.stop_active_drag(window);
    let running: Vec<Cancel> = cx.try_global::<Drags>()
        .map(|g| g.0.iter().filter(|p| (p.on)(cx) == Some(true)).map(|p| p.cancel.clone()).collect()).unwrap_or_default();
    for c in &running { c(cx); }
    prune(cx);
    gpui_drag || !running.is_empty()
}

/// The window went behind mid-drag: drags that can end where they are do, the rest go back. True when there was one.
pub fn let_go(window: &mut Window, cx: &mut App) -> bool {
    let gpui_drag = cx.stop_active_drag(window);
    let running: Vec<Cancel> = cx.try_global::<Drags>()
        .map(|g| g.0.iter().filter(|p| (p.on)(cx) == Some(true)).map(|p| p.end.as_ref().unwrap_or(&p.cancel).clone()).collect()).unwrap_or_default();
    for c in &running { c(cx); }
    prune(cx);
    gpui_drag || !running.is_empty()
}

/// Once at start: while a drag runs, Esc cancels it and no other key does anything (not even Space).
pub fn init(cx: &mut App) {
    struct On;
    impl Global for On {}
    if cx.has_global::<On>() { return; } // once, however many windows open
    cx.set_global(On);
    cx.intercept_keystrokes(|ev, window, cx| {
        if !active(cx) { return; }
        let k = &ev.keystroke;
        let m = k.modifiers;
        if k.key == "escape" && !(m.platform || m.control || m.alt || m.shift) { cancel(window, cx); }
        cx.stop_propagation();
    }).detach();
}
