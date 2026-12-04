//! The Versions tab (web arrange/ui/Collab.tsx Versions, collab.ts saveVersion/renameVersion/deleteVersion/restoreHere):
//! the project's versions (named ones, "Before restoring…" and the like; no auto versions since Leo 2026-12-03,
//! "drop"), newest on top, each with a ··· menu: Preview, Restore, Rename…, Delete
//! Version…. Save Version… (File menu, and the tab's top button) names the project as it is now. Asking happens in
//! place: a name field for Save and Rename, a question with its buttons for Restore and Delete.
//!
//! Preview shows the version read-only: `Doc::preview` holds its song, the timeline draws `Doc::shown()` and the
//! engine plays `Doc::heard()`, so the open project, its file and its undo history are never touched. `banner` is the
//! strip over the timeline with Restore and Back; the shell blocks the mouse on the timeline underneath while it shows.
//! The logic (reading a version, restoring it as one undo step) is `editor_core::versions`.
//! A named version saved in an online project gets its mix for listening (B4, crates/app/src/online.rs): the line
//! over the list says how far it is, and a version with a mix has Listen, which plays the mix to this person in the
//! place of Preview (the banner then has Back only).
use crate::kit::ScrollBar;
use super::state::Doc;
use crate::kit::{theme, FieldEvent, Menu, MenuItem, Push, TextField, Tone};
use editor_core::versions as logic;
use gpui::{
    anchored, deferred, div, point, prelude::*, px, App, Context, Entity, FontWeight, MouseButton, MouseDownEvent, SharedString,
    Subscription, Window,
};
use project::types::LocalVersion;

/// What the strip over the list is asking.
#[derive(Clone, Debug, PartialEq)]
enum Ask { Save, Rename(String), Delete(String), Restore(String) }

pub struct VersionsPanel {
    doc: Entity<Doc>,
    ask: Option<Ask>,
    field: Entity<TextField>,
    /// The ··· menu: which version, where (window px).
    menu: Option<(String, (f32, f32))>,
    /// Focus the name field on the next draw (Save Version…, Rename…), so typing never reaches the timeline's keys.
    want_focus: bool,
    /// A Delete or Restore question's keyboard (Esc cancels, Return answers), taken while it shows.
    confirm_focus: gpui::FocusHandle,
    _subs: Vec<Subscription>,
}

/// A time like the web's `toLocaleString` for the sentences: "2026-12-01 14:05" in this Mac's time zone.
pub fn when(ms: f64) -> String {
    #[cfg(unix)]
    {
        let secs = (ms / 1000.0).floor() as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&secs, &mut tm); }
        return format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min);
    }
    #[allow(unreachable_code)]
    super::ago(ms, super::now_ms())
}

/// A version's time as the web's `whenAt`: "Today, 9:25 AM", else "Dec 1, 9:25 AM".
pub fn when_at(ms: f64) -> String {
    let t = super::side::chat_clock(ms);
    if t.contains(',') { t } else { format!("Today, {t}") }
}

