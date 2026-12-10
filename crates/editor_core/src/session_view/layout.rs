//! Where everything in the Session View sits (sizes from web/src/arrange/ui/Session.tsx (deleted with the web editor)): tracks are columns, scenes
//! rows; the returns and the Main column (scene names over Main's strip) keep to the right edge as in Live, the track
//! columns scroll under them; the column heads stick to the top and the mixer to the bottom. Each column has its own
//! width (dragged at its edge, kept per person), its slots and strip follow it, and the strips touch. One list of
//! rectangles, in paint order, is both what the painter draws and what a click hits, so the two never disagree. Only
//! what is in view is laid out (a 100-track set lays out ~100 items, not 3,000).

pub const COL: f32 = 80.0; // a column's standard width, its slots and its strip (Leo 2026-12-04, "much slimmer", "30-40%": was 124)
pub const MAIN: f32 = 80.0; // the scenes column and Main's strip (Leo 2026-12-04, "smaller main": was 124)
pub const COL_MIN: f32 = 64.0; // the narrowest a column drags to: a strip's fader and value boxes still fit
pub const COL_MAX: f32 = 240.0;
/// The space between the tracks, the returns and Main: three groups, not one row of strips.
pub const SEP: f32 = 0.0; // the groups meet: no page between them (Leo 2026-12-04, pins 105-107 "no gaps")
pub const BOX_IN: f32 = 0.0; // a group's panel reaches this far round its columns (none: one panel, pins 105-107)
pub const GAP: f32 = 1.0; // between slots and between rows: a 1 px grid (Leo 2026-12-02, S5c on the lab); strips touch
pub const PAD: f32 = 0.0; // the grid's left and right padding: none, it meets the browser and the window's edge (pin 106)
pub const ADD_RETURN: f32 = 56.0; // "+ return", a small pill on the head row just left of the returns (Leo 2026-12-04, pin 69)
pub const ADD_TRACK: f32 = 52.0; // "+ track", a small pill on the head row after the last track (pin 69)
pub const PILL_H: f32 = 16.0; // the head row's small pills, as the strips' In and Out
pub const SLOT_H: f32 = 16.0; // a slot is a thin bar with its name (S5c), as tall as the In/Out pills (Leo 2026-12-04, pin 66: was 18)
pub const HEAD_H: f32 = 24.0; // the heads' row: 2 above, 20 tall, 2 below
pub const HEAD_BOX: f32 = 20.0; // a compact head: the name over a thin line in the track's color
pub const STOP_BOX: f32 = SLOT_H; // the Stop row is the last row of each column's slots box (Leo 2026-12-04, pin 72: "wrap it, without word")
pub const STOP_H: f32 = SLOT_H + GAP; // the Stop row: its hairline, then a slot tall
pub const ARR_W: f32 = 14.0; // the Stop row's arrangement button at its right (Live's: the track back to the timeline)
pub const EDGE: f32 = crate::hit::HIT; // the invisible zone (`hit` 16 pt, Leo 2026-12-04) over an edge that drags it (the mixer's top, a column's side)
pub const MIXER_MIN: f32 = 84.0;
pub const MIXER_DEFAULT: f32 = 224.0; // a full strip, two rows of sends and a short fader (Leo 2026-12-04, "can be much smaller": was 300; 212 before the boxes went back to 16)
pub const COMPACT_BELOW: f32 = 198.0; // under this a full strip's parts don't fit (`strip_full_h` and the bottom pad)
pub const STRIP_PAD_TOP: f32 = 0.0; // the strips meet the Stop row: the mixer's top edge drags (Leo 2026-12-04, no grip line)
pub const STRIP_PAD_BOTTOM: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
    pub fn contains(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h }
    pub fn inset(&self, l: f32, t: f32, r: f32, b: f32) -> R { R::new(self.x + l, self.y + t, (self.w - l - r).max(0.0), (self.h - t - b).max(0.0)) }
}

/// What a column is, and how wide (`COL` unless the person dragged it).
#[derive(Clone, Debug, PartialEq)]
pub struct Col { pub id: String, pub ret: bool, pub holds_clips: bool, pub w: f32 }

/// A column's width as kept: clamped to what a strip needs.
pub fn clamp_w(w: f32) -> f32 { w.clamp(COL_MIN, COL_MAX) }

/// What a rectangle is (and what a click there does).
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Head(usize),
    AddReturn,
    /// "+ track": a new audio track after the last one.
    AddTrack,
    /// A column's slots wrapped in one box (Leo 2026-12-04, pin 67: "connected, wrapped"), behind them: hairlines part
    /// the slots. Drawn only (a click between slots does nothing).
    Stack(Option<usize>),
    MainHead,
    /// A slot: column, scene row (None: the Add Scene row).
    Slot(usize, Option<usize>),
    /// A slot with nothing to hold (a return's or a group's column).
    Blank(usize),
    Scene(usize),
    AddScene,
    /// A column's Stop row with no Stop (a return, a group): the slots box's last row, empty.
    StopRow(usize),
    /// The empty slots drawn down to the mixer.
    Fill(usize),
    /// The same empty grid drawn under a column that holds no clips (a return, a group) and under Add Scene: drawn
    /// only, a click there does nothing.
    Rest,
    Stop(usize),
    StopAll,
    /// The mixer's top edge (nothing painted): drags its height.
    Grip,
    /// A column's sizing edge (None: Main's): a track's right edge, a return's or Main's left edge (they keep to the
    /// right, so they grow to the left). Nothing painted.
    Width(Option<usize>),
    /// A strip: column (None: Main), compact.
    Strip(Option<usize>, bool),
    /// A group's panel behind its columns, from the heads down to the strips' foot (Leo 2026-12-04, "do them each own
    /// placeholders"): the tracks, the returns, Main with the scenes. Drawn first; a click on it does nothing.
    Panel,
    /// The page between the tracks' box and the fixed one, filled with the empty slot grid from the first scene down
    /// (Leo 2026-12-04, pin 84: "fill space with white grid as well maybe"), and its foot from the Stop row down to the
    /// strips' foot (pin 92). Drawn only.
    Spare,
    SpareStop,
}

