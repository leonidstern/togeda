//! The picture view (M7 spike): the current frame of the project's video as a GPUI image under the playhead clock, with
//! the timecode burned over it and a layer for pins. Replaces the web view's <video>. Audio is not here: Togeda plays
//! the picture's sound through the engine (docs: crates/video/README.md).
//!
//! The decoder lives in `togeda-video` on its own thread; `PictureModel::at` only asks the ring for the best decoded
//! frame, so painting never waits on AVFoundation. The hook for the app is `mount` plus `PictureView::set_position`
//! (call it where the position arrives, about 20 times a second as `nativeState`, and on every paint while playing).
//!
//! Pins (guide 04-picture.md "Pins on the picture"): **Pin** in the bar over the picture, then a click on a spot or a
//! drag over a box, then the comment; your own pins drag to move. The view only says what happened (`PictureEvent`):
//! the timeline writes the comments doc. The bar also carries the 2-pop check's line (Check 2-Pop Sync).
use crate::kit::{FieldEvent, Push, TextField, Tone, Tool, theme};
use crate::picture_mount::PopCheck;
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, Focusable, FontWeight, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels,
    Point, Render, RenderImage, SharedString, Subscription, Window, canvas, div, img, prelude::*, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use togeda_video::{Frame, FrameCache, FrameSource, Info};

/// A decoded frame turned into what the GPU takes (BGRA, as GPUI wants it), made on the decoder thread.
pub struct Ready {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
}

fn ready(f: Frame) -> Ready {
    let (width, height) = (f.width, f.height);
    let mut px = f.rgba;
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(width, height, px).expect("frame size matches its pixels");
    Ready { image: Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])), width, height }
}

/// A place on the frame, 0..1 from the top left; `w` and `h` are 0 for a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A comment pinned to a point or box of a frame (`picture_mount::pins_of` fills these from the comments doc).
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub id: String,
    /// Its number in the Chat.
    pub n: usize,
    /// Picture frame index the pin belongs to.
    pub frame: i64,
    pub spot: Spot,
    /// This person wrote it, so they may move it (only its author moves a pin, as the relay allows).
    pub mine: bool,
}

/// What the person did on the picture; the timeline writes it into the comments doc or runs it.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureEvent {
    /// A new pin's comment, on the frame under the playhead.
    /// `secs`: the project time of the frame the pin was placed on (the playhead may have moved since).
    AddPin { spot: Spot, body: String, secs: f64 },
    MovePin { id: String, spot: Spot },
    CheckPop,
    /// The last play's late frames: the playhead to where it began (seconds of the project).
    GoTo(f64),
    /// A press on the window's title (where in the window, and how many clicks): the timeline moves it, or a
    /// double-click fills the screen and back.
    Grab { at: Point<Pixels>, clicks: usize },
    /// Hide, Dock (true) or Float (false), Set Offset…, and the window's menu (Window ▾, or a right-click on the picture).
    Hide,
    Dock(bool),
    Offset,
    Menu(Point<Pixels>),
}

/// A pointer held on the picture: a new pin being placed, or one of yours being moved.
#[derive(Clone, Debug)]
struct PinDrag {
    id: Option<String>,
    x0: f32,
    y0: f32,
    start: Spot,
    now: Spot,
    moved: bool,
}

/// Under this many pixels a press is a click, not a box.
const CLICK_PX: f32 = 4.0;

/// What to draw for a position: no GPUI types except the image, so tests run headless.
pub struct Look {
    pub image: Option<Arc<RenderImage>>,
    /// Frame index on screen and whether it's the one the clock asked for (false while the decoder catches up).
    pub index: i64,
    pub exact: bool,
    pub timecode: String,
    pub aspect: f32,
}

pub struct PictureModel {
    cache: FrameCache<Ready>,
    /// Where the picture's first frame sits on the project's timeline, seconds.
    pub offset: f64,
    /// This person's Offset for You, seconds: the picture they see is shown this much later (never moves an edit).
    pub shift: f64,
}

