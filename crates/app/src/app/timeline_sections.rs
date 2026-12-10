//! Sections (M5 of the native parity audit; web main.tsx's section strip, `addSection`, `renameSection`, the ruler's
//! section menu): a section is its marker up to the next one, a pill in the ruler's top strip. A click goes there, a
//! drag moves the marker, Option-click deletes it, a double-click renames it (or adds one on an empty spot), and the
//! ruler's right-click menu has the section's edits: play, loop, rename, color, Lock to Time, duplicate, move, delete.
use super::Timeline;
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::menu::{MenuItem, Swatch};
use crate::sections::{self, Pill};
use gpui::{prelude::*, px, Context, Entity, Window};
use project::PPQ;

/// A press on a section's pill: which marker, where it began, where it was, and where it is being dragged to.
/// `xb0` is the view's left at the press: a drag the edge scrolls moves on with the view.
pub struct SectionDrag { pub id: String, pub x0: f32, pub xb0: f64, pub beat0: f64, pub at: f64, pub moved: bool }

/// A name or value typed in place: a section's over its pill, a tempo or signature over the tempo track.
pub struct Naming { pub x: f32, pub y: f32, pub w: f32, pub field: Entity<TextField> }

/// A section as the overlay draws it (beats; `color` a palette index).
#[derive(Clone, Debug, Default)]
pub struct SectionOv { pub id: String, pub beat: f64, pub name: String, pub lock: bool, pub color: Option<u32> }

