//! The shell where GPUI itself is the shell (Linux now, Windows later): questions, the open dialog, Show in Folder
//! and the quit go to the app's own thread, which answers them with GPUI (`Window::prompt`, `prompt_for_paths`,
//! `reveal_path`, `quit`). The calls in `mac` queue an `Ask` here and wake the app (`set_waker`); the app takes them
//! (`take`) where it has `&mut App`. Main thread only, as the Mac's shell is.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;

use crate::mac::SaveAnswer;

/// Something for the app's thread to do.
pub enum Ask {
    /// A question with `ok` and `cancel`: `done(true)` for `ok`.
    Confirm { title: String, text: String, ok: String, cancel: String, done: Box<dyn FnOnce(bool)> },
    /// "Do you want to save the changes made to “name”?" with Save, Don't Save and Cancel.
    Save { name: String, done: Box<dyn FnOnce(SaveAnswer)> },
    /// File › Open…: a project file or folder, None when canceled.
    Open { done: Box<dyn FnOnce(Option<PathBuf>)> },
    /// A notice with OK alone (About Togeda).
    Info { title: String, text: String },
    /// Show in the file manager.
    Reveal(PathBuf),
    /// Quit was answered yes: the app ends.
    QuitNow,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ask>> = const { RefCell::new(VecDeque::new()) };
    static WAKER: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static SHOULD_QUIT: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
}

/// The app's thread takes asks when `wake` is called (it sends itself a message). Once set, this process is a real
/// app (not a test or a tool), and the shell's other parts (Open Recent's file) turn on.
pub fn set_waker(wake: impl Fn() + 'static) {
    WAKER.with(|w| *w.borrow_mut() = Some(Box::new(wake)));
}

/// A waker is set: an app answers asks.
pub fn active() -> bool {
    WAKER.with(|w| w.borrow().is_some())
}

/// Queues `a` and wakes the app; gives it back when no app answers.
pub fn push(a: Ask) -> Result<(), Ask> {
    if !active() {
        return Err(a);
    }
    QUEUE.with(|q| q.borrow_mut().push_back(a));
    WAKER.with(|w| {
        if let Some(w) = w.borrow().as_ref() {
            w()
        }
    });
    Ok(())
}

/// Everything waiting, oldest first.
pub fn take() -> Vec<Ask> {
    QUEUE.with(|q| q.borrow_mut().drain(..).collect())
}

/// What Quit asks first (`mac::on_should_quit`).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn set_should_quit(f: Box<dyn FnMut()>) {
    SHOULD_QUIT.with(|q| *q.borrow_mut() = Some(f));
}

/// Runs the Quit hook; false when there is none.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn ask_should_quit() -> bool {
    // Taken out while it runs, so a hook that asks to quit again doesn't borrow twice.
    let Some(mut f) = SHOULD_QUIT.with(|q| q.borrow_mut().take()) else { return false };
    f();
    SHOULD_QUIT.with(|q| {
        let mut q = q.borrow_mut();
        if q.is_none() {
            *q = Some(f);
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_and_quit() {
        assert!(push(Ask::QuitNow).is_err(), "no app: given back");
        let woke = std::rc::Rc::new(std::cell::Cell::new(0));
        let w = woke.clone();
        set_waker(move || w.set(w.get() + 1));
        assert!(push(Ask::Reveal("/tmp".into())).is_ok());
        assert!(push(Ask::QuitNow).is_ok());
        assert_eq!(woke.get(), 2);
        let got = take();
        assert!(matches!(got.as_slice(), [Ask::Reveal(_), Ask::QuitNow]));
        assert!(take().is_empty());

        assert!(!ask_should_quit());
        let n = std::rc::Rc::new(std::cell::Cell::new(0));
        let m = n.clone();
        set_should_quit(Box::new(move || {
            m.set(m.get() + 1);
            ask_should_quit(); // a hook asking again does nothing
        }));
        assert!(ask_should_quit());
        assert!(ask_should_quit());
        assert_eq!(n.get(), 2);
    }
}