impl VersionsPanel {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| TextField::new("Version name", cx).light());
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
                FieldEvent::Submit(s) => this.answer_name(s.clone(), cx),
                FieldEvent::Cancel => { this.ask = None; cx.notify(); }
                FieldEvent::Changed(_) => {}
            }),
        ];
        VersionsPanel { doc, ask: None, field, menu: None, want_focus: false, confirm_focus: cx.focus_handle(), _subs: subs }
    }

    fn version(&self, id: &str, cx: &App) -> Option<LocalVersion> { self.doc.read(cx).versions().find(|v| v.id == id).cloned() }

    /// File › Save Version…: a name field over the list.
    pub fn begin_save(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |f, cx| f.set_text("", cx));
        self.ask = Some(Ask::Save);
        self.menu = None;
        self.want_focus = true;
        cx.notify();
    }
    pub fn field_focus(&self, cx: &App) -> gpui::FocusHandle { gpui::Focusable::focus_handle(self.field.read(cx), cx) }
    fn begin_rename(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(v) = self.version(id, cx) else { return };
        self.field.update(cx, |f, cx| { f.set_text(v.name.clone().unwrap_or_default(), cx); f.select_whole(cx); });
        self.ask = Some(Ask::Rename(id.to_string()));
        self.want_focus = true;
        cx.notify();
    }
    fn answer_name(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.clone() else { return };
        let r = self.doc.update(cx, |d, cx| {
            let r = match &ask { Ask::Save => logic::save_named(&mut d.edit, &name), Ask::Rename(id) => logic::rename(&mut d.edit, id, &name), _ => return None };
            // Save Version is a Save too: the project and its new version go into the file (explicit save, Leo
            // 2026-12-03); a file an agent holds just now keeps it unsaved, said on the status line.
            let r = match r {
                Ok(line) if ask == Ask::Save => match d.edit.try_save() {
                    Ok(true) => Ok(line),
                    Ok(false) => Ok(format!("{line} Not saved yet: an agent is writing this project.")),
                    Err(e) => Ok(format!("{line} {}", editor_core::edit::save_problem(&e))),
                },
                r => r,
            };
            // A named version of an online project gets its mix for listening (online.rs).
            if ask == Ask::Save && r.is_ok()
                && let Some(v) = d.versions().filter(|v| v.kind == "named").max_by(|a, b| a.at.total_cmp(&b.at)) { let id = v.id.clone(); d.online.saved(id); }
            Some(Self::said(d, r, cx))
        });
        if r == Some(true) { self.ask = None; }
        cx.notify();
    }
    /// Shows a result's sentence on the status line; true when it worked.
    fn said(d: &mut Doc, r: Result<String, String>, cx: &mut Context<Doc>) -> bool {
        let ok = r.is_ok();
        d.last_step = Some(r.unwrap_or_else(|e| e));
        d.changed(cx);
        ok
    }

    fn preview(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(v) = self.version(id, cx) else { return };
        self.menu = None;
        self.doc.update(cx, |d, cx| {
            if d.preview.as_ref().is_some_and(|p| p.id == id) { return; }
            match logic::preview(&d.edit, id, &when(v.at)) {
                Ok(p) => { d.last_step = Some(format!("Previewing {}", p.name)); d.hear_before = None; d.preview = Some(p); d.changed(cx); }
                Err(e) => { d.last_step = Some(e); cx.notify(); }
            }
        });
    }
    fn confirmed(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.take() else { return };
        self.doc.update(cx, |d, cx| match ask {
            Ask::Restore(id) => restore(d, &id, cx),
            Ask::Delete(id) => {
                let w = d.versions().find(|v| v.id == id).map(|v| when(v.at)).unwrap_or_default();
                let r = logic::delete(&mut d.edit, &id, &w);
                if d.preview.as_ref().is_some_and(|p| p.id == id) { d.preview = None; }
                Self::said(d, r, cx);
            }
            _ => {}
        });
        cx.notify();
    }

    fn menu_items(&self, id: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let this = cx.entity().downgrade();
        let run = |f: fn(&mut VersionsPanel, &str, &mut Context<VersionsPanel>)| {
            let (this, id) = (this.clone(), id.to_string());
            move |_: &mut Window, cx: &mut App| { let _ = this.update(cx, |p, cx| { p.menu = None; f(p, &id, cx); cx.notify(); }); }
        };
        vec![
            MenuItem::new("Bring Back Tracks…", run(|p, id, cx| { let id = id.to_string(); p.doc.update(cx, |_, cx| cx.emit(super::DocEvent::BringBack(id))); })),
            MenuItem::new("Rename Version…", run(|p, id, cx| p.begin_rename(id, cx))),
            MenuItem::Divider,
            MenuItem::new("Delete Version…", run(|p, id, _| p.ask = Some(Ask::Delete(id.to_string())))),
        ]
    }

    fn asking(&self, ask: &Ask, vp: gpui::Size<gpui::Pixels>, cx: &mut Context<Self>) -> gpui::AnyElement {
        // Lighter panels P-f (Leo 2026-12-03): the line under the strip debossed, not black.
        let strip = div().flex().flex_col().gap(theme::sp(1.5)).flex_none().p(theme::sp(2.)).border_b_1().border_color(crate::kit::groove::clear())
            .child(crate::kit::groove::edge(crate::kit::groove::Side::Bottom)).text_size(px(theme::T_BASE));
        let cancel = Push::new("ver-cancel", "Cancel").small().on_click(cx.listener(|p, _, _, cx| { p.ask = None; cx.notify(); }));
        let named = |id: &str| self.version(id, cx).map(|v| logic::label(&v, &when(v.at))).unwrap_or_default();
        match ask {
            Ask::Save | Ask::Rename(_) => {
                let (title, ok) = if *ask == Ask::Save { ("Save Version", "Save") } else { ("Rename Version", "Rename") };
                strip
                    .child(div().font_weight(FontWeight::NORMAL).child(title))
                    .child(self.field.clone())
                    .child(div().flex().gap(theme::sp(1.5)).justify_end().child(cancel)
                        .child(Push::new("ver-ok", ok).small().tone(Tone::Main).on_click(cx.listener(|p, _, _, cx| { let t = p.field.read(cx).text().to_string(); p.answer_name(t, cx) }))))
                    .into_any_element()
            }
            // Confirmations are the shared sheet, in the window's middle (Leo 2026-12-03, "confirmation modals … should
            // be in central screen"), not a strip at the panel's top.
            Ask::Delete(_) | Ask::Restore(_) => {
                let (title, message, ok, tone) = match ask {
                    Ask::Delete(id) => (format!("Delete {}?", named(id)), "This can't be undone. The project itself doesn't change.".to_string(), "Delete", Tone::Danger),
                    Ask::Restore(id) => (format!("Restore {}?", named(id)), "The project changes back to it. You can undo it.".to_string(), "Restore", Tone::Main),
                    _ => unreachable!(),
                };
                let cancel = Push::new("ver-cancel", "Cancel").on_click(cx.listener(|p, _, _, cx| { p.ask = None; cx.notify(); }));
                let body = div().flex().flex_col().gap(theme::sp(2.5))
                    .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(message))
                    .child(div().flex().gap(theme::sp(2.)).justify_end().child(cancel)
                        .child(Push::new("ver-do", ok).tone(tone).on_click(cx.listener(|p, _, _, cx| p.confirmed(cx)))));
                deferred(anchored().position(gpui::Point::default()).child(
                    div().occlude().relative().w(vp.width).h(vp.height).font_weight(FontWeight::NORMAL)
                        .track_focus(&self.confirm_focus)
                        .on_key_down(cx.listener(|p, ev: &gpui::KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                            "escape" => { p.ask = None; cx.notify(); }
                            "enter" => p.confirmed(cx),
                            _ => {}
                        }))
                        .child(crate::kit::sheet::sheet(title, crate::kit::theme::P_PANEL_LG, body)))).with_priority(crate::kit::theme::Z_SHEET).into_any_element()
            }
        }
    }
}