impl Timeline {
    /// The project's sections for the overlay, the one being dragged where it is now.
    pub(super) fn sections_ov(&self, cx: &gpui::App) -> Vec<SectionOv> {
        let Some(doc) = &self.doc else { return vec![] };
        let song = &doc.read(cx).song;
        song.markers.iter().map(|m| SectionOv {
            id: m.id.clone(),
            beat: self.sec_drag.as_ref().filter(|d| d.id == m.id && d.moved).map_or(m.tick / PPQ, |d| d.at),
            name: m.name.clone(),
            lock: m.time,
            color: m.color.map(|c| project::PALETTE[(c as i64).rem_euclid(12) as usize]),
        }).collect()
    }
    /// The project's end in beats (the last clip's end).
    fn song_end(&self) -> f64 {
        self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start_beats + c.len_beats).fold(0.0, f64::max)
    }
    /// The section starts in beats, in order, and section `id`'s place among them.
    fn starts(&self, id: &str, cx: &gpui::App) -> Option<(Vec<f64>, usize)> {
        let song = &self.doc.as_ref()?.read(cx).song;
        let i = song.markers.iter().position(|m| m.id == id)?;
        Some((song.markers.iter().map(|m| m.tick / PPQ).collect(), i))
    }
    /// The pill under x (canvas), as drawn last frame (in window points).
    pub(super) fn pill_at(&self, x: f32) -> Option<(String, Pill)> {
        let x = x + self.area.get().0;
        let pills = self.pills.borrow();
        let ps: Vec<Pill> = pills.iter().map(|(_, p)| p.clone()).collect();
        sections::at(&ps, x).map(|i| pills[i].clone())
    }
    /// The section strip: from the ruler's top to the bar numbers.
    pub(super) fn in_section_strip(&self, x: f32, y: f32) -> bool { (0.0..crate::looping::MARKERS_H).contains(&y) && x >= self.view.lanes_x() }

    /// 1 to 9: the playhead to that section's start (Pro Tools' memory locations).
    pub(super) fn go_to_section(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(t) = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.get(i).map(|m| m.tick)) else { return };
        self.relocate(t / PPQ);
        cx.notify();
    }
    /// A press at x in the section strip.
    pub(super) fn section_down(&mut self, x: f32, alt: bool, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let beat = (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0);
        let hit = self.pill_at(x);
        if clicks >= 2 {
            match hit {
                Some((id, _)) => self.rename_section(&id, window, cx),
                None => self.add_section(crate::edit::snap(beat, self.grid_step()), window, cx),
            }
            return;
        }
        let Some((id, _)) = hit else { return };
        if alt {
            let name = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).map(|m| m.name.clone())).unwrap_or_default();
            self.write("Delete Section", cx, |e| e.delete_marker(&id));
            self.status(format!("Deleted the section “{name}”. Undo brings it back."));
            return;
        }
        let beat0 = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).map(|m| m.tick / PPQ)).unwrap_or(beat);
        self.sec_drag = Some(SectionDrag { id, x0: x, xb0: self.view.x_beats, beat0, at: beat0, moved: false });
    }
    pub(super) fn section_move(&mut self, x: f32, cx: &mut Context<Self>) {
        let step = self.grid_step();
        let Some(d) = self.sec_drag.as_mut() else { return };
        let scrolled = self.view.x_beats - d.xb0;
        if !d.moved && (x - d.x0).abs() < 3.0 && scrolled == 0.0 { return; }
        d.moved = true;
        d.at = crate::edit::snap((d.beat0 + (x - d.x0) as f64 / self.view.ppb + scrolled).max(0.0), step);
        cx.notify();
    }
    /// The press ends: a drag moves the marker, a click goes there.
    pub(super) fn section_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.sec_drag.take() else { return };
        if !d.moved { self.relocate(d.beat0); cx.notify(); return; }
        if (d.at - d.beat0).abs() > 1e-9 { self.write("Move Section", cx, |e| e.set_marker(&d.id, Some(d.at * PPQ), None, None)); }
        cx.notify();
    }

    /// Adds a section at `beat` named in turn, and opens its name for typing (as Logic does with a new marker); while
    /// playing it only adds it, as Pro Tools' auto-named markers, so no field catches the next key.
    pub(super) fn add_section(&mut self, beat: f64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.write("Add Section", cx, |e| {
            let name = super::timeline_menu::new_section_name(e.song().markers.iter().map(|m| m.name.as_str()));
            e.add_marker(beat * PPQ, &name)
        }) else { return };
        if !self.want_playing { self.rename_section(&id, window, cx); }
    }
    /// The section's name in a field over its pill: Return keeps it, Esc leaves it. What comes after "@" is the section's
    /// note for agents ("Verse @dark, sparse"); the name stays "Verse".
    pub(super) fn rename_section(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).cloned()) else { return };
        let f = cx.new(|cx| { let mut f = TextField::new("Name @Togeda note", cx); f.inline(crate::kit::theme::T_MICRO, 14.0); f.set_text(m.name.clone(), cx); f.select_whole(cx); f });
        let key = id.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let s = s.trim().to_string();
                    if !s.is_empty() {
                        let k = key.clone();
                        let name = if s.contains('@') { "Rename Section and Note" } else { "Rename Section" };
                        this.write(name, cx, |e| e.rename_marker_typed(&k, &s));
                    }
                    this.naming = None;
                }
                FieldEvent::Cancel => this.naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let x = (self.view.lanes_x() + ((m.tick / PPQ - self.view.x_beats) * self.view.ppb) as f32).max(self.view.lanes_x());
        // Over the name only, where its words are: the pill's number stays, the words don't move, at the pill's height
        // (inputs audit 14a, Leo 2026-12-05: the number went, the name moved left and the box ran far past the section).
        let pill = self.pills.borrow().iter().find(|(k, _)| k == id).map(|(_, p)| p.clone());
        let (fx, fw) = match pill { Some(p) => { let (x, w) = section_field(&p); (x - self.area.get().0, w) } /* pills are in window points */ None => (x + 4.0, crate::kit::theme::W_HEADER) };
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.naming = Some(Naming { x: fx, y: 2.0, w: fw, field: f });
        cx.notify();
    }
    /// The name field, placed over the section strip (window coordinates from the timeline's area).
    pub(super) fn naming_element(&self) -> Option<gpui::AnyElement> {
        let n = self.naming.as_ref()?;
        let (ox, oy, _, _) = self.area.get();
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(ox + n.x), px(oy + n.y))).child(
            gpui::div().occlude().w(px(n.w)).child(n.field.clone()),
        )).with_priority(crate::kit::theme::Z_POP).into_any_element())
    }

    /// Duplicate Section, Move Section Earlier/Later, Delete Section and Its Time: every track's clips and automation.
    pub(super) fn section_time(&self, id: &str, cx: &gpui::App) -> Option<(f64, f64)> {
        let (starts, i) = self.starts(id, cx)?;
        sections::time(&starts, i, self.song_end(), super::BEATS_PER_BAR)
    }
    fn duplicate_section(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((s, e)) = self.section_time(id, cx) else { return };
        let m = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).cloned());
        self.write("Duplicate Section", cx, |ed| ed.copy_song_range(s * PPQ, e * PPQ, e * PPQ, m.as_ref()));
    }
    fn move_section(&mut self, id: &str, later: bool, cx: &mut Context<Self>) {
        let Some((starts, i)) = self.starts(id, cx) else { return };
        let Some(to) = sections::move_to(&starts, i, later, self.song_end(), super::BEATS_PER_BAR) else { return };
        self.move_section_to(id, to, cx);
    }
    /// Section `id`'s time (every track's clips and automation) moved to beat `to`, one Undo step.
    fn move_section_to(&mut self, id: &str, to: f64, cx: &mut Context<Self>) {
        let Some((s, e)) = self.section_time(id, cx) else { return };
        let m = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).cloned());
        let len = e - s;
        let key = id.to_string();
        self.write("Move Section", cx, |ed| {
            ed.copy_song_range(s * PPQ, e * PPQ, to * PPQ, m.as_ref());
            let s1 = if s >= to { s + len } else { s };
            ed.delete_song_range(Some(&key), s1 * PPQ, (s1 + len) * PPQ);
        });
    }
    /// The Sections list's drag (web Browser `reorder`): section `id` dropped above or below section `onto` moves its
    /// time there; with Option a copy goes there and the rest of the project moves later (Ardour's copy).
    pub(crate) fn drop_section(&mut self, id: &str, onto: &str, after: bool, copy: bool, cx: &mut Context<Self>) {
        let Some((starts, i)) = self.starts(id, cx) else { return };
        let Some((_, j)) = self.starts(onto, cx) else { return };
        let Some(to) = sections::drop_to(&starts, i, j, after, copy, self.song_end(), super::BEATS_PER_BAR) else { return };
        let name = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).map(|m| m.name.clone())).unwrap_or_default();
        if !copy {
            self.move_section_to(id, to, cx);
            self.status(format!("Moved “{name}” with every track's clips and automation. Cmd+Z puts it back."));
        } else {
            let Some((s, e)) = self.section_time(id, cx) else { return };
            let m = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).cloned());
            self.write("Copy Section", cx, |ed| ed.copy_song_range(s * PPQ, e * PPQ, to * PPQ, m.as_ref()));
            self.status(format!("Copied “{name}” with every track's clips and automation; the rest of the project moved later. Cmd+Z takes it out."));
        }
        cx.notify();
    }
    fn delete_section_time(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((s, e)) = self.section_time(id, cx) else { return };
        let key = id.to_string();
        self.write("Delete Section and Its Time", cx, |ed| ed.delete_song_range(Some(&key), s * PPQ, e * PPQ));
    }

    /// The ruler menu's part for the section at `tick` (main.tsx rulerMenu).
    pub(super) fn section_items(&self, tick: f64, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(doc) = self.doc.clone() else { return vec![] };
        let song = doc.read(cx).song.clone();
        let Some(sec) = song.sections.iter().find(|s| tick >= s.start && s.end.is_none_or(|e| tick < e) && s.key != "all" && s.key != "start") else { return vec![] };
        let Some(m) = song.markers.iter().find(|m| m.id == sec.key).cloned() else { return vec![] };
        let me = cx.entity().downgrade();
        let act = |f: Box<dyn Fn(&mut Timeline, &mut Window, &mut Context<Timeline>)>| {
            let me = me.clone();
            move |w: &mut Window, cx: &mut gpui::App| { me.update(cx, |t, cx| { f(t, w, cx); cx.notify(); }).ok(); }
        };
        let id = m.id.clone();
        let (s, e) = self.section_time(&id, cx).unwrap_or((m.tick / PPQ, m.tick / PPQ + 4.0 * super::BEATS_PER_BAR));
        let first = song.markers.first().is_some_and(|x| x.id == id);
        let last = song.markers.last().is_some_and(|x| x.id == id);
        // Section Color: gray (hollow), then the palette, as squares in the menu itself.
        let mut colors = vec![{
            let id = id.clone();
            Swatch::new(None, m.color.is_none(), act(Box::new(move |t, _, cx| { t.write("Section Color", cx, |e| e.set_marker(&id, None, None, Some(None))); })))
        }];
        for (i, rgb) in project::KEPT.iter().map(|&i| (i as usize, &project::PALETTE[i as usize])) {
            let id = id.clone();
            colors.push(Swatch::new(Some(*rgb), m.color.is_some_and(|c| c as usize == i),
                act(Box::new(move |t, _, cx| { t.write("Section Color", cx, |e| e.set_marker(&id, None, None, Some(Some(i as f64)))); }))));
        }
        let (i1, i2, i3, i4, i5, i6, i7) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        let (i8, i9) = (id.clone(), id.clone());
        let lock = m.time;
        let no_agent = m.no_agent;
        vec![
            MenuItem::Divider,
            MenuItem::new(format!("Play from “{}”", m.name), act(Box::new(move |t, _, _| { t.relocate(s); if !t.want_playing { t.toggle_play(); } }))),
            MenuItem::new(format!("Loop “{}”", m.name), act(Box::new(move |t, _, cx| t.set_loop(crate::looping::Loop { on: true, s, e }, true, cx)))),
            MenuItem::Divider,
            MenuItem::new("Rename Section…", act(Box::new(move |t, w, cx| t.rename_section(&i1, w, cx)))),
            MenuItem::new(if m.about.is_some() { "Edit Togeda Note…" } else { "Add Togeda Note…" }, act(Box::new(move |t, w, cx| t.edit_note(&i8, w, cx)))),
            MenuItem::colors("Section Color", colors),
            // Logic's Lock SMPTE Position: the section keeps its time when the tempo changes.
            MenuItem::new("Lock to Time", act(Box::new(move |t, _, cx| { t.write(if lock { "Unlock Section" } else { "Lock Section to Time" }, cx, |e| e.set_marker_lock(&[i2.clone()], !lock)); }))).checked(lock),
            // Agents leave this section's bars as they are (`togeda` refuses a run that changes them).
            MenuItem::new("Lock from Claude", act(Box::new(move |t, _, cx| { t.write(if no_agent { "Unlock Section for Claude" } else { "Lock Section from Claude" }, cx, |e| e.set_marker_no_agent(&[i9.clone()], !no_agent)); }))).checked(no_agent),
            MenuItem::new("Duplicate Section", act(Box::new(move |t, _, cx| t.duplicate_section(&i3, cx)))),
            MenuItem::new("Move Section Earlier", act(Box::new(move |t, _, cx| t.move_section(&i4, false, cx)))).disabled(first),
            MenuItem::new("Move Section Later", act(Box::new(move |t, _, cx| t.move_section(&i5, true, cx)))).disabled(last),
            MenuItem::Divider,
            MenuItem::new("Delete Section Marker", act(Box::new(move |t, _, cx| { t.write("Delete Section", cx, |e| e.delete_marker(&i6)); }))),
            MenuItem::new("Delete Section and Its Time", act(Box::new(move |t, _, cx| t.delete_section_time(&i7, cx)))),
        ]
    }
}