/// Which part of the view a rectangle scrolls with, so the painter can clip it. `Main` and `MainMixer` are the fixed
/// block at the right (the returns and the Main column); `Free` is never clipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region { Heads, Grid, Main, MainHead, Mixer, MainMixer, Free }

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub r: R, pub hit: Hit, pub region: Region }

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub items: Vec<Item>,
    /// The regions' clip rectangles.
    pub heads: Option<R>, pub grid: Option<R>, pub main: Option<R>,
    /// The tracks' strips and Stop buttons (they scroll under the returns and the Main column, so they stop at their
    /// edge), and the whole band (the returns' and Main's strips, Stop All Clips).
    pub mixer: Option<R>, pub mixer_all: Option<R>,
    pub mixer_h: f32,
    pub compact: bool,
    /// How far the content scrolls (max x, max y).
    pub max_scroll: (f32, f32),
}
impl Layout {
    pub fn region(&self, g: Region) -> Option<R> {
        match g { Region::Heads | Region::MainHead => self.heads, Region::Grid => self.grid, Region::Main => self.main, Region::Mixer => self.mixer, Region::MainMixer => self.mixer_all, Region::Free => None }
    }
    /// The topmost item under a point (the last painted wins), within its region.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Item> {
        self.items.iter().rev().find(|it| it.r.contains(x, y) && self.region(it.region).is_none_or(|g| g.contains(x, y) || matches!(it.region, Region::MainHead)))
    }
}

pub struct Input<'a> {
    pub w: f32, pub h: f32,
    pub cols: &'a [Col],
    pub scenes: usize,
    pub add_return: bool,
    pub scroll: (f32, f32),
    pub mixer_h: f32,
    /// The Main column's width (the scenes and Main's strip).
    pub main_w: f32,
}

/// The mixer's height on a window this tall: it gives way so two rows of slots always show (test rerun U4).
pub fn mixer_height(h: f32, wanted: f32, _scenes: usize) -> f32 {
    MIXER_MIN.max(wanted.min(mixer_max(h)))
}
/// The tallest the mixer drags to on a window this tall: two rows of slots stay (Leo 2026-12-04, "on top of stop so i can
/// resize mixer").
pub fn mixer_max(h: f32) -> f32 { h - HEAD_H - 2.0 * (SLOT_H + GAP) - STOP_H }

pub fn layout(i: &Input) -> Layout {
    let mut out = Layout { mixer_h: mixer_height(i.h, i.mixer_h, i.scenes), ..Default::default() };
    out.compact = out.mixer_h < COMPACT_BELOW;
    let main_w = i.main_w;
    let main_x = i.w - PAD - main_w; // the Main column's left edge (its cells start here)
    // The returns, left to right, just left of Main (Live): fixed, with the Main column.
    let rets: Vec<usize> = (0..i.cols.len()).filter(|c| i.cols[*c].ret).collect();
    let tracks: Vec<usize> = (0..i.cols.len()).filter(|c| !i.cols[*c].ret).collect();
    // The returns touch Main and the scenes, one box (Leo 2026-12-04, pin 85: "do not separate them with main, glue it");
    // the tracks stand apart from them by SEP.
    let fixed_x = main_x - rets.iter().map(|c| i.cols[*c].w).sum::<f32>();
    let mut ret_x = std::collections::HashMap::new();
    { let mut x = fixed_x; for c in &rets { ret_x.insert(*c, x); x += i.cols[*c].w; } }
    let left_w = (fixed_x - SEP).max(0.0); // what the track columns scroll inside
    let bottom_h = STOP_H + out.mixer_h;
    let grid_top = HEAD_H;
    let grid_h = (i.h - grid_top - bottom_h).max(0.0);
    // Each track column's left edge in the content, before scrolling.
    let mut track_x = std::collections::HashMap::new();
    let mut cx = PAD;
    for c in &tracks { track_x.insert(*c, cx); cx += i.cols[*c].w; }
    let tracks_end = cx;
    let add_x = cx + SEP; // "+ track" stands outside the tracks' panel
    let content_w = add_x + ADD_TRACK + SEP;
    // "+ return" stands just left of the returns (or of Main with none), SEP from them, outside their panel; the track
    // heads scroll under it.
    let ret_add_x = fixed_x - SEP - ADD_RETURN;
    let rows = i.scenes as f32 + 1.0; // the scenes and the Add Scene row
    let content_h = rows * (SLOT_H + GAP);
    out.max_scroll = ((content_w - left_w).max(0.0), (content_h - grid_h).max(0.0));
    let (sx, sy) = (i.scroll.0.clamp(0.0, out.max_scroll.0), i.scroll.1.clamp(0.0, out.max_scroll.1));

    let heads_w = if i.add_return { left_w.min(ret_add_x - (SEP - 2.0 * BOX_IN)) } else { left_w };
    out.heads = Some(R::new(0.0, 0.0, heads_w.max(0.0), HEAD_H));
    out.grid = Some(R::new(0.0, grid_top, left_w, grid_h));
    out.main = Some(R::new(left_w, grid_top, (i.w - left_w).max(0.0), grid_h));
    out.mixer = Some(R::new(0.0, i.h - bottom_h, left_w, bottom_h));
    out.mixer_all = Some(R::new(0.0, i.h - bottom_h, i.w, bottom_h));

    // A column's left edge on screen, and whether it is the fixed block's.
    let col_x = |c: usize| match ret_x.get(&c) { Some(x) => *x, None => track_x[&c] - sx };
    let fixed = |c: usize| i.cols[c].ret;
    let visible = |c: usize, x: f32, w: f32| fixed(c) || (x + w >= 0.0 && x <= left_w);
    let row_y = |r: usize| grid_top + r as f32 * (SLOT_H + GAP) - sy;
    let row_on = |y: f32, h: f32| y + h >= grid_top && y <= grid_top + grid_h;
    let push = |out: &mut Layout, r: R, hit: Hit, region: Region| out.items.push(Item { r, hit, region });
    let reg = |c: usize, scroll: Region, still: Region| if fixed(c) { still } else { scroll };

    // The groups' panels, behind everything: tracks (cut where they scroll under the returns), returns, Main.
    // Down to the view's foot: no band of page under the strips (Leo 2026-12-04, pin 117: "what is this gap at bottom").
    let foot = i.h;
    // One panel under all of them, edge to edge (Leo 2026-12-04, pins 105-107: "no white gaps").
    push(&mut out, R::new(0.0, 0.0, i.w, foot), Hit::Panel, Region::Free);
    // The spare room between the boxes: the empty slot grid, SEP − BOX_IN of page from each box.
    let (spare_x, spare_w) = { let x0 = (tracks_end - sx + SEP).max(0.0); (x0, left_w - x0) };
    let spare = spare_w >= SLOT_H;

    // Heads: one grid gap apart, as the slots under them.
    for (c, col) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if visible(c, x, col.w) { push(&mut out, R::new(x, 2.0, col.w - GAP, HEAD_BOX), Hit::Head(c), reg(c, Region::Heads, Region::MainHead)); }
    }
    if i.add_return {
        if ret_add_x >= 0.0 { push(&mut out, R::new(ret_add_x, 2.0, ADD_RETURN - GAP, HEAD_BOX), Hit::AddReturn, Region::MainHead); }
    }
    {
        let x = add_x - sx;
        if x + ADD_TRACK >= 0.0 && x <= heads_w { push(&mut out, R::new(x, 2.0, ADD_TRACK - GAP, HEAD_BOX), Hit::AddTrack, Region::Heads); }
    }
    push(&mut out, R::new(main_x, 2.0, main_w, HEAD_BOX), Hit::MainHead, Region::MainHead);

    // Each column's slots in one box, from the first scene down to the mixer (behind the slots).
    let stack_y = row_y(0);
    let stack_h = (grid_top + grid_h - stack_y).max(0.0);
    for (c, col) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if visible(c, x, col.w) { push(&mut out, R::new(x, stack_y, col.w - GAP, stack_h), Hit::Stack(Some(c)), reg(c, Region::Grid, Region::Main)); }
    }
    push(&mut out, R::new(main_x, stack_y, main_w, stack_h), Hit::Stack(None), Region::Main);
    if spare { push(&mut out, R::new(spare_x, stack_y, spare_w, stack_h), Hit::Spare, Region::Grid); }

    // Slots, scenes, the Add Scene row, and the fill below it.
    for r in 0..=i.scenes {
        let y = row_y(r);
        if !row_on(y, SLOT_H) { continue; }
        let scene = (r < i.scenes).then_some(r);
        for (c, col) in i.cols.iter().enumerate() {
            let x = col_x(c);
            if !visible(c, x, col.w) { continue; }
            let hit = if col.holds_clips { Hit::Slot(c, scene) } else { Hit::Blank(c) };
            push(&mut out, R::new(x, y, col.w - GAP, SLOT_H), hit, reg(c, Region::Grid, Region::Main));
        }
        push(&mut out, R::new(main_x, y, main_w, SLOT_H), scene.map_or(Hit::AddScene, Hit::Scene), Region::Main);
    }
    if i.scenes > 0 {
        let y = row_y(i.scenes + 1);
        let fh = grid_top + grid_h - y;
        if fh > 0.0 {
            for (c, col) in i.cols.iter().enumerate() {
                let x = col_x(c);
                if !visible(c, x, col.w) { continue; }
                let hit = if col.holds_clips { Hit::Fill(c) } else { Hit::Rest };
                push(&mut out, R::new(x, y, col.w - GAP, fh), hit, reg(c, Region::Grid, Region::Main));
            }
            // Under Add Scene the Scenes column keeps the grid too (Leo 2026-12-04, "fill it like in tracks").
            push(&mut out, R::new(main_x, y, main_w, fh), Hit::Rest, Region::Main);
        }
    }

    // The Stop row: each slots box's last row (its hairline above it), fixed over the mixer; then the strips (touching),
    // then the invisible edges that drag.
    let mut y = i.h - bottom_h;
    let stop_top = y;
    for (c, col) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if !visible(c, x, col.w) { continue; }
        let hit = if col.holds_clips && !col.ret { Hit::Stop(c) } else { Hit::StopRow(c) };
        push(&mut out, R::new(x, y, col.w - GAP, STOP_H), hit, reg(c, Region::Mixer, Region::MainMixer));
    }
    push(&mut out, R::new(main_x, y, main_w, STOP_H), Hit::StopAll, Region::MainMixer);
    // ...and on down through the mixer to the strips' foot: one box, as the tracks' (Leo 2026-12-04, pin 92: "fill
    // emptiness as well").
    if spare { push(&mut out, R::new(spare_x, y, spare_w, i.h - STRIP_PAD_BOTTOM - y), Hit::SpareStop, Region::Mixer); }
    y += STOP_H;
    let top = y;
    let sh = out.mixer_h - STRIP_PAD_TOP - STRIP_PAD_BOTTOM;
    let compact = out.compact;
    for (c, col) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if visible(c, x, col.w) { push(&mut out, R::new(x, y + STRIP_PAD_TOP, col.w, sh), Hit::Strip(Some(c), compact), reg(c, Region::Mixer, Region::MainMixer)); }
    }
    push(&mut out, R::new(main_x, y + STRIP_PAD_TOP, main_w, sh), Hit::Strip(None, compact), Region::MainMixer);
    // A column's edge sizes it, on its head and its strip: a track's right edge, a return's and Main's left edge.
    let half = EDGE / 2.0;
    for (c, col) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if !visible(c, x, col.w) { continue; }
        let ex = if fixed(c) { x } else { x + col.w };
        for (ey, eh) in [(0.0, HEAD_H), (top, sh + STRIP_PAD_TOP)] {
            push(&mut out, R::new(ex - half, ey, EDGE, eh), Hit::Width(Some(c)), reg(c, if ey == 0.0 { Region::Heads } else { Region::Mixer }, Region::Free));
        }
    }
    for (ey, eh) in [(0.0, HEAD_H), (top, sh + STRIP_PAD_TOP)] { push(&mut out, R::new(main_x - half, ey, EDGE, eh), Hit::Width(None), Region::Free); }
    // The edge over the Stop row drags the mixer's height (Leo 2026-12-04, "on top of stop so i can resize mixer"); no line.
    push(&mut out, R::new(0.0, stop_top - half, i.w, EDGE), Hit::Grip, Region::Free);
    out
}

