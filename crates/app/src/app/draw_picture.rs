//! The picture track's painting (web ui/Picture.tsx PictureRow, canvas.ts drawPicture): its header laid out like a
//! track's, the filmstrip of frames from the picture's first frame with the cut marks and a bar over it, and the
//! timecode along the ruler's play strip. A child of draw.rs, so it uses the painter's helpers.
use super::*;
use crate::app::{PicLook, PicSync, PictureOv};
use crate::picture_row as pr;

/// The row: `y` its top (under the ruler), `w` the canvas's width.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_picture(window: &mut Window, cx: &mut App, p: &PictureOv, v: View, ox: f32, y: f32, w: f32, bar_xs: &[f32]) {
    let hw = v.lanes_x();
    let (lx, lw) = (ox + hw, (w - hw).max(0.0));
    // The header on a track's grid (Leo 2026-12-05, "do recs" A; draw_header.rs paint_track): its fill (a step lighter
    // when picked), the strip, the name with the cut as a chip, Chat, and Show | Lock where M S R sit; the file as a
    // chooser where Out sits, the offset and Sync where volume and pan sit; the rate, size and start (or what needs a
    // look) where "+ Add Plug-in" sits.
    use super::draw_header as dh;
    use crate::header as hd;
    window.paint_quad(fill(rect(ox, y, hw, p.h), hex(if p.picked { theme::FILL_2_TWICE_SOLID } else { theme::FILL_2_SOLID })));
    let (sx, sy, sw) = hd::STRIP;
    dh::boxed(window, (ox + sx, y + sy, sw, p.h - 2.0 * sy), hex(theme::FG_3));
    let parts = pr::parts(pr::cut_w(&p.cut), p.line3.2);
    let at = |k: pr::Part| parts.iter().find(|q| q.0 == k).map(|q| (ox + q.1, y + q.2, q.3, q.4));
    text(window, cx, "Picture", ox + hd::BODY_X, y + hd::NAME_DY.0, T_XS, hex(theme::FG));
    if let Some(b) = at(pr::Part::Cut) {
        dh::boxed(window, b, hex(theme::FILL_3_SOLID));
        crate::kit::hot::paint(window, b);
        text(window, cx, &p.cut, b.0 + theme::SPACE_GAP - 2.0, b.1, T_XS, hex(theme::FG));
        chevron(window, b.0 + b.2 - theme::SPACE_GAP, b.1 + b.3 / 2.0, true, hex(theme::FG_2));
    }
    if let Some(b) = at(pr::Part::Chat) { draw_header::chat_button(window, cx, b, p.chat.0, p.chat.1); }
    // Show and Lock are switches: blue while on (the blue-or-grey rule).
    let toggle = |window: &mut Window, cx: &mut App, k: pr::Part, s: &str, on: bool| if let Some(b) = at(k) {
        dh::boxed(window, b, hex(if on { theme::ACCENT } else { theme::FILL_3 }));
        crate::kit::hot::paint(window, b);
        dh::centered(window, cx, s, b, T_XS, hex(if on { theme::ON_ACCENT } else { theme::FG }));
    };
    toggle(window, cx, pr::Part::Show, "Show", p.show);
    toggle(window, cx, pr::Part::Lock, "Lock", p.lock);
    if let Some(b) = at(pr::Part::Name) { dh::io_box(window, cx, b, "File", &p.name, false); }
    if let Some(b) = at(pr::Part::Offset) { dh::value_box(window, cx, b, &p.offset, false, false, false); }
    if let Some(b) = at(pr::Part::Sync) {
        match &p.sync {
            Some((s, PicSync::Off)) => { dh::boxed(window, b, hex(theme::DANGER)); dh::centered(window, cx, s, b, T_XS, hex(theme::ON_ACCENT)); }
            Some((s, PicSync::In)) => dh::value_box(window, cx, b, s, false, false, false),
            _ => { dh::boxed(window, b, hex(theme::FILL_3)); dh::centered(window, cx, "Sync", b, T_XS, hex(theme::FG_3)); }
        }
    }
    let (words, look, part) = &p.line3;
    let col = match look { PicLook::Dim => theme::FG_2, PicLook::Warn => theme::WARNING, PicLook::Add => theme::FG_3 };
    let room = hd::pan().0 + hd::pan().2 - hd::BODY_X;
    let shown = crate::kit::glyph::ellipsize(words, room, |s| text_width(window, s, T_XS));
    if part.is_some() { if let Some(b) = at(part.unwrap()) { crate::kit::hot::paint(window, b); } }
    text(window, cx, &shown, ox + hd::BODY_X + theme::SPACE_INLINE, y + pr::LINE3 + 2.0, T_XS, hex(col));
    // Rows part with the groove, as tracks do (header and lane share it; no line where the two fills already part).
    crate::kit::line::h(window, ox, y + p.h - 1.0, w);

    // The lane, as a track's (Leo 2026-12-05, "look at timeframe on arrangement"): the work grey (a step lighter while
    // the picture is picked), the bar lines, and the filmstrip on it as a clip: square corners of a clip (R2), the
    // frames edge to edge with a grid hair between them (no black film behind, no bar over them), the cut marks as
    // 1 pt ticks at its top and bottom (K5).
    let lane = rect(lx, y, lw, p.h - theme::LINE_W);
    window.with_content_mask(Some(ContentMask { bounds: lane }), |window| {
        window.paint_quad(fill(lane, hex(if p.picked { theme::FILL_3_SOLID } else { theme::FILL_2_TWICE_SOLID })));
        let gy = y + theme::LINE_W / 2.0;
        for &x in bar_xs { crate::kit::line::grid_v(window, x, gy, p.h - 2.0 * theme::LINE_W, crate::kit::line::Grid::Bar); }
        // The overlay's x values are the canvas's own (no origin); the canvas sits at `ox` in the window.
        let (s_x, e_x) = (ox + p.s_x, ox + p.e_x);
        let (x0, x1) = (s_x.max(lx - 2.0), e_x.min(lx + lw + 2.0));
        if x1 <= x0 { return; }
        let (sy, sh) = (y + pr::PAD, p.h - 2.0 * pr::PAD - theme::LINE_W);
        let strip = rect(s_x, sy, (e_x - s_x).max(0.0), sh);
        window.paint_quad(quad(strip, Corners::all(px(theme::R2)), hex(theme::FILL_3_SOLID), Edges::default(), transparent_black(), BorderStyle::default()));
        window.with_content_mask(Some(ContentMask { bounds: strip }), |window| {
            for (x, img) in &p.tiles {
                let b = rect(ox + *x, sy, p.tile_w, sh);
                if let Some(img) = img { let _ = window.paint_image(b, b, Corners::default(), img.clone(), 0, false); }
                if *x > p.s_x { crate::kit::line::grid_v(window, ox + *x, sy, sh, crate::kit::line::Grid::Well); }
            }
        });
        for c in p.cuts_x.iter().map(|c| ox + c).filter(|c| *c >= lx - 2.0 && *c <= lx + lw + 2.0) {
            let x = c.round();
            window.paint_quad(fill(rect(x, sy, theme::LINE_W, pr::CUT_TICK), hex(theme::WARNING)));
            window.paint_quad(fill(rect(x, sy + sh - pr::CUT_TICK, theme::LINE_W, pr::CUT_TICK), hex(theme::WARNING)));
        }
        if let Some(t) = &p.text {
            let lines = wrap_lines(window, t, T_XS, (x1 - x0 - 24.0).max(80.0), 2);
            let lead = T_XS * theme::LEADING;
            for (k, l) in lines.iter().enumerate() {
                text(window, cx, l, x0.max(lx) + theme::SPACE_GAP, sy + sh / 2.0 - lead * lines.len() as f32 / 2.0 + k as f32 * lead, T_XS, hex(theme::FG_2));
            }
        }
    });
}

/// The picture's whole minutes on the ruler's bar row: a 1 pt tick each, no label (D1).
pub(super) fn paint_ruler_tc(window: &mut Window, _cx: &mut App, p: &PictureOv, ox: f32, lx: f32, rx: f32, oy: f32) {
    // Ticks only (Leo 2026-12-05, "do recs" D1): the labels sat on the bar numbers in warning yellow; the toolbar's
    // timecode display and the info bar over the filmstrip say the picture's timecode.
    let y0 = oy + crate::looping::MARKERS_H;
    for x in &p.tc {
        let x = ox + *x;
        if x < lx || x > rx { continue; }
        window.paint_quad(fill(rect(x.round(), y0, theme::LINE_W, RULER_H - theme::LINE_W - crate::looping::MARKERS_H), theme::c(theme::WARNING_MARK)));
    }
}