impl PictureModel {
    pub fn new(source: Box<dyn FrameSource>, offset_secs: f64) -> Self {
        // A second of frames at 24 fps, 6 decoded ahead; a 4K frame is 33 MB, so the app may lower the ring there.
        PictureModel { cache: FrameCache::with_map(source, 24, 6, ready), offset: offset_secs, shift: 0.0 }
    }
    pub fn info(&self) -> &Info {
        self.cache.info()
    }
    /// The project's clock in seconds (the app's `nativeState` position divided by the engine rate) to a look.
    pub fn at(&self, project_secs: f64, playing: bool) -> Look {
        let info = self.cache.info();
        let t = project_secs - self.offset - self.shift;
        let idx = info.index_at(t);
        match self.cache.want(t, playing) {
            Some(s) => Look { aspect: s.value.width as f32 / s.value.height as f32, image: Some(s.value.image.clone()), index: s.index, exact: s.exact, timecode: info.timecode(idx) },
            None => Look { image: None, index: idx, exact: false, timecode: info.timecode(idx), aspect: info.width as f32 / info.height.max(1) as f32 },
        }
    }
    pub fn error(&self) -> Option<String> {
        self.cache.error()
    }
    /// The frames decoded and kept (file indexes), for tests.
    pub fn cached(&self) -> Vec<i64> {
        self.cache.cached()
    }
}

pub struct PictureView {
    model: PictureModel,
    pos: f64,
    playing: bool,
    pins: Vec<Pin>,
    /// Pin is on: the next press on the picture places a pin.
    pinning: bool,
    drag: Option<PinDrag>,
    /// A placed pin waiting for its words, the frame it's on and that frame's project time.
    draft: Option<(Spot, i64, f64)>,
    field: Entity<TextField>,
    /// The frame's place in the window, from the last paint (pointer positions to parts of the frame).
    frame: Rc<Cell<Bounds<Pixels>>>,
    /// Whether the project has head pops, and what the last check found.
    has_pops: bool,
    pop: Option<PopCheck>,
    /// This person's picture settings (offset, overlay, window size), kept per computer.
    person: Person,
    /// The picture fills the editor (View › Full Screen Picture).
    full: bool,
    /// The play going on: where it began, the frames that came late so far and the last one counted.
    run: Option<(f64, i64, i64)>,
    /// The last play's late frames and where it began (seconds of the project), for the bar's line.
    pass: Option<(i64, f64)>,
    /// Frames the picture on screen is behind the clock (0 in sync), while playing.
    behind: i64,
    /// The project's picture timecode: the first frame's timecode (frames) and the project's rate, so the burn-in reads
    /// what the toolbar reads (01:00:00:00), not the file's own count (Leo 2026-12-05, D4 on the picture track page).
    stamp: Option<(f64, togeda_video::timecode::Rate)>,
    _subs: Vec<Subscription>,
}

/// The burn-in's words for frame `index` of the picture: the project's timecode when it has one, else the file's own.
pub fn burn_in(info: &Info, index: i64, stamp: Option<(f64, togeda_video::timecode::Rate)>) -> String {
    match stamp {
        Some((tc, rate)) => project::timecode::tc_at(tc, 0.0, rate, info.time_of(index)),
        None => info.timecode(index),
    }
}

use editor_core::picture_edit::Person;

/// Makes the view. The caller keeps the entity, puts it in its layout and feeds it the clock.
pub fn mount(cx: &mut App, source: Box<dyn FrameSource>, offset_secs: f64) -> Entity<PictureView> {
    cx.new(|cx| {
        let person = Person::load();
        let field = cx.new(|cx| TextField::new("Comment on this spot…", cx));
        let subs = vec![cx.subscribe(&field, |this: &mut PictureView, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(_) => this.send(cx),
            FieldEvent::Cancel => this.cancel_pin(cx),
            FieldEvent::Changed(_) => {}
        })];
        PictureView {
            model: { let mut m = PictureModel::new(source, offset_secs); m.shift = person.offset / m.info().fps.max(1.0); m },
            pos: offset_secs,
            playing: false,
            pins: Vec::new(),
            pinning: false,
            drag: None,
            draft: None,
            field,
            frame: Rc::new(Cell::new(Bounds::default())),
            has_pops: false,
            pop: None,
            person,
            full: false,
            run: None,
            pass: None,
            behind: 0,
            stamp: None,
            _subs: subs,
        }
    })
}

