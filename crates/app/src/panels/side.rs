//! The right-hand panels (web arrange/ui/Collab.tsx and the History panel): Comments with Chat · Notes, and History
//! with Versions · Undo. Chat lists every comment and reply on its own in time order (yours on the right, others on
//! the left with their name), each saying where it is ("Bar 9 to Bar 13 · Bass"); a click on one shows that place on
//! the timeline. The box at the foot sends a comment on the whole project. Notes shows the project's shared notes.
//! Versions lists the project's versions (name and time only, Leo's rule; no auto versions), Undo lists your undo
//! steps, newest on top.
//! Agent edits show as cards (agent_cards.rs) and Ask Agent runs the person's Claude Code (agent_state.rs). Not yet here: voice notes.
use crate::kit::ScrollBar;
use super::state::{Doc, DocEvent};
use crate::kit::{theme, FieldEvent, MenuItem, Push, Seg, TextField};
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
    /// The reply quotes the message it answers (who wrote it, its first words): the newest one before it by someone
    /// else, else the thread's first (web Collab.tsx `answers`).
    pub quote: Option<(String, String)>,
    /// The message's own id (a reply's, or the thread's), and who it names with "@".
    pub id: String,
    pub mentions: Vec<String>,
    /// Mine, and someone else wrote after it (or the thread was resolved): it gets a check mark.
    pub answered: bool,
    /// Someone else's, and newer than the thread's read time: the New line goes over the first of these.
    pub new: bool,
    /// The color of the track it points at (a bar range or a clip on a track): the message's edge and its place's
    /// mark take it (Leo 2026-12-08, "accents on bar or instrument with colors").
    pub color: Option<u32>,
}

/// A message's fill (Leo 2026-12-08, "lighter, more color like labit's chat", "in togeda theme, light track colors"):
/// its author's color (people take the track colors, `pins::person_color`) most of the way to white, so each voice
/// in the Chat has its own light tint and the words stay dark on it.
pub fn bubble(author: &str) -> gpui::Hsla {
    theme::track_light(project::PALETTE[crate::pins::person_color(author)])
}

/// The color of the track a comment's anchor points at, if it points at one.
pub fn track_color(song: &Song, anchor: &Value) -> Option<u32> {
    let id = super::agent_state::anchor_track(song, anchor)?;
    song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id).map(|t| project::PALETTE[t.color.rem_euclid(12) as usize])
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
        let color = track_color(song, &t.anchor);
        v.push(Msg {
            thread: t.id.clone(), author: t.author.clone(), at: t.at, body: t.body.clone(), place: place.clone(), tick, mine: project::comments::is_me(&t.author, me), resolved, quote: None,
            id: t.id.clone(), mentions: t.mentions.clone(), answered: project::comments::is_me(&t.author, me) && answered(t, t.at, me), new: !project::comments::is_me(&t.author, me) && t.at > seen, color,
        });
        for r in &t.replies {
            let (who, said) = editor_core::chat::answers(t, r.at, &r.author, &r.id);
            let said: String = said.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
            v.push(Msg {
                thread: t.id.clone(), author: r.author.clone(), at: r.at, body: r.body.clone(), place: place.clone(), tick,
                // Your own words quoted say "You", never your account's id (Leo 2026-12-07: a long id ran out of the card).
                mine: project::comments::is_me(&r.author, me), resolved, quote: Some((if project::comments::is_me(who, me) { "You".into() } else { author_name(who) }, said)),
                id: r.id.clone(), mentions: r.mentions.clone(), answered: project::comments::is_me(&r.author, me) && answered(t, r.at, me), new: !project::comments::is_me(&r.author, me) && r.at > seen, color,
            });
        }
    }
    v.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// A message's time as the web's `chatTime`: "9:25 AM" today, else "Dec 1, 9:25 AM", in this computer's time zone.
pub fn chat_clock(ms: f64) -> String {
    #[cfg(unix)]
    {
        let local = |ms: f64| {
            let secs = (ms / 1000.0).floor() as libc::time_t;
            let mut tm: libc::tm = unsafe { std::mem::zeroed() };
            unsafe { libc::localtime_r(&secs, &mut tm); }
            tm
        };
        let (t, now) = (local(ms), local(super::now_ms()));
        let today = t.tm_year == now.tm_year && t.tm_yday == now.tm_yday;
        return editor_core::chat::chat_time(t.tm_hour as u32, t.tm_min as u32, today, t.tm_mon as u32, t.tm_mday as u32);
    }
    #[allow(unreachable_code)]
    super::ago(ms, super::now_ms())
}

/// One message as the Chat and a pin's card draw it (web Collab.tsx ChatMsg): a pin's place over it, then who and
/// when, the quote of what it answers, the words. Yours on the right in fill-3, others on the left in fill-2.
pub fn message(id: impl Into<gpui::ElementId>, m: &Msg, me: &str) -> gpui::Stateful<gpui::Div> { message_sel(id, m, me, None) }

/// `message`, its words selectable and copyable in the Chat (super::chat_text).
pub fn message_sel(id: impl Into<gpui::ElementId>, m: &Msg, me: &str, sel: Option<(&super::chat_text::Shared, &gpui::FocusHandle)>) -> gpui::Stateful<gpui::Div> {
    use crate::kit::icon::{glyph, Icon};
    let named = !m.mine && m.mentions.iter().any(|x| x == me);
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(theme::sp(0.5))
        .max_w(gpui::relative(0.88))
        .min_w_0()
        .px(theme::sp(2.))
        .py(theme::sp(1.5))
        .rounded(px(theme::R2))
        // Lighter and in color, as labit's chat (Leo 2026-12-08): yours green, Claude's in its own warm color.
        .bg(bubble(&m.author))
        .when(m.mine, |d| d.self_end())
        .when(!m.mine, |d| d.self_start())
        .when(m.resolved, |d| d.opacity(theme::O_QUIET))
        // On a track: its color down the message's left edge (Leo 2026-12-08, "accents on bar or instrument").
        .when_some(m.color, |d, col| d.relative().child(div().absolute().left_0().top_0().bottom_0().w(theme::sp(1.)).bg(theme::c(col))))
        // A pin's messages say where it is; a click opens its card on the track. The pin takes the track's color.
        .when_some(m.place.clone().filter(|_| m.tick.is_some()), |d, p| d.child(
            div().flex().items_start().gap(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                .child(glyph(Icon::Pin, crate::kit::theme::ICON).text_color(m.color.map_or(theme::c(theme::FG_2), theme::c)))
                .child(div().flex_1().min_w_0().child(if m.resolved { format!("{p} · Resolved") } else { p })),
        ))
        .child(
            div().flex().items_center().gap(theme::sp(1.5)).min_h(theme::sp(4.))
                .when(!m.mine, |d| d.child(div().min_w_0().font_weight(FontWeight::NORMAL).child(author_name(&m.author))))
                // Yours start on the left too, as the words under them do (Leo 2026-12-07, "align it"): the time
                // over the words' first letter, not across the card from them.
                .child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(chat_clock(m.at)))
                .when(m.answered, |d| d.child(div().id("answered").aria_label("Answered").text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child("✓")))
                .when(named, |d| d.child(div().px(theme::sp(1.)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_3)).text_size(px(theme::T_XS)).child("Mentions You")))
                // A message with no pin that is resolved says so after its time.
                .when(m.resolved && m.tick.is_none(), |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Resolved"))),
        )
        .when_some(m.quote.clone(), |d, (who, q)| {
            d.child(div().pl(theme::sp(1.5)).border_l_1().border_color(theme::c(theme::FG_3)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)) // ds-ok: a quote's bar, words' color
                // One line: the quoted words end in "…" inside the card (design-system rule 7), never past its edge.
                .child(div().flex().min_w_0().gap_x(theme::sp(1.))
                    .child(div().flex_shrink_0().max_w(gpui::relative(0.5)).truncate().font_weight(FontWeight::NORMAL).text_color(theme::c(theme::FG)).child(who))
                    .child(div().flex_1().min_w_0().truncate().child(q))))
        })
        .child(div().text_size(px(theme::T_BASE)).child(super::chat_text::body(&m.id, &m.body, &m.mentions, sel)))
}

/// Add Comment… and Ask Agent… for a right-click menu on one piece (a plug-in, a slot, a scene): the Chat's box opens
/// on that piece (`anchor`'s `piece`), Ask Agent its main button.
pub fn comment_items(doc: &Entity<Doc>, label: &str, anchor: Value, place: String) -> Vec<crate::kit::MenuItem> {
    let go = |ask: bool| {
        let (doc, anchor, place) = (doc.clone(), anchor.clone(), place.clone());
        move |_: &mut Window, cx: &mut App| doc.update(cx, |d, cx| d.compose(super::state::Draft { anchor: anchor.clone(), place: place.clone(), ask }, cx))
    };
    vec![crate::kit::MenuItem::new(label.to_string(), go(false)), crate::kit::MenuItem::new("Ask Agent…", go(true))]
}

/// The newest messages the Chat draws at first, and how many more each Show Earlier Messages adds.
const CHAT_LIMIT: usize = 80;
/// The most lines the Chat's box grows to before its words scroll inside (#825).
pub const BOX_LINES: usize = 6;
/// The arrow's column in the box's bottom-right corner: the arrow and the gap before it. The words wrap clear of it and
/// the box's scroll bar runs down it above the arrow (Leo 2026-12-10, "825 why scrol on left?").
const ARROW_COL: f32 = theme::H_CTL + 4.0;
/// How long one frame may spend reading where Claude's edits landed (the Chat's places): the rest waits a frame.
const PLACES_BUDGET: std::time::Duration = std::time::Duration::from_millis(6);

