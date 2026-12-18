//! A one-line text field with IME, selection, copy and paste: GPUI's own `examples/input.rs` (zed-industries/zed,
//! Apache-2.0) in Togeda's look (a `lane` well, 1 px accent caret, 2 px corners, h-ctl). Return emits
//! `FieldEvent::Submit`, Esc `FieldEvent::Cancel`, every edit `FieldEvent::Changed`. Call `bind_keys` once at start.
use super::theme;
use std::ops::Range;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EventEmitter,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine,
    actions, deferred, anchored, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::*;

#[derive(Clone, Debug, PartialEq)]
pub enum FieldEvent { Changed(String), Submit(String), Cancel }

/// What a field does with line breaks in pasted text (it shows one line, so a break shows as a space either way).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Breaks {
    /// Each break becomes a space (a name, a number).
    #[default]
    Flatten,
    /// The breaks stay in the text (the Chat's message; Return still sends).
    Keep,
    /// The field inserts nothing: `PastedLines` carries the text to whoever stacks lines (the Notes).
    Lines,
}

/// Tab or Shift+Tab in a field that hands Tab to its owner (`tab_out`): what was typed, and whether it was back.
/// Renaming a track, Tab keeps the name and opens the next track's (Logic).
#[derive(Clone, Debug, PartialEq)]
pub struct TabOut { pub text: String, pub back: bool }

/// Emitted instead of inserting when a `Breaks::Lines` field gets text with line breaks (already `\n` only).
#[derive(Clone, Debug, PartialEq)]
pub struct PastedLines(pub String);