// ---------- inside a strip ----------

/// A strip's parts, laid out from its rectangle (Live-style tall strip, or the compact boxes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Input, Output,
    /// Send knob and its pre-fader letter, by return index.
    Send(usize), SendPre(usize),
    Peak, Volume, Pan, Activator, Solo, Fader,
    /// Record Enable's dot under S (audio tracks only), and Main's Mono and Bypass in the place of the Input and Output.
    Arm, Mono, Bypass,
    /// The Main strip's name in place of the activator and S.
    Name,
    /// The sends box around the knobs (the wheel scrolls it when it holds more rows than it shows).
    Sends,
    /// A MIDI track with no instrument (Live): in the meter's place, the notes it plays, by velocity (0-127 scale).
    Notes,
    /// Its MIDI channel, under Out (Live's MIDI To channel).
    Channel,
    /// Its last note played, name over velocity, where a track has its peak and volume.
    LastNote,
    /// Main's Solo/Cue switch in the S row (Leo 2026-12-04, G1 of the cue options; Live's), and its Cue volume knob
    /// with the Cue meter where a track's pan sits.
    CueSwitch, CueVol,
}

/// A strip's rows (Leo 2026-12-04, "unaligned and still big", "can be much smaller", "too big … especially font sizes
/// and containers", Live's mixer): every box 14 tall (the app's ctl-xs), 2 apart, on one grid from the strip's top for every column (a return or Main leaves a track's rows empty, never shifts
/// the next ones), the buttons from its bottom.
pub const ROW: f32 = 16.0; // ctl-sm: back from 14 (Leo 2026-12-04, "too small" in Togeda Edge)
pub const ROW_GAP: f32 = 2.0;
pub const IO_ROW: f32 = 16.0; // In, Out and Ch as the toolbar's small selects (ctl-sm); 12 (board pin 130) read too small in Togeda Edge (Leo 2026-12-04)
pub const IO_H: f32 = 2.0 * IO_ROW + ROW_GAP; // Input and Output, one above the other
pub const KNOB: f32 = 16.0; // a send's or the pan's knob
pub const SEND_ROW: f32 = KNOB + 8.0; // a row of send knobs and their pre-fader letters
pub const SENDS_PER_ROW: usize = 4; // knobs in a row of the sends box: four returns in one row (Leo 2026-12-04, pin 116)
const FADER_ROOM: f32 = 120.0; // the fader a taller mixer keeps before the sends box grows past two rows
const IN: f32 = 4.0; // a strip's inset at the top, the sides and between its groups

