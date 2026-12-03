//! Debossed lines to pick from (Leo 2026-12-02, on the debossed line between tracks: "looks good, what else lines can
//! be improved like this for example on track head, show me section with options"). Each place where the editor's
//! chrome draws a solid black line (`theme::EDGE`, 1 pt), as it is now beside the same spot with the line debossed the
//! way app/draw.rs draws the line between tracks: a dark hairline (black at half) then a light one (white at 6 %), one
//! device pixel each, in the same 1 pt slot. Every mock is a crop of one made-up window (toolbar, browser, ruler,
//! headers, lanes, Main, the Detail View and the piano roll) drawn in the colors and sizes the app's code uses; the
//! small square beside each is the same spot magnified, so the hairlines show on any screen. Options only: the app's
//! drawing is unchanged.
use super::{Lab, say, section};
use crate::kit::theme;
use editor_core::roll::layout as roll;
use gpui::{AnyElement, App, BorderStyle, Bounds, ContentMask, Corners, Edges, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, quad, size, transparent_black};

/// The lines to pick from, in the label order.
#[derive(Clone, Copy, PartialEq)]
enum L { Header, HeadEdge, Ruler, Toolbar, Detail, Main, Browser, Keys }

// The made-up window, in points from its top-left: the toolbar across, the browser left, the timeline right of it.
const TX: f32 = theme::W_BROWSER; // the timeline's left
const TY: f32 = theme::H_TOOLBAR; // the ruler's top
const HW: f32 = theme::W_HEADER;
const LX: f32 = TX + HW; // the lanes' left
const T1: f32 = TY + theme::H_RULER; // the first track's top
const T2: f32 = T1 + theme::H_TRACK; // the second track's top
const T2_SEEN: f32 = theme::H_TRACK * 0.625; // ds-ok: the second track cut off by Main (40 of its 64 pt show)
const MAIN_Y: f32 = T2 + T2_SEEN + 1.0; // ds-ok: Main's row under its 1 pt top line (draw.rs `main_y - 1`)
const MAIN_H: f32 = theme::H_TRACK;
const DV: f32 = MAIN_Y + MAIN_H; // the Detail View's top
const ROLL: f32 = DV + theme::H_BAR; // the piano roll's top, under the Detail View's bar
const SCENE_W: f32 = theme::W_BROWSER * 4.0; // ds-ok: wider than any crop
const SCENE_H: f32 = ROLL + theme::H_TRACK * 2.0; // ds-ok: two rows of the roll's keys and grid
const BAR: f32 = theme::H_TRACK * 1.25; // ds-ok: 80 pt a bar
const KEY_ROW: f32 = roll::ROW_DEFAULT;

/// A mock's size, and the magnifier's.
const MW: f32 = theme::H_TRACK * 6.25; // ds-ok: 400 pt, a crop of the window
const MH: f32 = theme::H_TRACK * 1.5; // ds-ok: 96 pt
const LOUPE: f32 = 6.0; // ds-ok: the magnifier's zoom

fn track(k: usize) -> u32 { theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize] }

/// Paints the made-up window at scale `k` from (`ox`, `oy`), `hair` a device pixel in points.
struct P { ox: f32, oy: f32, k: f32, hair: f32 }