/// A picture pasted into a field that takes them (`pictures`): one a picture, its kind (`png`, `jpg`, `gif`, `webp`;
/// None for one the Chat can't keep, a TIFF) and its bytes. Copied picture files come as pictures, not their paths.
#[derive(Clone, Debug, PartialEq)]
pub struct PastedPictures(pub Vec<(Option<&'static str>, std::sync::Arc<Vec<u8>>)>);

/// The pictures on a clipboard: picture data (a screenshot) and copied picture files, read from disk. Other files
/// are left out; an empty list when there are none.
pub fn clipboard_pictures(item: &gpui::ClipboardItem) -> Vec<(Option<&'static str>, std::sync::Arc<Vec<u8>>)> {
    use gpui::{ClipboardEntry, ImageFormat};
    let mut out = vec![];
    for e in item.entries() {
        match e {
            ClipboardEntry::Image(i) => {
                let kind = match i.format { ImageFormat::Png => Some("png"), ImageFormat::Jpeg => Some("jpg"), ImageFormat::Gif => Some("gif"), ImageFormat::Webp => Some("webp"), _ => None };
                out.push((kind, std::sync::Arc::new(i.bytes.clone())));
            }
            ClipboardEntry::ExternalPaths(p) => for f in p.paths() {
                if let Some(kind) = project::chat_images::kind_of(f) {
                    if let Ok(b) = std::fs::read(f) { out.push((Some(kind), std::sync::Arc::new(b))); }
                }
            },
            _ => {}
        }
    }
    out
}

actions!(
    togeda_field,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Submit,
        Cancel,
        Undo,
        Redo,
        Newline,
        Up,
        Down,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        DeleteWordLeft,
        DeleteWordRight,
        DeleteToStart,
    ]
);

/// How a field typed in place of words looks: their size and weight, the box just around them (a track's name in its
/// header, a section's in its pill), not the 28 px well of a form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inline { pub text: f32, pub h: f32 }

/// A form field's words: their size, line and inset (after its 1 px edge). A placeholder drawn over a bare field
/// (the Chat box's) takes the same, so nothing jumps on the first key (inputs audit 16a).
pub const TEXT: f32 = theme::T_XS;
pub const LINE: f32 = 14.0;
pub const PAD_X: f32 = 6.0;
/// The words a box shows over its empty bare field, set exactly as the field's own typed words.
pub fn hint(words: impl gpui::IntoElement) -> gpui::Div {
    use gpui::{Styled, ParentElement};
    gpui::div().absolute().top_0().left_0().right_0().h(px(theme::H_CTL)).border_1().border_color(gpui::transparent_black())
        .px(px(PAD_X)).flex().items_center().text_size(px(TEXT)).line_height(px(LINE)).text_color(theme::c(theme::FG_3)).child(words)
}

pub struct TextField {
    focus_handle: FocusHandle,
    pub content: SharedString,
    pub placeholder: SharedString,
    /// A glyph before the text, or a 1 px line icon (the search field's magnifier).
    pub lead: Option<SharedString>,
    pub lead_icon: Option<super::icon::Icon>,
    /// No well and no edge: the box around it draws them (a line of the Notes, the Chat's box).
    pub bare: bool,
    /// The lighter panels' look (Leo 2026-12-03, "do it" on the lab's Lighter panels): the S button's grey (fill-3) with
    /// no frame at rest; the accent ring while typed in and the red edge when refused stay. The 1 px edge keeps its
    /// place, so nothing moves.
    pub light: bool,
    /// What a paste does with line breaks.
    pub breaks: Breaks,
    /// A paste of pictures (a screenshot, copied picture files) goes to its owner as `PastedPictures` (the Chat's box).
    pub pictures: bool,
    /// Typed in place of the words it renames (None: the form's well).
    pub inline: Option<Inline>,
    /// Its words centered in the box while they fit, as the value it opened over shows them (inputs audit 11a, Leo
    /// 2026-12-05: a centered 0.0 jumped to the left when typed).
    pub center: bool,
    /// A number (a time, dB, BPM): no placeholder. Its digits are tabular, as every text's (theme::features).
    pub digits: bool,
    /// Where its words are kept when the sheet closes unsent (Esc, Cancel): the next one starts with them.
    draft: Option<&'static str>,
    /// Tab and Shift+Tab go to the owner as `TabOut` instead of moving the focus.
    pub tab_out: bool,
    /// Why what is typed was refused (the line under the field says it): a red edge, and VoiceOver reads it.
    /// The next edit clears it.
    pub error: Option<SharedString>,
    /// Read-only: the text can be selected and copied, never changed (a commenter's Notes).
    pub locked: bool,
    /// Can't be typed in now: dimmed, no Tab stop (the state contract's disabled).
    pub disabled: bool,
    /// The picked things hold different values: empty, it reads as an en dash in the mixed grey.
    pub mixed: bool,
    /// Drawn as in state `s` whatever the pointer and keyboard do (the lab's States page).
    pub shown: Option<super::states::State>,
    /// Earlier texts (and where the selection was) for Undo, and the ones Undo stepped back from for Redo.
    undo: Vec<(SharedString, Range<usize>)>,
    redo: Vec<(SharedString, Range<usize>)>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the line is scrolled left so the insertion point stays in the box (text longer than the field);
    /// 0 while the field isn't typed in, so it shows its start.
    scroll: Pixels,
    is_selecting: bool,
    /// A number field not typed in drags as values do (`value::ValueDrag`, Leo 2026-12-05 option 3): the press, the
    /// text it started from and the character under it. Each step sends the new text as a Submit.
    vdrag: Option<(super::value::ValueDrag, String, usize)>,
    /// Its value is a length (bars.beats.sixteenths from 0), not a position.
    pub length: bool,
    /// Told when a drag starts and ends (true, false): the owner holds its writes as one Undo step.
    /// A drag's steps are each a Submit too (a panel that writes a typed value on Enter), not only Changed.
    pub drag_submits: bool,
    pub on_hold: Option<std::rc::Rc<dyn Fn(bool, &mut App)>>,
    /// What Option-click puts back (one Undo step), set by the owner where one is obvious (0 dB, velocity 100); none,
    /// as on positions and lengths: Option-click does nothing (CodeRabbit on #737).
    pub default: Option<SharedString>,
    /// Esc mid-drag on a project's field: its held Undo step closed and taken back (`Doc::drag_writes`).
    pub on_cancel: Option<std::rc::Rc<dyn Fn(&mut App)>>,
    /// The text is the picture's timecode at this many frames a second: a drag moves the part under the press
    /// (hours, minutes, seconds, frames) with carry, not the hours as a number (CodeRabbit on #737).
    pub tc_fps: Option<u32>,
    /// Its number's step grows with it, at least this much (times in ms: fades, pads; `value_drag::scaled_step`), so a
    /// 1318 ms fade drags by 50s, not 1s (Leo 2026-12-07). None: a step of its last decimal place.
    pub scaled: Option<f64>,
    /// An Option-click reset went out: it sets the value, never steps it, even while the value is picked (#737); off
    /// again at the next press or arrow.
    resetting: bool,
    /// Its entity id: the pointer its drag hid is its own to show again (`value::release_pointer_of`).
    owner: u64,
    /// A single click picked it (option 5, Leo 2026-12-05): the ring shows and ↑/↓ step the part under the click
    /// (Shift a bar, or ten of the last place) until Esc, a click elsewhere or the focus going.
    picked: Option<usize>,
    pick_focus: Option<FocusHandle>,
    pick_sub: Option<gpui::Subscription>,
    /// The most lines it grows to, its words wrapping between words (the Chat's box, #825: Leo 2026-12-10, "do them"):
    /// past them it stops growing and scrolls inside, the kit's scroll bar on the right. 1 (every other field): one
    /// line that scrolls sideways. `multi` sets it.
    pub lines: usize,
    /// The lines as last laid out (`lines` above 1): each wrapped line and where its words start in the text.
    wrapped: Option<Wrap>,
    /// The caret and text length the last frame kept in view: a new one scrolls the lines to it, a wheel scroll alone
    /// doesn't snap back.
    caret_seen: Option<(usize, usize)>,
    /// A control the owner puts in the field's bottom-right corner (the Chat's arrow, #825), its width and height: the
    /// words wrap clear of its column and the scroll bar runs down the right edge above it.
    pub corner: Option<(f32, f32)>,
    /// Its right-click menu (#826): Cut, Copy, Paste, Delete, Select All, open where the press was (window px).
    menu: Option<Point<Pixels>>,
}

/// A field's lines as laid out with their words wrapped: each hard line (between breaks) wrapped to the box's width,
/// with the byte where it starts, and the line height they were laid out with.
pub(crate) struct Wrap { lines: Vec<(usize, WrappedLine)>, lh: Pixels }

impl Wrap {
    fn rows_of(l: &WrappedLine) -> usize { l.wrap_boundaries().len() + 1 }
    /// How many rows the words take on screen.
    pub fn rows(&self) -> usize { self.lines.iter().map(|(_, l)| Self::rows_of(l)).sum::<usize>().max(1) }
    /// Where byte `i` is drawn, from the words' top left.
    pub fn pos(&self, i: usize) -> Point<Pixels> {
        let mut y = px(0.);
        for (start, l) in &self.lines {
            if i <= start + l.len() && i >= *start {
                if let Some(p) = l.position_for_index(i - start, self.lh) { return point(p.x, p.y + y); }
            }
            y += self.lh * Self::rows_of(l) as f32;
        }
        point(px(0.), (y - self.lh).max(px(0.)))
    }
    /// The byte nearest a point (from the words' top left).
    pub fn index(&self, p: Point<Pixels>) -> usize {
        if p.y < px(0.) { return 0; }
        let mut y = px(0.);
        let n = self.lines.len();
        for (k, (start, l)) in self.lines.iter().enumerate() {
            let h = self.lh * Self::rows_of(l) as f32;
            if p.y < y + h || k + 1 == n {
                let local = point(p.x.max(px(0.)), (p.y - y).max(px(0.)).min(h - px(1.)));
                return start + l.closest_index_for_position(local, self.lh).unwrap_or_else(|e| e).min(l.len());
            }
            y += h;
        }
        0
    }
}

impl TextField {
    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        // An empty text box lets Cmd+A bubble to the editor's Select All (#935).
        if self.content.is_empty() { return cx.propagate(); }
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    // The Mac's text keys: Option moves by words, Cmd to the ends, Shift with either selects, and the deletes take
    // the same steps.
    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected_range.is_empty() { word_before(&self.content, self.cursor_offset()) } else { self.selected_range.start };
        self.move_to(to, window, cx);
    }
    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected_range.is_empty() { word_after(&self.content, self.cursor_offset()) } else { self.selected_range.end };
        self.move_to(to, window, cx);
    }
    fn select_word_left(&mut self, _: &SelectWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(word_before(&self.content, self.cursor_offset()), window, cx);
    }
    fn select_word_right(&mut self, _: &SelectWordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(word_after(&self.content, self.cursor_offset()), window, cx);
    }
    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) { self.select_to(0, window, cx) }
    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) { self.select_to(self.content.len(), window, cx) }
    fn delete_to(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            if to == self.cursor_offset() { return window.play_system_bell(); }
            self.select_to(to, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_to(word_before(&self.content, self.cursor_offset()), window, cx)
    }
    fn delete_word_right(&mut self, _: &DeleteWordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_to(word_after(&self.content, self.cursor_offset()), window, cx)
    }
    fn delete_to_start(&mut self, _: &DeleteToStart, window: &mut Window, cx: &mut Context<Self>) { self.delete_to(0, window, cx) }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A number field not typed in yet: a single click leaves it alone, a double-click types with the whole value
        // selected (values are typed on double-click only, `value::types_on`).
        // Dimmed: no drag, no pick, no typing (CodeRabbit on #737).
        if self.disabled || self.shown == Some(super::states::State::Disabled) { return; }
        self.resetting = false;
        if self.waits_for_double(window) {
            // A press left over from a drag whose let-go never came: it ends first (its Undo step closed, the pointer
            // back), then this one starts.
            if self.vdrag.is_some() { self.drag_cancel(false, cx); }
            // Option-click: back to the default, as one Undo step; with none, nothing (not a pick, not a drag).
            if event.modifiers.alt {
                cx.stop_propagation();
                if let Some(d) = self.default.clone() { self.reset_to(d, cx); }
                return;
            }
            if !super::value::types_on(event.click_count) {
                // A press that may drag it: a number, or bars.beats.sixteenths by the part under it.
                let i = self.index_for_mouse_position(event.position);
                let t = self.content.to_string();
                use editor_core::value_drag as vd;
                if self.tc_fps.is_some_and(|r| vd::tc_part_after(&t, i, 0, r).is_some()) || vd::text_part_after(&t, i, 0, self.length).is_some() || vd::text_number_after(&t, 0.0, false).is_some() {
                    self.vdrag = Some((super::value::ValueDrag::press_by(self.owner, f32::from(event.position.x), f32::from(event.position.y)), t, i));
                    cx.notify();
                }
                return;
            }
            self.unpick(cx);
            cx.stop_propagation();
            window.focus(&self.focus_handle, cx);
            self.move_to(0, window, cx);
            self.select_to(self.content.len(), window, cx);
            return;
        }
        // A text field takes the click and the keyboard on a single click: the card, row or panel round it never
        // takes the focus back (Leo 2026-12-04, "cant write text there": a card's select took it).
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        window.request_virtual_keyboard();

        let at = self.index_for_mouse_position(event.position);
        if event.click_count >= 3 {
            // Triple-click: the whole text (one line), as on a Mac.
            self.is_selecting = false;
            self.move_to(0, window, cx);
            self.select_to(self.content.len(), window, cx);
        } else if event.click_count == 2 {
            // Double-click: the word under the pointer.
            self.is_selecting = false;
            let w = word_at(&self.content, at);
            self.move_to(w.start, window, cx);
            self.select_to(w.end, window, cx);
        } else if event.modifiers.shift {
            self.select_to(at, window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = false;
        self.drag_up(window, cx);
    }

    /// A held number field followed the pointer: its text from where the press started, sent as a Submit per step.
    fn drag_move(&mut self, x: f32, y: f32, fine: bool, cx: &mut Context<Self>) {
        let Some((d, base, i)) = self.vdrag.as_mut() else { return };
        let first = !d.moved;
        let Some(dy) = d.up(x, y) else { return };
        let (base, i) = (base.clone(), *i);
        if first { if let Some(h) = self.on_hold.clone() { h(true, cx); } }
        use editor_core::value_drag as vd;
        let next = self.tc_fps.and_then(|r| vd::tc_part_after(&base, i, vd::steps(dy, fine), r))
            .or_else(|| vd::text_part_after(&base, i, vd::steps(dy, fine), self.length))
            .or_else(|| match self.scaled { Some(m) => vd::text_scaled_after(&base, dy, fine, m), None => vd::text_number_after(&base, dy, fine) });
        if let Some(t) = next.filter(|t| t.as_str() != self.content.as_ref()) {
            self.set_text(t.clone(), cx);
            // As typed: a sheet keeps its value from Changed (Enter there runs the sheet, so no Submit); a panel that
            // writes on Enter gets a Submit a step (`drag_submits`), one Undo step with `on_hold`.
            cx.emit(FieldEvent::Changed(t.clone()));
            if self.drag_submits { cx.emit(FieldEvent::Submit(t)); }
        }
    }
    /// It let go: a drag ends (one Undo step, the pointer back); a click with no move picks the value (option 5).
    fn drag_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((mut d, _, i)) = self.vdrag.take() else { return };
        d.end();
        if d.moved { if let Some(h) = self.on_hold.clone() { h(false, cx); } } else { self.pick(i, window, cx); }
        cx.notify();
    }
    /// A drag ended without its let-go (Esc, the window let go of, a new press): the pointer back, its Undo step closed,
    /// and with `restore` the value from before it.
    pub fn drag_cancel(&mut self, restore: bool, cx: &mut Context<Self>) {
        let Some((mut d, base, _)) = self.vdrag.take() else { return };
        d.end();
        if d.moved {
            match (restore, self.on_cancel.clone()) {
                // A project's field: its drag's Undo step is taken back, the exact inverse of what it wrote (several
                // clips each back to their own gain; CodeRabbit on #737), and the field shows its value from before.
                (true, Some(c)) => { c(cx); self.set_text(base, cx); }
                // A sheet's field (no project step): the value from before, sent as typed.
                (true, None) => {
                    if base.as_str() != self.content.as_ref() {
                        self.set_text(base.clone(), cx);
                        cx.emit(FieldEvent::Changed(base.clone()));
                        if self.drag_submits { cx.emit(FieldEvent::Submit(base)); }
                    }
                    if let Some(h) = self.on_hold.clone() { h(false, cx); }
                }
                (false, _) => if let Some(h) = self.on_hold.clone() { h(false, cx); },
            }
        }
        cx.notify();
    }
    /// Option-click's reset: the default as the owner's typed value, its writes one Undo step.
    fn reset_to(&mut self, d: SharedString, cx: &mut Context<Self>) {
        // Always sent, even when the shown value is the default already: other selected clips may not be (the owner skips
        // what doesn't change; CodeRabbit on #737).
        let hold = self.on_hold.clone();
        if let Some(h) = &hold { h(true, cx); }
        self.set_text(d.clone(), cx);
        // Absolute for everything it sets: an owner that steps several things by the same amount sets them instead.
        // Events go out after this update, so it stays on until the next press or arrow.
        self.resetting = true;
        cx.emit(FieldEvent::Changed(d.to_string()));
        cx.emit(FieldEvent::Submit(d.to_string()));
        if let Some(h) = &hold { h(false, cx); }
        cx.notify();
    }
    /// A drag or the picked value's arrows are moving it now (an owner steps several things by the same amount then).
    pub fn stepping(&self) -> bool { !self.resetting && (self.vdrag.is_some() || self.picked.is_some()) }
    /// A single click picks the value: it takes the arrows (`ValuePick`) until Esc, a click elsewhere or focus loss.
    fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let h = self.pick_focus.get_or_insert_with(|| cx.focus_handle()).clone();
        self.picked = Some(i);
        window.focus(&h, cx);
        if self.pick_sub.is_none() { self.pick_sub = Some(cx.on_blur(&h, window, |f, _, cx| f.unpick(cx))); }
    }
    fn unpick(&mut self, cx: &mut Context<Self>) {
        if self.picked.take().is_some() {
            if let Some(h) = self.on_hold.clone() { h(false, cx); }  // a held run of arrows ends with it
            cx.notify();
        }
    }
    /// ↑/↓ on the picked value: `n` steps of the part under the click (Shift: a bar, or ten of the last place).
    fn pick_step(&mut self, n: i64, shift: bool, cx: &mut Context<Self>) {
        let Some(i) = self.picked else { return };
        self.resetting = false;
        use editor_core::value_drag as vd;
        let t = self.content.to_string();
        let next = self.tc_fps.and_then(|r| vd::tc_part_after(&t, i, if shift { n * 10 } else { n }, r))
            .or_else(|| vd::text_part_after(&t, if shift { 0 } else { i }, n, self.length))
            .or_else(|| match self.scaled { Some(m) => vd::text_scaled_stepped(&t, n, shift, m), None => vd::text_number_stepped(&t, n, shift) });
        if let Some(t) = next.filter(|x| x != &t) {
            self.set_text(t.clone(), cx);
            cx.emit(FieldEvent::Changed(t.clone()));
            if self.drag_submits { cx.emit(FieldEvent::Submit(t)); }
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked { return window.play_system_bell(); }
        if self.pictures {
            let pics = cx.read_from_clipboard().map(|c| clipboard_pictures(&c)).unwrap_or_default();
            if !pics.is_empty() { return cx.emit(PastedPictures(pics)); }
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = editor_core::notes::normalize_breaks(&text);
            match self.breaks {
                Breaks::Keep => self.replace_text_in_range(None, &text, window, cx),
                Breaks::Lines if text.contains('\n') => cx.emit(PastedLines(text)),
                _ => self.replace_text_in_range(None, &text.replace('\n', " "), window, cx),
            }
        }
    }
    /// Edit › Undo and Cmd+Z with this field typed in: the field's own last change. With nothing typed to undo, the key
    /// becomes the project's Undo (as a Mac text field hands it on to its document), never only the bell.
    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) { self.key_history(false, window, cx) }
    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) { self.key_history(true, window, cx) }
    fn key_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.can_step(redo) { return self.step_history(redo, window, cx); }
        let a: Box<dyn gpui::Action> = if redo { Box::new(crate::commands::Redo) } else { Box::new(crate::commands::Undo) };
        window.dispatch_action(a, cx);
    }
    fn can_step(&self, redo: bool) -> bool { !(if redo { &self.redo } else { &self.undo }).is_empty() }
    /// The menu bar's Undo and Redo: the field's own change, else on to the project behind it.
    fn menu_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.locked && !self.can_step(redo) { return cx.propagate(); }
        self.step_history(redo, window, cx)
    }
    fn step_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked { return window.play_system_bell(); }
        let Some((text, sel)) = (if redo { self.redo.pop() } else { self.undo.pop() }) else { return window.play_system_bell() };
        let now = (std::mem::replace(&mut self.content, text), std::mem::replace(&mut self.selected_range, sel));
        (if redo { &mut self.undo } else { &mut self.redo }).push(now);
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        self.keep();
        self.error = None;
        cx.emit(FieldEvent::Changed(self.content.to_string()));
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    /// Delete in its right-click menu: the selected words go, nothing goes to the clipboard.
    fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() { self.replace_text_in_range(None, "", window, cx) }
    }

    /// Shift+Return in a field that grows (`multi`): a line break where the caret is. Elsewhere it does what Return does.
    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() { return; }
        if !self.is_multi() { return self.submit(&Submit, window, cx); }
        self.replace_text_in_range(None, "\n", window, cx)
    }
    /// ↑/↓ in a field that grows: the caret a line up or down at the same x (past the first line, the start; past the
    /// last, the end, as on a Mac). One line: the key goes on to whoever holds the field.
    fn line_step(&mut self, down: bool, select: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.wrapped.as_ref().filter(|_| self.is_multi()) else { return cx.propagate() };
        let at = w.pos(self.cursor_offset());
        let to = if down { w.index(point(at.x, at.y + w.lh + w.lh / 2.)) } else if at.y < w.lh / 2. { 0 } else { w.index(point(at.x, at.y - w.lh / 2.)) };
        let to = if down && to == self.cursor_offset() { self.content.len() } else { to }.min(self.content.len());
        if select { self.select_to(to, window, cx) } else { self.move_to(to, window, cx) }
    }
    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) { self.line_step(false, false, window, cx) }
    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) { self.line_step(true, false, window, cx) }
    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) { self.line_step(false, true, window, cx) }
    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) { self.line_step(true, true, window, cx) }

    /// A right-click opens the field's own menu (#826) where it was pressed, the field taking the keyboard: a press
    /// inside the selection keeps it (Cut and Copy take it), anywhere else the caret goes there.
    fn on_right_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.shown == Some(super::states::State::Disabled) { return; }
        cx.stop_propagation();
        self.unpick(cx);
        window.focus(&self.focus_handle, cx);
        let at = self.index_for_mouse_position(ev.position);
        let r = self.selected_range.clone();
        if r.is_empty() || at < r.start || at > r.end { self.move_to(at, window, cx); }
        self.menu = Some(ev.position);
        cx.notify();
    }
    /// The right-click menu is open.
    pub fn menu_open(&self) -> bool { self.menu.is_some() }
    /// The right-click menu's rows: Cut, Copy, Paste, Delete, then Select All (#826, Leo 2026-12-10: Select All too).
    /// Cut, Copy and Delete are grey with nothing selected, Paste with no text on the clipboard (from any app); a
    /// locked field only copies and selects.
    pub fn menu_items(&self, cx: &mut Context<Self>) -> Vec<super::MenuItem> {
        use super::MenuItem;
        let me = cx.entity().downgrade();
        let run = |f: fn(&mut TextField, &mut Window, &mut Context<TextField>)| {
            let me = me.clone();
            move |w: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.menu = None; f(t, w, cx); cx.notify(); }).ok(); }
        };
        let none = self.selected_range.is_empty();
        let clip = cx.read_from_clipboard().is_some_and(|c| c.text().is_some_and(|t| !t.is_empty()) || (self.pictures && !clipboard_pictures(&c).is_empty()));
        let all = self.selected_range.len() == self.content.len();
        vec![
            MenuItem::new("Cut", run(|t, w, cx| t.cut(&Cut, w, cx))).command_key("Cut").disabled(none || self.locked),
            MenuItem::new("Copy", run(|t, w, cx| t.copy(&Copy, w, cx))).command_key("Copy").disabled(none),
            MenuItem::new("Paste", run(|t, w, cx| t.paste(&Paste, w, cx))).command_key("Paste").disabled(!clip || self.locked),
            MenuItem::new("Delete", run(|t, w, cx| t.delete_selection(w, cx))).disabled(none || self.locked),
            MenuItem::Divider,
            MenuItem::new("Select All", run(|t, w, cx| t.select_all(&SelectAll, w, cx))).command_key("Select All").disabled(self.content.is_empty() || all),
        ]
    }
    /// The open menu, drawn over everything where the press was; a press outside only closes it (`menu::swallow`, in
    /// the Menu itself).
    fn menu_view(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let at = self.menu?;
        let me = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.menu = None; cx.notify(); }).ok(); };
        let id = SharedString::from(format!("field-menu-{}", cx.entity_id()));
        Some(deferred(anchored().position(at).child(div().occlude().child(super::Menu::new(id, self.menu_items(cx)).right_click().min_w(180.).on_close(close))))
            .with_priority(theme::Z_POP).into_any_element())
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        if let (Some(b), Some(w)) = (self.last_bounds.as_ref(), self.wrapped.as_ref()) && self.is_multi() {
            return w.index(position - b.origin).min(self.content.len());
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        line.closest_index_for_x(position.x - bounds.left() + self.scroll)
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    pub fn reset(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.content = "".into();
        self.undo.clear();
        self.redo.clear();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
        self.is_selecting = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.locked { return window.play_system_bell(); }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        if self.undo.len() >= 200 { self.undo.remove(0); }
        self.undo.push((self.content.clone(), self.selected_range.clone()));
        self.redo.clear();
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        self.keep();
        self.error = None;
        cx.emit(FieldEvent::Changed(self.content.to_string()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.locked { return; }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.is_multi() {
            // The input method's box (its candidates' place): where the range starts, one line high.
            let w = self.wrapped.as_ref()?;
            let range = self.range_from_utf16(&range_utf16);
            let (a, b) = (w.pos(range.start), w.pos(range.end));
            let b = if b.y == a.y { b } else { a };
            return Some(Bounds::from_corners(bounds.origin + a, bounds.origin + point(b.x, b.y + w.lh)));
        }
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(
                bounds.left() + last_layout.x_for_index(range.start) - self.scroll,
                bounds.top(),
            ),
            point(
                bounds.left() + last_layout.x_for_index(range.end) - self.scroll,
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        if self.is_multi() { let i = self.wrapped.as_ref()?.index(line_point); return Some(self.offset_to_utf16(i)); }
        let last_layout = self.last_layout.as_ref()?;

        if last_layout.text != self.content {
            return None;
        }
        let utf8_index = last_layout.closest_index_for_x(line_point.x + self.scroll);
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct TextElement {
    input: Entity<TextField>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    wrap: Option<Wrap>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
}

/// The scroll state of a growing field's lines (kit::scroll's key), by the field's entity.
fn lines_key(id: gpui::EntityId) -> SharedString { SharedString::from(format!("field-lines-{id}")) }

/// What a field shows: its words (the placeholder or the mixed dash while empty), in what color, as runs with the
/// typed-but-not-chosen words (an input method's) underlined. One line shows a break as a space; a growing field keeps it.
fn shown_words(input: &TextField, style: &gpui::TextStyle) -> (SharedString, Vec<TextRun>) {
    let content = input.content.clone();
    let mixed = input.mixed || input.shown == Some(super::states::State::Mixed);
    let (display_text, text_color) = if content.is_empty() && mixed {
        let l = super::states::look(super::states::Control::TextField, super::states::State::Mixed);
        (SharedString::from(super::states::MIXED_WORD), theme::c(l.word.unwrap_or(theme::FG_3)))
    } else if content.is_empty() {
        (input.placeholder.clone(), theme::c(theme::FG_3))
    } else if !input.is_multi() && content.contains(['\n', '\r']) {
        // One line on screen: a break shows as a space (the same byte, so every offset stays right).
        (SharedString::from(content.replace(['\n', '\r'], " ")), style.color)
    } else {
        (content, style.color)
    };
    let run = TextRun { len: display_text.len(), font: style.font(), color: text_color, background_color: None, underline: None, strikethrough: None };
    let runs = match input.marked_range.as_ref().filter(|_| !input.content.is_empty()) {
        Some(m) => vec![
            TextRun { len: m.start, ..run.clone() },
            TextRun { len: m.end - m.start, underline: Some(UnderlineStyle { color: Some(run.color), thickness: px(1.0), wavy: false }), ..run.clone() },
            TextRun { len: display_text.len() - m.end, ..run },
        ].into_iter().filter(|run| run.len > 0).collect(),
        None => vec![run],
    };
    (display_text, runs)
}

/// The words laid out in lines `w` wide, each hard line with the byte it starts at.
fn wrap_words(text: SharedString, runs: &[TextRun], font_size: Pixels, w: Pixels, lh: Pixels, window: &Window) -> Wrap {
    let shaped = window.text_system().shape_text(text, font_size, runs, Some(w), None).unwrap_or_default();
    let mut start = 0;
    let lines = shaped.into_iter().map(|l| { let at = start; start += l.len() + 1; (at, l) }).collect();
    Wrap { lines, lh }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        if !input.is_multi() {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        // A growing field is as tall as its wrapped words, a line at least (the box round it stops at `lines`).
        let ts = window.text_style();
        let (text, runs) = shown_words(input, &ts);
        let (size_px, lh) = (ts.font_size.to_pixels(window.rem_size()), window.line_height());
        let id = window.request_measured_layout(style, move |known, avail, window, _| {
            let w = known.width.or(match avail.width { gpui::AvailableSpace::Definite(w) => Some(w), _ => None }).unwrap_or(px(0.));
            let rows = wrap_words(text.clone(), &runs, size_px, w, lh, window).rows();
            size(w, lh * rows as f32)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let selected_range = if input.shown == Some(super::states::State::On) && !input.content.is_empty() { 0..input.content.len() } else { input.selected_range.clone() };
        let cursor = input.cursor_offset();
        let style = window.text_style();
        let (display_text, runs) = shown_words(input, &style);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let focused = input.focus_handle.is_focused(window);
        // Selected words: the contract's On for a field.
        let pick = theme::c(super::states::look(super::states::Control::TextField, super::states::State::On).mark.unwrap_or(theme::ACCENT_PICK));
        if input.is_multi() {
            let lh = window.line_height();
            let wrap = wrap_words(display_text, &runs, font_size, bounds.size.width, lh, window);
            let at = |i: usize| bounds.origin + wrap.pos(i);
            let (selection, cursor_q) = if selected_range.is_empty() {
                (vec![], Some(fill(Bounds::new(at(cursor), size(px(1.), lh)), theme::c(theme::ACCENT))))
            } else {
                // Row by row: the first from its start to the line's end, whole rows between, the last up to its end.
                let (a, b) = (at(selected_range.start), at(selected_range.end));
                let (l, r) = (bounds.left(), bounds.right());
                let mut q = vec![];
                if a.y == b.y { q.push(Bounds::from_corners(a, point(b.x, b.y + lh))); } else {
                    q.push(Bounds::from_corners(a, point(r, a.y + lh)));
                    if b.y > a.y + lh { q.push(Bounds::from_corners(point(l, a.y + lh), point(r, b.y))); }
                    q.push(Bounds::from_corners(point(l, b.y), point(b.x, b.y + lh)));
                }
                (q.into_iter().map(|b| fill(b, pick)).collect(), None)
            };
            // A new caret or new words: the lines scroll to show the caret (a wheel scroll alone stays where it is).
            let seen = (cursor, input.content.len());
            if focused && input.caret_seen != Some(seen) {
                let h = super::scroll::handle(&lines_key(self.input.entity_id()));
                let view = h.bounds().size.height;
                if view > px(0.) {
                    let (top, y) = (-h.offset().y, wrap.pos(cursor).y);
                    let to = if y < top { Some(y) } else if y + lh > top + view { Some(y + lh - view) } else { None };
                    if let Some(to) = to { h.set_offset(point(h.offset().x, -to)); window.refresh(); }
                }
            }
            self.input.update(cx, |input, _| { input.scroll = px(0.); input.caret_seen = focused.then_some(seen); });
            return PrepaintState { line: None, wrap: Some(wrap), cursor: cursor_q, selection };
        }
        let line = window.text_system().shape_line(display_text, font_size, &runs, None);

        // Longer than the box: scroll so the insertion point stays inside it (the Mac's one-line field), else none.
        let scroll = shown_scroll(scroll_for(line.width, bounds.size.width, line.x_for_index(cursor), input.scroll, focused), line.width, bounds.size.width, input.center);
        let cursor_pos = line.x_for_index(cursor) - scroll;
        let sel_x = |i: usize| line.x_for_index(i) - scroll;
        let (selection, cursor) = if selected_range.is_empty() {
            (vec![], Some(fill(Bounds::new(point(bounds.left() + cursor_pos, bounds.top()), size(px(1.), bounds.bottom() - bounds.top())), theme::c(theme::ACCENT))))
        } else {
            (vec![fill(Bounds::from_corners(point(bounds.left() + sel_x(selected_range.start), bounds.top()), point(bounds.left() + sel_x(selected_range.end), bounds.bottom())), pick)], None)
        };
        self.input.update(cx, |input, _| input.scroll = scroll);
        PrepaintState { line: Some(line), wrap: None, cursor, selection }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(wrap) = prepaint.wrap.take() {
            for q in prepaint.selection.drain(..) { window.paint_quad(q) }
            let mut y = px(0.);
            for (_, l) in &wrap.lines {
                let _ = l.paint(point(bounds.origin.x, bounds.origin.y + y), wrap.lh, gpui::TextAlign::Left, None, window, cx);
                y += wrap.lh * Wrap::rows_of(l) as f32;
            }
            if focus_handle.is_focused(window) && let Some(c) = prepaint.cursor.take() { window.paint_quad(c); }
            self.input.update(cx, |input, _| { input.wrapped = Some(wrap); input.last_layout = None; input.last_bounds = Some(bounds); });
            return;
        }
        let line = prepaint.line.take().unwrap();
        let scroll = self.input.read(cx).scroll;
        // Nothing past the box: a long name never draws over what sits beside the field.
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection)
            }
            line.paint(
                point(bounds.origin.x - scroll, bounds.origin.y),
                window.line_height(),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .unwrap();
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
        });
    }
}

impl TextField {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        TextField {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            lead: None,
            lead_icon: None,
            bare: false,
            light: false,
            breaks: Breaks::Flatten,
            pictures: false,
            inline: None,
            center: false,
            digits: false,
            draft: None,
            error: None,
            tab_out: false,
            locked: false,
            disabled: false,
            mixed: false,
            shown: None,
            undo: vec![],
            redo: vec![],
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll: px(0.),
            is_selecting: false,
            vdrag: None,
            drag_submits: false,
            length: false,
            on_hold: None,
            default: None,
            on_cancel: None,
            tc_fps: None,
            scaled: None,
            resetting: false,
            owner: cx.entity_id().as_u64(),
            picked: None,
            pick_focus: None,
            pick_sub: None,
            lines: 1,
            wrapped: None,
            caret_seen: None,
            corner: None,
            menu: None,
        }
    }
    /// A field that grows with its words up to `lines` lines, wrapping between words, then scrolls inside (#825): Return
    /// still submits, Shift+Return puts in a line break, ↑/↓ move between its lines. Breaks in pasted text stay.
    pub fn multi(mut self, lines: usize) -> Self { self.lines = lines.max(1); self.breaks = Breaks::Keep; self }
    /// Grows and wraps (`multi`).
    pub fn is_multi(&self) -> bool { self.lines > 1 }
    /// Keeps what is typed under `key` while it isn't sent, and starts with what was kept there (Feedback's words,
    /// Share's address): Esc or Cancel never throws typing away. The owner calls `forget_draft` once it is sent.
    pub fn keep_draft(&mut self, key: &'static str, cx: &mut Context<Self>) -> String {
        let kept = DRAFTS.with(|d| d.borrow().get(key).cloned()).unwrap_or_default();
        if !kept.is_empty() { self.set_text(kept.clone(), cx); self.select_whole(cx); }
        self.draft = Some(key);
        kept
    }
    /// Marks the field refused (the owner shows `line` under it), or clears the mark.
    pub fn set_error(&mut self, line: Option<String>, cx: &mut Context<Self>) { self.error = line.map(Into::into); cx.notify(); }
    fn keep(&self) {
        if let Some(k) = self.draft { DRAFTS.with(|d| { d.borrow_mut().insert(k, self.content.to_string()); }); }
    }
    /// A field for a number (a time, dB, BPM): no placeholder.
    pub fn number(cx: &mut Context<Self>) -> Self {
        let mut t = Self::new("", cx);
        t.digits = true;
        // Esc mid-drag (and a window let go of mid-drag, Shell): the value from before it, the pointer back.
        crate::drags::watch(cx, |f: &TextField, _| f.vdrag.is_some(), |f, cx| f.drag_cancel(true, cx));
        t
    }
    /// `light` set: a field in a lighter panel.
    pub fn light(mut self) -> Self { self.light = true; self }
    /// A 16 pt field, the height of the small pills beside it (Clip/Track, Loop, Mute): Leo 2026-12-04,
    /// "smaller pills like clip/track/loop size".
    pub fn sm(mut self) -> Self { self.inline = Some(Inline { text: theme::T_XS, h: theme::H_CTL_SM }); self }
    pub fn text(&self) -> &str { &self.content }
    /// Whether a window point is on the field as last drawn (its words' box and a few points round it): a press
    /// anywhere else ends an inline rename (see [`TextField::keep_typed`]).
    pub fn holds(&self, p: gpui::Point<Pixels>) -> bool {
        self.last_bounds.is_some_and(|b| b.dilate(px(4.0)).contains(&p))
    }
    /// Keeps what was typed, as Return does (a press outside an inline rename, as in the Finder).
    pub fn keep_typed(&mut self, cx: &mut Context<Self>) {
        if self.marked_range.is_some() { return; }
        cx.emit(FieldEvent::Submit(self.content.to_string()));
    }
    /// Names an empty-placeholder field for VoiceOver by its row's label (`sheet::field_row_to`).
    pub fn placeholder_or(&mut self, label: &str) { if self.placeholder.is_empty() { self.placeholder = label.to_string().into(); } }
    /// The caret's byte offset, and where it goes (a line of the Notes taking the caret after Return or Backspace).
    pub fn caret(&self) -> usize { self.cursor_offset() }
    pub fn set_caret(&mut self, at: usize, cx: &mut Context<Self>) {
        let at = at.min(self.content.len());
        self.selected_range = at..at;
        self.selection_reversed = false;
        cx.notify();
    }
    /// A number field without the keyboard: typing into it starts only on a double-click (or Tab), never a click.
    pub fn waits_for_double(&self, window: &Window) -> bool { self.digits && !self.locked && !self.focus_handle.is_focused(window) }
    /// Whether this field has the keyboard.
    pub fn focus_handle_is(&self, window: &Window, _cx: &App) -> bool { self.focus_handle.is_focused(window) }
    /// Whether the text is selected as a whole range (a selection is more than a caret).
    pub fn has_selection(&self) -> bool { !self.selected_range.is_empty() }
    /// The selected byte range (empty: the caret).
    pub fn selection(&self) -> Range<usize> { self.selected_range.clone() }
    pub fn set_text(&mut self, s: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = s.into();
        self.keep();
        self.undo.clear();
        self.redo.clear();
        let n = self.content.len();
        self.selected_range = n..n;
        cx.notify();
    }
    /// Typed in place of words `text` px big on a line `h` px tall (Medium like a track's name, or Regular).
    pub fn inline(&mut self, text: f32, h: f32) { self.inline = Some(Inline { text, h }); }
    /// The whole text selected, so the first key typed replaces it (a name opened for renaming).
    pub fn select_whole(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }
    // While an input method composes (Japanese, Chinese, accents held), Return and Esc are its own: they never reach
    // the field's keys then, and if one does it does nothing.
    fn tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() { return; }
        if self.tab_out { cx.emit(TabOut { text: self.content.to_string(), back }) } else {
            // A number keeps what was typed before the keyboard moves on, as Return does (inputs audit 19a, Leo
            // 2026-12-05: Tab left a raw, unsaved "7" in Clip View's Start).
            if tab_commits(self.digits, self.typed()) { cx.emit(FieldEvent::Submit(self.content.to_string())); }
            super::focus::go(back, window, cx)
        }
    }
    /// Whether something was typed since the field got its value (its own Undo has a step).
    fn typed(&self) -> bool { !self.undo.is_empty() }
    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() { return; }
        cx.emit(FieldEvent::Submit(self.content.to_string()));
    }
    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() { return; }
        cx.emit(FieldEvent::Cancel);
    }
}

