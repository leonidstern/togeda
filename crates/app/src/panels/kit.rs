//! A kit's card (web ui/Kit.tsx; Leo 2026-11-30, "do pad grid"): any kit Togeda made shows its pads as Live's Drum Rack
//! grid, 4 x 4 a page, name and key in full; M and S per pad (shared: slot keys padMute and padSolo, the engine skips
//! those notes), pads light while their notes play, and the picked pad as Bitwig's strip: M, S, a Level knob (zone
//! gain, one Undo step) and the sounds an agent offered for it (‹ name ›, Keep, Back; a step plays only for this
//! person). What needs no window is in editor_core::kitpads and editor_core::offers.
use crate::kit::glyph::Fit as _;
use super::devices::DevicePanel;
use crate::kit::{knob, theme, Push, Tone, Tool};
use editor_core::kitpads as kp;
use editor_core::offers::{self, Place};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, MouseDownEvent, SharedString};
use project::types::{FxSlot, Track};
use std::collections::BTreeMap;
use editor_core::roll::layout::note_name as roll_note;

const KIT_W: f32 = 436.0; // ds-ok: four pads across (292) and the picked pad's column beside them (Leo 2026-12-02, no scrolling cards)
const GRID_W: f32 = 292.0; // ds-ok: the pad grid's column
const PAD_H: f32 = 46.0; // ds-ok: a pad: its name, its key and M S; four rows fit the Detail View with no scrolling
const KNOB_SIZE: f32 = crate::kit::theme::P_KNOB_LG;

/// The Level knob being turned.
#[derive(Clone, Debug)]
pub struct PadDrag { track: String, key: String, pad: i64, v0: f32, y0: f32, v: f32 }

#[derive(Default)]
pub struct KitUi {
    /// The first key in view and the picked pad, per kit (track, slot).
    view: BTreeMap<(String, String), i64>,
    picked: BTreeMap<(String, String), i64>,
    drag: Option<PadDrag>,
    /// An offered sound this person hears on a pad: (track, slot) -> (pad, option id).
    trying: BTreeMap<(String, String), (i64, String)>,
    pub(super) ticking: bool,
}

pub fn card_width(s: &FxSlot) -> Option<f32> { s.kit.then_some(KIT_W) }

/// The kit's page tabs (pick 19): the start of each page of 16 that holds a pad, in steps of 16 from the one in view
/// (a kit's view starts at 36, so its pages are 36–51, 52–67…), in order; past five, the five nearest the view.
pub fn page_starts(pads: &[i64], view: i64) -> Vec<i64> {
    let mut v: Vec<i64> = pads.iter().map(|k| kp::view_at(k - (k - view).rem_euclid(kp::PAGE))).chain([view]).collect();
    v.sort();
    v.dedup();
    if v.len() > 5 {
        v.sort_by_key(|s| (s - view).abs());
        v.truncate(5);
        v.sort();
    }
    v
}

#[cfg(test)]
mod page_tests {
    use super::*;
    #[test]
    fn a_kit_has_a_tab_per_page_with_pads_and_the_one_in_view() {
        assert_eq!(page_starts(&[36, 38, 42, 51], 36), [36]);
        assert_eq!(page_starts(&[36, 51, 60], 36), [36, 52]);
        assert_eq!(page_starts(&[36], 68), [36, 68]);
        let many: Vec<i64> = (0..8).map(|i| 4 + i * 16).collect();
        assert_eq!(page_starts(&many, 68), [36, 52, 68, 84, 100]);
    }
}