/// Restore (preview ended first): one undo step, "Restore Version", and what the project was stays a version.
fn restore(d: &mut Doc, id: &str, cx: &mut Context<Doc>) {
    d.preview = None;
    let w = d.versions().find(|v| v.id == id).map(|v| when(v.at)).unwrap_or_default();
    let r = logic::restore(&mut d.edit, id, &w);
    d.last_step = Some(r.unwrap_or_else(|e| e));
    d.changed(cx);
}

/// The strip over the timeline while a version is previewed: its name, Restore and Back.
pub fn banner(doc: &Entity<Doc>, cx: &App) -> Option<gpui::AnyElement> {
    let p = doc.read(cx).preview.as_ref()?;
    let (id, name) = (p.id.clone(), p.name.clone());
    let listen = id.starts_with(crate::online::LISTEN);
    let (d1, d2, d3, id3) = (doc.clone(), doc.clone(), doc.clone(), id.clone());
    Some(
        div()
            .id("version-banner")
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::sp(2.))
            .h(px(theme::H_BAR))
            .px(theme::sp(3.))
            .bg(theme::c(theme::FILL_2))
            .border_b_1()
            .border_color(crate::kit::line::edge_color())
            .text_size(px(theme::T_BASE))
            .text_color(theme::c(theme::FG))
            .child(div().flex_1().min_w_0().child(if listen { format!("Listening to {name}. Read-only: nothing here changes the project.") } else { format!("Previewing {name}. Read-only: nothing here changes the project.") }))
            .when(!listen, |d| d.child(Push::new("preview-bring", "Bring Back Tracks…").small().on_click(move |_, _, cx| {
                let id = id3.clone();
                d3.update(cx, |_, cx| cx.emit(super::DocEvent::BringBack(id)));
            }))
            .child(Push::new("preview-restore", "Restore").small().tone(Tone::Main).on_click(move |_, _, cx| {
                let id = id.clone();
                d1.update(cx, |d, cx| restore(d, &id, cx));
            })))
            .child(Push::new("preview-back", "Back").small().on_click(move |_, _, cx| {
                d2.update(cx, |d, cx| { d.preview = None; d.last_step = Some("Back to the project".into()); d.changed(cx); });
            }))
            .into_any_element(),
    )
}