impl EventEmitter<PictureEvent> for PictureView {}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// A new pin from where the press began to where the pointer is: a point for a click, else the box between them.
pub fn new_spot(x0: f32, y0: f32, x: f32, y: f32, moved: bool) -> Spot {
    if !moved {
        return Spot { x: clamp01(x0), y: clamp01(y0), w: 0.0, h: 0.0 };
    }
    let (l, t) = (clamp01(x0.min(x)), clamp01(y0.min(y)));
    Spot { x: l, y: t, w: clamp01(x0.max(x)) - l, h: clamp01(y0.max(y)) - t }
}

/// A pin moved by (dx, dy) parts of the frame: its box stays inside the frame.
pub fn moved_spot(s: Spot, dx: f32, dy: f32) -> Spot {
    Spot { x: (s.x + dx).clamp(0.0, 1.0 - s.w), y: (s.y + dy).clamp(0.0, 1.0 - s.h), ..s }
}

impl PictureView {
    pub fn set_position(&mut self, project_secs: f64, playing: bool, cx: &mut Context<Self>) {
        if playing != self.playing {
            if playing { self.run = Some((project_secs, 0, -1)); }
            else if let Some((from, late, _)) = self.run.take() { self.pass = Some((late, from)); }
        }
        if project_secs != self.pos || playing != self.playing {
            self.pos = project_secs;
            self.playing = playing;
            cx.notify();
        }
    }
    pub fn set_pins(&mut self, pins: Vec<Pin>, cx: &mut Context<Self>) {
        if pins != self.pins {
            self.pins = pins;
            cx.notify();
        }
    }
    /// Where the picture was drawn on the last frame, in window points (scripts' `picture_frame`: a line over the
    /// picture showing or going must leave it where it was).
    pub fn frame_words(&self) -> String {
        let b = self.frame.get();
        format!("{:.1},{:.1} {:.1}x{:.1}", f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
    }
    /// The burn-in's words for the frame at the clock now (scripts' `burn_in`).
    pub fn burn_in_now(&self) -> String {
        let info = self.model.info();
        burn_in(info, info.index_at(self.pos - self.model.offset - self.model.shift), self.stamp)
    }
    /// The project's picture timecode for the burn-in (see `stamp`).
    pub fn set_stamp(&mut self, stamp: Option<(f64, togeda_video::timecode::Rate)>, cx: &mut Context<Self>) {
        if self.stamp != stamp { self.stamp = stamp; cx.notify(); }
    }
    pub fn set_has_pops(&mut self, has: bool, cx: &mut Context<Self>) {
        if has != self.has_pops {
            self.has_pops = has;
            if !has {
                self.pop = None;
            }
            cx.notify();
        }
    }
    /// What Check 2-Pop Sync found (the bar's line until the next check); `None` while a check runs.
    pub fn set_pop(&mut self, pop: Option<PopCheck>, cx: &mut Context<Self>) {
        self.pop = pop;
        cx.notify();
    }
    pub fn model(&self) -> &PictureModel {
        &self.model
    }
    pub fn person(&self) -> &Person { &self.person }
    /// Changes this person's settings, keeps them and shows them (Offset for You moves only the picture they see).
    pub fn set_person(&mut self, p: Person, cx: &mut Context<Self>) {
        self.model.shift = p.offset / self.model.info().fps.max(1.0);
        p.save();
        self.person = p;
        cx.notify();
    }
    /// Where the picture's first frame plays (seconds of the project): Spot Video moves it.
    pub fn set_at(&mut self, secs: f64, cx: &mut Context<Self>) { if (self.model.offset - secs).abs() > 1e-9 { self.model.offset = secs; cx.notify(); } }
    pub fn full(&self) -> bool { self.full }
    pub fn set_full(&mut self, on: bool, cx: &mut Context<Self>) { if self.full != on { self.full = on; cx.notify(); } }
    /// The play's late frames ended with the last stop: how many, and where it began (seconds of the project).
    pub fn last_pass(&self) -> Option<(i64, f64)> { self.pass }
    /// What the last Check 2-Pop Sync found.
    pub fn pop(&self) -> Option<&PopCheck> { self.pop.as_ref() }
    /// The window sits in the Detail View rather than floating over the timeline (this person's choice).
    pub fn docked(&self) -> bool { self.person.dock }
    /// While playing, how many frames the picture is behind (−) or ahead (+) of the sound; None when stopped.
    pub fn sync(&self) -> Option<i64> { self.playing.then_some(-self.behind) }
    /// The sync chip's words (Picture.tsx SyncChip).
    pub fn sync_words(&self) -> String {
        let t = self.pos - self.model.offset - self.model.shift;
        if t < 0.0 { return "Before the Picture".into(); }
        if t > self.model.info().duration { return "After the Picture".into(); }
        match self.sync() {
            Some(0) => "In Sync".into(),
            Some(n) => format!("Out of Sync by {} Frame{}", n.abs(), if n.abs() == 1 { "" } else { "s" }),
            None => "In Sync".into(),
        }
    }
    pub fn pinning(&self) -> bool {
        self.pinning
    }
    /// Pin on or off; off also drops a pin placed but not written yet.
    pub fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        self.pinning = !self.pinning;
        if !self.pinning {
            self.draft = None;
        }
        cx.notify();
    }
    fn cancel_pin(&mut self, cx: &mut Context<Self>) {
        self.pinning = false;
        self.draft = None;
        self.drag = None;
        self.field.update(cx, |f, cx| f.set_text("", cx));
        cx.notify();
    }
    fn send(&mut self, cx: &mut Context<Self>) {
        let body = self.field.read(cx).text().trim().to_string();
        let Some((spot, _, secs)) = self.draft else { return };
        if body.is_empty() {
            return;
        }
        cx.emit(PictureEvent::AddPin { spot, body, secs });
        self.cancel_pin(cx);
    }
    /// A window position to parts of the frame.
    fn parts(&self, p: Point<Pixels>) -> (f32, f32) {
        let b = self.frame.get();
        let (w, h) = (f32::from(b.size.width).max(1.0), f32::from(b.size.height).max(1.0));
        ((f32::from(p.x) - f32::from(b.origin.x)) / w, (f32::from(p.y) - f32::from(b.origin.y)) / h)
    }
    /// Your own pin whose head is under the pointer, on the frame showing.
    fn own_pin_at(&self, x: f32, y: f32, index: i64) -> Option<&Pin> {
        let b = self.frame.get();
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let r = f32::from(theme::sp(2.5));
        self.pins.iter().rev().filter(|p| p.mine && p.frame == index).find(|p| ((p.spot.x - x) * w).hypot((p.spot.y - y) * h) <= r)
    }
    fn mouse_down(&mut self, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.parts(ev.position);
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return;
        }
        if self.pinning && self.draft.is_none() {
            let s = new_spot(x, y, x, y, false);
            self.drag = Some(PinDrag { id: None, x0: x, y0: y, start: s, now: s, moved: false });
        } else if !self.playing {
            let index = self.model.at(self.pos, false).index;
            if let Some(p) = self.own_pin_at(x, y, index) {
                self.drag = Some(PinDrag { id: Some(p.id.clone()), x0: x, y0: y, start: p.spot, now: p.spot, moved: false });
            }
        }
        if self.drag.is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }
    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.parts(ev.position);
        let b = self.frame.get();
        let Some(g) = self.drag.as_mut() else { return };
        let (dx, dy) = (x - g.x0, y - g.y0);
        g.moved = g.moved || (dx * f32::from(b.size.width)).abs() > CLICK_PX || (dy * f32::from(b.size.height)).abs() > CLICK_PX;
        g.now = if g.id.is_none() { new_spot(g.x0, g.y0, x, y, g.moved) } else { moved_spot(g.start, dx, dy) };
        cx.notify();
    }
    fn mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.drag.take() else { return };
        match g.id {
            None => {
                // The frame on screen, which lags the clock while the decoder catches up: the middle of it, so rounding
                // to a tick never lands on the frame before.
                let look = self.model.at(self.pos, false);
                let secs = self.model.offset + self.model.info().time_of(look.index) + 0.5 / self.model.info().fps.max(1.0);
                self.draft = Some((g.now, look.index, secs));
                window.focus(&self.field.read(cx).focus_handle(cx), cx);
            }
            Some(id) if g.moved => cx.emit(PictureEvent::MovePin { id, spot: g.now }),
            Some(_) => {}
        }
        cx.notify();
    }
}