/// A section name's field over its pill (x and width in the timeline's area): from where the name's words start, less
/// the field's edge and inset so they stay put, as wide as the rest of the pill with room to type (14a).
pub(super) fn section_field(p: &Pill) -> (f32, f32) {
    let inset = crate::kit::theme::SPACE_INLINE + 1.0;
    let name_x = p.x + 7.0 + p.lock_w + p.num_w;
    let x = name_x - inset;
    (x, (p.x + 1.0 + p.w - x).max(crate::kit::theme::W_HEADER / 2.0))
}

#[cfg(test)]
mod section_field_tests {
    /// 14a: the field starts where the name's words start (less its edge and inset), after the number, never over it.
    #[test]
    fn the_section_field_opens_over_the_name_only() {
        let p = sections::Pill { x: 100.0, w: 60.0, num: "2".into(), name: "Verse".into(), lock: false, lock_w: 0.0, num_w: 9.0 };
        let (x, w) = super::section_field(&p);
        let inset = crate::kit::theme::SPACE_INLINE + 1.0;
        assert_eq!(x + inset, 100.0 + 7.0 + 9.0, "the words stay where the pill drew them");
        assert!(x > 100.0 + 7.0, "the number stays visible");
        assert!(w >= 161.0 - x, "reaches the pill's end at least");
    }
    use editor_core::sections;
}
