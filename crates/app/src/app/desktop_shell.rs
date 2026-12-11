//! GPUI as the shell off a Mac (Linux now, Windows later): what macshell's calls queued (macshell::host), answered
//! with GPUI's own question, open dialog, Show in Folder and quit. One question at a time: a window shows one, so the
//! next waits for the answer.
use std::collections::VecDeque;
use std::path::PathBuf;

use gpui::{App, Global, PathPromptOptions, PromptLevel};
use macshell::host::Ask;
use macshell::mac::SaveAnswer;

/// Asks waiting their turn, and whether one is open now.
#[derive(Default)]
struct Waiting {
    asks: VecDeque<Ask>,
    open: bool,
}
impl Global for Waiting {}

/// Takes what macshell queued and starts the next question when none is open.
pub fn serve(cx: &mut App) {
    let new = macshell::host::take();
    cx.default_global::<Waiting>().asks.extend(new);
    next(cx);
}

fn next(cx: &mut App) {
    loop {
        let w = cx.default_global::<Waiting>();
        if w.open {
            return;
        }
        let Some(ask) = w.asks.pop_front() else { return };
        match ask {
            Ask::Reveal(path) => cx.reveal_path(&path),
            Ask::QuitNow => {
                crate::agents::stop_all();
                cx.quit();
                return;
            }
            Ask::Confirm { title, text, ok, cancel, done } => {
                return question(cx, &title, &text, vec![ok, cancel], Box::new(move |i| done(i == Some(0))));
            }
            Ask::Save { name, done } => {
                let title = format!("Do you want to save the changes made to “{name}”?");
                let answers = vec!["Save".into(), "Don’t Save".into(), "Cancel".into()];
                return question(cx, &title, "Your changes will be lost if you don’t save them.", answers, Box::new(move |i| {
                    done(match i {
                        Some(0) => SaveAnswer::Save,
                        Some(1) => SaveAnswer::DontSave,
                        _ => SaveAnswer::Cancel,
                    })
                }));
            }
            Ask::Open { done } => {
                cx.default_global::<Waiting>().open = true;
                // The desktop's file dialog (the XDG portal): a project file; a project's folder opens too.
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Open".into()),
                });
                cx.spawn(async move |cx| {
                    let path: Option<PathBuf> = match rx.await {
                        Ok(Ok(Some(paths))) => paths.into_iter().next(),
                        Ok(Err(e)) => {
                            eprintln!("the file dialog couldn't open: {e}");
                            None
                        }
                        _ => None,
                    };
                    done(path);
                    cx.update(|cx| {
                        cx.default_global::<Waiting>().open = false;
                        next(cx);
                    })
                    .ok();
                })
                .detach();
                return;
            }
        }
    }
}

/// A question in the front window; `done(None)` when there's no window or it went away unanswered.
fn question(cx: &mut App, title: &str, text: &str, answers: Vec<String>, done: Box<dyn FnOnce(Option<usize>)>) {
    let Some(w) = cx.active_window().or_else(|| cx.windows().into_iter().next()) else {
        // No window to ask in (after Close Window): the first answer, as Quit with nothing open goes ahead.
        done(Some(0));
        return next(cx);
    };
    let rx = w.update(cx, |_, window, cx| {
        let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
        window.prompt(PromptLevel::Warning, title, Some(text), &answers, cx)
    });
    let Ok(rx) = rx else {
        done(None);
        return next(cx);
    };
    cx.default_global::<Waiting>().open = true;
    cx.spawn(async move |cx| {
        let i = rx.await.ok();
        done(i);
        cx.update(|cx| {
            cx.default_global::<Waiting>().open = false;
            next(cx);
        })
        .ok();
    })
    .detach();
}