impl P {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(self.ox + x * self.k), px(self.oy + y * self.k)), size(px((w * self.k).max(0.0)), px((h * self.k).max(0.0))))
    }
    fn block(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) { w.paint_quad(fill(self.r(x, y, bw, bh), c)); }
    fn soft_box(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, bw, bh), Corners::all(px(theme::R2 * self.k)), c, Edges::default(), transparent_black(), BorderStyle::default())); // ds-ok: R2, scaled with the magnifier
    }
    fn text(&self, w: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, c: Hsla) {
        crate::app::lab_text(w, cx, s, self.ox + x * self.k, self.oy + y * self.k, sz * self.k, c);
    }
    /// A 1 pt line across from `x`, its slot at `y`: solid black as now, or debossed (draw.rs's line between tracks:
    /// a dark device pixel, then a light one under it, both in the slot).
    fn hline(&self, w: &mut Window, x: f32, y: f32, len: f32, deboss: bool) {
        if deboss {
            self.block(w, x, y + 1.0 - 2.0 * self.hair, len, self.hair, theme::ca(theme::EDGE, 0.5)); // ds-ok: draw.rs's line between tracks
            self.block(w, x, y + 1.0 - self.hair, len, self.hair, theme::ca(theme::WHITE, 0.06)); // ds-ok: draw.rs's line between tracks
        } else {
            self.block(w, x, y, len, 1.0, theme::c(theme::EDGE));
        }
    }
    /// A 1 pt line down from `y`, its slot at `x`; debossed, the light pixel on its right (as the bar lines).
    fn vline(&self, w: &mut Window, x: f32, y: f32, len: f32, deboss: bool) {
        if deboss {
            self.block(w, x + 1.0 - 2.0 * self.hair, y, self.hair, len, theme::ca(theme::EDGE, 0.5)); // ds-ok: draw.rs's line between tracks
            self.block(w, x + 1.0 - self.hair, y, self.hair, len, theme::ca(theme::WHITE, 0.06)); // ds-ok: draw.rs's line between tracks
        } else {
            self.block(w, x, y, 1.0, len, theme::c(theme::EDGE));
        }
    }
}

/// The lanes' own debossed lines, as draw.rs draws them today: bar lines and the line under a track.
fn lane_lines(p: &P, w: &mut Window, top: f32, h: f32) {
    let mut x = LX;
    while x < SCENE_W {
        p.block(w, x, top, p.hair, h, theme::ca(theme::EDGE, 0.3)); // ds-ok: draw.rs's bar line
        p.block(w, x + p.hair, top, p.hair, h, theme::ca(theme::WHITE, 0.06)); // ds-ok: draw.rs's bar line
        x += BAR;
    }
}

/// A track's header (draw_header.rs paint_track): fill-2, the color strip, the name; Main's is fill-1 with a white strip.
fn header(p: &P, w: &mut Window, cx: &mut App, y: f32, h: f32, name: &str, color: Hsla, bg: Hsla) {
    let (sx, sy, sw) = editor_core::header::STRIP;
    p.block(w, TX, y, HW, h, bg);
    p.soft_box(w, TX + sx, y + sy, sw, h - 2.0 * sy, color);
    p.text(w, cx, name, TX + editor_core::header::BODY_X + 4.0, y + editor_core::header::NAME_DY.0, theme::T_SM, theme::c(theme::FG)); // ds-ok: the name's inset
}