pub struct SidePanel {
    pub(super) doc: Entity<Doc>,
    /// The Chat follows the newest message while it is scrolled to the bottom (or the newest is yours); scrolled up,
    /// a Jump to Latest button says new ones came instead (UI SDK's message list).
    chat_scroll: gpui::ScrollHandle,
    chat_seen: std::rc::Rc<std::cell::Cell<(usize, usize)>>,
    /// How many of the newest messages the Chat draws (Show Earlier Messages adds more): a long project's Chat of
    /// hundreds of messages took ~200 ms to lay out on every open.
    chat_limit: std::cell::Cell<usize>,
    /// What the Chat lists (its track, or the whole project) when the limit was set: a new scope starts again.
    chat_scope: Option<String>,
    chat_behind: std::rc::Rc<std::cell::Cell<bool>>,
    kind: Kind,
    tab: Tab,
    pub(super) field: Entity<TextField>,
    /// A menu asked for the box (Add Comment…, Ask Agent…): it takes the keyboard on the next frame.
    want_focus: bool,
    /// The message the New line sits over: the first one that was new when the Chat opened (the Chat reads them).
    line: Option<String>,
    /// The New Comment pop-up (Selection, Clip, Playhead, Whole Project, Pick a Spot) is open; the head's ··· menu, where
    /// it opened (window px).
    picker: bool,
    more: Option<(f32, f32)>,
    /// The tab each panel opens on: Comments (Chat or Notes) and History (Undo or Versions), as the web keeps them.
    comments_tab: Tab,
    history_tab: Tab,
    /// When this window opened: Undo's "Opened in this tab" row.
    opened_at: f64,
    /// The Versions tab: its list, ··· menus and Save/Rename/Restore/Delete questions (versions.rs).
    versions: Entity<super::versions::VersionsPanel>,
    /// Reviewers' comments coming back (review_back.rs).
    pub(super) back: super::review_back::Back,
    /// The Chat's selected words (chat_text.rs) and the keys' place while they're selected (Cmd+C copies them).
    pub(super) chat_sel: super::chat_text::Shared,
    chat_text_focus: gpui::FocusHandle,
    notes: Entity<super::notes::NotesEditor>,
    /// Edit on your last ask put its words back in the box (#827): sending replaces that ask.
    editing: Option<super::agent_state::LastAsk>,
    /// A message's right-click menu (Copy, and Edit on your last ask): the message and where it was pressed.
    msg_menu: Option<(String, (f32, f32))>,
    _subs: Vec<Subscription>,
}