impl DevicePanel {
    fn kit_view(&self, t: &Track, s: &FxSlot, pads: &[kp::KitPad]) -> i64 {
        self.kit.view.get(&(t.id.clone(), s.key.clone())).copied().unwrap_or_else(|| kp::first_view(pads))
    }
    fn kit_pick(&mut self, track: &str, key: &str, pad: i64, cx: &mut Context<Self>) {
        let me = (track.to_string(), key.to_string());
        if self.kit.picked.get(&me) != Some(&pad) { self.kit_back(track, key, cx); }
        self.kit.picked.insert(me, pad);
        cx.notify();
    }
    fn kit_scroll(&mut self, t: &Track, s: &FxSlot, pads: &[kp::KitPad], to: i64, cx: &mut Context<Self>) {
        let _ = pads;
        self.kit.view.insert((t.id.clone(), s.key.clone()), kp::view_at(to));
        cx.notify();
    }
    /// Plays pad `pad` on the track once (Listen, pick 19): a note on now, off 300 ms later, as the roll's preview.
    fn kit_listen(&mut self, track: &str, pad: i64, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return };
        let p = pad.clamp(0, 127) as u8;
        let _ = live.client.send(&applink::msg::ClientMsg::MidiNote { track: track.to_string(), d: vec![0x90, p, 100] });
        let track = track.to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = this.update(cx, |p2, cx| { if let Some(l) = p2.live.as_ref().and_then(|f| f(cx)) { let _ = l.client.send(&applink::msg::ClientMsg::MidiNote { track: track.clone(), d: vec![0x80, p, 0] }); } });
        }).detach();
    }
    /// Mutes pad `pad` of the first kit on any track, for a lab picture (pick 19).
    pub fn mute_pad_for_picture(&mut self, pad: i64, cx: &mut Context<Self>) {
        let found = self.doc.read(cx).edit.song().tracks.iter().find_map(|t| t.fx.iter().find(|s| s.kit).map(|s| (t.id.clone(), s.key.clone())));
        if let Some((t, k)) = found { self.kit_switch(&t, &k, pad, false, cx); }
    }
    fn kit_switch(&mut self, track: &str, key: &str, pad: i64, solo: bool, cx: &mut Context<Self>) {
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        let now = s.pads.as_ref().is_some_and(|p| if solo { p.solo.contains(&pad) } else { p.mute.contains(&pad) });
        let what = format!("{} Pad {pad}", match (solo, now) { (false, false) => "Mute", (false, true) => "Unmute", (true, false) => "Solo", (true, true) => "Unsolo" });
        let (tid, kid) = (track.to_string(), key.to_string());
        self.doc.update(cx, |d, cx| d.write(&what, cx, move |e| { e.set_pad_switch(&tid, &kid, pad, solo, !now); }));
    }

    // The Level knob.
    fn kit_knob_down(&mut self, track: &str, key: &str, pad: i64, v: f32, y: f32, cx: &mut Context<Self>) {
        self.kit.drag = Some(PadDrag { track: track.into(), key: key.into(), pad, v0: v, y0: y, v });
        cx.notify();
    }
    fn kit_level_reset(&mut self, track: &str, key: &str, pad: i64, cx: &mut Context<Self>) {
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        let tr = track.to_string();
        self.doc.update(cx, |dc, cx| dc.write(&format!("Pad {pad} Level {}", kp::db_text(0.0)), cx, move |e| { kp::set_pad_level(e, &tr, &s, pad, 0.0); }));
        cx.notify();
    }
    /// A key on the focused Level knob, or VoiceOver's up and down: one step, one Undo step.
    fn kit_level_key(&mut self, track: &str, key: &str, pad: i64, n: crate::kit::access::Nudge, fine: bool, cx: &mut Context<Self>) {
        let Some((t, s)) = self.slot_of(track, key, cx) else { return };
        let song = self.doc.read(cx).song.clone();
        let Some(now) = kp::kit_pads(&song, &t, &s).into_iter().find(|p| p.key == pad).map(|p| p.gain_db) else { return };
        let v = knob::key_step(kp::level_to_v(now) as f32, n, fine, 0);
        let db = kp::level_from_v(v as f64);
        if db == now { return; }
        let tr = track.to_string();
        self.doc.update(cx, |dc, cx| dc.write(&format!("Pad {pad} Level {}", kp::db_text(db)), cx, move |e| { kp::set_pad_level(e, &tr, &s, pad, db); }));
        cx.notify();
    }
    pub(super) fn kit_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = self.kit.drag.as_mut() else { return };
        d.v = knob::drag(d.v0, d.y0 - f32::from(ev.position.y), ev.modifiers.shift);
        let w = format!("Pad {} level: {} · Shift: fine", d.pad, kp::db_text(kp::level_from_v(d.v as f64)));
        crate::info::drag(cx, &w);
        cx.notify();
    }
    pub(super) fn kit_end(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.kit.drag.take() else { return };
        crate::info::drag(cx, "");
        let Some((_, s)) = self.slot_of(&d.track, &d.key, cx) else { return };
        let db = kp::level_from_v(d.v as f64);
        let (track, pad) = (d.track.clone(), d.pad);
        let name = format!("Pad {pad} Level {}", kp::db_text(db));
        self.doc.update(cx, |dc, cx| dc.write(&name, cx, move |e| { kp::set_pad_level(e, &track, &s, pad, db); }));
        cx.notify();
    }

    // Offered sounds on the picked pad: a step plays for this person only until Keep.
    fn kit_step(&mut self, track: &str, key: &str, pad: i64, dir: i32, cx: &mut Context<Self>) {
        let song = self.doc.read(cx).song.clone();
        let place = Place::Pad { track: track.into(), key: key.into(), pad };
        let list = offers::offers_at(&song, &place);
        if list.is_empty() { return; }
        let me = (track.to_string(), key.to_string());
        let on = self.kit.trying.get(&me).filter(|(p, _)| *p == pad).map(|(_, i)| i.clone()).or_else(|| offers::on_at(&song, &place));
        let at = list.iter().position(|o| Some(&o.id) == on.as_ref()).unwrap_or(0);
        let next = &list[offers::step_index(list.len(), at, dir)];
        let Some(state) = offers::pad_option_state(&song, track, key, pad, &next.id) else { return };
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) { let _ = live.client.play_settings(track, key, &state, &BTreeMap::new()); }
        self.kit.trying.insert(me, (pad, next.id.clone()));
        cx.notify();
    }
    /// Back: the kit as the project has it plays again.
    fn kit_back(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        if self.kit.trying.remove(&(track.to_string(), key.to_string())).is_none() { return; }
        if let (Some(live), Some((_, s))) = (self.live.as_ref().and_then(|f| f(cx)), self.slot_of(track, key, cx)) {
            if let Some(st) = s.state.as_deref() { let _ = live.client.play_settings(track, key, st, &BTreeMap::new()); }
        }
        cx.notify();
    }
    fn kit_keep(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let Some((pad, id)) = self.kit.trying.remove(&(track.to_string(), key.to_string())) else { return };
        let song = self.doc.read(cx).song.clone();
        let place = Place::Pad { track: track.into(), key: key.into(), pad };
        let (t, k) = (track.to_string(), key.to_string());
        let name = format!("Keep {}", offers::place_name(&song, &place));
        self.doc.update(cx, |d, cx| d.write(&name, cx, move |e| { offers::use_offer(e, &song, &Place::Pad { track: t, key: k, pad }, &id); }));
        cx.notify();
    }

    /// The card's body: the pad grid, page buttons and the picked pad's strip.
    pub(super) fn kit_body(&mut self, t: &Track, s: &FxSlot, cx: &mut Context<Self>) -> AnyElement {
        let me = (t.id.clone(), s.key.clone());
        let song = self.doc.read(cx).song.clone();
        let pads = kp::kit_pads(&song, t, s);
        let view = self.kit_view(t, s, &pads);
        let picked = self.kit.picked.get(&me).copied().filter(|p| pads.iter().any(|x| x.key == *p)).or_else(|| pads.first().map(|p| p.key));
        let lit = match self.mix.as_ref().map(|m| m.read(cx).transport.clone()) {
            Some(tr) if tr.playing => kp::lit_pads(&song, &t.id, tr.pos),
            _ => self.held_shown.clone().unwrap_or_default(),
        };
        if !lit.is_empty() || self.mix.as_ref().is_some_and(|m| m.read(cx).transport.playing) {
            if !std::mem::replace(&mut self.kit.ticking, true) {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(60)).await;
                    let _ = this.update(cx, |p, cx| { p.kit.ticking = false; cx.notify(); });
                }).detach();
            }
        }
        let (track, key) = (t.id.clone(), s.key.clone());
        let tcol = theme::c(project::PALETTE[t.color.rem_euclid(project::PALETTE.len() as i64) as usize]);
        let weak = cx.entity().downgrade();
        let page = |d: i64, name: &'static str, glyph: &'static str| {
            let (this, t, s) = (weak.clone(), t.clone(), s.clone());
            let pads = pads.clone();
            Tool::new(SharedString::from(format!("kit-page-{name}-{}", s.key)), glyph).info(name).on_click(move |_, _, cx| {
                let (t, s, pads) = (t.clone(), s.clone(), pads.clone());
                let _ = this.update(cx, |p, cx| p.kit_scroll(&t, &s, &pads, view + d, cx));
            })
        };
        let rows: Vec<AnyElement> = (0..kp::PAGE / kp::ROW).rev().map(|r| {
            div().flex().gap(theme::sp(1.)).children((0..kp::ROW).map(|c| {
                let k = view + r * kp::ROW + c;
                let pad = pads.iter().find(|p| p.key == k);
                let (muted, soloed) = s.pads.as_ref().map_or((false, false), |p| (p.mute.contains(&k), p.solo.contains(&k)));
                let quiet = kp::is_quiet(s, k);
                let isp = picked == Some(k) && pad.is_some();
                let name = pad.map(|p| p.name.clone()).or_else(|| kp::drum_name(k).map(str::to_string)).unwrap_or_default();
                let (this, tid, kid) = (cx.entity().downgrade(), track.clone(), key.clone());
                let nn = roll_note(k);
                let words = match pad {
                    Some(p) => format!("{} on {nn}{}. Click to pick it.", p.name,
                        p.from.as_ref().map(|f| format!(", from {}", song.tracks.iter().find(|t| &t.id == f).map_or("a deleted track", |t| t.name.as_str()))).unwrap_or_default()),
                    None => format!("{nn}: no pad{}", kp::drum_name(k).map(|g| format!(" (General MIDI's {g})")).unwrap_or_default()),
                };
                let pn = name.clone();
                let cell = div().id(SharedString::from(format!("kit-pad-{key}-{k}"))).role(gpui::Role::Button)
                    .aria_label(SharedString::from(format!("Pad {k} {name}")))
                    .flex().flex_col().flex_1().min_w_0().h(px(PAD_H)).p(theme::sp(1.)).gap(px(theme::LINE_W)).rounded(px(theme::R1))
                    // Pick 19: the hit pad in the track's color, its words on it as on any light fill.
                    .bg(if lit.contains(&k) { tcol } else { theme::c(if pad.is_some() { theme::FILL_3_SOLID } else { theme::FILL_2_SOLID }) })
                    .border_1().border_color(if isp { theme::c(theme::ACCENT) } else { crate::kit::line::edge_color() })
                    .when(quiet, |d| d.opacity(theme::O_DIM))
                    .text_size(px(theme::T_MICRO))
                    // A muted pad's name is grey (pick 19), as an empty one's.
                    .child(div().flex_1().min_h_0().text_color(if lit.contains(&k) { theme::c(theme::PAGE) } else { theme::c(if pad.is_some() && !muted { theme::FG } else { theme::FG_3 }) }).child(name))
                    .child(div().flex().items_center().justify_between().text_color(theme::c(if lit.contains(&k) { theme::PAGE } else { theme::FG_2 }))
                        .child(format!("{k}"))
                        .children(pad.map(|_| {
                            let (t1, k1, th1) = (tid.clone(), kid.clone(), this.clone());
                            let (t2, k2, th2) = (tid.clone(), kid.clone(), this.clone());
                            div().flex().gap(px(theme::LINE_W))
                                .child(Tool::new(format!("kit-m-{kid}-{k}"), "M").on(muted).info(format!("Mute {pn}: its notes don't play, for everyone"))
                                    .on_click(move |_, _, cx| { cx.stop_propagation(); let (t, kk) = (t1.clone(), k1.clone()); let _ = th1.update(cx, |p, cx| p.kit_switch(&t, &kk, k, false, cx)); }))
                                .child(Tool::new(format!("kit-s-{kid}-{k}"), "S").on(soloed).info(format!("Solo {pn}: only soloed pads play, for everyone"))
                                    .on_click(move |_, _, cx| { cx.stop_propagation(); let (t, kk) = (t2.clone(), k2.clone()); let _ = th2.update(cx, |p, cx| p.kit_switch(&t, &kk, k, true, cx)); }))
                        })));
                let cell = crate::info::tip(cell, words);
                cell.when(pad.is_some(), |d| d.on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| {
                    let (t, kk) = (tid.clone(), kid.clone());
                    let _ = this.update(cx, |p, cx| p.kit_pick(&t, &kk, k, cx));
                })).into_any_element()
            })).into_any_element()
        }).collect();
        let strip = picked.and_then(|pk| pads.iter().find(|p| p.key == pk)).map(|p| self.kit_strip(t, s, p, cx));
        let (hi, lo) = (view + kp::PAGE - 1, view);
        // Pick 19: the pages as tabs, one per page of 16 that holds pads (and the one in view), at most five round it.
        let starts = page_starts(&pads.iter().map(|p| p.key).collect::<Vec<_>>(), view);
        let mut tabs = div().w_full().h(px(theme::H_CTL_SM)).flex().gap(px(theme::LINE_W)).p(px(theme::LINE_W)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2));
        for st in starts {
            let lit = st == view;
            let (this, t2, s2, pads2) = (weak.clone(), t.clone(), s.clone(), pads.clone());
            tabs = tabs.child(div().id(SharedString::from(format!("kit-tab-{key}-{st}"))).role(gpui::Role::Tab).aria_label(SharedString::from(format!("Pads {st} to {}", st + kp::PAGE - 1))).aria_selected(lit)
                .flex_1().min_w_0().h_full().flex().items_center().justify_center().rounded(px(theme::R1)).name_line()
                .when(lit, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_MICRO)).text_color(theme::c(if lit { theme::WHITE } else { theme::FG_2 }))
                .child(format!("{st}–{}", st + kp::PAGE - 1))
                .when(!lit, |d| d.on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| { cx.stop_propagation(); let (t, s, pads) = (t2.clone(), s2.clone(), pads2.clone()); let _ = this.update(cx, |p, cx| p.kit_scroll(&t, &s, &pads, st, cx)); })));
        }
        // Pads on the left, the picked pad and Update Kit on the right: the whole kit fits the card, nothing scrolls.
        let grid = div().flex().flex_col().flex_none().w(px(GRID_W)).gap(theme::sp(1.))
            .child(div().flex().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                .child(page(-kp::PAGE, "Previous pads", "‹"))
                .child(crate::info::tip(div().id("kit-pads-view").flex_1().min_w_0(), format!("Pads {} to {} in view. A tab for each page with pads; ‹ and › reach the empty ones.", roll_note(lo), roll_note(hi)))
                    .child(tabs))
                .child(page(kp::PAGE, "Next pads", "›")))
            .children(rows);
        let side = div().flex().flex_col().flex_1().min_w_0().gap(theme::sp(1.5)).pl(theme::sp(1.5)).border_l_1().border_color(crate::kit::line::edge_color())
            .children(strip)
            .children((!t.kit_from.is_empty()).then(|| {
                // A kit made from tracks prints its sources again into the same pads (the timeline does it through the app).
                let (doc, tid) = (self.doc.clone(), t.id.clone());
                Push::new(SharedString::from(format!("kit-update-{}", t.id)), "Update Kit").small()
                    .on_click(move |_, _, cx| doc.update(cx, |_, cx| cx.emit(crate::panels::state::DocEvent::UpdateKit(tid.clone()))))
            }));
        div().flex().gap(theme::sp(1.5)).child(grid).child(side).into_any_element()
    }

    /// The picked pad as Bitwig's strip: its name, M, S, the Level knob and the sounds offered for it.
    fn kit_strip(&mut self, t: &Track, s: &FxSlot, pad: &kp::KitPad, cx: &mut Context<Self>) -> AnyElement {
        let (track, key, k) = (t.id.clone(), s.key.clone(), pad.key);
        let turning = self.kit.drag.as_ref().filter(|d| d.track == track && d.key == key && d.pad == k).map(|d| d.v);
        let db = turning.map_or(pad.gain_db, |v| kp::level_from_v(v as f64));
        let v = turning.unwrap_or(kp::level_to_v(pad.gain_db) as f32);
        let (muted, soloed) = s.pads.as_ref().map_or((false, false), |p| (p.mute.contains(&k), p.solo.contains(&k)));
        let song = self.doc.read(cx).song.clone();
        let place = Place::Pad { track: track.clone(), key: key.clone(), pad: k };
        let list = offers::offers_at(&song, &place);
        let try_id = self.kit.trying.get(&(track.clone(), key.clone())).filter(|(p, _)| *p == k).map(|(_, i)| i.clone());
        let on = try_id.clone().or_else(|| offers::on_at(&song, &place));
        let line = (!list.is_empty()).then(|| {
            let at = list.iter().position(|o| Some(&o.id) == on.as_ref()).unwrap_or(0);
            let (this, t1, k1) = (cx.entity().downgrade(), track.clone(), key.clone());
            let step = move |dir: i32| { let (this, t, kk) = (this.clone(), t1.clone(), k1.clone()); move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| { let (t, kk) = (t.clone(), kk.clone()); let _ = this.update(cx, |p, cx| p.kit_step(&t, &kk, k, dir, cx)); } };
            let (th2, t2, k2) = (cx.entity().downgrade(), track.clone(), key.clone());
            let (th3, t3, k3) = (cx.entity().downgrade(), track.clone(), key.clone());
            div().flex().flex_wrap().items_center().gap_x(theme::sp(0.5)).text_size(px(theme::T_XS))
                .child(Tool::new(format!("kit-opt-prev-{key}"), "‹").info("Previous sound offered for this pad").on_click(step(-1)))
                .child(div().flex_1().min_w_0().child(format!("{} ({} of {})", list[at].name, at + 1, list.len())))
                .child(Tool::new(format!("kit-opt-next-{key}"), "›").info("Next sound offered for this pad").on_click(step(1)))
                .children(try_id.map(|_| div().flex().gap(theme::sp(0.5))
                    .child(Push::new(format!("kit-keep-{key}"), "Keep").small().info("Keep: this sound goes into the project, for everyone, as one Undo step").tone(Tone::Main).on_click(move |_, _, cx| { let (t, kk) = (t2.clone(), k2.clone()); let _ = th2.update(cx, |p, cx| p.kit_keep(&t, &kk, cx)); }))
                    .child(Push::new(format!("kit-back-{key}"), "Back").small().info("Back: what was there plays again; the project didn't change").on_click(move |_, _, cx| { let (t, kk) = (t3.clone(), k3.clone()); let _ = th3.update(cx, |p, cx| p.kit_back(&t, &kk, cx)); }))))
        });
        let (this, t4, k4) = (cx.entity().downgrade(), track.clone(), key.clone());
        let (th5, t5, k5) = (cx.entity().downgrade(), track.clone(), key.clone());
        let (th6, t6, k6) = (cx.entity().downgrade(), track.clone(), key.clone());
        let (th9, t9) = (cx.entity().downgrade(), track.clone());
        let (th7, t7, k7, th8, t8, k8) = (cx.entity().downgrade(), track.clone(), key.clone(), cx.entity().downgrade(), track.clone(), key.clone());
        let face = div().id(SharedString::from(format!("kit-level-{key}"))).role(gpui::Role::Slider)
            .aria_label(SharedString::from(format!("Level of pad {k}"))).aria_value(SharedString::from(kp::db_text(db)))
            .aria_numeric_value(v as f64).aria_min_numeric_value(0.0).aria_max_numeric_value(1.0)
            .focusable()
            .map(|d| crate::panels::state::held_steps(d, Some(self.doc.downgrade())))
            .on_key_down(move |ev: &gpui::KeyDownEvent, _, cx| {
                if let Some((n, fine)) = crate::kit::access::nudge(ev) { cx.stop_propagation(); th7.update(cx, |p, cx| p.kit_level_key(&t7, &k7, k, n, fine, cx)).ok(); }
            })
            .size(px(KNOB_SIZE)).flex_none().cursor(gpui::CursorStyle::ResizeUpDown)
            .child(gpui::canvas(|_, _, _| (), move |b, _, window, _| knob::paint(window, b, v, kp::level_to_v(0.0) as f32, false)).size_full())
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let y = f32::from(ev.position.y);
                let (t, kk) = (t4.clone(), k4.clone());
                // Option-click puts the Level back at 0 dB (web Kit.tsx def), as one step.
                if ev.modifiers.alt { let _ = this.update(cx, |p, cx| p.kit_level_reset(&t, &kk, k, cx)); return; }
                let _ = this.update(cx, |p, cx| p.kit_knob_down(&t, &kk, k, v, y, cx));
            });
        let face = crate::kit::access::on_step(face, move |n, _, cx| { th8.update(cx, |p, cx| p.kit_level_key(&t8, &k8, k, n, false, cx)).ok(); });
        let face = crate::info::tip(face, format!("{} level: {}. Drag up or down to change it, for everyone.", pad.name, kp::db_text(db)));
        div().flex().flex_col().gap(theme::sp(1.))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(format!("{} · {k}", pad.name)))
            .child(div().flex().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS))
                .child(Tool::new(format!("kit-strip-m-{key}"), "M").on(muted).info(format!("Mute {}: its notes don't play, for everyone", pad.name))
                    .on_click(move |_, _, cx| { let (t, kk) = (t5.clone(), k5.clone()); let _ = th5.update(cx, |p, cx| p.kit_switch(&t, &kk, k, false, cx)); }))
                .child(Tool::new(format!("kit-strip-s-{key}"), "S").on(soloed).info(format!("Solo {}: only soloed pads play, for everyone", pad.name))
                    .on_click(move |_, _, cx| { let (t, kk) = (t6.clone(), k6.clone()); let _ = th6.update(cx, |p, cx| p.kit_switch(&t, &kk, k, true, cx)); }))
                // Pick 19: Listen plays the pad once, for you only.
                .child(Tool::new(format!("kit-strip-listen-{key}"), "Listen").info(format!("Listen: hear {} once (only you hear it)", pad.name))
                    .on_click(move |_, _, cx| { let t = t9.clone(); let _ = th9.update(cx, |p, cx| p.kit_listen(&t, k, cx)); })))
            .child(div().flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_XS))
                .child(face)
                .child(div().flex().flex_col().child(div().text_color(theme::c(theme::FG_2)).child("Level")).child(div().text_color(theme::c(theme::FG_3)).child(kp::db_text(db)))))
            .children(line)
            .into_any_element()
    }
}