thread_local! {
    static DRAFTS: std::cell::RefCell<std::collections::HashMap<&'static str, String>> = Default::default();
}
/// The kept words under `key` were sent: the next field starts empty.
pub fn forget_draft(key: &'static str) { DRAFTS.with(|d| { d.borrow_mut().remove(key); }); }

/// Whether Tab commits a field before moving on: a number that was typed in (19a).
pub fn tab_commits(digits: bool, typed: bool) -> bool { digits && typed }

/// The scroll a field draws with: a centered field's words that fit sit in the middle (a negative scroll), else as
/// `scroll_for` says (11a).
pub fn shown_scroll(scroll: Pixels, line_w: Pixels, box_w: Pixels, center: bool) -> Pixels {
    if center && line_w < box_w { -(box_w - line_w) / 2. } else { scroll }
}

/// One editing fill (inputs audit 12a, Leo 2026-12-05): a field typed in place (`inline`) takes the lighter panels'
/// grey (FILL_3 on a panel, solid) as the Clip View's fields show it, and no hover veil shows while it has the keyboard, so the fill no
/// longer flips from grey to white on the first key (the pointer hides as you type). Returns the fill and whether the
/// veil shows.
pub fn edit_fill(light: bool, inline: bool, focused: bool) -> (theme::Col, bool) {
    // Typed in place over painted words, the grey is solid (the Clip View's fill-3 on its panel), so what it covers
    // never shows through.
    (if inline { theme::FILL_3_SOLID } else if light { theme::FILL_3 } else { theme::PAGE }, !focused)
}

/// How far a one-line field's text is scrolled left: none when it fits or isn't typed in; else as little as keeps
/// the insertion point (`at`, from the line's start) inside the box, never past the line's end (`was`: the last one).
pub fn scroll_for(line_w: Pixels, box_w: Pixels, at: Pixels, was: Pixels, focused: bool) -> Pixels {
    let room = box_w - px(1.); // the insertion point is 1 px wide
    if !focused || line_w <= room { return px(0.); }
    let mut s = was;
    if at - s > room { s = at - room; }
    if at < s { s = at; }
    s.max(px(0.)).min(line_w - room)
}

/// Where Option+← lands: the start of the word before `at` (or of the word `at` is inside).
pub fn word_before(s: &str, at: usize) -> usize {
    s.split_word_bound_indices().filter(|(i, w)| *i < at && w.chars().any(char::is_alphanumeric)).map(|(i, _)| i).last().unwrap_or(0)
}
/// Where Option+→ lands: the end of the word after `at` (or of the word `at` is inside).
pub fn word_after(s: &str, at: usize) -> usize {
    s.split_word_bound_indices().find(|(i, w)| i + w.len() > at && w.chars().any(char::is_alphanumeric)).map_or(s.len(), |(i, w)| i + w.len())
}
/// What a double-click at `at` selects: the word there (or the run of spaces or the mark).
pub fn word_at(s: &str, at: usize) -> Range<usize> {
    let mut last = 0..0;
    for (i, w) in s.split_word_bound_indices() {
        last = i..i + w.len();
        if at < i + w.len() { break; }
    }
    last
}

impl EventEmitter<FieldEvent> for TextField {}
impl EventEmitter<PastedLines> for TextField {}
impl EventEmitter<PastedPictures> for TextField {}
impl EventEmitter<TabOut> for TextField {}

/// The field's keys; call once when the app starts.
pub fn bind_keys(cx: &mut App) {
    let k = Some("TextField");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, k),
        KeyBinding::new("delete", Delete, k),
        KeyBinding::new("left", Left, k),
        KeyBinding::new("right", Right, k),
        KeyBinding::new("shift-left", SelectLeft, k),
        KeyBinding::new("shift-right", SelectRight, k),
        KeyBinding::new("cmd-a", SelectAll, k),
        KeyBinding::new("cmd-v", Paste, k),
        KeyBinding::new("cmd-c", Copy, k),
        KeyBinding::new("cmd-x", Cut, k),
        KeyBinding::new("ctrl-a", SelectAll, k),
        KeyBinding::new("ctrl-v", Paste, k),
        KeyBinding::new("ctrl-c", Copy, k),
        KeyBinding::new("ctrl-x", Cut, k),
        KeyBinding::new("cmd-z", Undo, k),
        KeyBinding::new("cmd-shift-z", Redo, k),
        KeyBinding::new("ctrl-z", Undo, k),
        KeyBinding::new("ctrl-shift-z", Redo, k),
        KeyBinding::new("home", Home, k),
        KeyBinding::new("end", End, k),
        KeyBinding::new("cmd-left", Home, k),
        KeyBinding::new("cmd-right", End, k),
        KeyBinding::new("shift-home", SelectHome, k),
        KeyBinding::new("shift-end", SelectEnd, k),
        KeyBinding::new("cmd-shift-left", SelectHome, k),
        KeyBinding::new("cmd-shift-right", SelectEnd, k),
        KeyBinding::new("alt-left", WordLeft, k),
        KeyBinding::new("alt-right", WordRight, k),
        KeyBinding::new("alt-shift-left", SelectWordLeft, k),
        KeyBinding::new("alt-shift-right", SelectWordRight, k),
        KeyBinding::new("ctrl-left", WordLeft, k),
        KeyBinding::new("ctrl-right", WordRight, k),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, k),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, k),
        KeyBinding::new("alt-backspace", DeleteWordLeft, k),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, k),
        KeyBinding::new("alt-delete", DeleteWordRight, k),
        KeyBinding::new("cmd-backspace", DeleteToStart, k),
        KeyBinding::new("shift-backspace", Backspace, k),
        KeyBinding::new("enter", Submit, k),
        KeyBinding::new("shift-enter", Newline, Some("TextField && multi")),
        KeyBinding::new("up", Up, Some("TextField && multi")),
        KeyBinding::new("down", Down, Some("TextField && multi")),
        KeyBinding::new("shift-up", SelectUp, Some("TextField && multi")),
        KeyBinding::new("shift-down", SelectDown, Some("TextField && multi")),
        KeyBinding::new("escape", Cancel, k),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, k),
    ]);
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use super::states::{self, Control, State};
        let disabled = self.disabled || self.shown == Some(State::Disabled);
        // Typed in: the accent edge (the contract's focus mark); from the lab, the ring as well.
        let focused = self.focus_handle.is_focused(window) || self.shown == Some(State::Focus);
        let focus_edge = states::look(Control::TextField, State::Focus).mark.unwrap_or(theme::ACCENT);
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed)).and_then(|s| states::look(Control::TextField, s).layer);
        let (well, unfocused_veil) = edit_fill(self.light, self.inline.is_some(), focused);
        let veil = !self.bare && !disabled && unfocused_veil;
        div()
            // VoiceOver: a text field named by its placeholder ("Search"), with what is typed as its value.
            .id(("text-field", cx.entity_id()))
            .role(gpui::Role::TextInput)
            .aria_label(self.placeholder.clone())
            .aria_value(self.content.clone())
            .when_some(self.error.clone(), |d, e| d.aria_description(e))
            .flex()
            .items_center()
            // A growing field's own keys (Shift+Return, ↑/↓ between its lines) bind under `multi` only.
            .key_context(if self.is_multi() { "TextField multi" } else { "TextField" })
            // Fields are always Tab stops (as on every Mac app); Tab and Shift+Tab go to the next and the one before.
            .track_focus(&self.focus_handle(cx).tab_stop(!disabled))
            .on_action(cx.listener(|f, _: &super::focus::FocusNext, w, cx| f.tab(false, w, cx)))
            .on_action(cx.listener(|f, _: &super::focus::FocusPrev, w, cx| f.tab(true, w, cx)))
            .map(|d| if self.waits_for_double(window) {
                // A single click doesn't give a number field the keyboard (value::types_on); a double-click does.
                d.cursor(CursorStyle::Arrow).capture_any_mouse_down(|ev: &MouseDownEvent, window, _| {
                    if !super::value::types_on(ev.click_count) { window.prevent_default(); }
                })
            } else { d.cursor(CursorStyle::IBeam) })
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            // Edit's items reach the field that has the keyboard, not the project behind it (Undo and Redo only while
            // the field has its own step).
            .on_action(cx.listener(|f, _: &crate::commands::Undo, w, cx| f.menu_history(false, w, cx)))
            .on_action(cx.listener(|f, _: &crate::commands::Redo, w, cx| f.menu_history(true, w, cx)))
            .on_action(cx.listener(|f, _: &crate::commands::Cut, w, cx| f.cut(&Cut, w, cx)))
            .on_action(cx.listener(|f, _: &crate::commands::Copy, w, cx| f.copy(&Copy, w, cx)))
            .on_action(cx.listener(|f, _: &crate::commands::Paste, w, cx| f.paste(&Paste, w, cx)))
            // An empty text box lets Edit › Select All bubble to the editor (#935).
            .on_action(cx.listener(|f, _: &crate::commands::SelectAll, w, cx| if f.content.is_empty() { cx.propagate() } else { f.select_all(&SelectAll, w, cx) }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .when(self.vdrag.is_some(), |d| {
                let (m, u) = (cx.entity().downgrade(), cx.entity().downgrade());
                d.child(super::value::follow(
                    move |x, y, shift, _, cx| { m.update(cx, |f, cx| f.drag_move(x, y, shift, cx)).ok(); },
                    move |w, cx| { u.update(cx, |f, cx| f.drag_up(w, cx)).ok(); },
                ))
            })
            .map(|d| {
                use editor_core::value_drag as vd;
                let drags = vd::text_part_after(&self.content, 0, 0, self.length).is_some() || vd::text_number_after(&self.content, 0.0, false).is_some();
                if self.waits_for_double(window) && drags { d.cursor(CursorStyle::ResizeUpDown) } else { d }
            })
            .w_full()
            // Under 28 px (an inline field) small parts take 1 px corners.
            .map(|d| if self.light && self.inline.is_some_and(|i| i.h < theme::H_CTL) { d.rounded(px(theme::R1)) } else { d.rounded(px(theme::R2)) })
            .when(!self.bare, |d| d.bg(theme::c(well)))
            .border_1()
            .border_color(if self.bare { gpui::transparent_black() } else if self.error.is_some() { theme::c(theme::DANGER) } else if focused { theme::c(focus_edge) }
                else if self.light || self.inline.is_some() { gpui::transparent_black() } else { theme::c(theme::FILL_2) })
            .text_color(theme::c(theme::FG))
            .map(|d| match self.inline {
                // In place: the words keep their size and place (1 px edge + 2 px in), the box hugs their line.
                Some(i) => d.h(px(i.h)).px(px(theme::SPACE_INLINE)).text_size(px(i.text)).line_height(px((i.text + 2.).min(i.h - 2.))),
                // Growing: a line at least, its first line where a one-line field's sits (the same inset in the 1 px edge).
                None if self.is_multi() => d.min_h(px(theme::H_CTL)).items_start().py(px((theme::H_CTL - 2. - LINE) / 2.)).px(px(PAD_X)).text_size(px(TEXT)).line_height(px(LINE)),
                None => d.h(px(theme::H_CTL)).px(px(PAD_X)).text_size(px(TEXT)).line_height(px(LINE)),
            })
            .when_some(self.lead.clone(), |d, g| d.gap(px(6.)).child(div().flex_none().text_color(theme::c(theme::FG_3)).child(g)))
            // A lead icon sits in a square as tall as the field, as a source icon in its 20 pt button, so the search's
            // magnifier stands on the same x middle as the icons above it (sasa's bold themes review, comment 6).
            .when_some(self.lead_icon, |d, i| d.when(self.inline.is_none(), |d| d.pl(px((theme::H_CTL - f32::from(theme::ICON)) / 2.0 - 1.0))).gap(px(4.))
                .child(crate::targets::mark(div().id("lead-icon").flex_none().flex(), &format!("{} icon", self.placeholder), "words")
                    .child(super::icon::glyph(i, crate::kit::theme::ICON).text_color(theme::c(theme::FG_2)))))
            .map(|d| if self.is_multi() {
                // Up to `lines` lines, then they scroll inside; the kit's bar on the right (as on a Mac) over the room
                // kept clear for it, so the words never reflow when it shows.
                use super::ScrollBar;
                // With a control in the corner the words keep clear of its column and the bar runs down that column
                // above it (Leo 2026-12-10, "825 why scrol on left?": it was beside the arrow, mid-box).
                let (room, clear) = match self.corner {
                    // From the lines' right edge: the field's inset and edge, then the corner's column; its top from
                    // the lines' foot, with a 2 pt gap.
                    Some((w, h)) => ((w - PAD_X - 1.).max(super::scroll::BAR_W + 2.), (h + 2. - 1. - (theme::H_CTL - 2. - LINE) / 2.).max(0.)),
                    None => (super::scroll::BAR_W + 2., 0.),
                };
                d.child(div().id("field-lines").debug_selector(|| "field-lines".into()).flex_1().min_w_0().max_h(px(LINE * self.lines as f32)).overflow_y_scroll()
                    .pr(px(room))
                    .child(TextElement { input: cx.entity() })
                    .scroll_bar_clear(lines_key(cx.entity_id()), clear))
            } else { d.child(TextElement { input: cx.entity() }) })
            .children(self.menu_view(cx))
            // Hover and pressed: a veil over the well (the words show through it).
            .relative()
            .group("kit-field")
            .when(veil, |d| d.child(div().id("veil").absolute().inset_0().rounded(px(theme::R2))
                .when_some(still, |d, c| d.bg(theme::c(c)))
                .group_hover("kit-field", |s| s.bg(states::layer(Control::TextField, State::Hover)))
                .group_active("kit-field", |s| s.bg(states::layer(Control::TextField, State::Pressed)))))
            .when(self.shown == Some(State::Focus) || self.picked.is_some(), |d| d.shadow(super::focus::ring()))
            .when(disabled, |d| d.opacity(states::look(Control::TextField, State::Disabled).opacity))
            .map(|d| self.pick_keys(d, cx))
    }
}