impl SidePanel {
    pub fn new(doc: Entity<Doc>, kind: Kind, cx: &mut Context<Self>) -> Self {
        // The box's words show wrapped under it (`composer`), so the field's own placeholder stays empty.
        // It grows with its words up to 6 lines, then scrolls inside (#825, Leo 2026-12-10).
        let field = cx.new(|cx| { let mut f = TextField::new("", cx).multi(BOX_LINES); f.bare = true; f.corner = Some((ARROW_COL, theme::H_CTL)); f });
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.subscribe(&doc, |this: &mut Self, _, ev: &DocEvent, cx| {
                if let DocEvent::Compose = ev {
                    this.kind = Kind::Comments;
                    this.tab = Tab::Chat;
                    this.want_focus = true;
                    cx.notify();
                }
                // ShowChat is the shell's: it opens or closes the Chat (show + focus_box), deciding from the tab shown
                // before anything here changes it.
            }),
            cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| {
                match ev {
                    // Return does what the box's main (blue) button does (`enter_does`): Ask Agent where the agent can
                    // be asked, not a project message under an Ask Agent button (Leo 2026-12-07, "sup" got no answer).
                    FieldEvent::Submit(_) => this.submit(cx),
                    // Esc in the box closes the ··· and Pin… lists over it.
                    FieldEvent::Cancel if this.more.is_some() || this.picker => { this.more = None; this.picker = false; cx.notify(); }
                    // "/" alone in the box opens where to pin it (Leo 2026-12-08, "maybe as / command to pick
                    // destination"): the box's pin button went for it.
                    FieldEvent::Changed(t) if t == "/" => {
                        this.picker = true;
                        let f = this.field.clone();
                        cx.defer(move |cx| f.update(cx, |f, cx| f.set_text("", cx)));
                        cx.notify();
                    }
                    _ => {}
                }
            }),
        ];
        let versions = cx.new(|cx| super::versions::VersionsPanel::new(doc.clone(), cx));
        let notes = cx.new(|cx| super::notes::NotesEditor::new(doc.clone(), cx));
        let tab = if kind == Kind::Comments { Tab::Chat } else { Tab::Undo };
        SidePanel { chat_scroll: gpui::ScrollHandle::new(), chat_seen: Default::default(), chat_limit: std::cell::Cell::new(CHAT_LIMIT), chat_scope: None, chat_behind: Default::default(), versions, notes, doc, kind, tab, field, want_focus: false, line: None, picker: false, more: None, comments_tab: Tab::Chat, history_tab: Tab::Undo,
            opened_at: super::now_ms(), back: Default::default(), chat_sel: Default::default(), chat_text_focus: cx.focus_handle(), editing: None, msg_menu: None, _subs: subs }
    }
    pub fn kind(&self) -> Kind { self.kind }
    /// The Chat box's words (shots' `chat_box`).
    pub fn box_text(&self, cx: &App) -> String { self.field.read(cx).text().to_string() }
    /// File › Save Version…: the Versions tab with its name field focused.
    pub fn save_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show("versions", cx);
        self.versions.update(cx, |v, cx| v.begin_save(cx));
        let h = self.versions.read(cx).field_focus(cx);
        window.focus(&h, cx);
    }
    pub fn set_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.kind = kind;
        self.tab = if kind == Kind::Comments { self.comments_tab } else { self.history_tab };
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
        if k == Kind::Comments { self.comments_tab = t } else { self.history_tab = t }
        // Opening the Chat asks for the reviewers' comments again.
        if t == Tab::Chat { self.pull_reviews(cx); self.chat_limit.set(CHAT_LIMIT); self.chat_seen.set((0, 0)); }
        cx.notify();
    }
    /// The Chat is the tab shown.
    /// The Chat's box takes the keyboard on the next frame: a press opened the Chat (Leo 2026-12-03, "chat should be in
    /// input"). A window that opens with the Chat as it was left doesn't, so the timeline keeps its keys.
    pub fn focus_box(&mut self, cx: &mut Context<Self>) { self.want_focus = true; cx.notify(); }
    /// The Chat's box has the keyboard.
    pub fn box_focused(&self, window: &Window, cx: &App) -> bool { self.field.read(cx).focus_handle(cx).is_focused(window) }
    pub fn chat_open(&self) -> bool { self.kind == Kind::Comments && self.tab == Tab::Chat }
    /// Send: a comment on the project (or the place the menu named). `ask`: it also goes to the agent, as a reply in
    /// the thread whose answer is the newest message (Answer Claude), else as a new message (Ask Agent).
    /// Return in the box: the main button's action (`enter_does`).
    pub(super) fn submit(&mut self, cx: &mut Context<Self>) {
        let (can_ask, draft) = { let d = self.doc.read(cx); (d.can_ask_agent(), d.draft.is_some()) };
        let review = !draft && self.review_answering(cx).is_some();
        match enter_does(can_ask, review) {
            Enter::Review => if !self.review_sending() { self.answer_review(cx) },
            Enter::Ask => self.send(true, cx),
            Enter::Send => self.send(false, cx),
        }
    }
    fn send(&mut self, ask: bool, cx: &mut Context<Self>) {
        let body = self.field.read(cx).text().trim().to_string();
        if body.is_empty() { return; }
        // A reviewer's newer comment means the agent's answer isn't the newest: Ask Agent starts a new message.
        let reviewer_newest = self.review_answering(cx).is_some();
        // An edited ask (#827): the old one goes (its run stopped, its unfinished answer with it) and this one takes its
        // place: in its thread when it answered there, else a new thread where the old one was pinned.
        let editing = self.editing.take();
        let sent = self.doc.update(cx, |d, cx| {
            if let Some(e) = &editing { d.drop_ask(e, cx); }
            let draft = if editing.is_some() { None } else { d.draft.take() };
            let ask = ask || editing.is_some() || draft.as_ref().is_some_and(|x| x.ask);
            let answering = match &editing {
                Some(e) => e.reply.as_ref().map(|_| e.thread.clone()),
                None if ask && draft.is_none() && !reviewer_newest && d.narrow.is_none() => d.answering(),
                None => None,
            };
            let draft = match &editing { Some(e) => Some(super::state::Draft { anchor: e.anchor.clone(), place: String::new(), ask: true }), None => draft };
            // Narrowed, a message without a place of its own goes where the Chat is narrowed to (rec 8): on that track,
            // or on the picture as a whole frame where the selected time or the insert line is, so it stays in view.
            let at = d.range.as_ref().map(|r| r.s).or(d.insert.as_ref().map(|i| i.tick)).unwrap_or(0.0);
            let anchor = draft.map_or_else(|| match &d.narrow {
                Some((t, _)) if t == editor_core::chat::PICTURE =>
                    serde_json::json!({ "k": "time", "s": at, "e": null, "track": null, "piece": { "k": "spot", "x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0 } }),
                Some((t, _)) => serde_json::json!({ "k": "time", "s": 0, "e": null, "track": t, "piece": { "k": "track" } }),
                None => serde_json::json!({ "k": "song" }),
            }, |x| x.anchor);
            let people = editor_core::chat::people(&d.own_threads(), &d.user);
            let mentions = editor_core::chat::mentions_in(&body, &people);
            let id = match &answering {
                Some(t) => d.edit.ed.reply(t, &body, &mentions).then(|| t.clone()),
                None => d.edit.ed.add_comment(&anchor, &body, &mentions, None),
            };
            d.edit.dirty = true;
            d.last_step = Some(if answering.is_some() { "Reply".into() } else { "Add Comment".into() });
            // Your own message never counts as new: the chat reads up to it (narrowed, only what it shows).
            d.mark_shown_read();
            d.changed(cx);
            if let (Some(id), true) = (&id, ask) { d.note_ask(id, answering.is_some(), &body, anchor.clone()); }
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
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Pin it to"))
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

    /// A message's right-click menu: Copy (the selected words, else the whole message), and on your last ask Edit, which
    /// puts its words back in the box to change and send again (#827; only the last ask, Leo 2026-12-10).
    fn msg_items(&self, id: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let d = self.doc.read(cx);
        let threads = d.threads_kept();
        let body = threads.iter().find_map(|t| if t.id == id { Some(t.body.clone()) } else { t.replies.iter().find(|r| r.id == id).map(|r| r.body.clone()) }).unwrap_or_default();
        let picked = super::chat_text::selected(&self.chat_sel.borrow(), id, &body).map(str::to_string);
        let ask = d.editable_ask().filter(|a| a.msg() == id).cloned();
        let this = cx.entity().downgrade();
        let mut items = vec![MenuItem::new("Copy", move |_, cx| super::chat_text::copy(picked.as_deref().unwrap_or(&body), cx))];
        if let Some(a) = ask {
            items.push(MenuItem::new("Edit", move |_, cx| { let _ = this.update(cx, |p, cx| p.edit_ask(a.clone(), cx)); }));
        }
        items
    }
    /// Edit on your last ask (#827): its words in the box with the keyboard, a line over the box saying Send replaces it.
    pub(super) fn edit_ask(&mut self, a: super::agent_state::LastAsk, cx: &mut Context<Self>) {
        self.field.update(cx, |f, cx| f.set_text(a.body.clone(), cx));
        self.editing = Some(a);
        self.msg_menu = None;
        self.want_focus = true;
        cx.notify();
    }

    /// The Comments head's ··· menu (web Collab.tsx "More for comments"): Go to Previous and Next Comment, Mark All
    /// Read, and Export the Open Comments as markers or a spreadsheet.
    fn more_items(&self, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let (unread, open) = { let d = self.doc.read(cx); (d.unread(), editor_core::comment_export::count(&d.own_threads(), false)) };
        let doc = self.doc.clone();
        let act = |a: fn() -> Box<dyn gpui::Action>| move |w: &mut Window, cx: &mut App| w.dispatch_action(a(), cx);
        vec![
            MenuItem::new("Go to Previous Comment", act(|| Box::new(crate::commands::PreviousComment))).command_key("Go to Previous Comment"),
            MenuItem::new("Go to Next Comment", act(|| Box::new(crate::commands::NextComment))).command_key("Go to Next Comment"),
            MenuItem::new(if unread > 0 { format!("Mark All Read ({unread} New)") } else { "Mark All Read".into() }, move |_, cx| doc.update(cx, |d, cx| d.mark_all_read(cx))).disabled(unread == 0),
            MenuItem::Divider,
            MenuItem::Heading(if open == 1 { "Export the Open Comment".into() } else { format!("Export the {open} Open Comments").into() }),
            MenuItem::new("As Markers for Pro Tools, Cubase or Logic (.mid)", act(|| Box::new(crate::commands::ExportCommentsMidi))).disabled(open == 0),
            MenuItem::new("As a Spreadsheet (.csv)", act(|| Box::new(crate::commands::ExportCommentsCsv))).disabled(open == 0),
        ]
    }

    /// What the agent is doing now (Leo 2026-12-03, quieter agent chat, pick 2): one muted line under the ask that
    /// changes in place ("Claude is working · adding track Pad…") with Stop, and becomes the agent's message when it
    /// is done; a failed run's why and what plays held back go at the foot. Each with the ask it follows (None: the foot).
    fn agent_status(&self, cx: &App) -> Vec<(Option<String>, gpui::AnyElement)> {
        let d = self.doc.read(cx);
        let mut out = vec![];
        let line = |id: String, text: String, stop: Option<String>| {
            let doc = self.doc.clone();
            div().id(SharedString::from(id)).flex().items_center().gap(theme::sp(1.5)).px(theme::sp(2.))
                .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                .child(div().flex_1().min_w_0().child(text))
                .when_some(stop, move |d, t| d.child(Push::new(SharedString::from(format!("stop-{t}")), "Stop").small().on_click(move |_, _, cx| doc.update(cx, |d, _| d.stop_agent(&t)))))
                .into_any_element()
        };
        // Working and stopped as the agent's own message (Leo 2026-12-08, "better chat window design"): its name, then
        // what it is on (or why it stopped) in the words' size, Stop under it; the reply takes its place when it comes.
        let said = |id: String, who: String, text: String, stop: Option<String>, bad: bool| {
            let doc = self.doc.clone();
            div().id(SharedString::from(id)).flex().flex_col().gap(theme::sp(0.5)).max_w(gpui::relative(0.88)).min_w_0().self_start()
                .px(theme::sp(2.)).py(theme::sp(1.5)).rounded(px(theme::R2)).bg(bubble("agent:claude"))
                .child(div().min_h(theme::sp(4.)).flex().items_center().font_weight(FontWeight::NORMAL).child(who))
                .child(div().text_size(px(theme::T_BASE)).text_color(theme::c(if bad { theme::DANGER } else { theme::FG_2 })).child(text))
                .when_some(stop, move |d, t| d.child(div().flex().pt(theme::sp(0.5)).child(Push::new(SharedString::from(format!("stop-{t}")), "Stop").small().on_click(move |_, _, cx| doc.update(cx, |d, _| d.stop_agent(&t))))))
                .into_any_element()
        };
        let threads = d.own_threads();
        for t in d.agent.working.keys() {
            let progress = threads.iter().find(|x| &x.id == t).and_then(|x| x.progress.as_ref()).and_then(|p| {
                Some((author_name(&format!("agent:{}", p.get("by")?.as_str()?.trim_start_matches("agent:"))), p.get("text")?.as_str()?.to_string()))
            });
            let (who, text) = match progress { Some((who, what)) => (who, format!("Working: {what}…")), None => ("Claude".into(), "Working…".into()) };
            out.push((Some(t.clone()), said(format!("run-{t}"), who, text, Some(t.clone()), false)));
        }
        // Waiting asks (the queue): which run they wait on, in their words, with Stop to take them out.
        for (i, (t, _)) in d.agent.queue.iter().enumerate() {
            let on = d.ask_track(t).and_then(|id| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.name.clone()));
            let n = d.agent.queue.len();
            let text = match (i, on) {
                (0, Some(n)) => format!("Waiting: next, once the {n} is free."),
                (0, None) => "Waiting: next, once the run before it ends.".into(),
                (i, _) => format!("Waiting: {} of {n} in line.", i + 1),
            };
            out.push((Some(t.clone()), said(format!("wait-{t}"), "Claude".into(), text, Some(t.clone()), false)));
        }
        for (t, why) in &d.agent.failed { if !d.agent.working.contains_key(t) { out.push((Some(t.clone()), said(format!("failed-{t}"), "Claude".into(), format!("Stopped: {why}"), None, true))); } }
        if let Some(h) = d.held_line() { out.push((None, line("held".into(), h, None))); }
        out
    }

    fn chat_list(&self, cx: &Context<Self>) -> gpui::AnyElement {
        let d = self.doc.read(cx);
        let threads = d.threads_kept();
        let msgs = narrowed(&d.song, chat(&d.song, &threads, &d.user, &d.reads), &threads, d.narrow.as_ref().map(|n| n.0.as_str()));
        let me = d.user.clone();
        let line = self.line.clone();
        let groups = d.agent_groups_kept();
        let status = self.agent_status(cx);
        if msgs.is_empty() && groups.is_empty() && status.is_empty() {
            if d.agent_reading() { return div().into_any_element(); }
            return hint(match &d.narrow { Some((_, n)) => format!("Nothing on {n} yet. Write one below: it goes on {n}."), None if d.can_ask_agent() => "Ask Claude to change this project: the mix, a part, a sound. What it changes comes in here, to Listen to or Revert.".into(), None => "No comments yet. Write one below.".into() }).into_any_element();
        }
        let doc = self.doc.clone();
        // Following: at the bottom (within a line) when the last frame was drawn, or a new message is mine (an agent's
        // edit or status line alone never pulls a reader who scrolled up).
        // Counted without the status lines, so a working line that clears as the reply comes doesn't hide the reply.
        let count = msgs.len() + groups.len();
        let (off, max) = (self.chat_scroll.offset().y, self.chat_scroll.max_offset().y);
        let at_bottom = f32::from(max + off) < 24.0;
        let (seen, seen_msgs) = self.chat_seen.replace((count, msgs.len()));
        let mine = msgs.len() > seen_msgs && msgs.last().is_some_and(|m| m.mine);
        let following = at_bottom || mine || seen == 0;
        if count > seen || msgs.len() > seen_msgs || (seen == 0 && !status.is_empty()) {
            if following { self.chat_scroll.scroll_to_bottom(); self.chat_behind.set(false); } else { self.chat_behind.set(true); }
        } else if at_bottom { self.chat_behind.set(false); }
        // Messages counted on their own: an agent edit kept or reverted while a message comes leaves `count` the same.
        self.chat_limit.set(limit_after(self.chat_limit.get(), seen_msgs, msgs.len(), following));
        // Only the newest messages are drawn; the rest wait behind Show Earlier Messages.
        let earlier = msgs.len().saturating_sub(self.chat_limit.get());
        let more_btn = (earlier > 0).then(|| {
            let this = cx.entity().downgrade();
            div().flex().justify_center().child(crate::kit::Push::new("chat-earlier", format!("Show Earlier Messages ({earlier})")).small()
                .on_click(move |_, _, cx| { let _ = this.update(cx, |p, cx| { p.chat_limit.set(p.chat_limit.get() + CHAT_LIMIT); cx.notify(); }); }))
        });
        let jump = self.chat_behind.get().then(|| {
            let (h, behind) = (self.chat_scroll.clone(), self.chat_behind.clone());
            div().absolute().bottom(theme::sp(2.)).left_0().right_0().flex().justify_center()
                .child(crate::kit::Push::new("chat-latest", "Jump to Latest").small().on_click(move |_, _, cx| { h.scroll_to_bottom(); behind.set(false); cx.refresh_windows(); }))
        });
        // The agent's messages and its working line go in time order among the others: a message after the last one
        // written before it, a working or failed line under its ask's newest message; slot i is drawn before message i.
        let mut slots: Vec<Vec<gpui::AnyElement>> = (0..=msgs.len()).map(|_| vec![]).collect();
        for c in super::agent_cards::cards(&self.doc, cx) {
            // Commits keep whole seconds: a run in the second its ask was written still comes after the ask.
            let at = if c.at > 0.0 { c.at + 999.0 } else { 0.0 };
            // An ask's runs come right after the ask (the person's newest message in its thread before them), ahead
            // of the agent's answer; a terminal agent's by time.
            let asked = c.thread.as_ref().and_then(|t| msgs.iter().rposition(|m| &m.thread == t && !m.author.starts_with("agent:") && m.at <= at));
            let times: Vec<f64> = msgs.iter().map(|m| m.at).collect();
            slots[card_slot(&times, asked, at, earlier)].push(c.el);
        }
        for (t, el) in status {
            // A working line under an ask behind Show Earlier Messages shows at the top of what's drawn.
            let at = t.and_then(|t| msgs.iter().rposition(|m| m.thread == t)).map_or(msgs.len(), |i| i + 1).max(earlier);
            slots[at].push(el);
        }
        let tail = slots.pop().unwrap_or_default();
        let (sel, focus) = (self.chat_sel.clone(), self.chat_text_focus.clone());
        // What Cmd+C copies: the selected words of the message they're in (its words by id, as drawn).
        let bodies: std::collections::HashMap<String, String> = msgs.iter().map(|m| (m.id.clone(), m.body.clone())).collect();
        let (sel_copy, sel_all, sel_esc, sel_off) = (self.chat_sel.clone(), self.chat_sel.clone(), self.chat_sel.clone(), self.chat_sel.clone());
        let bodies_all = bodies.clone();
        let mut slots: Vec<Option<Vec<gpui::AnyElement>>> = slots.into_iter().map(Some).collect();
        let this = cx.entity().downgrade();
        div().flex_1().min_h_0().relative().flex().flex_col().child(div()
            .id("chat")
            // Words selected in a message keep the keys here: Cmd+C copies them, Cmd+A takes that whole message, Esc
            // lets go. A press anywhere else in the Chat lets go too.
            .track_focus(&self.chat_text_focus)
            .key_context("TextField")
            .on_action(move |_: &crate::kit::field::Copy, _, cx| {
                let s = sel_copy.borrow();
                if let Some(t) = s.as_ref().and_then(|x| bodies.get(&x.msg).and_then(|b| super::chat_text::selected(&s, &x.msg, b))) { super::chat_text::copy(t, cx); }
            })
            .on_action(move |_: &crate::kit::field::SelectAll, window, _| {
                let mut s = sel_all.borrow_mut();
                if let Some(x) = s.as_mut() { if let Some(b) = bodies_all.get(&x.msg) { x.anchor = 0; x.head = b.len(); window.refresh(); } }
            })
            .on_key_down(move |ev, window, _| if ev.keystroke.key == "escape" && sel_esc.borrow_mut().take().is_some() { window.refresh(); })
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, _| if sel_off.borrow_mut().take().is_some() { window.refresh(); })
            .track_scroll(&self.chat_scroll)
            .flex()
            .flex_col()
            .gap(theme::sp(2.))
            .p(px(theme::INSET_PANEL))
            .overflow_y_scroll()
            .flex_1()
            .children(more_btn)
            .children(msgs.into_iter().enumerate().skip(earlier).map(move |(i, m)| {
                let doc = doc.clone();
                let thread = m.thread.clone();
                let pinned = m.tick.is_some();
                let new_line = line.as_deref() == Some(m.id.as_str());
                // A pinned message opens its pin's card on the timeline (and the view goes there).
                // A reviewer's comment has no pin of its own: a click shows its time.
                let tick = m.tick;
                let open_words = format!("{}'s comment: click to open it here", m.author);
                // A right-click opens the message's menu: Copy, and Edit on your last ask (#827).
                let (menu_for, menu_id) = (this.clone(), m.id.clone());
                let msg = message_sel(i, &m, &me, Some((&sel, &focus)))
                    .on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
                        cx.stop_propagation();
                        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                        let _ = menu_for.update(cx, |p, cx| { p.msg_menu = Some((menu_id.clone(), at)); cx.notify(); });
                    }).when(pinned, |d| crate::info::tip(d, open_words).on_click(move |_, _, cx| doc.update(cx, |_, cx| match tick {
                    Some(tick) if editor_core::reviewback::is_review(&thread) => cx.emit(super::DocEvent::Show { tick }),
                    _ => cx.emit(super::DocEvent::OpenPin(thread.clone())),
                })));
                // Over the first message you hadn't read: a line with "New".
                div().flex().flex_col().gap(theme::sp(2.))
                    .children(slots[i].take().unwrap_or_default())
                    .when(new_line, |d| d.child(
                        div().flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                            .child(div().flex_1().h(px(theme::LINE_W)).bg(theme::c(theme::FILL_4)))
                            .child("New")
                            .child(div().flex_1().h(px(theme::LINE_W)).bg(theme::c(theme::FILL_4))),
                    ))
                    .child(div().flex().flex_col().child(msg))
            }))
            .children(tail))
            .children(jump)
            .into_any_element()
    }

    /// The Undo History (web Collab.tsx UndoList, as Pro Tools' window and Logic's list): newest on top, the steps Redo
    /// can put back greyed above the "Now" line, "Opened in this tab" at the bottom. A click goes back (or forward) to
    /// just after that step. Name and time only.
    fn undo(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (undos, redos) = self.doc.read(cx).editor().undo_steps();
        let doc = self.doc.clone();
        #[derive(PartialEq)]
        enum K { Redo, Now, Back, Start }
        // k < 0: that many redos back to it; k >= 0: k undos (0 is where you are).
        let row = |i: usize, name: String, at: f64, kind: K, k: i64| {
            let doc = doc.clone();
            let n = k.unsigned_abs();
            let steps = if n == 1 { "1 step".to_string() } else { format!("{n} steps") };
            let words = match kind {
                K::Now => format!("{name}: where the project is now"),
                K::Redo => format!("Click to redo up to “{name}”: {steps}"),
                K::Start => format!("Click to undo all {steps} made in this tab"),
                K::Back => format!("Click to go back to just after “{name}”: undoes {steps}"),
            };
            crate::info::tip(div().id(("undo-step", i)), words).flex().items_start().gap(theme::sp(2.)).px(theme::sp(2.)).py(theme::sp(1.)).rounded(px(theme::R2))
                
                .text_size(px(if kind == K::Start { theme::T_XS } else { theme::T_BASE }))
                .text_color(theme::c(match kind { K::Redo => theme::FG_3, K::Start => theme::FG_2, _ => theme::FG }))
                .when(matches!(kind, K::Now | K::Back), |d| d.bg(theme::c(theme::FILL_2)))
                .when(kind == K::Now, |d| d.border_l_1().border_color(theme::c(theme::ACCENT)))
                .hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED)))
                .child(div().flex_1().min_w_0().child(name))
                .child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(if kind == K::Redo { theme::FG_3 } else { theme::FG_2 })).child(chat_clock(at)))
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
        };
        let n_redo = redos.len() as i64;
        let mut list = div().id("undo").flex().flex_col().gap(theme::sp(0.5)).px(theme::sp(2.5)).pt(theme::sp(0.5)).pb(theme::sp(3.)).overflow_y_scroll().flex_1().min_h_0();
        let mut i = 0;
        for (j, st) in redos.iter().rev().enumerate() { list = list.child(row(i, st.name.clone(), st.at, K::Redo, -(n_redo - j as i64))); i += 1; }
        // "Now": where the project is; what's above it, Redo can put back.
        list = list.child(div().relative().flex_none().h(px(theme::LINE_W)).my(theme::sp(1.)).bg(theme::c(theme::ACCENT))
            .child(div().absolute().right_0().top(-theme::sp(1.5)).px(theme::sp(1.)).bg(theme::c(theme::FILL_2_SOLID)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::ACCENT)).child("Now")));
        for (j, st) in undos.iter().rev().enumerate() { list = list.child(row(i, st.name.clone(), st.at, if j == 0 { K::Now } else { K::Back }, j as i64)); i += 1; }
        list = list.child(row(i, "Opened in this tab".into(), self.opened_at, K::Start, undos.len() as i64));
        if undos.is_empty() && redos.is_empty() {
            list = list.child(div().my(theme::sp(2.)).px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Your edits will show here. Click one to go back to it."));
        }
        div().flex().flex_col().flex_1().min_h_0()
            .child(list.scroll_bar(format!("undo-{}", cx.entity_id())))
            .child(div().flex_none().px(theme::sp(3.)).pb(theme::sp(3.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                .child("Your own edits in this tab, up to 200. To go further back, use Versions."))
            .into_any_element()
    }
}

fn hint(s: impl Into<String>) -> impl IntoElement {
    div().flex_1().px(theme::sp(4.)).py(theme::sp(3.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.into())
}

/// The Chat's messages on one track or the picture (`key`), or all of them (Leo 2026-12-02, rec 1: the one Chat
/// narrowed, nothing stored apart).
pub fn narrowed(song: &Song, msgs: Vec<Msg>, threads: &[Thread], key: Option<&str>) -> Vec<Msg> {
    let Some(key) = key else { return msgs };
    let on: std::collections::HashSet<&str> = threads.iter().filter(|t| editor_core::chat::chat_key(song, &t.anchor).as_deref() == Some(key)).map(|t| t.id.as_str()).collect();
    msgs.into_iter().filter(|m| on.contains(m.thread.as_str())).collect()
}

/// Close on a side panel's head (web PanelHead's ✕): the window closes the panel.
pub struct SideClose;
impl gpui::EventEmitter<SideClose> for SidePanel {}

impl SidePanel {
    /// The panel's head (web PanelHead): its title, what it adds (Comments' ···, History's Save Version…), Close.
    fn head(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        use crate::kit::icon::{button, Icon};
        let title = match (self.kind, self.tab) { (Kind::History, _) => "History", (_, Tab::Notes) => "Notes", _ => "Comments" };
        let extra = match (self.kind, self.tab) {
            (Kind::Comments, Tab::Chat) => Some(button("comments-more", Icon::Dots, "More for comments", self.more.is_some(), false)
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.more = if this.more.is_some() { None } else { Some((f32::from(ev.position.x), f32::from(ev.position.y))) };
                    cx.notify();
                })).into_any_element()),
            (Kind::History, _) => Some(Push::new("ver-save", "Save Version…").small().on_click(cx.listener(|this, _, window, cx| this.save_version(window, cx))).into_any_element()),
            _ => None,
        };
        div().id("side-head").flex().items_center().gap(theme::sp(1.5)).flex_none().pt(px(theme::INSET_PANEL)).px(px(theme::INSET_PANEL)).mb(theme::sp(1.5))
            .child(div().flex_1().min_w_0().text_size(px(theme::T_BASE)).font_weight(FontWeight::NORMAL).child(title))
            .children(extra)
            .child(button("side-close", Icon::Close, "Close", false, false).on_click(cx.listener(|_, _, _, cx| cx.emit(SideClose))))
            .into_any_element()
    }

    /// The panel's two tabs under its head: Chat · Notes, or Undo · Versions.
    fn tabs(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let cur = match self.tab { Tab::Chat => "chat", Tab::Notes => "notes", Tab::Versions => "versions", Tab::Undo => "undo" };
        let view = cx.entity().downgrade();
        let seg = if self.kind == Kind::Comments { Seg::new("comments-tabs", cur).tabs().small().fill().item_said("chat", "Chat", "Every comment and pin, and asking the agent, in the order they were written")
                .item_said("notes", "Notes", "One text for the whole project: lyrics, credits, mics, delivery specs, to-dos") }
            else { Seg::new("history-tabs", cur).tabs().small().fill().item_said("undo", "Undo", "Your undo steps in this tab, to go back or forward to")
                .item_said("versions", "Versions", "Every saved version of the project, and going back to one") };
        div().id("side-tabs").flex_none().px(px(theme::INSET_PANEL)).mb(theme::sp(1.5))
            .child(seg.on_change(move |v: &SharedString, _, cx| {
                let v = v.to_string();
                view.update(cx, |this, cx| this.show(&v, cx)).ok();
            }))
            .into_any_element()
    }

    /// The Chat's box at the panel's foot: one line that grows with its words up to `BOX_LINES` (#825), the arrow inside it
    /// (Ask Agent, Answer Claude, answer a reviewer, or Send), Stop in its place while Claude works on your last ask (#827).
    fn composer(&self, ask_label: Option<String>, review_ask: Option<String>, review_note: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        use crate::kit::icon::Icon;
        let empty = self.field.read(cx).text().is_empty();
        // While Claude works on the newest ask the arrow is Stop (#827, Leo 2026-12-10), as the working message's Stop; once
        // words are typed it is the arrow again, so a click never stops a run when you meant to send (Return sends either way).
        let stop = self.doc.read(cx).newest_ask_working().filter(|_| empty);
        let focused = self.field.read(cx).focus_handle_is(window, cx);
        let answer = review_ask.as_ref().or(ask_label.as_ref().filter(|l| l.starts_with("Answer ")));
        let words = match (answer, &ask_label) {
            // The Chat is a chat with agents (Leo 2026-12-07, "its only with agents chat"): the words say who Return asks.
            (Some(a), _) => format!("Answer {}…", a.trim_start_matches("Answer ")),
            (None, Some(l)) if l.starts_with("Ask Claude about ") => format!("Ask the agent about {}…", l.trim_start_matches("Ask Claude about ")),
            (None, Some(_)) => "Ask the agent…".to_string(),
            (None, None) => "Message the project… Type @ to name someone.".to_string(),
        };
        let field = self.field.clone();
        // Lighter panels P-f (Leo 2026-12-03): the line over the box debossed, the field fill-3 with no frame at rest
        // (its accent ring while typed in stays).
        div().id("chat-box").flex().flex_col().gap(theme::sp(1.5)).p(px(theme::INSET_PANEL)).flex_none().border_t_1().border_color(crate::kit::line::clear())
            .child(crate::kit::line::edge(crate::kit::line::Side::Top))
            .when_some(review_note, |d, n| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(n)))
            // Send inside the box, as labit's (Leo 2026-12-08, "send inside input, like on labit"). What it does (Ask
            // Agent, Answer Claude, answer a reviewer, or Send where no agent can be asked) is its tip; Return does it too.
            // labit's box (Leo 2026-12-08, "send button rework it too pls make it similar to labit behaviour"): one
            // line, the words and the arrow side by side, the arrow on the words' last line; grey while empty, dark
            // (FG, not the accent: blue means on or selected) once there are words.
            .child(crate::targets::mark(div().id("chat-field"), "Chat box", "control").relative().flex().flex_row().items_end().py(theme::sp(1.)).pl(theme::sp(1.)).pr(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).border_1()
                .border_color(if focused { theme::c(theme::ACCENT) } else { crate::kit::line::clear() })
                .cursor_text()
                .on_click(move |_, window, cx| { let h = field.read(cx).focus_handle(cx); window.focus(&h, cx); })
                .child(div().relative().flex_1().min_w_0()
                    .child(self.field.clone())
                    // The box's words while it is empty, on one line cut with "…": a long track name never makes them a
                    // second line (Leo 2026-12-03, "same here"). Set as the typed words are (size, line, inset), so
                    // nothing jumps on the first key (inputs audit 16a, Leo 2026-12-05: the hint was 13 px over 11 px).
                    .when(empty, |d| d.child(crate::kit::field::hint(div().min_w_0().truncate().child(words)))))
                // The arrow in the field's bottom-right corner, over the column the field keeps for it.
                .child(div().absolute().right(theme::sp(1.)).bottom(theme::sp(1.)).child(if let Some(t) = stop {
                        let doc = self.doc.clone();
                        crate::info::tip(div().id("stop-ask").debug_selector(|| "stop-ask".into()), "Stop: Claude stops working on your last ask; what it changed so far stays, with Revert")
                            .role(gpui::Role::Button).aria_label("Stop")
                            .flex().flex_none().items_center().justify_center().size(px(theme::H_CTL)).rounded(px(theme::R1))
                            .bg(theme::c(theme::FG)).cursor_pointer()
                            .child(crate::kit::icon::glyph(Icon::StopSm, theme::ICON).text_color(theme::c(theme::PAGE)))
                            .on_click(move |_, _, cx| { cx.stop_propagation(); doc.update(cx, |d, cx| { d.stop_agent(&t); cx.notify(); }); })
                            .into_any_element()
                    } else {
                        let (tip, what) = match (&review_ask, &ask_label) {
                            (Some(l), _) => (format!("{l} (Return)"), 2u8),
                            (None, Some(l)) if l.starts_with("Answer") => (format!("{l}: sends it to the agent, who goes on where it was (Return)"), 1),
                            (None, Some(l)) => (format!("{l}: sends it and starts Claude Code on this project to answer (Return; its edits come in here, to Listen or Revert)"), 1),
                            (None, None) => ("Send: posts it in the Chat (Return)".to_string(), 0),
                        };
                        let off = empty || (what == 2 && self.review_sending());
                        crate::info::tip(div().id(if what == 1 { "ask-agent" } else if what == 2 { "answer-review" } else { "send" }), tip)
                            .flex().flex_none().items_center().justify_center().size(px(theme::H_CTL)).rounded(px(theme::R1))
                            .bg(theme::c(if off { theme::FILL_2 } else { theme::FG }))
                            .when(!off, |d| d.cursor_pointer())
                            .child(crate::kit::icon::glyph(Icon::Send, theme::ICON).text_color(theme::c(if off { theme::FG_3 } else { theme::PAGE })))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if off { return; }
                                match what { 2 => this.answer_review(cx), 1 => this.send(true, cx), _ => this.send(false, cx) }
                            }))
                            .into_any_element()
                    })))
            .into_any_element()
    }
}