/// What a strip shows, for `strip_parts`. `sends`: this strip's knobs (a track's: one per return; 0 for a return, a VCA,
/// Main); `returns`: the song's returns, which size the sends box on every strip so the rows below line up; `scroll`:
/// the sends box's first row (one for every strip, scrolled with the wheel when it holds more rows than it shows);
/// `notes`: a MIDI track with no instrument, which plays no sound (Live; Leo 2026-12-04, pin 68, option 1): no fader,
/// pan or sends, a note meter in the meter's place; its buttons keep their rows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// `out`: a return's Output alone, where a track has Input (Live's Audio To on a return; Leo 2026-12-04, pin 121).
pub struct Spec { pub compact: bool, pub track: bool, pub io: bool, pub out: bool, pub sends: usize, pub returns: usize, pub pan: bool, pub arm: bool, pub scroll: usize, pub notes: bool }

/// Rows of send knobs `returns` returns need.
pub fn send_rows(returns: usize) -> usize { returns.div_ceil(SENDS_PER_ROW) }
/// The sends box's rows on a strip `h` tall (Leo 2026-12-04, pin 62 follow-up, "like live does its own box"): two rows,
/// fewer when the strip is short, more when the mixer is dragged taller; past that it scrolls.
pub fn sends_shown(h: f32, returns: usize) -> usize {
    let n = send_rows(returns);
    if n == 0 { return 0; }
    let base = strip_full_h(0);
    let fit = ((h - base - IN) / SEND_ROW).floor().max(1.0) as usize;
    let cap = 2 + ((h - base - IN - 2.0 * SEND_ROW - FADER_ROOM) / SEND_ROW).floor().max(0.0) as usize;
    n.min(fit).min(cap).max(1)
}
/// How far the sends box scrolls (rows) on a strip `h` tall.
pub fn sends_max_scroll(h: f32, returns: usize) -> usize { send_rows(returns).saturating_sub(sends_shown(h, returns)) }

