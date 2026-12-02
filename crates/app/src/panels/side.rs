//! The right-hand panels (web arrange/ui/Collab.tsx and the History panel): Comments with Chat · Notes, and History
//! with Versions · Undo. Chat lists every comment and reply on its own in time order (yours on the right, others on
//! the left with their name), each saying where it is ("Bar 9 to Bar 13 · Bass"); a click on one shows that place on
//! the timeline. The box at the foot sends a comment on the whole project. Notes shows the project's shared notes.
//! Versions lists named and auto versions (name and time only, Leo's rule), Undo lists your undo steps, newest on top.
//! Agent edits show as cards (agent_cards.rs) and Ask Agent runs the person's Claude Code (agent_state.rs). Not yet here: voice notes.
use super::state::{Doc, DocEvent};
use crate::kit::{theme, FieldEvent, Push, Seg, TextField, Tone};
use gpui::{App, Context, Entity, Focusable, FontWeight, SharedString, Subscription, Window, div, prelude::*, px};
use project::types::Thread;
use project::Song;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Comments, History }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Chat, Notes, Versions, Undo }

/// One message in the Chat: a thread's first words or one of its replies.
#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub thread: String,
    pub author: String,
    pub at: f64,
    pub body: String,
    pub place: Option<String>,
    pub tick: Option<f64>,
    pub mine: bool,
    pub resolved: bool,
    /// The reply quotes the message it answers (the one before it in its thread).
    pub quote: Option<String>,
    /// The message's own id (a reply's, or the thread's), and who it names with "@".
    pub id: String,
    pub mentions: Vec<String>,
    /// Mine, and someone else wrote after it (or the thread was resolved): it gets a check mark.
    pub answered: bool,
    /// Someone else's, and newer than the thread's read time: the New line goes over the first of these.
    pub new: bool,
}

/// "Claude" for `agent:claude`, else the author as stored.
pub fn author_name(a: &str) -> String {
    match a.strip_prefix("agent:") {
        Some(n) => {
            let mut c = n.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_else(|| "Agent".into())
        }
        None => a.to_string(),
    }
}

fn bar_of(song: &Song, tick: f64) -> i64 {
    (tick / project::PPQ / song.sig.0.max(1) as f64).floor() as i64 + 1
}

/// Where a comment points, in words, and its start tick (collab.ts whereOf + trackName); None for the whole project.
pub fn place_of(song: &Song, anchor: &Value) -> (Option<String>, Option<f64>) {
    let (place, tick) = place_without_piece(song, anchor);
    // A piece (a plug-in, a lane, a slot, a scene, notes) says what the comment points at.
    match (editor_core::chat::piece_text(song, anchor), place) {
        (Some(p), Some(w)) => (Some(format!("{p} · {w}")), tick),
        (Some(p), None) => (Some(p), tick),
        (None, w) => (w, tick),
    }
}

fn place_without_piece(song: &Song, anchor: &Value) -> (Option<String>, Option<f64>) {
    let k = anchor.get("k").and_then(Value::as_str).unwrap_or("song");
    let track_name = |id: Option<&str>| {
        id.and_then(|id| song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id)).map(|t| format!(" · {}", t.name)).unwrap_or_default()
    };
    match k {
        "time" => {
            let s = anchor.get("s").and_then(Value::as_f64).unwrap_or(0.0);
            let e = anchor.get("e").and_then(Value::as_f64);
            let at = match e {
                Some(e) if bar_of(song, e) > bar_of(song, s) => format!("Bar {} to Bar {}", bar_of(song, s), bar_of(song, e)),
                _ => format!("Bar {}", bar_of(song, s)),
            };
            (Some(format!("{at}{}", track_name(anchor.get("track").and_then(Value::as_str)))), Some(s))
        }
        "clip" => {
            let id = anchor.get("clip").and_then(Value::as_str).unwrap_or("");
            match song.clips.iter().find(|c| c.id == id) {
                Some(c) => {
                    let s = c.span.s + anchor.get("dt").and_then(Value::as_f64).unwrap_or(0.0);
                    (Some(format!("{}, Bar {}{}", c.name, bar_of(song, s), track_name(Some(&c.span.t)))), Some(s))
                }
                None => (Some("A deleted clip".into()), None),
            }
        }
        _ => (None, None),
    }
}