/// The whole made-up window, with `deb` debossed (None: as now).
fn scene(p: &P, deb: Option<L>, w: &mut Window, cx: &mut App) {
    let on = |l: L| deb == Some(l);
    p.block(w, 0.0, 0.0, SCENE_W, SCENE_H, theme::c(theme::PAGE));

    // The browser (panels/browser.rs): fill-1, a black line down its right edge (shell.rs).
    p.block(w, 0.0, TY, TX, SCENE_H - TY, theme::c(theme::FILL_1_SOLID));
    for (k, s) in ["Sounds", "Drums", "Bass", "Keys", "Vocals"].iter().enumerate() {
        p.text(w, cx, s, theme::H_CTL * 0.5, TY + theme::H_CTL * (k as f32 + 0.25), theme::T_SM, theme::c(if k == 0 { theme::FG_2 } else { theme::FG })); // ds-ok: one list row each
    }

    // The ruler (draw.rs): the corner over the headers fill-1, over the lanes the sections, the bar numbers and the play strip.
    let ruler_y = TY;
    p.block(w, TX, ruler_y, SCENE_W - TX, theme::H_RULER, theme::c(theme::FILL_1_SOLID));
    let (mk, be) = (crate::looping::MARKERS_H, crate::looping::BARS_END);
    p.block(w, LX, ruler_y + mk, SCENE_W - LX, be - mk, theme::c(theme::FILL_3_SOLID));
    p.block(w, LX, ruler_y + be, SCENE_W - LX, theme::H_RULER - be, theme::c(theme::FILL_2_TWICE_SOLID));
    let mut x = LX;
    let mut n = 1;
    while x < SCENE_W {
        p.block(w, x, ruler_y + be, 1.0, theme::H_RULER - be, theme::c(theme::FILL_2_SOLID));
        p.text(w, cx, &n.to_string(), x + 4.0, ruler_y + mk + 3.0, theme::T_SM, theme::c(theme::RULER_TEXT)); // ds-ok: the number's inset
        x += BAR;
        n += 1;
    }
    p.text(w, cx, "Show", TX + 12.0, ruler_y + theme::H_RULER * 0.5 - 8.0, theme::T_XS, theme::c(theme::FG_2)); // ds-ok: px-3, centered on the corner
    p.hline(w, TX, ruler_y + theme::H_RULER - 1.0, SCENE_W - TX, on(L::Ruler));
    p.vline(w, LX - 1.0, ruler_y, theme::H_RULER, on(L::HeadEdge));

    // Two tracks, the second cut off by Main's row: the lanes' lines are debossed today already.
    let tracks = [(T1, theme::H_TRACK, "Drums", 0usize), (T2, T2_SEEN, "Bass", 1)];
    for (y, h, name, k) in tracks {
        header(p, w, cx, y, h, name, theme::c(track(k)), theme::c(theme::FILL_2_SOLID));
        lane_lines(p, w, y, h);
        if h >= theme::H_TRACK {
            // The line under a track: the header's part solid now, the lanes' part debossed (draw.rs).
            p.hline(w, TX, y + h - 1.0, HW, on(L::Header));
            p.hline(w, LX, y + h - 1.0, SCENE_W - LX, true);
        }
        p.vline(w, LX - 1.0, y, h, on(L::HeadEdge));
    }
    // A clip on Drums from bar 2 for two bars.
    p.soft_box(w, LX + BAR, T1 + 1.0, BAR * 2.0, theme::H_TRACK - 3.0, theme::c(track(0))); // ds-ok: inset 1 pt, over the line
    p.text(w, cx, "Drums", LX + BAR + 5.0, T1 + 1.0, theme::T_XS, theme::c(theme::PAGE)); // ds-ok: the clip name's inset

    // Main's row at the bottom when the tracks don't fit (draw.rs): its top line across headers and lanes.
    p.hline(w, TX, MAIN_Y - 1.0, SCENE_W - TX, on(L::Main));
    header(p, w, cx, MAIN_Y, MAIN_H, "Main", theme::c(theme::FG), theme::c(theme::FILL_1_SOLID));
    p.vline(w, LX - 1.0, MAIN_Y, MAIN_H, on(L::HeadEdge));
    p.hline(w, TX, MAIN_Y + MAIN_H - 1.0, HW, false);

    // The Detail View's bar (panels/detail.rs): fill-2, a black line on top and at its foot, Clip | Track.
    p.block(w, TX, DV, SCENE_W - TX, theme::H_BAR, theme::c(theme::FILL_2_SOLID));
    p.hline(w, TX, DV, SCENE_W - TX, on(L::Detail));
    p.hline(w, TX, DV + theme::H_BAR - 1.0, SCENE_W - TX, false);
    let seg_y = DV + (theme::H_BAR - theme::H_CTL_SM) / 2.0;
    let seg_w = theme::H_TRACK * 1.75; // ds-ok: "Clip | Track"
    p.soft_box(w, TX + 12.0, seg_y, seg_w, theme::H_CTL_SM, theme::c(theme::FILL_2_TWICE_SOLID)); // ds-ok: px-3
    p.soft_box(w, TX + 14.0, seg_y + 2.0, seg_w / 2.0 - 2.0, theme::H_CTL_SM - 4.0, theme::c(theme::FILL_4_SOLID)); // ds-ok: the chosen half, 2 pt in
    p.text(w, cx, "Clip", TX + 30.0, seg_y + 4.0, theme::T_SM, theme::c(theme::FG)); // ds-ok: centered in its half
    p.text(w, cx, "Track", TX + 12.0 + seg_w / 2.0 + 12.0, seg_y + 4.0, theme::T_SM, theme::c(theme::FG)); // ds-ok: centered in its half
    p.text(w, cx, "Bass line", TX + 12.0 + seg_w + 16.0, seg_y + 4.0, theme::T_SM, theme::c(theme::FG_2)); // ds-ok: gap-3

    // The piano roll (roll/paint.rs): its ruler fill-1 with a black foot, the keys on the page grey, the grid sunk
    // outside the clip, the keys' column edge black.
    p.block(w, TX, ROLL, SCENE_W - TX, roll::RULER, theme::c(theme::FILL_1_SOLID));
    p.hline(w, TX, ROLL + roll::RULER - 1.0, SCENE_W - TX, false);
    let grid_y = ROLL + roll::RULER;
    let kx = TX + roll::KEYS;
    p.block(w, kx + BAR * 3.0, grid_y, SCENE_W, SCENE_H - grid_y, theme::c(theme::SUNK_SOLID)); // ds-ok: the clip ends at bar 4
    let mut i = 0;
    let mut y = grid_y;
    while y < SCENE_H {
        let black = matches!(i % 12, 1 | 3 | 6 | 8 | 10); // ds-ok: the black keys of an octave
        let (c, kw) = if black { (theme::SUNK_SOLID, (roll::KEYS * 0.6).round()) } else { (theme::FILL_3_SOLID, roll::KEYS - 5.0) }; // ds-ok: roll/paint.rs's keys
        p.soft_box(w, TX + 2.0, y + 1.0, kw, KEY_ROW - 2.0, theme::c(c)); // ds-ok: roll/paint.rs's keys
        y += KEY_ROW;
        i += 1;
    }
    for k in 0..4 { p.block(w, kx + k as f32 * BAR, grid_y, 1.0, SCENE_H - grid_y, theme::c(theme::FILL_2_SOLID)); } // ds-ok: a bar line each bar
    for (bar, row, len) in [(0.0, 2.0, 0.5), (0.5, 4.0, 0.25), (1.0, 2.0, 0.5), (2.0, 6.0, 0.75)] { // ds-ok: a few notes (bar, row, bars)
        p.block(w, kx + bar * BAR + 1.0, grid_y + row * KEY_ROW, len * BAR - 2.0, KEY_ROW, theme::c(track(1))); // ds-ok: 1 pt apart
    }
    p.vline(w, kx - 1.0, grid_y, SCENE_H - grid_y, on(L::Keys));

    // The browser's right edge and the toolbar over everything (shell.rs, timeline_toolbar.rs): fill-2, a black foot.
    p.vline(w, TX - 1.0, TY, SCENE_H - TY, on(L::Browser));
    p.block(w, 0.0, 0.0, SCENE_W, TY, theme::c(theme::FILL_2_SOLID));
    p.text(w, cx, "Demo project", 12.0, TY * 0.5 - 9.0, theme::T_BASE, theme::c(theme::FG)); // ds-ok: px-3, centered
    p.soft_box(w, theme::W_BROWSER * 0.5, (TY - theme::H_CTL) / 2.0, theme::H_TRACK, theme::H_CTL, theme::c(theme::FILL_3_SOLID)); // ds-ok: the Snap button
    p.text(w, cx, "Bar ▾", theme::W_BROWSER * 0.5 + 12.0, TY * 0.5 - 8.0, theme::T_SM, theme::c(theme::FG)); // ds-ok: its words
    p.hline(w, 0.0, TY - 1.0, SCENE_W, on(L::Toolbar));
}

