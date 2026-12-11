//! GPUI as the shell off a Mac (Linux now, Windows later): what macshell's calls queued (macshell::host), answered
//! with GPUI's own question, open dialog, Show in Folder and quit. One question at a time: a window shows one, so the
//! next waits for the answer.
use std::collections::VecDeque;
use std::path::PathBuf;

use gpui::{
    div, prelude::*, px, App, Context, EventEmitter, FocusHandle, Focusable, Global, KeyDownEvent, PathPromptOptions,
    PromptLevel, PromptResponse, SharedString, Window,
};
use macshell::host::Ask;
use macshell::mac::SaveAnswer;

use crate::kit::{sheet, theme, Push, Tone};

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
            Ask::Info { title, text } => return question(cx, &title, &text, vec!["OK".into()], Box::new(|_| {})),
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
                    });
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
        });
    })
    .detach();
}

/// Questions as the kit's confirmation sheet (design-system: confirmations are `kit::sheet`, in the middle of the
/// window), not GPUI's fallback box, whose fixed width cut the words off. Set once at start.
pub fn install(cx: &mut App) {
    cx.set_prompt_builder(|_level, message, detail, answers, handle, window, cx| {
        let answers: Vec<SharedString> = answers.iter().map(|a| SharedString::from(a.label().to_string())).collect();
        let view = cx.new(|cx| Question {
            title: message.to_string().into(),
            text: detail.map(|d| SharedString::from(d.to_string())),
            answers,
            focus: cx.focus_handle(),
        });
        handle.with_view(view, window, cx)
    });
}

struct Question {
    title: SharedString,
    text: Option<SharedString>,
    /// The first is the default (Return), the last Cancel when there are several (Esc).
    answers: Vec<SharedString>,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for Question {}
impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.answers.len();
        let push = |i: usize, cx: &mut Context<Self>| {
            Push::new(SharedString::from(format!("answer-{i}")), self.answers[i].clone())
                .when(i == 0, |p| p.tone(Tone::Main))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptResponse(i))))
        };
        // The desktop's order: the default on the right, Cancel beside it, a third answer (Don't Save) on the left.
        let mut row = div().flex().items_center().gap(theme::sp(2.));
        if n == 3 {
            row = row.child(push(1, cx)).child(div().flex_1()).child(push(2, cx)).child(push(0, cx));
        } else {
            row = row.justify_end();
            for i in (0..n).rev() {
                row = row.child(push(i, cx));
            }
        }
        let body = div()
            .flex()
            .flex_col()
            .gap(theme::sp(2.5))
            .when_some(self.text.clone(), |d, t| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(t)))
            .child(row);
        let last = n.saturating_sub(1);
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |_, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "enter" => cx.emit(PromptResponse(0)),
                "escape" if last > 0 => cx.emit(PromptResponse(last)),
                _ => {}
            }))
            .child(sheet::sheet(self.title.clone(), theme::P_PANEL_LG, body))
    }
}