pub fn chat(song: &Song, threads: &[Thread], me: &str, reads: &editor_core::chat::Reads) -> Vec<Msg> {
    use editor_core::chat::answered;
    let mut v = vec![];
    for t in threads {
        let (place, tick) = place_of(song, &t.anchor);
        // A reviewer's comment says which review it came with ("Review v2 · Bar 9").
        let place = match (editor_core::reviewback::tag(t), place) {
            (Some(g), Some(p)) => Some(format!("{g} · {p}")),
            (Some(g), None) => Some(g),
            (None, p) => p,
        };
        let resolved = t.resolved.is_some();
        let seen = reads.seen(&t.id);
        let first: String = t.body.chars().take(80).collect();
        v.push(Msg {
            thread: t.id.clone(), author: t.author.clone(), at: t.at, body: t.body.clone(), place: place.clone(), tick, mine: t.author == me, resolved, quote: None,
            id: t.id.clone(), mentions: t.mentions.clone(), answered: t.author == me && answered(t, t.at, me), new: t.author != me && t.at > seen,
        });
        let mut before = first;
        for r in &t.replies {
            v.push(Msg {
                thread: t.id.clone(), author: r.author.clone(), at: r.at, body: r.body.clone(), place: place.clone(), tick,
                mine: r.author == me, resolved, quote: Some(before.clone()),
                id: r.id.clone(), mentions: r.mentions.clone(), answered: r.author == me && answered(t, r.at, me), new: r.author != me && r.at > seen,
            });
            before = r.body.chars().take(80).collect();
        }
    }
    v.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// One message as the Chat and a pin's card draw it: who, the words (quoting what it answers), where and when.
pub fn message(id: impl Into<gpui::ElementId>, m: &Msg, me: &str) -> gpui::Stateful<gpui::Div> {
    let named = !m.mine && m.mentions.iter().any(|x| x == me);
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(theme::sp(0.5))
        .max_w(theme::sp(65.))
        .when(m.mine, |d| d.self_end())
        .when(!m.mine, |d| d.self_start())
        .when(!m.mine, |d| d.child(div().text_size(px(theme::T_XS)).font_weight(FontWeight::MEDIUM).text_color(theme::c(theme::FG_2)).child(author_name(&m.author))))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::sp(1.))
                .px(theme::sp(2.))
                .py(theme::sp(1.5))
                .rounded(px(theme::R2))
                .bg(theme::c(theme::FILL_2))
                .when(m.resolved, |d| d.opacity(0.6))
                .when_some(m.quote.clone(), |d, q| {
                    d.child(div().pl(theme::sp(1.5)).border_l_1().border_color(theme::c(theme::FILL_4)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(q))
                })
                .child(div().text_size(px(theme::T_BASE)).child(m.body.clone())),
        )
        .child(
            div()
                .flex()
                .gap(theme::sp(1.5))
                .text_size(px(theme::T_XS))
                .text_color(theme::c(theme::FG_3))
                .when_some(m.place.clone(), |d, p| d.child(p))
                .child(super::ago(m.at, super::now_ms()))
                .when(m.resolved, |d| d.child("Resolved"))
                .when(named, |d| d.child(div().px(theme::sp(1.)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_3)).text_color(theme::c(theme::FG)).child("Mentions You")))
                .when(m.answered, |d| d.child(div().id("answered").aria_label("Answered").text_color(theme::c(theme::FG)).child("✓"))),
        )
}

/// Add Comment… and Ask Agent… for a right-click menu on one piece (a plug-in, a slot, a scene): the Chat's box opens
/// on that piece (`anchor`'s `piece`), Ask Agent its main button.
pub fn comment_items(doc: &Entity<Doc>, label: &str, anchor: Value, place: String) -> Vec<crate::kit::MenuItem> {
    let go = |ask: bool| {
        let (doc, anchor, place) = (doc.clone(), anchor.clone(), place.clone());
        move |_: &mut Window, cx: &mut App| doc.update(cx, |d, cx| d.compose(super::state::Draft { anchor: anchor.clone(), place: place.clone(), ask, plan: false }, cx))
    };
    vec![crate::kit::MenuItem::new(label.to_string(), go(false)), crate::kit::MenuItem::new("Ask Agent…", go(true))]
}