impl SidePanel {
    /// Over a narrowed Chat (rec 6): "Drums", how many of the Chat's messages show, and × back to the whole project.
    fn narrow_line(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let d = self.doc.read(cx);
        let (key, name) = d.narrow.clone()?;
        let threads = d.threads_kept();
        let all = chat(&d.song, &threads, &d.user, &d.reads);
        let total = all.len();
        let shown = narrowed(&d.song, all, &threads, Some(&key)).len();
        let doc = self.doc.clone();
        Some(div().flex().items_center().gap(theme::sp(1.5)).mx(theme::sp(2.5)).mb(theme::sp(1.)).px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex_none()
            .rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).text_size(px(theme::T_XS))
            .child(div().min_w_0().flex_shrink(1.).truncate().font_weight(FontWeight::NORMAL).text_color(theme::c(theme::FG)).child(format!("Only {name}")))
            .child(div().flex_none().whitespace_nowrap().text_color(theme::c(theme::FG_2)).child(format!("{shown} of {total}")))
            .child(div().flex_1())
            .child(crate::info::tip(div().id("narrow-off").px(theme::sp(1.)).rounded(px(theme::R1)).text_color(theme::c(theme::FG)).hover(|s| s.bg(theme::c(theme::FILL_3))).child("×"), "Show the whole project's Chat again")
                .on_click(move |_, _, cx| doc.update(cx, |d, cx| { d.narrow = None; cx.notify(); })))
            .into_any_element())
    }
}