impl Render for VersionsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            let h = self.field_focus(cx);
            window.focus(&h, cx);
        }
        let (list, previewing): (Vec<LocalVersion>, Option<String>) = {
            let d = self.doc.read(cx);
            (d.versions().rev().cloned().collect(), d.preview.as_ref().map(|p| p.id.clone()))
        };
        // Versions with a mix for listening, the one loading for Listen, and the mix being made (online.rs).
        let (mixes, listening, making) = {
            let o = &self.doc.read(cx).online;
            (o.mixes.clone(), o.listen.clone(), o.making.as_ref().map(|m| m.lock().unwrap().clone()))
        };
        let vp = window.viewport_size();
        if matches!(self.ask, Some(Ask::Delete(_) | Ask::Restore(_))) && !self.confirm_focus.is_focused(window) {
            let f = self.confirm_focus.clone();
            cx.defer_in(window, move |_, window, cx| window.focus(&f, cx));
        }
        let ask = self.ask.clone().map(|a| self.asking(&a, vp, cx));
        // A card per version (web Collab.tsx Versions): its name, when and who, then Listen (a mix to hear), Preview,
        // Restore and ··· (Bring Back Tracks…, Rename Version…, Delete Version…).
        let rows = list.into_iter().enumerate().map(|(i, v)| {
            let title = match v.name.clone().filter(|n| !n.is_empty()) { Some(n) => n, None if v.kind == "restore" => "Restored".into(), None => when_at(v.at) };
            let line = match v.by.trim() {
                "" => when_at(v.at),
                by => format!("{} · {by}", when_at(v.at)),
            };
            let (pid, rid, mid) = (v.id.clone(), v.id.clone(), v.id.clone());
            let on = previewing.as_deref() == Some(v.id.as_str());
            // A version with a mix on the server: Listen plays it to this person (online.rs).
            let listen = mixes.contains_key(&v.id).then(|| {
                let (lid, doc) = (v.id.clone(), self.doc.clone());
                let playing = previewing.as_deref() == Some(format!("{}{}", crate::online::LISTEN, v.id).as_str());
                let waiting = listening.as_deref() == Some(v.id.as_str());
                Push::new(SharedString::from(format!("ver-listen-{}", v.id)), if waiting { "Loading…" } else { "Listen" }).small().info("Listen to the mix of this version").disabled(waiting || playing)
                    .on_click(move |_, _, cx| {
                        let id = lid.clone();
                        doc.update(cx, |d, cx| { d.online.listen = Some(id); cx.notify(); });
                    })
            });
            div().id(("version", i)).flex().flex_col().gap(theme::sp(1.)).px(theme::sp(2.)).py(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .when(on, |d| d.border_1().border_color(crate::kit::line::outline()))
                .child(div().font_weight(FontWeight::NORMAL).child(title))
                .when(!line.is_empty(), |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(line)))
                .child(div().flex().flex_wrap().items_center().justify_end().gap(theme::sp(1.5))
                    .children(listen)
                    .child(Push::new(SharedString::from(format!("ver-preview-{}", v.id)), "Preview").small().info("Preview: hear and see this version without changing the project").disabled(on).on_click(cx.listener(move |p, _, _, cx| p.preview(&pid, cx))))
                    .child(Push::new(SharedString::from(format!("ver-restore-{}", v.id)), "Restore").small().on_click(cx.listener(move |p, _, _, cx| { p.ask = Some(Ask::Restore(rid.clone())); cx.notify(); })))
                    .child(crate::info::tip(div().id(SharedString::from(format!("ver-more-{}", v.id))), "Bring back tracks from this version, rename it or delete it").role(gpui::Role::Button).aria_label("More for this version")
                        .flex().flex_none().items_center().justify_center().h(px(theme::H_CTL_SM)).min_w(px(theme::H_CTL_SM)).rounded(px(theme::R1))
                        .text_color(theme::c(theme::FG_2)).hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED))).child(crate::kit::icon::glyph(crate::kit::icon::Icon::Dots, crate::kit::theme::ICON).text_color(theme::c(theme::FG_2)))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            p.menu = Some((mid.clone(), (f32::from(ev.position.x), f32::from(ev.position.y))));
                            cx.notify();
                        }))))
        }).collect::<Vec<_>>();
        // The Mac's own menu in the Mac app (shown after this frame); ours elsewhere.
        if crate::kit::menu::native(cx) && let Some((id, at)) = self.menu.take() { let items = self.menu_items(&id, cx); crate::kit::menu::pop_after(items, at, 0., window, cx); }
        let menu = self.menu.clone().map(|(id, at)| {
            let items = self.menu_items(&id, cx);
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut App| { let _ = this.update(cx, |p, cx| { p.menu = None; cx.notify(); }); };
            deferred(anchored().position(point(px(at.0), px(at.1))).child(div().occlude().child(Menu::new("ver-menu", items).min_w(160.).on_close(close))))
        });
        let empty = rows.is_empty();
        div()
            .id("versions")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(ask)
            .children(making.map(|m| div().flex_none().px(theme::sp(2.)).pt(theme::sp(2.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(m)))
            .child(if empty {
                div().flex_1().px(theme::sp(3.)).py(theme::sp(3.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                    .child("No versions yet. Save Version… saves the project under a name.").into_any_element()
            } else {
                div().id("versions-list").flex().flex_col().gap(theme::sp(2.)).px(theme::sp(2.5)).pt(theme::sp(1.5)).pb(theme::sp(4.)).overflow_y_scroll().flex_1().children(rows).scroll_bar("versions-list").into_any_element()
            })
            .children(menu)
    }
}