/// One crop of the window (`at` its top-left), or the magnifier round `focus`.
fn mock(deb: Option<L>, at: (f32, f32), focus: Option<(f32, f32)>) -> impl IntoElement {
    let (w, h) = if focus.is_some() { (MH, MH) } else { (MW, MH) };
    canvas(|_, _, _| (), move |b, _, window, cx| {
        let (bx, by) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let hair = 1.0 / window.scale_factor();
        let p = match focus {
            Some((fx, fy)) => P { ox: bx + MH / 2.0 - fx * LOUPE, oy: by + MH / 2.0 - fy * LOUPE, k: LOUPE, hair },
            None => P { ox: bx - at.0, oy: by - at.1, k: 1.0, hair },
        };
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| scene(&p, deb, window, cx));
    }).w(px(w)).h(px(h)).flex_none()
}

fn opt(lab: &mut Lab, label: &str, l: L, at: (f32, f32), focus: (f32, f32)) -> AnyElement {
    say(lab, format!("Debossed lines · {label}"));
    let framed = |e: gpui::AnyElement| div().flex_none().border_1().border_color(theme::c(theme::FILL_3)).child(e);
    div().flex().items_center().gap(theme::sp(2.)).py(theme::sp(1.5)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(framed(mock(None, at, None).into_any_element()))
        .child(framed(mock(None, at, Some(focus)).into_any_element()))
        .child(framed(mock(Some(l), at, None).into_any_element()))
        .child(framed(mock(Some(l), at, Some(focus)).into_any_element()))
        .into_any_element()
}

pub fn line_deboss(lab: &mut Lab, _: &mut Window, _: &mut gpui::Context<Lab>) -> AnyElement {
    let cap = |s: &str, wd: f32| div().w(px(wd)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string());
    let head = div().flex().gap(theme::sp(2.)).pb(theme::sp(1.))
        .child(cap("", theme::H_TRACK * 2.5)).child(cap("Now", MW + 2.0)).child(cap("Now × 6", MH + 2.0)) // ds-ok: the frame's 1 pt each side
        .child(cap("Debossed", MW + 2.0)).child(cap("Debossed × 6", MH + 2.0)); // ds-ok: the frame's 1 pt each side
    let crop_x = TX - 20.0; // ds-ok: the headers with their names and the first lanes
    let rows = div().flex().flex_col().child(head)
        .child(opt(lab, "D1 · under each track header: the lanes' part is debossed already, the header's is still solid black; debossed, one line across (rec)", L::Header, (crop_x, T1 + 16.0), (LX - 4.0, T2 - 1.0))) // ds-ok: crop and focus
        .child(opt(lab, "D2 · between the headers and the lanes, down the window: a groove where the headers' grey steps down to the lanes (rec)", L::HeadEdge, (crop_x, T1 - 24.0), (LX - 1.0, T1 + 20.0))) // ds-ok: crop and focus
        .child(opt(lab, "D3 · under the ruler: stays solid. The play strip is the lightest grey, so the light pixel lands on the dark lanes as a bright lip, not a groove", L::Ruler, (crop_x, TY + 8.0), (LX + 24.0, T1 - 1.0))) // ds-ok: crop and focus
        .child(opt(lab, "D4 · under the toolbar, across the window: the groove reads between the toolbar and the browser and ruler (rec)", L::Toolbar, (TX - theme::W_BROWSER * 0.6, 0.0), (TX + 8.0, TY - 1.0))) // ds-ok: crop and focus
        .child(opt(lab, "D5 · the top of the Detail View's bar: stays solid. The dark pixel is the lanes' own grey above it and vanishes, leaving only a light lip", L::Detail, (crop_x, DV - 48.0), (LX + 24.0, DV))) // ds-ok: crop and focus
        .child(opt(lab, "D6 · Main's row's top edge, when the tracks don't all fit: the same line as between tracks (rec)", L::Main, (crop_x, MAIN_Y - 48.0), (LX - 4.0, MAIN_Y - 1.0))) // ds-ok: crop and focus
        .child(opt(lab, "D7 · the browser panel's right edge: stays solid. The light pixel vanishes into the headers' grey beside it, leaving a half-strength line at a panel that opens and closes", L::Browser, (TX - theme::W_BROWSER * 0.6, TY + 20.0), (TX - 1.0, T1 + 30.0))) // ds-ok: crop and focus
        .child(opt(lab, "D8 · the piano roll's key column edge: soft, like its rounded keys (rec)", L::Keys, (TX - 120.0, ROLL - 4.0), (TX + roll::KEYS - 1.0, ROLL + roll::RULER + 30.0))); // ds-ok: crop and focus
    div().flex().flex_col().child(section("Each place with a solid black line, as it is now and debossed: a dark device pixel, then a light one", rows)).into_any_element()
}
