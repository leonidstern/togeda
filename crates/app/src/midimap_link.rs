//! MIDI Map mode's hand-off from the controls to the timeline (which owns the map): while Map mode is on, a click on a
//! mappable control (a plug-in knob, a Session View fader) arms it for learning instead of using it. Controls ask
//! [`on`] and call [`arm`]; the timeline reads the request each frame. What the controls show in Map mode (Live's MIDI
//! Map Mode, Leo 2026-12-02 MP6: a tint, the picked one outlined, a mapped one's "1/CC 21") is the [`Marks`] global,
//! which the timeline in front sets whenever it changes; views that draw mappable controls observe it.
use gpui::{App, EntityId, Global};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ON: AtomicBool = AtomicBool::new(false);
static REQ: Mutex<Option<String>> = Mutex::new(None);

/// MIDI Map mode is on: controls arm themselves instead of working.
pub fn on() -> bool { ON.load(Ordering::Relaxed) }
/// The tab in front says whether its Map mode is on (every frame it draws, so another tab's flag never lingers); turning
/// it off drops a request armed meanwhile, so only a timeline in Map mode ever consumes one.
pub fn set_on(v: bool) {
    ON.store(v, Ordering::Relaxed);
    if !v { REQ.lock().unwrap().take(); }
}
/// A control (its target key, see editor_core::midimap) was clicked in Map mode.
pub fn arm(key: String) { *REQ.lock().unwrap() = Some(key); }
pub fn take() -> Option<String> { REQ.lock().unwrap().take() }

/// What Map mode shows on the controls: whether it is on, the picked control (a target key) and each mapped target's
/// words ("1/CC 21"). Set by the timeline in front (`owner`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub on: bool,
    pub picked: Option<String>,
    pub texts: HashMap<String, String>,
    pub owner: Option<EntityId>,
}
impl Global for Marks {}
impl Marks {
    /// The tint a mappable control gets: None while Map mode is off, else (picked, its mapping's words).
    pub fn of(&self, key: &str) -> Option<(bool, Option<&str>)> {
        self.on.then(|| (self.picked.as_deref() == Some(key), self.texts.get(key).map(String::as_str)))
    }
}
/// The marks now (empty while no timeline set any).
pub fn marks(cx: &App) -> Option<&Marks> { cx.try_global::<Marks>().filter(|m| m.on) }