/// The field gone mid-drag (its panel closed): the pointer it hid comes back (CodeRabbit on #737).
impl Drop for TextField {
    fn drop(&mut self) { super::value::release_pointer_of(self.owner); }
}

impl TextField {
    /// A picked number field's keys (option 5): ↑/↓ step it, Shift bigger, Esc gives them back; an arrow held is one
    /// Undo step (`on_hold`, as `held_steps` does for a knob).
    fn pick_keys(&self, d: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        use super::value::{PickDone, PickDown, PickDownBig, PickUp, PickUpBig};
        let Some(h) = self.pick_focus.clone() else { return d };
        // The keys go to an empty spot inside the field (its own focus would be typing), so the field's box is the same.
        d.child(div().id(("text-field-pick", cx.entity_id())).absolute().size_0().track_focus(&h)
            .when(self.picked.is_some(), |w| w.key_context("ValuePick"))
            .on_action(cx.listener(|f, _: &PickUp, _, cx| f.pick_step(1, false, cx)))
            .on_action(cx.listener(|f, _: &PickDown, _, cx| f.pick_step(-1, false, cx)))
            .on_action(cx.listener(|f, _: &PickUpBig, _, cx| f.pick_step(1, true, cx)))
            .on_action(cx.listener(|f, _: &PickDownBig, _, cx| f.pick_step(-1, true, cx)))
            .on_action(cx.listener(|f, _: &PickDone, window, cx| { f.unpick(cx); window.blur(cx); }))
            .capture_key_down(cx.listener(|f, ev: &gpui::KeyDownEvent, _, cx| {
                if f.picked.is_some() && let Some(h) = f.on_hold.clone() { h(matches!(ev.keystroke.key.as_str(), "up" | "down"), cx); }
            }))
            .on_key_up(cx.listener(|f, ev: &gpui::KeyUpEvent, _, cx| {
                if matches!(ev.keystroke.key.as_str(), "up" | "down") && let Some(h) = f.on_hold.clone() { h(false, cx); }
            })))
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 11a: a centered field's words that fit sit in the middle of the box; longer ones scroll as before.
    #[test]
    fn a_centered_field_keeps_its_words_in_the_middle() {
        assert_eq!(shown_scroll(px(0.), px(20.), px(40.), true), px(-10.));
        assert_eq!(shown_scroll(px(0.), px(20.), px(40.), false), px(0.));
        assert_eq!(shown_scroll(px(5.), px(60.), px(40.), true), px(5.), "too long: scrolls");
    }

    /// 12a: a field typed in place has one fill from open to Return (solid fill-3, the Clip View's) and no hover veil
    /// while typed in, so the fill can't flip when the pointer hides on the first key.
    #[test]
    fn one_editing_fill_while_typed_in() {
        let (fill, veil) = edit_fill(false, true, true);
        assert_eq!(fill, theme::FILL_3_SOLID);
        assert!(!veil, "no veil while typed in");
        assert!(edit_fill(false, true, false).1, "hover still shows at rest");
        assert_eq!(edit_fill(true, false, true).0, theme::FILL_3, "the Clip View's own fields");
    }

    /// 19a: Tab commits a number that was typed in, as Return does; untouched or words, it just moves on.
    #[test]
    fn tab_commits_a_typed_number() {
        assert!(tab_commits(true, true));
        assert!(!tab_commits(true, false));
        assert!(!tab_commits(false, true), "a name or a message isn't sent by Tab");
    }
    #[test]
    fn a_long_line_scrolls_to_keep_the_insertion_point_in_the_box() {
        let (line, room) = (px(300.), px(100.));
        assert_eq!(scroll_for(px(80.), room, px(80.), px(0.), true), px(0.), "fits: no scroll");
        assert_eq!(scroll_for(line, room, px(300.), px(0.), false), px(0.), "not typed in: shows its start");
        assert_eq!(scroll_for(line, room, px(300.), px(0.), true), px(201.), "at the end: the end shows");
        assert_eq!(scroll_for(line, room, px(150.), px(201.), true), px(150.), "back left: just enough");
        assert_eq!(scroll_for(line, room, px(180.), px(150.), true), px(150.), "inside the box: stays");
    }
    #[test]
    fn option_arrows_step_by_words() {
        let s = "Lead Vox (dbl)";
        assert_eq!(word_before(s, s.len()), 10, "back over the bracket to dbl");
        assert_eq!(word_before(s, 10), 5);
        assert_eq!(word_before(s, 3), 0);
        assert_eq!(word_after(s, 0), 4);
        assert_eq!(word_after(s, 4), 8, "over the space to Vox's end");
        assert_eq!(word_after(s, 13), s.len());
    }
    #[test]
    fn double_click_takes_the_word() {
        let s = "Bass DI 2";
        assert_eq!(word_at(s, 1), 0..4);
        assert_eq!(word_at(s, 6), 5..7);
        assert_eq!(word_at(s, s.len()), 8..9, "past the end: the last word");
    }

    /// A text field in something that takes the keyboard on a press (a card, a row): one click in the field and typing
    /// goes in (Save Look's name, Ask Agent for a Look, chat boxes, renames; Leo 2026-12-04, "cant write text there").
    struct Host { field: Entity<TextField>, focus: FocusHandle }
    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let f = self.focus.clone();
            div().size_full().track_focus(&self.focus)
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, w, cx| w.focus(&f, cx)))
                .child(div().w(px(200.)).debug_selector(|| "host-field".into()).child(self.field.clone())) // ds-ok: a test's own layout
        }
    }
    /// A dimmed number field (the `disabled` flag, or the Disabled state the lab shows) keeps still when dragged: its
    /// value stays and nothing is sent (CodeRabbit on #737); an enabled one moves, so the drag itself reaches it.
    #[gpui::test]
    fn a_dimmed_number_field_does_not_drag(cx: &mut gpui::TestAppContext) {
        for how in [None, Some("flag"), Some("state")] {
            let (host, vcx) = cx.add_window_view(|_, cx| {
                let field = cx.new(|cx| { let mut t = TextField::number(cx); t.set_text("120", cx); t });
                Host { field, focus: cx.focus_handle() }
            });
            let field = host.read_with(vcx, |h, _| h.field.clone());
            field.update(vcx, |t, _| match how { Some("flag") => t.disabled = true, Some("state") => t.shown = Some(super::super::states::State::Disabled), _ => {} });
            let sent = std::rc::Rc::new(std::cell::Cell::new(0));
            let s2 = sent.clone();
            vcx.update(|_, cx| cx.subscribe(&field, move |_, ev: &FieldEvent, _| if matches!(ev, FieldEvent::Changed(_) | FieldEvent::Submit(_)) { s2.set(s2.get() + 1) }).detach());
            vcx.run_until_parked();
            let b = vcx.debug_bounds("host-field").expect("drawn");
            let at = b.origin + gpui::point(px(8.), px(6.));
            vcx.simulate_mouse_down(at, MouseButton::Left, gpui::Modifiers::default());
            for dy in [10., 20., 40.] { vcx.simulate_mouse_move(at - gpui::point(px(0.), px(dy)), MouseButton::Left, gpui::Modifiers::default()); vcx.run_until_parked(); }
            vcx.simulate_mouse_up(at - gpui::point(px(0.), px(40.)), MouseButton::Left, gpui::Modifiers::default());
            vcx.run_until_parked();
            let text = field.read_with(vcx, |t, _| t.text().to_string());
            if how.is_none() {
                assert_ne!(text, "120", "an enabled field drags");
                assert!(sent.get() > 0);
            } else {
                assert_eq!(text, "120", "{how:?}: a dimmed field keeps its value");
                assert_eq!(sent.get(), 0, "{how:?}: and sends nothing");
            }
            super::super::value::scrub_pointer(false);
        }
    }
    fn host(cx: &mut gpui::TestAppContext, make: impl FnOnce(&mut Context<TextField>) -> TextField + 'static) -> (Entity<TextField>, &mut gpui::VisualTestContext) {
        cx.update(super::super::init);
        let (host, vcx) = cx.add_window_view(|_, cx| Host { field: cx.new(make), focus: cx.focus_handle() });
        vcx.run_until_parked();
        let field = host.read_with(vcx, |h, _| h.field.clone());
        (field, vcx)
    }
    fn menu_rows(field: &Entity<TextField>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
        field.update(cx, |f, cx| super::super::menu::labels(&f.menu_items(cx)))
    }
    fn run_row(field: &Entity<TextField>, row: &str, cx: &mut gpui::VisualTestContext) {
        let items = field.update(cx, |f, cx| f.menu_items(cx));
        let (grey, act) = super::super::menu::find(&items, row).expect("a row");
        assert!(!grey, "{row} is greyed");
        cx.update(|w, cx| act(w, cx));
        cx.run_until_parked();
    }

    /// #826 (Leo 2026-12-10, "do them"): a right-click in a field opens our own menu, Cut, Copy, Paste, Delete, then Select
    /// All; with nothing selected Cut, Copy and Delete are grey, and Paste is grey while the clipboard holds no text.
    #[gpui::test]
    fn a_right_click_opens_the_fields_own_edit_menu(cx: &mut gpui::TestAppContext) {
        let (field, cx) = host(cx, |cx| { let mut t = TextField::new("Name", cx); t.set_text("Bass DI", cx); t });
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        let b = cx.debug_bounds("host-field").expect("drawn");
        cx.simulate_mouse_down(b.origin + gpui::point(px(150.), px(6.)), MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(field.read_with(cx, |f, _| f.menu_open()), "the menu is open");
        assert_eq!(menu_rows(&field, cx), ["Cut (grey)", "Copy (grey)", "Paste (grey)", "Delete (grey)", "Select All"]);
        cx.write_to_clipboard(ClipboardItem::new_string("Keys".into()));
        assert_eq!(menu_rows(&field, cx)[2], "Paste", "text on the clipboard (from any app): Paste");
    }

    /// #826: the menu's rows do what the keys do: Select All, Cut puts the words on the clipboard, Paste brings words
    /// copied anywhere, Delete takes the selection without the clipboard.
    #[gpui::test]
    fn the_edit_menu_cuts_copies_pastes_and_deletes(cx: &mut gpui::TestAppContext) {
        let (field, cx) = host(cx, |cx| { let mut t = TextField::new("Name", cx); t.set_text("Lead Vox", cx); t });
        let text = |cx: &mut gpui::VisualTestContext| field.read_with(cx, |f, _| f.text().to_string());
        run_row(&field, "Select All", cx);
        assert_eq!(field.read_with(cx, |f, _| f.selection()), 0..8);
        assert_eq!(menu_rows(&field, cx)[0], "Cut");
        run_row(&field, "Copy", cx);
        assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("Lead Vox"));
        run_row(&field, "Cut", cx);
        assert_eq!(text(cx), "");
        cx.write_to_clipboard(ClipboardItem::new_string("Pad from Notes".into()));
        run_row(&field, "Paste", cx);
        assert_eq!(text(cx), "Pad from Notes", "words copied outside Togeda paste in");
        field.update(cx, |f, cx| { f.selected_range = 0..4; cx.notify(); });
        run_row(&field, "Delete", cx);
        assert_eq!(text(cx), "from Notes");
        assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("Pad from Notes"), "Delete leaves the clipboard");
    }

    /// #825: a growing field (the Chat's box) is one line while its words fit, wraps them between words as they grow, and
    /// stops at its lines (then scrolls inside); a one-line field stays one line whatever it holds.
    #[gpui::test]
    fn a_growing_field_wraps_up_to_its_lines_and_a_plain_one_stays_one_line(cx: &mut gpui::TestAppContext) {
        let long = "make the drums punchier and the bass a bit warmer, then pull the pad back under the vocal ".repeat(4);
        let (field, cx) = host(cx, |cx| TextField::new("", cx).multi(6));
        let long = long.clone();
        let h = |cx: &mut gpui::VisualTestContext| f32::from(cx.debug_bounds("host-field").expect("drawn").size.height);
        let one = h(cx);
        assert_eq!(one, theme::H_CTL, "empty: one line, a one-line field's height");
        field.update(cx, |f, cx| f.set_text("louder", cx));
        cx.run_until_parked();
        assert_eq!(h(cx), one, "short words: still one line");
        field.update(cx, |f, cx| f.set_text(long.clone(), cx));
        cx.run_until_parked();
        let rows = field.read_with(cx, |f, _| f.wrapped.as_ref().map(Wrap::rows)).unwrap();
        assert!(rows > 6, "the words take {rows} lines");
        assert_eq!(h(cx), one + LINE * 5.0, "it stops at 6 lines");
        field.update(cx, |f, cx| f.set_text("one\ntwo", cx));
        cx.run_until_parked();
        assert_eq!(h(cx), one + LINE, "a break is a line of its own");
        field.update(cx, |f, cx| f.set_text("", cx));
        cx.run_until_parked();
        assert_eq!(h(cx), one, "emptied (sent): one line again");
    }
    #[gpui::test]
    fn a_plain_field_stays_one_line_whatever_it_holds(cx: &mut gpui::TestAppContext) {
        let long = "make the drums punchier and the bass a bit warmer ".repeat(8);
        let (field, cx) = host(cx, move |cx| { let mut t = TextField::new("", cx); t.set_text(long, cx); t });
        assert!(!field.read_with(cx, |f, _| f.is_multi()));
        assert_eq!(f32::from(cx.debug_bounds("host-field").expect("drawn").size.height), theme::H_CTL);
    }

    /// #825: Return still sends, Shift+Return puts in a line break; ↑ and ↓ move between the lines.
    #[gpui::test]
    fn shift_return_breaks_the_line_and_return_sends(cx: &mut gpui::TestAppContext) {
        let (field, cx) = host(cx, |cx| TextField::new("", cx).multi(6));
        let sent = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
        let s2 = sent.clone();
        cx.update(|_, cx| cx.subscribe(&field, move |_, ev: &FieldEvent, _| if let FieldEvent::Submit(t) = ev { s2.borrow_mut().push(t.clone()) }).detach());
        let b = cx.debug_bounds("host-field").expect("drawn");
        cx.simulate_click(b.origin + gpui::point(px(8.), px(6.)), gpui::Modifiers::default());
        cx.simulate_keystrokes("a b shift-enter c d");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "ab\ncd");
        assert!(sent.borrow().is_empty(), "Shift+Return sends nothing");
        cx.simulate_keystrokes("up");
        assert!(field.read_with(cx, |f, _| f.caret()) <= 2, "↑ goes to the first line");
        cx.simulate_keystrokes("down");
        assert!(field.read_with(cx, |f, _| f.caret()) >= 3, "↓ back to the second");
        cx.simulate_keystrokes("enter");
        assert_eq!(*sent.borrow(), ["ab\ncd".to_string()], "Return sends the words, breaks and all");
    }

    #[gpui::test]
    fn one_click_in_a_text_field_takes_typing_whatever_holds_it(cx: &mut gpui::TestAppContext) {
        let (host, cx) = cx.add_window_view(|_, cx| Host { field: cx.new(|cx| TextField::new("Name", cx)), focus: cx.focus_handle() });
        cx.run_until_parked();
        let b = cx.debug_bounds("host-field").expect("drawn");
        cx.simulate_click(b.origin + gpui::point(px(8.), px(6.)), gpui::Modifiers::default());
        cx.simulate_keystrokes("h i");
        assert_eq!(host.read_with(cx, |h, cx| h.field.read(cx).text().to_string()), "hi");
    }
}