impl Render for SidePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            let h = self.field.read(cx).focus_handle(cx);
            window.focus(&h, cx);
        }
        // Opening the Chat reads it: the New line stays over the first unread message until the Chat is left.
        if self.tab == Tab::Chat {
            // Narrowed to a track or back to the whole project: the newest messages of what it lists now.
            let scope = self.doc.read(cx).narrow.as_ref().map(|n| n.0.clone());
            if scope != self.chat_scope {
                self.chat_scope = scope;
                self.chat_limit.set(CHAT_LIMIT);
                self.chat_seen.set((0, 0));
            }
            let d = self.doc.read(cx);
            // Narrowed, only the threads it shows are read: another track's new ones stay new (its count stays blue).
            // Nothing new anywhere (the kept count): no need to list the messages on every frame.
            let threads = d.threads_kept();
            let msgs = if d.unread() == 0 { vec![] } else { narrowed(&d.song, chat(&d.song, &threads, &d.user, &d.reads), &threads, d.narrow.as_ref().map(|n| n.0.as_str())) };
            if let Some(i) = msgs.iter().position(|m| m.new) {
                // The first unread message and the New line over it are drawn, not left behind Show Earlier Messages
                // (up to a few pages, so a long unread history still opens at once).
                self.chat_limit.set(limit_to_show(self.chat_limit.get(), msgs.len(), i));
                let m = &msgs[i];
                self.line = Some(m.id.clone());
                self.doc.update(cx, |d, cx| { d.mark_shown_read(); cx.notify(); });
            }
        } else {
            self.line = None;
            self.more = None;
        }
        // A share of this frame for where each edit landed; what's left comes in the next frames, newest first.
        let limit = self.chat_limit.get();
        if self.doc.update(cx, |d, cx| d.fill_places(limit, PLACES_BUDGET, cx)) { cx.on_next_frame(window, |_, _, cx| cx.notify()); }
        let draft = self.doc.read(cx).draft.as_ref().map(|d| d.place.clone());
        // A reviewer's comment is the newest message of the whole Chat (reviews included): the box can answer them
        // through the api (Answer Ben), beside Ask Agent.
        let review_ask = if draft.is_none() { self.review_answering(cx).map(|(_, who, _)| format!("Answer {who}")) } else { None };
        // Ask Agent, or Answer Claude while the agent's answer is the newest message (it goes on where it was).
        let ask_label = {
            let d = self.doc.read(cx);
            d.can_ask_agent().then(|| match (d.answering(), &d.narrow) {
                (_, Some((_, n))) if d.draft.is_none() => format!("Ask Claude about {n}"),
                (Some(t), _) if d.draft.is_none() && review_ask.is_none() => format!("Answer {}", d.own_threads().iter().find(|x| x.id == t).and_then(|x| x.replies.last()).map(|r| author_name(&r.author)).unwrap_or_else(|| "Claude".into())),
                _ => "Ask Agent".to_string(),
            })
        };
        let review_note = self.back.note.clone();
        let head = self.head(cx);
        let tabs = self.tabs(cx);
        let body = match self.tab {
            Tab::Chat => self.chat_list(cx),
            Tab::Notes => self.notes.clone().into_any_element(),
            Tab::Versions => self.versions.clone().into_any_element(),
            Tab::Undo => self.undo(cx),
        };
        let more = self.more.map(|at| {
            let items = self.more_items(cx);
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut App| { let _ = this.update(cx, |p, cx| { p.more = None; cx.notify(); }); };
            gpui::deferred(gpui::anchored().position(gpui::point(px(at.0), px(at.1))).child(div().occlude().child(crate::kit::Menu::new("more-comments", items).min_w(300.).on_close(close))))
        });
        let msg_menu = self.msg_menu.clone().filter(|_| self.tab == Tab::Chat).map(|(id, at)| {
            let items = self.msg_items(&id, cx);
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut App| { let _ = this.update(cx, |p, cx| { p.msg_menu = None; cx.notify(); }); };
            gpui::deferred(gpui::anchored().position(gpui::point(px(at.0), px(at.1))).child(div().occlude().child(crate::kit::Menu::new("chat-msg-menu", items).right_click().min_w(160.).on_close(close))))
                .with_priority(theme::Z_POP)
        });
        // An edited ask whose message left the Chat (sent, or taken out elsewhere) is no longer edited.
        if self.editing.as_ref().is_some_and(|e| self.doc.read(cx).editable_ask() != Some(e)) { self.editing = None; }
        let editing = self.editing.is_some();
        let chat = self.tab == Tab::Chat;
        let composer = chat.then(|| self.composer(ask_label, review_ask, review_note, window, cx));
        div()
            .id("side")
            // Esc anywhere in the panel closes the ··· and Pin… lists (the old app's menus closed on Esc).
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" && (this.more.is_some() || this.picker) {
                this.more = None; this.picker = false; cx.stop_propagation(); cx.notify();
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::c(theme::FILL_2))
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_BASE))
            .child(head)
            .child(tabs)
            .when_some(self.narrow_line(cx).filter(|_| self.tab == Tab::Chat), |d, l| d.child(l))
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
            .when(chat, |d| {
                d.when(self.picker, |d| d.child(self.picker_list(cx)))
                .when(editing, |d| d.child(
                    // Editing your last ask: Send replaces it (its unfinished answer goes); × keeps it as it was.
                    div().flex().items_center().gap(theme::sp(1.5)).px(theme::sp(2.5)).pt(theme::sp(2.)).flex_none()
                        .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                        .child(div().flex_1().child("Editing your last ask: sending replaces it"))
                        .child(crate::info::tip(div().id("edit-off").px(theme::sp(1.)).rounded(px(theme::R1)).hover(|s| s.bg(theme::c(theme::FILL_2))).child("×"), "Keep your last ask as it was")
                            .on_click(cx.listener(|this, _, _, cx| { this.editing = None; this.field.update(cx, |f, cx| f.set_text("", cx)); cx.notify(); }))),
                ))
                .when_some(draft, |d, place| d.child(
                    // Where the comment goes, in full; × sends it to the whole project again.
                    div().flex().items_center().gap(theme::sp(1.5)).px(theme::sp(2.5)).pt(theme::sp(2.)).flex_none()
                        .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                        .child(div().flex_1().child(place))
                        .child(div().id("draft-off").px(theme::sp(1.)).rounded(px(theme::R1))
                            .hover(|s| s.bg(theme::c(theme::FILL_2)))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| this.doc.update(cx, |d, cx| { d.draft = None; cx.notify(); })))),
                ))
            })
            .children(composer)
            .children(more)
            .children(msg_menu)
    }
}