pub struct SidePanel {
    pub(super) doc: Entity<Doc>,
    kind: Kind,
    tab: Tab,
    pub(super) field: Entity<TextField>,
    /// A menu asked for the box (Add Comment…, Ask Agent…): it takes the keyboard on the next frame.
    want_focus: bool,
    /// The message the New line sits over: the first one that was new when the Chat opened (the Chat reads them).
    line: Option<String>,
    /// The New Comment pop-up (Selection, Clip, Playhead, Whole Project, Pick a Spot) and the panel's more list are open.
    picker: bool,
    more: bool,
    /// The Versions tab: its list, ··· menus and Save/Rename/Restore/Delete questions (versions.rs).
    versions: Entity<super::versions::VersionsPanel>,
    /// Reviewers' comments coming back (review_back.rs).
    pub(super) back: super::review_back::Back,
    notes: Entity<super::notes::NotesEditor>,
    _subs: Vec<Subscription>,
}

impl SidePanel {
    pub fn new(doc: Entity<Doc>, kind: Kind, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| TextField::new("Message the project…", cx));
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.subscribe(&doc, |this: &mut Self, _, ev: &DocEvent, cx| {
                if let DocEvent::Compose = ev {
                    this.kind = Kind::Comments;
                    this.tab = Tab::Chat;
                    this.want_focus = true;
                    cx.notify();
                }
            }),
            cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| {
                match ev {
                    FieldEvent::Submit(_) => this.send(false, cx),
                    // Esc in the box closes the ··· and Pin… lists over it.
                    FieldEvent::Cancel if this.more || this.picker => { this.more = false; this.picker = false; cx.notify(); }
                    _ => {}
                }
            }),
        ];
        let versions = cx.new(|cx| super::versions::VersionsPanel::new(doc.clone(), cx));
        let notes = cx.new(|cx| super::notes::NotesEditor::new(doc.clone(), cx));
        SidePanel { versions, notes, doc, kind, tab: if kind == Kind::Comments { Tab::Chat } else { Tab::Versions }, field, want_focus: false, line: None, picker: false, more: false, back: Default::default(), _subs: subs }
    }
    pub fn kind(&self) -> Kind { self.kind }
    /// File › Save Version…: the Versions tab with its name field focused.
    pub fn save_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show("versions", cx);
        self.versions.update(cx, |v, cx| v.begin_save(cx));
        let h = self.versions.read(cx).field_focus(cx);
        window.focus(&h, cx);
    }
    pub fn set_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.kind = kind;
        self.tab = if kind == Kind::Comments { Tab::Chat } else { Tab::Versions };
        cx.notify();
    }
    /// Shows a tab by name: "chat", "notes", "versions" or "undo".
    pub fn show(&mut self, tab: &str, cx: &mut Context<Self>) {
        let (k, t) = match tab {
            "notes" => (Kind::Comments, Tab::Notes),
            "versions" => (Kind::History, Tab::Versions),
            "undo" => (Kind::History, Tab::Undo),
            _ => (Kind::Comments, Tab::Chat),
        };
        self.kind = k;
        self.tab = t;
        // Opening the Chat asks for the reviewers' comments again.
        if t == Tab::Chat { self.pull_reviews(cx); }
        cx.notify();
    }
    /// The Chat is the tab shown.
    pub(super) fn chat_open(&self) -> bool { self.kind == Kind::Comments && self.tab == Tab::Chat }
    /// Send: a comment on the project (or the place the menu named). `ask`: it also goes to the agent, as a reply in
    /// the thread whose answer is the newest message (Answer Claude), else as a new message (Ask Agent).
    fn send(&mut self, ask: bool, cx: &mut Context<Self>) {
        let body = self.field.read(cx).text().trim().to_string();
        if body.is_empty() { return; }
        // A reviewer's newer comment means the agent's answer isn't the newest: Ask Agent starts a new message.
        let reviewer_newest = self.review_answering(cx).is_some();
        let sent = self.doc.update(cx, |d, cx| {
            let draft = d.draft.take();
            let ask = ask || draft.as_ref().is_some_and(|x| x.ask);
            let answering = if ask && draft.is_none() && !reviewer_newest { d.answering() } else { None };
            let plan = draft.as_ref().is_some_and(|x| x.plan && x.ask);
            let anchor = draft.map_or_else(|| serde_json::json!({ "k": "song" }), |x| x.anchor);
            let people = editor_core::chat::people(&d.edit.ed.threads(), &d.user);
            let mentions = editor_core::chat::mentions_in(&body, &people);
            let id = match &answering {
                Some(t) => d.edit.ed.reply(t, &body, &mentions).then(|| t.clone()),
                None => d.edit.ed.add_comment(&anchor, &body, &mentions, None),
            };
            if let (true, Some(id), Some(s)) = (plan, &id, anchor.get("s").and_then(|v| v.as_f64())) {
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |t| t.as_millis() as f64);
                d.plan_asks.retain(|a| editor_core::plan_row::working(a, at, false, false));
                d.plan_asks.push(editor_core::plan_row::PlanAsk { thread: id.clone(), s, e: anchor.get("e").and_then(|v| v.as_f64()).unwrap_or(s), at });
            }
            d.edit.dirty = true;
            d.last_step = Some(if answering.is_some() { "Reply".into() } else { "Add Comment".into() });
            // Your own message never counts as new: the chat reads up to it.
            d.reads.mark_all(super::now_ms());
            d.changed(cx);
            let err = match (&id, ask) { (Some(id), true) => d.ask_agent(id, &body, cx).err(), _ => None };
            if let Some(e) = err { d.last_step = Some(format!("Couldn't ask the agent: {e}")); }
            id.is_some()
        });
        if sent {
            self.field.update(cx, |f, cx| f.set_text("", cx));
        }
    }

    /// The New Comment pop-up: where the comment goes (web NewComment). A place that isn't there is greyed.
    fn picker_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        use editor_core::chat::{available, Here, Where};
        let (range, clips) = { let d = self.doc.read(cx); (d.range.clone(), d.selected_clips.ids().to_vec()) };
        let here = Here { range: range.as_ref(), clips: &clips, track: None, playhead: 0.0 };
        div().id("new-comment").flex().flex_col().gap(theme::sp(0.5)).px(theme::sp(2.)).pt(theme::sp(2.)).flex_none()
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("New Comment"))
            .children(Where::ALL.iter().map(|w| {
                let w = *w;
                let on = available(w, &here);
                Push::new(SharedString::from(format!("nc-{w:?}")), w.label()).small().disabled(!on).on_click(cx.listener(move |this, _, _, cx| {
                    this.picker = false;
                    this.doc.update(cx, |_, cx| cx.emit(DocEvent::NewComment(w)));
                    cx.notify();
                }))
            }).collect::<Vec<_>>())
            .into_any_element()
    }

    /// The panel's more list: Mark All Read, Go to Next and Previous Comment, Export Comments.
    fn more_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (unread, open) = { let d = self.doc.read(cx); (d.unread(), editor_core::comment_export::count(&d.editor().threads(), false)) };
        let export = |mid: bool| cx.listener(move |this, _, window, cx| {
            this.more = false;
            window.dispatch_action(if mid { Box::new(crate::commands::ExportCommentsMidi) } else { Box::new(crate::commands::ExportCommentsCsv) }, cx);
            cx.notify();
        });
        div().id("more-comments").flex().flex_col().gap(theme::sp(0.5)).px(theme::sp(2.)).pt(theme::sp(2.)).flex_none()
            .child(Push::new("mark-read", if unread > 0 { format!("Mark All Read ({unread} New)") } else { "Mark All Read".into() }).small().disabled(unread == 0)
                .on_click(cx.listener(|this, _, _, cx| { this.more = false; this.doc.update(cx, |d, cx| d.mark_all_read(cx)); cx.notify(); })))
            .child(Push::new("prev-comment", "Go to Previous Comment").small().on_click(cx.listener(|this, _, window, cx| { this.more = false; window.dispatch_action(Box::new(crate::commands::PreviousComment), cx); cx.notify(); })))
            .child(Push::new("next-comment", "Go to Next Comment").small().on_click(cx.listener(|this, _, window, cx| { this.more = false; window.dispatch_action(Box::new(crate::commands::NextComment), cx); cx.notify(); })))
            .child(div().pt(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(if open == 1 { "Export the Open Comment".to_string() } else { format!("Export the {open} Open Comments") }))
            .child(Push::new("export-mid", "As Markers for Pro Tools, Cubase or Logic (.mid)").small().disabled(open == 0).on_click(export(true)))
            .child(Push::new("export-csv", "As a Spreadsheet (.csv)").small().disabled(open == 0).on_click(export(false)))
            .into_any_element()
    }

    /// What the agent is doing now: its progress line and Stop, a failed run's why, and what plays held back.
    fn agent_status(&self, cx: &App) -> Vec<gpui::AnyElement> {
        let d = self.doc.read(cx);
        let mut out = vec![];
        let line = |id: String, text: String, stop: Option<String>| {
            let doc = self.doc.clone();
            div().id(SharedString::from(id)).flex().items_center().gap(theme::sp(1.5)).px(theme::sp(2.)).py(theme::sp(1.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_1))
                .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                .child(div().flex_1().min_w_0().child(text))
                .when_some(stop, move |d, t| d.child(Push::new(SharedString::from(format!("stop-{t}")), "Stop").small().on_click(move |_, _, cx| doc.update(cx, |d, _| d.stop_agent(&t)))))
                .into_any_element()
        };
        let threads = d.editor().threads();
        for t in d.agent.working.keys() {
            let progress = threads.iter().find(|x| &x.id == t).and_then(|x| x.progress.as_ref()).and_then(|p| {
                Some(format!("{} · {}", author_name(&format!("agent:{}", p.get("by")?.as_str()?.trim_start_matches("agent:"))), p.get("text")?.as_str()?))
            });
            out.push(line(format!("run-{t}"), progress.unwrap_or_else(|| "The agent is on it. Its answer and edits show here.".into()), Some(t.clone())));
        }
        for (t, why) in &d.agent.failed { if !d.agent.working.contains_key(t) { out.push(line(format!("failed-{t}"), format!("The agent stopped: {why}"), None)); } }
        if let Some(h) = d.held_line() { out.push(line("held".into(), h, None)); }
        out
    }

    fn chat_list(&self, cx: &App) -> gpui::AnyElement {
        let d = self.doc.read(cx);
        let msgs = chat(&d.song, &d.chat_threads(), &d.user, &d.reads);
        let me = d.user.clone();
        let line = self.line.clone();
        let edits = d.open_agent_edits();
        let status = self.agent_status(cx);
        if msgs.is_empty() && edits.is_empty() && status.is_empty() {
            return hint("No comments yet. Write one below.").into_any_element();
        }
        let doc = self.doc.clone();
        div()
            .id("chat")
            .flex()
            .flex_col()
            .gap(theme::sp(2.))
            .p(theme::sp(2.))
            .overflow_y_scroll()
            .flex_1()
            .children(super::agent_cards::cards(&self.doc, cx))
            .children(status)
            .children(msgs.into_iter().enumerate().map(move |(i, m)| {
                let doc = doc.clone();
                let thread = m.thread.clone();
                let pinned = m.tick.is_some();
                let new_line = line.as_deref() == Some(m.id.as_str());
                // A pinned message opens its pin's card on the timeline (and the view goes there).
                // A reviewer's comment has no pin of its own: a click shows its time.
                let tick = m.tick;
                let msg = message(i, &m, &me).when(pinned, |d| d.on_click(move |_, _, cx| doc.update(cx, |_, cx| match tick {
                    Some(tick) if editor_core::reviewback::is_review(&thread) => cx.emit(super::DocEvent::Show { tick }),
                    _ => cx.emit(super::DocEvent::OpenPin(thread.clone())),
                })));
                // Over the first message you hadn't read: a line with "New".
                div().flex().flex_col().gap(theme::sp(2.))
                    .when(new_line, |d| d.child(
                        div().flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                            .child(div().flex_1().h(theme::sp(0.25)).bg(theme::c(theme::FILL_4)))
                            .child("New")
                            .child(div().flex_1().h(theme::sp(0.25)).bg(theme::c(theme::FILL_4))),
                    ))
                    .child(div().flex().flex_col().child(msg))
            }))
            .into_any_element()
    }

    fn undo(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (undos, redos) = self.doc.read(cx).editor().undo_steps();
        if undos.is_empty() && redos.is_empty() {
            return hint("Nothing to undo yet.").into_any_element();
        }
        let now = super::now_ms();
        let n_undo = undos.len();
        let doc = self.doc.clone();
        // Newest on top: the redo steps (greyed), then the undo steps from the newest.
        let rows: Vec<(String, f64, i64)> = redos
            .iter()
            .rev()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), s.at, -(redos.len() as i64 - i as i64)))
            .chain(undos.iter().rev().enumerate().map(|(i, s)| (s.name.clone(), s.at, i as i64)))
            .collect();
        div()
            .id("undo")
            .flex()
            .flex_col()
            .gap(theme::sp(0.25))
            .p(theme::sp(2.))
            .overflow_y_scroll()
            .flex_1()
            .children(rows.into_iter().enumerate().map(move |(i, (name, at, k))| {
                let doc = doc.clone();
                // k < 0: that many redos back to it; k >= 0: k undos (0 is where you are).
                crate::kit::ListRow::new(i, name)
                    .right(super::ago(at, now))
                    .dim(k < 0)
                    .selected(k == 0)
                    .on_click(move |_, _, cx| {
                        doc.update(cx, |d, cx| {
                            // One step at a time, so each keeps a collaborator's newer values (Undo's rule).
                            let mut last = None;
                            if k < 0 {
                                for _ in 0..(-k) { last = d.edit.redo_done().map(|u| editor_core::edit::undo_line(true, &u)).or(last); }
                            } else {
                                for _ in 0..k { last = d.edit.undo_done().map(|u| editor_core::edit::undo_line(false, &u)).or(last); }
                            }
                            if last.is_some() { d.last_step = last; }
                            d.changed(cx);
                        })
                    })
            }))
            .child(div().h(theme::sp(1.)))
            .child(div().px(theme::sp(2.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(if n_undo == 1 { "1 step".to_string() } else { format!("{n_undo} steps") }))
            .into_any_element()
    }
}