/// The parts of a strip `r` (Live-style tall strip, or the compact boxes).
pub fn strip_parts(r: R, sp: &Spec) -> Vec<(R, Part)> {
    let Spec { compact, track, io, out: ret_out, sends, returns, pan, arm, scroll, notes } = *sp;
    let (sends, pan) = if notes { (0, false) } else { (sends, pan) };
    let mut out = vec![];
    let step = ROW + ROW_GAP;
    if compact {
        // Two columns of slot-tall boxes on the same grid; the meter takes 7 px on the right.
        let inner = r.inset(IN, IN, IN + 7.0 + IN, IN);
        let cw = (inner.w - ROW_GAP) / 2.0;
        let cell = |i: usize| R::new(inner.x + (i % 2) as f32 * (cw + ROW_GAP), inner.y + (i / 2) as f32 * step, cw, ROW);
        let mut i = 0;
        if track { out.push((cell(0), Part::Activator)); out.push((cell(1), Part::Solo)); } else { out.push((R::new(inner.x, inner.y, inner.w, ROW), Part::Name)); }
        i += 2;
        out.push((cell(i), if notes { Part::LastNote } else { Part::Volume }));
        if pan { out.push((cell(i + 1), Part::Pan)); }
        i += 2;
        if io || ret_out { let c = cell(i); out.push((R::new(c.x, c.y, inner.w, ROW), Part::Output)); i += 2; }
        if notes { out.push((cell(i), Part::Channel)); i += 2; }
        if !track {
            out.push((cell(i), Part::Mono)); out.push((cell(i + 1), Part::Bypass)); i += 2;
            let c = cell(i); out.push((R::new(c.x, c.y, inner.w, ROW), Part::CueSwitch)); i += 2;
            out.push((cell(i), Part::CueVol)); i += 2;
        }
        if arm { out.push((cell(i), Part::Arm)); i += 1; }
        for s in 0..sends { out.push((cell(i + s), Part::Send(s))); }
        out.push((R::new(r.x + r.w - IN - 7.0, r.y + IN, 7.0, r.h - 2.0 * IN), if notes { Part::Notes } else { Part::Fader }));
        return out.into_iter().filter(|(b, _)| b.y + b.h <= r.y + r.h).collect();
    }
    let inner = r.inset(IN, IN, IN, IN);
    let mut y = inner.y;
    // Main's slim strip stacks three rows (Mono, Bypass, the Solo/Cue switch) where a track has two: the level boxes and
    // the fader start under the third (Leo 2026-12-04, "main also skewed": the switch sat over −∞ and 0.0).
    let top_h = if !track && !io && !ret_out && r.w < 100.0 { 3.0 * IO_ROW + 2.0 * ROW_GAP } else { IO_H };
    if io {
        out.push((R::new(inner.x, y, inner.w, IO_ROW), Part::Input));
        out.push((R::new(inner.x, y + IO_ROW + ROW_GAP, inner.w, IO_ROW), Part::Output));
        // A MIDI track with no instrument: its channel under Out, in the sends box's room (it has no sends).
        if notes { out.push((R::new(inner.x, y + 2.0 * (IO_ROW + ROW_GAP), inner.w, IO_ROW), Part::Channel)); }
    } else if ret_out {
        out.push((R::new(inner.x, y, inner.w, IO_ROW), Part::Output));
    } else if !track && r.w < 100.0 {
        // Main's slim strip (MAIN 80): Mono over Bypass, where a track has Input over Output, so both keep their words.
        out.push((R::new(inner.x, y, inner.w, IO_ROW), Part::Mono));
        out.push((R::new(inner.x, y + IO_ROW + ROW_GAP, inner.w, IO_ROW), Part::Bypass));
        // The Solo/Cue switch under them, the strip's whole width so both words show (G1 of the cue options).
        out.push((R::new(inner.x, y + 2.0 * (IO_ROW + ROW_GAP), inner.w, IO_ROW), Part::CueSwitch));
    } else if !track {
        let w = (inner.w - ROW_GAP) / 2.0;
        out.push((R::new(inner.x, y, w, IO_ROW), Part::Mono));
        out.push((R::new(inner.x + w + ROW_GAP, y, w, IO_ROW), Part::Bypass));
        out.push((R::new(inner.x, y + IO_ROW + ROW_GAP, inner.w, IO_ROW), Part::CueSwitch));
    }
    y += IO_H + IN;
    // The sends box (Live): rows of up to four knobs, as tall on every strip (the song's returns size it, so the rows
    // below line up); a row with fewer knobs centers them. Rows past what it shows scroll into view.
    let shown = sends_shown(r.h, returns);
    if shown > 0 {
        let bx = R::new(inner.x, y, inner.w, shown as f32 * SEND_ROW);
        let gap = 4.0;
        let k = KNOB.min(((inner.w - (SENDS_PER_ROW - 1) as f32 * gap) / SENDS_PER_ROW as f32).floor());
        let first = scroll.min(sends_max_scroll(r.h, returns));
        for s in 0..sends {
            let row = s / SENDS_PER_ROW;
            if row < first || row >= first + shown { continue; }
            let m = (sends - row * SENDS_PER_ROW).min(SENDS_PER_ROW) as f32;
            let sw = m * k + (m - 1.0) * gap;
            let x = inner.x + (inner.w - sw) / 2.0 + (s % SENDS_PER_ROW) as f32 * (k + gap);
            let ry = bx.y + (row - first) as f32 * SEND_ROW;
            out.push((R::new(x, ry + (KNOB - k) / 2.0, k, k), Part::Send(s)));
            out.push((R::new(x + (k - 10.0) / 2.0, ry + KNOB - 1.0, 10.0, 10.0), Part::SendPre(s)));
        }
        if sends > 0 { out.push((bx, Part::Sends)); } // after the knobs: a hit finds a knob first
        y += bx.h + IN;
    }
    if notes && io { y = y.max(inner.y + 3.0 * IO_ROW + 2.0 * ROW_GAP + IN); } // clear of the channel box
    y = y.max(inner.y + top_h + IN); // clear of Main's third row (its sends box room, when the song has returns, already is)
    let bottom = inner.y + inner.h;
    let colw = if r.w < 100.0 { 36.0 } else { 52.0 }; // wide enough for "−16.2" and "−∞" at 10 pt (Leo 2026-12-04, Edge cut −9.4 to "−9.")
    if notes {
        out.push((R::new(inner.x, y, colw, ROW + step), Part::LastNote));
    } else {
        out.push((R::new(inner.x, y, colw, ROW), Part::Peak));
        out.push((R::new(inner.x, y + step, colw, ROW), Part::Volume));
    }
    // From the bottom up: S, the activator (or Main's name), pan.
    let mut b = bottom;
    if track {
        if arm { b -= ROW; out.push((R::new(inner.x, b, colw, ROW), Part::Arm)); b -= ROW_GAP; }
        b -= ROW; out.push((R::new(inner.x, b, colw, ROW), Part::Solo));
        b -= step; out.push((R::new(inner.x, b, colw, ROW), Part::Activator));
    } else {
        // Main: its name at the foot of the button column, as a track's S, the Cue volume knob where a track's pan sits
        // (G1 of the cue options; the Solo/Cue switch is under Mono and Bypass).
        b -= ROW; out.push((R::new(inner.x, b, colw, ROW), Part::Name));
        b -= ROW_GAP + 10.0 + KNOB; out.push((R::new(inner.x + (colw - KNOB) / 2.0, b, KNOB, KNOB), Part::CueVol));
    }
    // The fader and its meter span the button column exactly: from the peak's top to the last button's foot (Leo
    // 2026-12-04, pin 70: "align meter with it"); a taller mixer makes them taller, the buttons keep their size.
    let fader_bottom = bottom;
    if pan {
        b -= ROW_GAP + 10.0 + KNOB; // the knob, its value under it
        out.push((R::new(inner.x + (colw - KNOB) / 2.0, b, KNOB, KNOB), Part::Pan));
    }
    let fg = IN;
    out.push((R::new(inner.x + colw + fg, y, inner.w - colw - fg, (fader_bottom - y).max(0.0)), if notes { Part::Notes } else { Part::Fader }));
    out.into_iter().filter(|(p, _)| p.y >= r.y && p.y + p.h <= r.y + r.h + 0.5).collect()
}

/// The tallest a full strip's parts need (with Record Enable and pan) with `send_rows` rows of sends; under it (one
/// row) the mixer turns compact.
pub fn strip_full_h(send_rows: usize) -> f32 {
    let sends = if send_rows > 0 { send_rows as f32 * SEND_ROW + IN } else { 0.0 };
    IN + IO_H + IN + sends + 2.0 * (ROW + ROW_GAP) + KNOB + 10.0 + ROW_GAP + 3.0 * ROW + 2.0 * ROW_GAP + IN
}

