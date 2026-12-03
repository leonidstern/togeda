//! The Computer MIDI Keyboard's keys (Cmd+K; Leo 2026-12-03): with it on, the letter keys play notes wherever the
//! keyboard is, except in text fields and with Cmd, Control or Option held. A note also goes into the piano roll's
//! clip as step input when its track is armed and the song stopped (RollView::step_note).

use super::Shell;
use editor_core::qwerty::Press;
use gpui::Context;
#[cfg(test)]
use gpui::Entity;

impl Shell {
    /// Takes the keyboard's keys ahead of the window's commands while it is on.
    pub(super) fn watch_qwerty(cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        cx.intercept_keystrokes(move |ev, window, cx| {
            let k = &ev.keystroke;
            if k.modifiers.platform || k.modifiers.control || k.modifiers.alt { return; }
            if ev.context_stack.iter().any(|c| c.contains("TextField")) { return; }
            let Some(shell) = me.upgrade() else { return };
            // The interceptor hears every window: only this project's window plays this project's keyboard.
            // A project tab behind the front one in the same window doesn't play either.
            let s = shell.read(cx);
            if s.behind || s.win.is_some_and(|w| w != window.window_handle()) { return; }
            let key = k.key.clone();
            let took = shell.update(cx, |s: &mut Shell, cx| s.qwerty_down(&key, cx));
            if took { cx.stop_propagation(); }
        }).detach();
    }

    /// A key down: false when the keyboard is off or the key isn't one of its.
    pub(in crate::app) fn qwerty_down(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(press) = self.timeline.update(cx, |t, cx| t.qwerty_down(key, cx)) else { return false };
        if let Press::Note([_, p, v]) = press {
            if let Some(roll) = self.roll.clone() { roll.update(cx, |r, cx| { r.step_note(p, v, cx); }); }
        }
        press != Press::Not
    }

    /// A key let go: its note off; with every key up, step input moves on a step.
    pub(in crate::app) fn qwerty_up(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.timeline.update(cx, |t, cx| t.qwerty_up(key, cx)).is_none() { return; }
        let idle = self.timeline.read(cx).qwerty.as_ref().is_none_or(|q| q.idle());
        if idle { if let Some(roll) = self.roll.clone() { roll.update(cx, |r, cx| r.step_on(cx)); } }
    }

    /// Lets go of every key still down (the window or tab went behind, so their key-ups go elsewhere), and a step
    /// chord they held moves step input on as their key-ups would have.
    pub(in crate::app) fn qwerty_let_go(&mut self, cx: &mut Context<Self>) {
        if !self.timeline.update(cx, |t, cx| t.qwerty_let_go(cx)) { return; }
        if let Some(roll) = self.roll.clone() { roll.update(cx, |r, cx| r.step_on(cx)); }
    }

    #[cfg(test)]
    pub(crate) fn roll_for_tests(&self) -> Option<Entity<crate::roll::RollView>> { self.roll.clone() }
}