/// One pin on the frame: its box (when it has one) and its numbered head at the top left corner.
fn pin_element(id: SharedString, n: Option<usize>, s: Spot, lit: bool, dot: bool) -> gpui::AnyElement {
    let head_d = if dot { theme::sp(2.) } else { theme::sp(5.) };
    let mut el = div().absolute().left(relative(s.x)).top(relative(s.y)).w(relative(s.w)).h(relative(s.h));
    if (s.w > 0.0 || s.h > 0.0) && !dot {
        el = el.child(div().absolute().size_full().border_1().border_color(theme::c(if lit { theme::ACCENT } else { theme::WHITE }))); // ds-ok: a box drawn over the picture
    }
    let half = head_d * -0.5;
    let mut head = div()
        .id(id)
        .absolute()
        .left(half)
        .top(half)
        .size(head_d)
        .rounded(theme::round(f32::from(head_d)))
        .flex()
        .items_center()
        .justify_center()
        .bg(theme::c(if lit { theme::ACCENT } else { theme::FG }))
        .text_color(theme::c(if lit { theme::ON_ACCENT } else { theme::LABEL }))
        .text_size(px(theme::T_XS))
        .font_weight(FontWeight::NORMAL)
        .border_1()
        .border_color(theme::c(theme::LINE_DARK));
    if let Some(n) = n.filter(|_| !dot) {
        head = head.child(SharedString::from(n.to_string()));
    }
    el.child(head).into_any_element()
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.model.at(self.pos, self.playing);
        // A frame the decoder hadn't ready while playing is one the person saw late (counted once per frame).
        if let (Some((_, late, last)), false) = (self.run.as_mut(), look.exact)
            && *last != look.index
        {
            *last = look.index;
            *late += 1;
        }
        self.behind = if self.playing && !look.exact { (self.model.info().index_at(self.pos - self.model.offset - self.model.shift) - look.index).max(0) } else { 0 };
        if !look.exact && look.image.is_some() || look.image.is_none() && self.model.error().is_none() {
            window.request_animation_frame(); // the decoder is still on its way: look again next frame
        }
        let tc: SharedString = burn_in(self.model.info(), look.index, self.stamp).into();
        let bounds = self.frame.clone();
        let mut frame = div()
            .id("picture-frame")
            .relative()
            .h_full()
            .max_w_full()
            .aspect_ratio(look.aspect)
            .bg(theme::c(theme::EDGE))
            .when(self.pinning && self.draft.is_none(), |d| d.cursor_crosshair())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().size_full());
        if let Some(image) = look.image {
            frame = frame.child(img(image).size_full().object_fit(ObjectFit::Contain));
        }
        // Pins on this frame; while playing just a dot. The one you're moving shows where it goes.
        let dot = self.playing;
        for p in self.pins.iter().filter(|p| p.frame == look.index) {
            let moving = self.drag.as_ref().filter(|g| g.id.as_deref() == Some(p.id.as_str()));
            let s = moving.map_or(p.spot, |g| g.now);
            frame = frame.child(pin_element(p.id.clone().into(), Some(p.n), s, moving.is_some(), dot));
        }
        let new_n = self.pins.iter().map(|p| p.n).max().unwrap_or(0) + 1;
        if let Some(g) = self.drag.as_ref().filter(|g| g.id.is_none()) {
            frame = frame.child(pin_element("pin-new".into(), Some(new_n), g.now, true, false));
        } else if let Some((s, _, _)) = self.draft.filter(|d| d.1 == look.index) {
            frame = frame.child(pin_element("pin-new".into(), Some(new_n), s, true, false));
        }
        // This person's timecode overlay (video.ts Overlay): on or off, top or bottom, the type's size as a share of the
        // picture's height, and the box behind it.
        let ov = self.person.overlay.clone();
        if ov.on {
            let h = f32::from(self.frame.get().size.height);
            let size = if h > 40.0 { (h * ov.size.pct() / 100.0).max(theme::T_XS) } else { theme::T_BASE };
            let mut badge = div().absolute().left(theme::sp(2.)).px(theme::sp(1.5)).py(theme::sp(0.5)).rounded(px(theme::R2))
                .bg(theme::ca(theme::EDGE, (ov.box_pct / 100.0) as f32)).text_color(theme::c(theme::WHITE)).text_size(px(size)).font_weight(FontWeight::NORMAL).child(tc); // ds-ok: the timecode box over the picture, a fill
            badge = if ov.top { badge.top(theme::sp(2.)) } else { badge.bottom(theme::sp(2.)) };
            frame = frame.child(badge);
        }
        if let Some(e) = self.model.error() {
            frame = frame.child(div().absolute().top(theme::sp(2.)).left(theme::sp(2.)).text_color(theme::c(theme::WARNING)).text_size(px(theme::T_XS)).child(SharedString::from(e)));
        }

        // The title bar, a kit panel title row (Leo 2026-12-05, D3 on the picture track page): Picture and the sync chip,
        // which drag the window, then Pin, Dock or Float, Window ▾ and Hide as Tools. Set Offset… is in the Window menu
        // and the picture's Track View (Timing). It wraps to two lines when narrow.
        let me = cx.entity();
        let docked = self.person.dock;
        let outside = { let t = self.pos - self.model.offset - self.model.shift; t < 0.0 || t > self.model.info().duration };
        let (dot, chip_words) = match self.sync() {
            _ if outside => (theme::FG_3, self.sync_words()),
            Some(0) | None if !self.playing => (theme::FG_3, self.sync_words()),
            Some(0) => (theme::LEVEL, self.sync_words()),
            _ => (theme::WARNING, self.sync_words()),
        };
        // A slot as wide as its longest words ("Out of Sync by 9999 Frames"), so a change of words never moves the
        // bar's Tools or wraps it (pin "be sure out of sync message wont jump"); the dot says how it is. The words are
        // never cut (Leo 2026-12-08, "Out of Sync by 71 Fra…"): past four digits the chip grows instead.
        let chip = div().flex().flex_none().items_center().gap(px(theme::SPACE_TIGHT)).min_w(px(theme::P_SYNC_CHIP)).h(px(theme::H_CTL_XS)).px(px(theme::SPACE_TIGHT)).rounded(px(theme::R1))
            .bg(theme::c(theme::FILL_3_SOLID)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2))
            .child(div().flex_none().size(theme::sp(2.)).rounded(theme::round(8.0)).bg(theme::c(dot)))
            .child(div().flex_none().whitespace_nowrap().child(SharedString::from(chip_words)));
        let grab = div().id("picture-title").flex().flex_1().min_w(theme::sp(30.)).items_center().gap(px(theme::SPACE_GAP)).h(px(theme::H_CTL)).cursor_grab()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, ev: &MouseDownEvent, _, cx| { cx.stop_propagation(); cx.emit(PictureEvent::Grab { at: ev.position, clicks: ev.click_count }); }))
            .child(div().text_color(theme::c(theme::FG)).child("Picture"))
            .child(chip);
        let ev = |e: PictureEvent| { let me = me.clone(); move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| me.update(cx, |_, cx| cx.emit(e.clone())) };
        let mut bar = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(theme::SPACE_TIGHT))
            .min_h(px(theme::H_CTL))
            .px(px(theme::INSET_PANEL))
            .bg(theme::c(if docked { theme::FILL_2_SOLID } else { theme::FLOAT }))
            .text_size(px(theme::T_XS))
            .child(grab);
        bar = bar.child(Tool::new("picture-pin", "Pin").on(self.pinning).info("Pin: click a spot on the picture to comment on it").on_click({
            let me = me.clone();
            move |_, _, cx| me.update(cx, |v, cx| v.toggle_pin(cx))
        }));
        bar = bar.child(Tool::new("picture-dock", if docked { "Float" } else { "Dock" })
            .info(if docked { "Float: the picture in its own window" } else { "Dock: the picture in the Detail View" }).on_click(ev(PictureEvent::Dock(!docked))));
        bar = bar.child(Tool::new("picture-window-menu", "Window ▾").info("The picture's sizes, Full Screen, overlay, Keep on Top, Set Offset…").on_click({
            let me = me.clone();
            move |e: &gpui::ClickEvent, _, cx| { let at = e.position(); me.update(cx, |_, cx| cx.emit(PictureEvent::Menu(at))) }
        }));
        if !docked { bar = bar.child(Tool::new("picture-hide", "Hide").info("Hide the picture window").on_click(ev(PictureEvent::Hide))); }
        let bar = div().flex().flex_col().flex_none().child(bar).child(crate::kit::line::across());
        // The line under the bar while placing a pin, and the 2-pop check's (a click checks again).
        // Lines over the picture at fixed spots, one line each, cut with "…" (Leo 2026-12-05, pin on the picture track
        // page: "be sure out of sync message wont jump"): showing, hiding or changing one never moves the bar, the
        // picture or anything else. At the top: placing a pin's hint, else a failing 2-pop check (a click checks again).
        // At the foot: the last play's late frames (a click goes where they began).
        let over = |id: &'static str, top: bool| {
            let d = div().id(id).absolute().left(theme::sp(2.)).right(theme::sp(2.)).flex().justify_center();
            if top { d.top(theme::sp(2.)) } else { d.bottom(theme::sp(2.)) }
        };
        let line = |color| div().min_w_0().px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(theme::ON_PICTURE)).text_color(theme::c(color))
            .text_size(px(theme::T_XS)).whitespace_nowrap().overflow_hidden().text_ellipsis();
        if self.pinning && self.draft.is_none() {
            frame = frame.child(over("picture-hint", true).child(line(theme::ON_ACCENT).child("Click a spot on the picture or drag over a box.")));
        } else if let Some(p) = self.pop.as_ref().filter(|p| self.has_pops && !p.ok) {
            frame = frame.child(over("picture-pop", true).child(line(theme::WARNING).cursor_pointer().child(SharedString::from(p.text.clone())))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(PictureEvent::CheckPop))));
        }
        if let Some((late, from)) = self.pass.filter(|p| p.0 > 0 && !self.playing) {
            let info = self.model.info();
            let at = burn_in(info, info.index_at((from - self.model.offset - self.model.shift).max(0.0)), self.stamp);
            frame = frame.child(over("picture-late", false)
                .child(line(theme::WARNING).cursor_pointer().child(SharedString::from(format!("{late} frame{} came late in the last play, from {at}", if late == 1 { "" } else { "s" }))))
                .on_click(cx.listener(|this, _, _, cx| if let Some((_, from)) = this.pass { cx.emit(PictureEvent::GoTo(from)); })));
        }
        let frame = frame.on_mouse_down(MouseButton::Right, cx.listener(|_, ev: &MouseDownEvent, _, cx| { cx.stop_propagation(); cx.emit(PictureEvent::Menu(ev.position)); }));
        let draft_bar = self.draft.is_some().then(|| {
            let (send, cancel) = (me.clone(), me.clone());
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(theme::sp(2.))
                .p(theme::sp(2.))
                .bg(theme::c(theme::FILL_2))
                .border_t_1()
                .border_color(crate::kit::line::edge_color())
                .child(div().flex_1().child(self.field.clone()))
                .child(Push::new("pin-send", "Comment").small().tone(Tone::Main).on_click(move |_, _, cx| send.update(cx, |v, cx| v.send(cx))))
                .child(Push::new("pin-cancel", "Cancel").small().on_click(move |_, _, cx| cancel.update(cx, |v, cx| v.cancel_pin(cx))))
        });
        div()
            .id("picture-view")
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .child(bar)
            .child(div().flex().flex_1().min_h_0().items_center().justify_center().bg(theme::c(theme::EDGE)).child(frame))
            .children(draft_bar)
    }
}