fn hint(s: &str) -> impl IntoElement {
    div().flex_1().px(theme::sp(4.)).py(theme::sp(3.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string())
}

impl Render for SidePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            let h = self.field.read(cx).focus_handle(cx);
            window.focus(&h, cx);
        }
        // Opening the Chat reads it: the New line stays over the first unread message until the Chat is left.
        if self.tab == Tab::Chat {
            let d = self.doc.read(cx);
            let msgs = chat(&d.song, &d.chat_threads(), &d.user, &d.reads);
            if let Some(m) = msgs.iter().find(|m| m.new) {
                self.line = Some(m.id.clone());
                self.doc.update(cx, |d, cx| d.mark_all_read(cx));
            }
        } else {
            self.line = None;
        }
        self.doc.update(cx, |d, _| d.fill_places());
        let draft = self.doc.read(cx).draft.as_ref().map(|d| d.place.clone());
        // A reviewer's comment is the newest message of the whole Chat (reviews included): the box can answer them
        // through the api (Answer Ben), beside Ask Agent.
        let review_ask = if draft.is_none() { self.review_answering(cx).map(|(_, who, _)| format!("Answer {who}")) } else { None };
        // Ask Agent, or Answer Claude while the agent's answer is the newest message (it goes on where it was).
        let ask_label = {
            let d = self.doc.read(cx);
            d.can_ask_agent().then(|| match d.answering() {
                Some(t) if d.draft.is_none() && review_ask.is_none() => format!("Answer {}", d.editor().threads().iter().find(|x| x.id == t).and_then(|x| x.replies.last()).map(|r| author_name(&r.author)).unwrap_or_else(|| "Claude".into())),
                _ => "Ask Agent".to_string(),
            })
        };

        let review_note = self.back.note.clone();
        // All four tabs in one row (the window has room; nothing hides behind a switch). Kind only picks the start tab.
        let cur = match self.tab { Tab::Chat => "chat", Tab::Notes => "notes", Tab::Versions => "versions", Tab::Undo => "undo" };
        let view = cx.entity().downgrade();
        let body = match self.tab {
            Tab::Chat => self.chat_list(cx),
            Tab::Notes => self.notes.clone().into_any_element(),
            Tab::Versions => self.versions.clone().into_any_element(),
            Tab::Undo => self.undo(cx),
        };
        div()
            .id("side")
            // Esc anywhere in the panel closes the ··· and Pin… lists (the old app's menus closed on Esc).
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" && (this.more || this.picker) {
                this.more = false; this.picker = false; cx.stop_propagation(); cx.notify();
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::c(theme::FILL_1))
            .border_l_1()
            .border_color(theme::c(theme::EDGE))
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_BASE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(theme::H_BAR))
                    .px(theme::sp(2.))
                    .flex_none()
                    .border_b_1()
                    .border_color(theme::c(theme::EDGE))
                    .child(
                        Seg::new("side-tabs", cur).fill()
                            .item("chat", "Chat")
                            .item("notes", "Notes")
                            .item("versions", "Versions")
                            .item("undo", "Undo")
                            .on_change(move |v: &SharedString, _, cx| {
                                let v = v.to_string();
                                view.update(cx, |this, cx| this.show(&v, cx)).ok();
                            }),
                    ),
            )
            .child(body)
            .when(self.tab == Tab::Chat, |d| {
                d.when(self.more, |d| d.child(self.more_list(cx)))
                .when(self.picker, |d| d.child(self.picker_list(cx)))
                .when_some(draft, |d, place| d.child(
                    // Where the comment goes, in full; × sends it to the whole project again.
                    div().flex().items_center().gap(theme::sp(1.5)).px(theme::sp(2.)).pt(theme::sp(2.)).flex_none()
                        .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                        .child(div().flex_1().child(place))
                        .child(div().id("draft-off").px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                            .hover(|s| s.bg(theme::c(theme::FILL_2)))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| this.doc.update(cx, |d, cx| { d.draft = None; cx.notify(); })))),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::sp(1.5))
                        .p(theme::sp(2.))
                        .flex_none()
                        .border_t_1()
                        .border_color(theme::c(theme::EDGE))
                        .when_some(review_note, |d, n| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(n)))
                        .child(self.field.clone())
                        .child(div().flex().items_center().justify_end().gap(theme::sp(1.5))
                            .child(Push::new("more", "···").on_click(cx.listener(|this, _, _, cx| { this.more = !this.more; this.picker = false; cx.notify(); })))
                            .child(Push::new("pin", "Pin…").on_click(cx.listener(|this, _, _, cx| { this.picker = !this.picker; this.more = false; cx.notify(); })))
                            .child(Push::new("send", "Send").tone(if ask_label.is_some() || review_ask.is_some() { Tone::Plain } else { Tone::Main }).on_click(cx.listener(|this, _, _, cx| this.send(false, cx))))
                            .when_some(ask_label, |d, l| d.child(Push::new("ask-agent", l).tone(if review_ask.is_some() { Tone::Plain } else { Tone::Main }).on_click(cx.listener(|this, _, _, cx| this.send(true, cx)))))
                            .when_some(review_ask, |d, l| d.child(Push::new("answer-review", l).tone(Tone::Main).disabled(self.review_sending()).on_click(cx.listener(|this, _, _, cx| this.answer_review(cx)))))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_chat_marks_new_answered_and_quotes_the_message_before() {
        use editor_core::chat::Reads;
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut doc = crate::edit::EditDoc::open(&file, "Anna").unwrap();
        let id = doc.ed.add_comment(&serde_json::json!({"k":"song"}), "mine", &[], None).unwrap();
        doc.ed.reply(&id, "answer", &[]);
        let mut threads = doc.ed.threads();
        threads[0].replies[0].author = "Ben".into();
        threads[0].replies[0].at = threads[0].at + 5.0;
        let song = doc.ed.song();
        let v = chat(&song, &threads, "Anna", &Reads::default());
        assert!(v[0].answered && !v[0].new && v[0].quote.is_none());
        assert!(v[1].new && !v[1].mine && v[1].quote.as_deref() == Some("mine"));
        let mut r = Reads::default();
        r.mark_all(f64::MAX);
        assert!(!chat(&song, &threads, "Anna", &r)[1].new);
    }

    /// The ··· and Pin… lists: Esc in the chat box closes them (the old app's menus did).
    #[gpui::test]
    fn escape_in_the_chat_box_closes_the_more_and_pin_lists(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        cx.update(crate::kit::init);
        let (view, cx) = cx.add_window_view(|_, cx| SidePanel::new(doc, Kind::Comments, cx));
        cx.run_until_parked();
        let lists = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| (v.more, v.picker));
        view.update(cx, |v, _| v.picker = true);
        view.update(cx, |v, _| v.more = true);
        view.update_in(cx, |v, window, cx| { let h = v.field.read(cx).focus_handle(cx); window.focus(&h, cx) });
        cx.simulate_keystrokes("escape");
        assert_eq!(lists(cx), (false, false), "Esc closes both");
    }

    #[test]
    fn names() {
        assert_eq!(author_name("agent:claude"), "Claude");
        assert_eq!(author_name("leo"), "leo");
    }
}