/// The fader's travel inside its part: the track 16 px wide (20 in a wide strip), the part's whole height (the meter lines
/// up with the buttons beside it; the thumb may stand out half its height at the ends).
pub fn fader_track(f: R) -> R { R::new(f.x, f.y, if f.w < 48.0 { 16.0 } else { 20.0 }, f.h.max(1.0)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn cols(n: usize) -> Vec<Col> { (0..n).map(|i| Col { id: format!("t{i}"), ret: false, holds_clips: true, w: COL }).collect() }
    fn input<'a>(w: f32, h: f32, cols: &'a [Col], scenes: usize, scroll: (f32, f32)) -> Input<'a> {
        Input { w, h, cols, scenes, add_return: false, scroll, mixer_h: MIXER_DEFAULT, main_w: MAIN }
    }
    /// A strip's spec in a song with `sends` returns (2 when the strip itself has none).
    fn sp(compact: bool, track: bool, io: bool, sends: usize, pan: bool, arm: bool) -> Spec {
        Spec { compact, track, io, out: false, sends, returns: sends.max(2), pan, arm, scroll: 0, notes: false }
    }
    fn find(l: &Layout, h: Hit) -> R { l.items.iter().find(|i| i.hit == h).unwrap_or_else(|| panic!("{h:?} missing")).r }

    #[test]
    fn only_whats_in_view() {
        let c = cols(100);
        let l = layout(&Input { add_return: true, ..input(1280.0, 800.0, &c, 80, (0.0, 0.0)) });
        let heads = l.items.iter().filter(|i| matches!(i.hit, Hit::Head(_))).count();
        assert!(heads < 18, "{heads} heads laid out"); // 80 pt columns: ~14 in a 1280 window
        assert!(l.items.len() < 700, "{} items", l.items.len()); // 18 pt rows: more of them in view, still not 8,000
        assert!(l.max_scroll.0 > 6_000.0 && l.max_scroll.1 > 800.0); // 100 columns of 80 pt, 81 rows
    }

    #[test]
    fn hits() {
        let c = cols(3);
        let l = layout(&input(1000.0, 700.0, &c, 2, (0.0, 0.0)));
        let slot = find(&l, Hit::Slot(1, Some(0)));
        assert_eq!(l.hit(slot.x + 5.0, slot.y + 5.0).unwrap().hit, Hit::Slot(1, Some(0)));
        let main = find(&l, Hit::Scene(1));
        assert_eq!(main.x + MAIN + PAD, 1000.0);
        assert!(l.items.iter().any(|i| i.hit == Hit::StopAll));
        assert!(!l.compact);
        // A track's strip scrolled under the Main column is cut at its edge; Main's own strip is not.
        let main_strip = find(&l, Hit::Strip(None, false));
        assert!(l.region(Region::Mixer).unwrap().x + l.region(Region::Mixer).unwrap().w <= main_strip.x);
        assert!(l.hit(main_strip.x + 10.0, main_strip.y + 10.0).is_some_and(|i| i.hit == Hit::Strip(None, false)));
        // A short window: the mixer gives way, then turns compact.
        let l = layout(&input(1000.0, 240.0, &c, 2, (0.0, 0.0)));
        assert!(l.compact && l.mixer_h >= MIXER_MIN);
    }

    #[test]
    fn strips_touch_and_follow_their_width() {
        let mut c = cols(3);
        c[1].w = 120.0;
        let l = layout(&input(1000.0, 700.0, &c, 2, (0.0, 0.0)));
        let (a, b, d) = (find(&l, Hit::Strip(Some(0), false)), find(&l, Hit::Strip(Some(1), false)), find(&l, Hit::Strip(Some(2), false)));
        assert_eq!(a.x + a.w, b.x); // no gap between strips
        assert_eq!(b.x + b.w, d.x);
        assert_eq!(b.w, 120.0);
        assert_eq!(find(&l, Hit::AddTrack).x, d.x + d.w + SEP); // "+ track" right after the last track
        // The slots and the head above follow the column (one grid gap between slots).
        assert_eq!(find(&l, Hit::Slot(1, Some(0))).w, 120.0 - GAP);
        assert_eq!(find(&l, Hit::Head(1)).x, b.x);
        // The column's right edge drags its width, on the strip and on the head; nothing in between is lost.
        let e = l.hit(b.x + b.w, b.y + 60.0).unwrap();
        assert_eq!(e.hit, Hit::Width(Some(1)));
        assert_eq!(l.hit(b.x + b.w, 10.0).unwrap().hit, Hit::Width(Some(1)));
        // The Stop row is each slots box's last row, right over the strips; the edge over it drags the mixer's height.
        let stop = find(&l, Hit::Stop(0));
        assert_eq!((stop.h, stop.y + stop.h), (STOP_H, b.y));
        assert_eq!(l.hit(300.0, stop.y).unwrap().hit, Hit::Grip);
        assert_eq!(b.y, 700.0 - l.mixer_h + STRIP_PAD_TOP);
        assert_eq!(find(&l, Hit::StopAll).y, stop.y); // Main's stop-all in the same row
    }

    #[test]
    fn returns_and_main_stay_at_the_right() {
        let mut c = cols(40);
        c.push(Col { id: "ra".into(), ret: true, holds_clips: false, w: COL });
        c.push(Col { id: "rb".into(), ret: true, holds_clips: false, w: 100.0 });
        let main_w = 90.0;
        for sx in [0.0, 500.0, 5_000.0] {
            let l = layout(&Input { main_w, add_return: true, ..input(1200.0, 700.0, &c, 3, (sx, 0.0)) });
            let main = find(&l, Hit::Strip(None, false));
            assert_eq!((main.x, main.w), (1200.0 - PAD - main_w, main_w));
            let rb = find(&l, Hit::Strip(Some(41), false));
            let ra = find(&l, Hit::Strip(Some(40), false));
            assert_eq!(rb.x + rb.w, main.x); // the returns touch Main: one box (pin 85)
            assert_eq!(ra.x + ra.w, rb.x);
            assert_eq!(rb.w, 100.0);
            // A return's left edge sizes it (the fixed block grows to the left), Main's too.
            assert_eq!(l.hit(ra.x, ra.y + 60.0).unwrap().hit, Hit::Width(Some(40)));
            assert_eq!(l.hit(main.x, main.y + 60.0).unwrap().hit, Hit::Width(None));
            // Tracks scroll under the returns: their region stops at the first return.
            assert_eq!(l.region(Region::Mixer).unwrap().w, ra.x - SEP);
            assert!(l.items.iter().any(|i| i.hit == Hit::Blank(40)));
            // Under the scenes, the returns and the Scenes column keep the empty grid (drawn only).
            let rest = l.items.iter().filter(|i| i.hit == Hit::Rest).count();
            assert!(rest >= 3, "{rest} rest items");
            assert!(l.items.iter().any(|i| i.hit == Hit::Rest && i.r.x == main.x));
            // One panel under every group, edge to edge: no page between them (pins 105-107).
            let p: Vec<R> = l.items.iter().filter(|i| i.hit == Hit::Panel).map(|i| i.r).collect();
            assert_eq!(p.len(), 1);
            assert!(p[0].x == 0.0 && p[0].x + p[0].w >= main.x + main.w && p[0].y == 0.0 && p[0].y + p[0].h >= main.y + main.h);
            // The spare room runs from the last track to the returns, with no gap (pin 84).
            if let Some(sp) = l.items.iter().find(|i| i.hit == Hit::Spare) {
                assert_eq!(sp.r.x + sp.r.w, ra.x);
                let foot = find(&l, Hit::SpareStop);
                assert_eq!((foot.x, foot.w, foot.y), (sp.r.x, sp.r.w, sp.r.y + sp.r.h));
            }
            // "+ return" is a head just left of the first return, one grid gap from it; "+ track" after the last track.
            let add = find(&l, Hit::AddReturn);
            assert_eq!(add.x + add.w + GAP, ra.x);
            assert!(add.y >= 0.0 && add.y + add.h <= HEAD_H);
            // Each column's slots stand in one box behind them.
            assert!(l.items.iter().filter(|i| matches!(i.hit, Hit::Stack(_))).count() >= 3);
        }
    }

    #[test]
    fn a_midi_track_with_no_instrument_shows_its_notes_not_a_fader() {
        let r = R::new(0.0, 0.0, COL, 289.0);
        let full = strip_parts(r, &sp(false, true, true, 2, true, true));
        let bare = strip_parts(r, &Spec { notes: true, ..sp(false, true, true, 2, true, true) });
        let get = |p: &[(R, Part)], x: Part| p.iter().find(|(_, k)| *k == x).map(|(b, _)| *b);
        for gone in [Part::Fader, Part::Volume, Part::Peak, Part::Pan, Part::Sends, Part::Send(0)] { assert!(get(&bare, gone).is_none(), "{gone:?}"); }
        // The note meter takes the meter's place; the buttons and In/Out keep their rows.
        assert_eq!(get(&bare, Part::Notes), get(&full, Part::Fader));
        for keep in [Part::Input, Part::Output, Part::Activator, Part::Solo, Part::Arm] { assert_eq!(get(&bare, keep), get(&full, keep), "{keep:?}"); }
        // Its channel right under Out; its last note where the peak and volume were, as tall as both.
        let (out, ch) = (get(&bare, Part::Output).unwrap(), get(&bare, Part::Channel).unwrap());
        assert_eq!((ch.x, ch.w, ch.h, ch.y), (out.x, out.w, IO_ROW, out.y + IO_ROW + ROW_GAP));
        let (peak, vol, last) = (get(&full, Part::Peak).unwrap(), get(&full, Part::Volume).unwrap(), get(&bare, Part::LastNote).unwrap());
        assert_eq!((last.x, last.y, last.w, last.y + last.h), (peak.x, peak.y, peak.w, vol.y + vol.h));
        assert!(ch.y + ch.h <= last.y);
        // With no returns (no sends box) the last note still clears the channel.
        let none = strip_parts(r, &Spec { notes: true, returns: 0, ..sp(false, true, true, 0, true, true) });
        assert!(get(&none, Part::Channel).unwrap().y + IO_ROW < get(&none, Part::LastNote).unwrap().y);
        let compact = strip_parts(R::new(0.0, 0.0, COL, 150.0), &Spec { notes: true, ..sp(true, true, true, 2, true, true) });
        assert!(get(&compact, Part::Notes).is_some() && get(&compact, Part::Volume).is_none() && get(&compact, Part::Fader).is_none());
    }

    #[test]
    fn the_room_between_the_boxes_holds_the_empty_grid() {
        let mut c = cols(2);
        c.push(Col { id: "ra".into(), ret: true, holds_clips: false, w: COL });
        let l = layout(&Input { add_return: true, ..input(1200.0, 700.0, &c, 3, (0.0, 0.0)) });
        let sp = find(&l, Hit::Spare);
        let last = find(&l, Hit::Stack(Some(1)));
        assert_eq!(sp.x, last.x + last.w + GAP); // right after the last track (pin 105: no gaps)
        assert_eq!(sp.x + sp.w, find(&l, Hit::AddReturn).x + ADD_RETURN);
        assert_eq!(sp.y, find(&l, Hit::Stack(Some(0))).y);
        let foot = find(&l, Hit::SpareStop);
        assert_eq!(foot.y, find(&l, Hit::Stop(0)).y);
        let strip = find(&l, Hit::Strip(Some(0), false));
        assert_eq!(foot.y + foot.h, strip.y + strip.h); // down to the strips' foot (pin 92)
        // "+ track" and "+ return" stay on the head row above it.
        assert!(find(&l, Hit::AddTrack).y + PILL_H <= HEAD_H && find(&l, Hit::AddReturn).y + PILL_H <= HEAD_H);
    }

    #[test]
    fn strip_parts_fit() {
        let r = R::new(0.0, 0.0, COL, 289.0);
        let p = strip_parts(r, &sp(false, true, true, 2, true, true));
        for want in [Part::Input, Part::Output, Part::Send(1), Part::Peak, Part::Volume, Part::Pan, Part::Activator, Part::Solo, Part::Arm, Part::Fader] {
            assert!(p.iter().any(|(_, x)| *x == want), "{want:?} missing");
        }
        let p = strip_parts(R::new(0.0, 0.0, COL, 120.0), &sp(true, true, true, 4, true, true));
        assert!(p.iter().any(|(_, x)| *x == Part::Activator));
        // Four and six returns: every knob in the sends box (two rows of three), inside the strip, none over another; a
        // narrow column too.
        for (n, w) in [(4, COL), (4, COL_MIN), (6, COL), (6, COL_MIN)] {
            let r = R::new(0.0, 0.0, w, MIXER_DEFAULT - STRIP_PAD_BOTTOM);
            let p = strip_parts(r, &sp(false, true, true, n, true, true));
            let k: Vec<R> = p.iter().filter(|(_, x)| matches!(x, Part::Send(_))).map(|(b, _)| *b).collect();
            assert_eq!(k.len(), n, "{n} at {w}");
            assert!(k.iter().all(|b| b.x >= r.x + 4.0 - 0.01 && b.x + b.w <= r.x + w - 4.0 + 0.01), "{w}: {k:?}");
            for (i, a) in k.iter().enumerate() { for b in &k[i + 1..] { assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y); } }
            let bx = p.iter().find(|(_, x)| *x == Part::Sends).unwrap().0;
            assert!(k.iter().all(|b| b.y >= bx.y && b.y + b.h <= bx.y + bx.h));
        }
        // The fader's meter spans the button column: the peak's top to the last button's foot (track, return, Main).
        for (track, io, arm) in [(true, true, true), (true, false, false), (false, false, false)] {
            let r = R::new(0.0, 0.0, COL, 220.0);
            let p = strip_parts(r, &sp(false, track, io, 2, track, arm));
            let get = |w: Part| p.iter().find(|(_, x)| *x == w).unwrap().0;
            let t = fader_track(get(Part::Fader));
            let low = p.iter().filter(|(_, x)| matches!(x, Part::Arm | Part::Solo | Part::Name | Part::CueSwitch)).map(|(b, _)| b.y + b.h).fold(0.0, f32::max);
            assert_eq!((t.y, t.y + t.h), (get(Part::Peak).y, low), "{track} {io}");
        }
        // Main's slim strip keeps Mono and Bypass, one over the other, inside it.
        let r = R::new(0.0, 0.0, MAIN, 289.0);
        let p = strip_parts(r, &sp(false, false, false, 0, true, false));
        let mono = p.iter().find(|(_, x)| *x == Part::Mono).unwrap().0;
        let byp = p.iter().find(|(_, x)| *x == Part::Bypass).unwrap().0;
        assert!(byp.y > mono.y && mono.x + mono.w <= r.w && byp.x + byp.w <= r.w);
        // The narrowest column still fits a whole strip.
        let p = strip_parts(R::new(0.0, 0.0, COL_MIN, 289.0), &sp(false, true, true, 2, true, true));
        assert!(p.iter().all(|(b, _)| b.x >= 0.0 && b.x + b.w <= COL_MIN));
        // The smallest full strip holds every part without overlaps; under it the mixer is compact.
        assert!(COMPACT_BELOW >= strip_full_h(1) + STRIP_PAD_BOTTOM);
        let r = R::new(0.0, 0.0, COL, COMPACT_BELOW - STRIP_PAD_BOTTOM);
        let p = strip_parts(r, &sp(false, true, true, 2, true, true));
        assert_eq!(p.iter().filter(|(_, x)| !matches!(x, Part::Send(_) | Part::SendPre(_) | Part::Sends)).count(), 9);
        for (i, (a, pa)) in p.iter().enumerate() {
            for (b, pb) in &p[i + 1..] {
                let over = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
                assert!(!over || matches!((pa, pb), (Part::Send(_) | Part::SendPre(_), Part::Send(_) | Part::SendPre(_) | Part::Sends)), "{pa:?} over {pb:?}");
            }
        }
        // Every column's rows sit on one grid: a return's (no Input) and Main's peak are where a track's is.
        let peak = |p: Vec<(R, Part)>| p.into_iter().find(|(_, x)| *x == Part::Peak).unwrap().0.y;
        let full = R::new(0.0, 0.0, COL, 224.0);
        assert_eq!(peak(strip_parts(full, &sp(false, true, true, 2, true, true))), peak(strip_parts(full, &sp(false, true, false, 0, true, false))));
        assert_eq!(peak(strip_parts(full, &sp(false, true, true, 2, true, true))), peak(strip_parts(R { w: MAIN, ..full }, &sp(false, false, false, 0, false, false))));
        // Main: the Solo/Cue switch under Mono and Bypass, the Cue volume where a track's pan is (G1 of the cue options).
        let r = R::new(0.0, 0.0, COL, 224.0);
        let main = strip_parts(r, &sp(false, false, false, 0, false, false));
        let track = strip_parts(r, &sp(false, true, true, 2, true, true));
        let at = |p: &[(R, Part)], w: Part| p.iter().find(|(_, x)| *x == w).map(|(b, _)| *b).unwrap();
        assert!(at(&main, Part::CueSwitch).y > at(&main, Part::Mono).y && at(&main, Part::CueSwitch).y + IO_ROW <= at(&main, Part::Peak).y);
        assert!(at(&main, Part::CueVol).y < at(&main, Part::Name).y && at(&main, Part::CueVol).w == at(&track, Part::Pan).w);
        let compact = strip_parts(R::new(0.0, 0.0, COL, 200.0), &sp(true, false, false, 0, false, false));
        assert!(compact.iter().any(|(_, x)| *x == Part::CueSwitch) && compact.iter().any(|(_, x)| *x == Part::CueVol));
    }

    /// No two controls of any strip overlap, at any mixer height and returns count (Leo 2026-12-04, "main also skewed":
    /// Main's Solo/Cue switch sat over its −∞ and 0.0 boxes).
    #[test]
    fn no_strip_controls_overlap() {
        let kinds = [
            Spec { track: true, io: true, sends: 2, pan: true, arm: true, ..Default::default() },
            Spec { track: true, io: true, pan: true, arm: true, notes: true, ..Default::default() },
            Spec { out: true, pan: true, ..Default::default() }, // a return
            Spec::default(), // Main
        ];
        for returns in [0usize, 1, 2, 4] {
            for w in [COL_MIN, COL, MAIN, 124.0, COL_MAX] {
                for h in (COMPACT_BELOW as i32 - STRIP_PAD_BOTTOM as i32..520).step_by(7) {
                    for k in kinds {
                        let sp = Spec { returns, sends: if k.sends > 0 { returns } else { 0 }, ..k };
                        let p = strip_parts(R::new(0.0, 0.0, w, h as f32), &sp);
                        let ctl = |x: &Part| !matches!(x, Part::Send(_) | Part::SendPre(_) | Part::Sends);
                        for (i, (a, pa)) in p.iter().enumerate().filter(|(_, (_, x))| ctl(x)) {
                            for (b, pb) in p[i + 1..].iter().filter(|(_, x)| ctl(x)) {
                                let over = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
                                assert!(!over, "{w}x{h}, {returns} returns, {sp:?}: {pa:?} {a:?} over {pb:?} {b:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn more_returns_than_the_sends_box_shows_scroll() {
        // Ten returns: three rows of four; a default mixer shows two, the wheel scrolls to the third.
        let h = MIXER_DEFAULT - STRIP_PAD_BOTTOM;
        assert_eq!((send_rows(10), sends_shown(h, 10), sends_max_scroll(h, 10)), (3, 2, 1));
        let r = R::new(0.0, 0.0, COL, h);
        let knobs = |scroll: usize| -> Vec<usize> {
            strip_parts(r, &Spec { scroll, ..sp(false, true, true, 10, true, true) }).into_iter().filter_map(|(_, x)| match x { Part::Send(i) => Some(i), _ => None }).collect()
        };
        assert_eq!(knobs(0), (0..8).collect::<Vec<_>>());
        assert_eq!(knobs(1), (4..10).collect::<Vec<_>>());
        assert_eq!(knobs(9), (4..10).collect::<Vec<_>>()); // past the end: the last rows
        // A return's strip in the same song keeps the box's height, so its peak lines up with the track's.
        let peak = |s: Spec| strip_parts(r, &s).into_iter().find(|(_, x)| *x == Part::Peak).unwrap().0.y;
        assert_eq!(peak(sp(false, true, true, 10, true, true)), peak(Spec { sends: 0, io: false, arm: false, ..sp(false, true, true, 10, true, true) }));
        // A much taller mixer shows every row.
        assert_eq!(sends_shown(600.0, 10), 3);
    }

    #[test]
    fn a_taller_mixer_makes_the_meter_taller_not_the_buttons() {
        let c = cols(2);
        let parts = |mixer_h: f32| {
            let l = layout(&Input { mixer_h, ..input(1000.0, 900.0, &c, 2, (0.0, 0.0)) });
            let s = find(&l, Hit::Strip(Some(0), false));
            (l.mixer_h, strip_parts(s, &sp(false, true, true, 2, true, true)))
        };
        let ((h0, a), (h1, b)) = (parts(MIXER_DEFAULT), parts(MIXER_DEFAULT + 200.0));
        assert_eq!(h1 - h0, 200.0);
        let get = |p: &Vec<(R, Part)>, w: Part| p.iter().find(|(_, x)| *x == w).unwrap().0;
        assert_eq!(get(&b, Part::Fader).h - get(&a, Part::Fader).h, 200.0);
        for w in [Part::Solo, Part::Volume, Part::Peak, Part::Input, Part::Pan] { assert_eq!(get(&a, w).h, get(&b, w).h, "{w:?}"); }
        // It stops where two rows of slots still show.
        let l = layout(&Input { mixer_h: 5_000.0, ..input(1000.0, 900.0, &c, 2, (0.0, 0.0)) });
        assert_eq!(l.mixer_h, mixer_max(900.0));
    }
}