/// Where an agent message goes among the Chat's messages (`times`, oldest first): right after its ask (`asked`), else
/// by time; one newer than the first drawn message whose ask is behind Show Earlier Messages (the first `earlier`)
/// goes at the top of what's drawn, so a recent message never hides there.
fn card_slot(times: &[f64], asked: Option<usize>, at: f64, earlier: usize) -> usize {
    let slot = asked.map_or_else(|| times.partition_point(|t| *t <= at), |i| i + 1);
    if slot < earlier && times.get(earlier).is_some_and(|t| at >= *t) { earlier } else { slot }
}

/// The Chat's limit after `now` messages where `seen` were: a reader scrolled up keeps the same first message (the limit
/// grows by what came in); one following the newest keeps the limit, so the list moves on with them.
fn limit_after(limit: usize, seen: usize, now: usize, following: bool) -> usize {
    if following || seen == 0 { limit } else { limit + now.saturating_sub(seen) }
}

/// The Chat's limit so the message at `first_new` of `len` is drawn, up to four pages.
fn limit_to_show(limit: usize, len: usize, first_new: usize) -> usize {
    limit.max(len.saturating_sub(first_new).min(4 * CHAT_LIMIT))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_recent_agent_message_answering_an_old_ask_is_drawn() {
        // 100 messages a minute apart, the newest 80 drawn: an answer now to the very first ask shows at the top.
        let times: Vec<f64> = (0..100).map(|i| i as f64 * 60_000.0).collect();
        assert_eq!(super::card_slot(&times, Some(0), 100.0 * 60_000.0, 20), 20);
        // An old answer to an old ask stays with it, behind Show Earlier Messages.
        assert_eq!(super::card_slot(&times, Some(0), 30_000.0, 20), 1);
        // With everything drawn it goes right under its ask.
        assert_eq!(super::card_slot(&times, Some(0), 100.0 * 60_000.0, 0), 1);
    }
    #[test]
    fn the_first_unread_message_is_drawn_when_the_chat_opens() {
        use super::{limit_to_show, CHAT_LIMIT};
        assert_eq!(limit_to_show(CHAT_LIMIT, 200, 150), CHAT_LIMIT, "already among the newest");
        assert_eq!(limit_to_show(CHAT_LIMIT, 200, 50), 150, "the limit reaches back to it");
        assert_eq!(limit_to_show(CHAT_LIMIT, 1000, 0), 4 * CHAT_LIMIT, "a long unread history stops at four pages");
    }

    #[test]
    fn a_reader_scrolled_up_keeps_the_first_message_as_new_ones_come() {
        let (limit, seen, now) = (super::CHAT_LIMIT, 200, 203);
        let first = |limit: usize| now - limit.min(now);
        assert_eq!(first(super::limit_after(limit, seen, now, false)), seen - limit, "the same first message stays");
        assert_eq!(super::limit_after(limit, seen, now, true), limit, "at the bottom the list follows the newest");
        assert_eq!(super::limit_after(limit, seen, seen, false), limit, "nothing new, nothing grows");
    }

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
        assert!(v[1].new && !v[1].mine && v[1].quote.as_ref().map(|q| q.1.as_str()) == Some("mine"));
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
        let lists = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| (v.more.is_some(), v.picker));
        view.update(cx, |v, _| v.picker = true);
        view.update(cx, |v, _| v.more = Some((0.0, 0.0)));
        view.update_in(cx, |v, window, cx| { let h = v.field.read(cx).focus_handle(cx); window.focus(&h, cx) });
        cx.simulate_keystrokes("escape");
        // The ··· menu has the keys while open (Leo 2026-12-05, every menu ours): Esc closes it and the keys go back to
        // the chat box, where the next Esc closes the Pin… list.
        assert_eq!(lists(cx), (false, true), "Esc closes the open ··· menu first");
        cx.simulate_keystrokes("escape");
        assert_eq!(lists(cx), (false, false), "then the Pin… list");
    }

    /// A track's chat button narrows the one Chat to it, and a message written there goes on that track (recs 1, 8).
    #[gpui::test]
    fn the_chat_narrowed_to_a_track_shows_its_messages_and_writes_on_it(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let drums = doc.read_with(cx, |d, _| d.song.tracks[0].id.clone());
        doc.update(cx, |d, _| {
            d.edit.ed.add_comment(&serde_json::json!({"k": "time", "s": 0, "e": 3840, "track": drums}), "kick", &[], None);
            d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "whole project", &[], None);
        });
        cx.update(crate::kit::init);
        let (view, cx) = cx.add_window_view(|_, cx| SidePanel::new(doc.clone(), Kind::Comments, cx));
        let shown = |cx: &mut gpui::VisualTestContext| doc.read_with(cx, |d, _| {
            let threads = d.chat_threads();
            narrowed(&d.song, chat(&d.song, &threads, &d.user, &d.reads), &threads, d.narrow.as_ref().map(|n| n.0.as_str())).len()
        });
        assert_eq!(shown(cx), 2, "the whole project's Chat");
        let (id, name) = (drums.clone(), "Drums".to_string());
        doc.update(cx, |d, cx| d.show_chat_for(id, name, cx));
        cx.run_until_parked();
        assert_eq!(shown(cx), 1, "only the Drums' message");
        assert_eq!(doc.read_with(cx, |d, _| d.chat_counts().get(&drums).copied()), Some((1, false)));
        view.update(cx, |v, cx| { v.field.update(cx, |f, cx| f.set_text("louder here", cx)); v.send(false, cx); });
        let on = doc.read_with(cx, |d, _| d.edit.ed.threads().into_iter().find(|t| t.body == "louder here").map(|t| editor_core::chat::chat_key(&d.song, &t.anchor)));
        assert_eq!(on, Some(Some(drums.clone())), "written while narrowed, it goes on the track");
        doc.update(cx, |d, _| d.narrow = None);
        assert_eq!(shown(cx), 3, "× shows everything again");
    }

    /// Narrowed to the picture, a message written there goes on the picture and stays in that Chat.
    #[gpui::test]
    fn leaving_a_tracks_chat_opens_the_whole_projects_chat_on_its_newest_page(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let drums = doc.read_with(cx, |d, _| d.song.tracks[0].id.clone());
        cx.update(crate::kit::init);
        let (view, cx) = cx.add_window_view(|_, cx| SidePanel::new(doc.clone(), Kind::Comments, cx));
        doc.update(cx, |d, cx| d.show_chat_for(drums.clone(), "Drums".into(), cx));
        view.update(cx, |v, cx| v.show("chat", cx));
        cx.run_until_parked();
        // Paged back on the track, with every message already read.
        view.update(cx, |v, cx| { v.chat_limit.set(3 * CHAT_LIMIT); v.chat_seen.set((10, 10)); cx.notify(); });
        cx.run_until_parked();
        doc.update(cx, |d, cx| { d.narrow = None; cx.notify(); });
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.chat_limit.get()), CHAT_LIMIT, "the whole project's Chat starts at its newest page");
    }

    #[gpui::test]
    fn a_message_written_in_the_picture_chat_goes_on_the_picture(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        cx.update(crate::kit::init);
        let (view, cx) = cx.add_window_view(|_, cx| SidePanel::new(doc.clone(), Kind::Comments, cx));
        doc.update(cx, |d, cx| d.show_chat_for(editor_core::chat::PICTURE.into(), "Picture".into(), cx));
        view.update(cx, |v, cx| { v.field.update(cx, |f, cx| f.set_text("cut here", cx)); v.send(false, cx); });
        let on = doc.read_with(cx, |d, _| d.edit.ed.threads().into_iter().find(|t| t.body == "cut here").map(|t| editor_core::chat::chat_key(&d.song, &t.anchor)));
        assert_eq!(on, Some(Some(editor_core::chat::PICTURE.to_string())));
    }

    /// Reading a Chat narrowed to one track leaves another track's threads unread.
    #[gpui::test]
    fn a_narrowed_chat_reads_only_the_threads_it_shows(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let (drums, bass) = doc.read_with(cx, |d, _| (d.song.tracks[0].id.clone(), d.song.tracks[1].id.clone()));
        let (on_drums, on_bass) = doc.update(cx, |d, _| (
            d.edit.ed.add_comment(&serde_json::json!({"k": "time", "s": 0, "e": 3840, "track": drums}), "kick", &[], None).unwrap(),
            d.edit.ed.add_comment(&serde_json::json!({"k": "time", "s": 0, "e": 3840, "track": bass}), "low end", &[], None).unwrap(),
        ));
        doc.update(cx, |d, cx| { d.reads = Default::default(); d.show_chat_for(drums.clone(), "Drums".into(), cx); d.mark_shown_read(); });
        doc.read_with(cx, |d, _| {
            assert!(d.reads.seen(&on_drums) > 0.0, "the Drums' thread is read");
            assert_eq!(d.reads.seen(&on_bass), 0.0, "the Bass's thread stays unread");
        });
    }

    /// Return does the box's main button (Leo 2026-12-07, "sup" got no answer: Return sent it to the project only, under
    /// a blue Ask Agent).
    #[test]
    fn return_does_the_main_button() {
        assert_eq!(enter_does(true, false), Enter::Ask, "the agent can answer: Return asks it");
        assert_eq!(enter_does(false, false), Enter::Send, "no agent here: a message to the project");
        assert_eq!(enter_does(true, true), Enter::Review, "a reviewer's comment is newest: Return answers them");
    }

    /// Return in the box while the agent's answer is the newest message: the words go to the agent (here it is still
    /// busy on that thread, so the ask waits in the queue and no Claude Code starts in a test).
    #[gpui::test]
    fn return_in_the_chat_box_asks_the_agent(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let id = doc.update(cx, |d, _| {
            let id = d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "make it louder", &[], None).unwrap();
            d.edit.ed.user = "agent:claude".into();
            d.edit.ed.reply(&id, "Done, +2 dB.", &[]);
            d.edit.ed.user = "anna".into();
            d.agent.working.insert(id.clone(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
            id
        });
        cx.update(crate::kit::init);
        let (view, cx) = cx.add_window_view(|_, cx| SidePanel::new(doc.clone(), Kind::Comments, cx));
        cx.run_until_parked();
        assert!(doc.read_with(cx, |d, _| d.can_ask_agent()), "the project has a folder: the agent can be asked");
        view.update_in(cx, |v, window, cx| { v.field.update(cx, |f, cx| f.set_text("sup", cx)); let h = v.field.read(cx).focus_handle(cx); window.focus(&h, cx) });
        cx.simulate_keystrokes("enter");
        let (replies, step) = doc.read_with(cx, |d, _| (
            d.edit.ed.threads().into_iter().find(|t| t.id == id).map(|t| t.replies.iter().map(|r| r.body.clone()).collect::<Vec<_>>()),
            d.last_step.clone(),
        ));
        assert_eq!(replies, Some(vec!["Done, +2 dB.".to_string(), "sup".to_string()]), "Return answers Claude in its thread");
        // Claude still works on that thread: the ask waits its turn in the queue (Leo 2026-12-08), no Claude Code starts.
        assert_eq!(step.as_deref(), Some("Reply"));
        assert_eq!(doc.read_with(cx, |d, _| d.queued_at(&id)), Some(0), "and asks the agent: it waits for the run on its thread");
    }

    /// The Chat's words copy (Leo 2026-12-07, "make it copyable"): selected words go to the clipboard on Cmd+C, Cmd+A
    /// takes the whole message; a quote of your own words says "You", not your account's id.
    #[gpui::test]
    fn selected_chat_words_copy_and_your_quote_says_you(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "73014739-cc74-409c-9864-f7447a4093f2").unwrap());
        let (id, reply) = doc.update(cx, |d, _| {
            let id = d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "make this cooking video", &[], None).unwrap();
            d.edit.ed.user = "agent:claude".into();
            d.edit.ed.reply(&id, "Hey! Demo Song: 120 BPM", &[]);
            d.edit.ed.user = "73014739-cc74-409c-9864-f7447a4093f2".into();
            let r = d.edit.ed.threads().into_iter().find(|t| t.id == id).unwrap().replies[0].id.clone();
            (id, r)
        });
        let quote = doc.read_with(cx, |d, _| chat(&d.song, &d.chat_threads(), &d.user, &d.reads).into_iter().find(|m| m.id == reply).and_then(|m| m.quote));
        assert_eq!(quote.map(|q| q.0), Some("You".to_string()), "your words quoted say You");
        cx.update(crate::kit::init);
        let (view, cx) = cx.add_window_view(|_, cx| SidePanel::new(doc.clone(), Kind::Comments, cx));
        view.update(cx, |v, cx| v.show("chat", cx));
        cx.run_until_parked();
        view.update_in(cx, |v, window, cx| {
            *v.chat_sel.borrow_mut() = Some(super::super::chat_text::Sel { msg: id.clone(), anchor: 5, head: 10, dragging: false });
            window.focus(&v.chat_text_focus, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-c");
        assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()), Some("this ".to_string()), "Cmd+C copies the selected words");
        cx.simulate_keystrokes("cmd-a cmd-c");
        assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()), Some("make this cooking video".to_string()), "Cmd+A takes the whole message");
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |v, _| v.chat_sel.borrow().is_none()), "Esc lets go");
    }

    /// A project with a folder (the agent can be asked) and the Chat open on it; a run on another track holds every new
    /// ask in the queue, so no Claude Code starts in a test.
    fn asking(cx: &mut gpui::TestAppContext) -> (Entity<Doc>, Entity<SidePanel>, &mut gpui::VisualTestContext, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        doc.update(cx, |d, _| { d.agent.working.insert("other".into(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false))); });
        cx.update(crate::kit::init);
        let (view, vcx) = cx.add_window_view(|_, cx| SidePanel::new(doc.clone(), Kind::Comments, cx));
        view.update(vcx, |v, cx| v.show("chat", cx));
        vcx.run_until_parked();
        (doc, view, vcx, dir)
    }
    fn ask(view: &Entity<SidePanel>, words: &str, cx: &mut gpui::VisualTestContext) {
        view.update(cx, |v, cx| { v.field.update(cx, |f, cx| f.set_text(words.to_string(), cx)); v.send(true, cx); });
        cx.run_until_parked();
    }
    fn bodies(doc: &Entity<Doc>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
        doc.read_with(cx, |d, _| d.edit.ed.threads().into_iter().flat_map(|t| std::iter::once(t.body.clone()).chain(t.replies.into_iter().map(|r| r.body))).collect())
    }

    /// #825: the Chat's box grows up to 6 lines (the other fields stay one line, kit/field.rs's tests).
    #[gpui::test]
    fn the_chat_box_grows_up_to_six_lines(cx: &mut gpui::TestAppContext) {
        let (_doc, view, cx, _dir) = asking(cx);
        assert_eq!(view.read_with(cx, |v, cx| (v.field.read(cx).is_multi(), v.field.read(cx).lines)), (true, BOX_LINES));
        assert_eq!(BOX_LINES, 6);
    }

    /// #825 (Leo 2026-12-10, "825 why scrol on left?"): the box's lines, and so its scroll bar at their right edge, run
    /// down the arrow's column at the box's right, not beside the arrow in the middle of the box.
    #[gpui::test]
    fn the_box_scroll_bar_runs_down_the_right_edge_above_the_arrow(cx: &mut gpui::TestAppContext) {
        let (_doc, view, cx, _dir) = asking(cx);
        ask(&view, "make the pad wider", cx);
        let (lines, arrow) = (cx.debug_bounds("field-lines").expect("the box's lines"), cx.debug_bounds("stop-ask").expect("the arrow"));
        let mid = arrow.left() + arrow.size.width / 2.;
        assert!(lines.right() > mid, "the lines' right edge (the bar) is in the arrow's column: {lines:?} {arrow:?}");
        assert!(lines.right() <= arrow.right(), "and never past the box's right");
    }

    /// #827: while Claude works on (or waits with) your newest ask the box's arrow is Stop; Stop takes it out, and once
    /// words are typed the arrow is Send again.
    #[gpui::test]
    fn while_claude_works_on_your_ask_the_arrow_is_stop(cx: &mut gpui::TestAppContext) {
        let (doc, view, cx, _dir) = asking(cx);
        assert!(cx.debug_bounds("stop-ask").is_none(), "nothing asked: the arrow");
        ask(&view, "make the pad wider", cx);
        let t = doc.read_with(cx, |d, _| d.newest_ask_working()).expect("the ask waits for its run");
        assert!(cx.debug_bounds("stop-ask").is_some(), "the arrow is Stop");
        view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.set_text("and", cx)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("stop-ask").is_none(), "words typed: Send again");
        view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.set_text("", cx)));
        cx.run_until_parked();
        let at = cx.debug_bounds("stop-ask").unwrap().center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(!doc.read_with(cx, |d, _| d.agent_working(&t)), "Stop took the ask out");
        assert!(cx.debug_bounds("stop-ask").is_none());
    }

    /// #827: Edit is on your last ask only; it puts the words back in the box, and sending them replaces the ask: the old
    /// ask and Claude's unfinished answer leave the Chat, the new ask goes in its place.
    #[gpui::test]
    fn edit_puts_the_last_ask_back_and_sending_replaces_it(cx: &mut gpui::TestAppContext) {
        let (doc, view, cx, _dir) = asking(cx);
        ask(&view, "make it louder", cx);
        ask(&view, "make the pad wider", cx);
        let (first, last) = doc.read_with(cx, |d, _| {
            let ts = d.edit.ed.threads();
            (ts.iter().find(|t| t.body == "make it louder").unwrap().id.clone(), ts.iter().find(|t| t.body == "make the pad wider").unwrap().id.clone())
        });
        // Claude started answering the last one.
        doc.update(cx, |d, cx| { d.edit.ed.user = "agent:claude".into(); d.edit.ed.reply(&last, "Widening the Pad…", &[]); d.edit.ed.user = "anna".into(); d.changed(cx); });
        let rows = |id: &str, cx: &mut gpui::VisualTestContext| view.update(cx, |v, cx| crate::kit::menu::labels(&v.msg_items(id, cx)));
        assert_eq!(rows(&first, cx), ["Copy"], "an older ask can't be edited");
        assert_eq!(rows(&last, cx), ["Copy", "Edit"], "the last one can");
        let items = view.update(cx, |v, cx| v.msg_items(&last, cx));
        let (_, edit) = crate::kit::menu::find(&items, "Edit").unwrap();
        cx.update(|w, cx| edit(w, cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, cx| v.box_text(cx)), "make the pad wider", "its words are back in the box");
        ask(&view, "make the pad wider and darker", cx);
        let b = bodies(&doc, cx);
        assert!(!b.iter().any(|x| x == "make the pad wider" || x == "Widening the Pad…"), "the old ask and its answer are gone: {b:?}");
        assert!(b.iter().any(|x| x == "make the pad wider and darker") && b.iter().any(|x| x == "make it louder"), "{b:?}");
        assert!(!doc.read_with(cx, |d, _| d.agent_working(&last)), "the old ask's run is stopped");
        let new = doc.read_with(cx, |d, _| d.editable_ask().map(|a| a.body.clone()));
        assert_eq!(new.as_deref(), Some("make the pad wider and darker"), "the new ask is the one Edit reaches now");
    }

    /// #827: an ask that answered Claude in its thread is replaced in that thread; Claude's words after it go with it.
    #[gpui::test]
    fn an_edited_answer_stays_in_its_thread(cx: &mut gpui::TestAppContext) {
        let (doc, view, cx, _dir) = asking(cx);
        let id = doc.update(cx, |d, cx| {
            let id = d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "make it louder", &[], None).unwrap();
            d.edit.ed.user = "agent:claude".into();
            d.edit.ed.reply(&id, "Done, +2 dB.", &[]);
            d.edit.ed.user = "anna".into();
            d.changed(cx);
            id
        });
        ask(&view, "now the bass", cx);
        doc.update(cx, |d, cx| { d.edit.ed.user = "agent:claude".into(); d.edit.ed.reply(&id, "Turning the Bass…", &[]); d.edit.ed.user = "anna".into(); d.changed(cx); });
        let a = doc.read_with(cx, |d, _| d.editable_ask().cloned()).expect("the answer is the last ask");
        assert_eq!(a.thread, id);
        view.update(cx, |v, cx| v.edit_ask(a, cx));
        ask(&view, "now the bass, −3 dB", cx);
        let replies = doc.read_with(cx, |d, _| d.edit.ed.threads().into_iter().find(|t| t.id == id).map(|t| t.replies.into_iter().map(|r| r.body).collect::<Vec<_>>()));
        assert_eq!(replies, Some(vec!["Done, +2 dB.".to_string(), "now the bass, −3 dB".to_string()]));
    }

    #[test]
    fn names() {
        assert_eq!(author_name("agent:claude"), "Claude");
        assert_eq!(author_name("leo"), "leo");
    }
}

/// What Return in the Chat's box does: the box's main (blue) button. A reviewer's comment as the newest message makes
/// Answer them main; else, where the agent can be asked, Ask Agent (or Answer Claude); else Send to the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Enter { Send, Ask, Review }
pub(super) fn enter_does(can_ask: bool, review: bool) -> Enter {
    if review { Enter::Review } else if can_ask { Enter::Ask } else { Enter::Send }
}

#[cfg(test)]
mod hint_tests {
    /// 16a: the Chat box's empty-box words are set as its typed words (kit::field::hint: the field's size, line and
    /// inset), not a size of their own, so nothing jumps on the first key.
    #[test]
    fn the_chat_hint_is_set_as_the_typed_words() {
        let src = include_str!("side.rs");
        let at = src.find(".when(empty, |d| d.child(").expect("the empty box's words");
        let line = &src[at..src[at..].find('\n').map_or(src.len(), |e| at + e)];
        assert!(line.contains("kit::field::hint("), "the hint goes through kit::field::hint: {line}");
        assert!(!line.contains("T_BASE"), "no size of its own");
    }
}
