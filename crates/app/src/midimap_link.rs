//! MIDI Map mode's hand-off from the controls to the timeline (which owns the map): while Map mode is on, a click on a
//! mappable control (a Session View fader, a plug-in knob) arms it for learning instead of using it. Controls ask
//! [`on`] and call [`arm`]; the timeline reads the request each frame.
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
