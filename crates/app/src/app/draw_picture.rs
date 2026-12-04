//! The picture track's painting (web ui/Picture.tsx PictureRow, canvas.ts drawPicture): its header laid out like a
//! track's, the filmstrip of frames from the picture's first frame with the cut marks and a bar over it, and the
//! timecode along the ruler's play strip. A child of draw.rs, so it uses the painter's helpers.
use super::*;
use crate::app::{PicLook, PicSync, PictureOv};
use crate::picture_row as pr;

/// A small box: the fill, its words centered.
fn boxed(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, bg: Hsla, s: &str, col: Hsla) {
    window.paint_quad(quad(b, Corners::all(px(theme::R1)), bg, Edges::default(), transparent_black(), BorderStyle::default()));
    let tw = text_width(window, s, T_XS);
    text(window, cx, s, f32::from(b.origin.x) + (f32::from(b.size.width) - tw) / 2.0, f32::from(b.origin.y) + 2.0, T_XS, col);
}

/// The row: `y` its top (under the ruler), `w` the canvas's width.
pub(super) fn paint_picture(window: &mut Window, cx: &mut App, p: &PictureOv, v: View, ox: f32, y: f32, w: f32) {
    let hw = v.lanes_x();
    let (lx, lw) = (ox + hw, (w - hw).max(0.0));
    // The header: the picture's white line down its edge (Picture.tsx `strip`), then a line per thing.
    window.paint_quad(fill(rect(ox, y, hw, p.h), hex(theme::FILL_1_SOLID)));
    window.paint_quad(fill(rect(ox, y, 3.0, p.h), hex(theme::FG)));
    let cut_w = pr::cut_w(&p.cut);
    let lines: Vec<Option<pr::Part>> = p.lines.iter().map(|l| l.2).collect();
    let parts = pr::parts(HEADER_W, cut_w, &lines);
    let at = |k: pr::Part| parts.iter().find(|q| q.0 == k).map(|q| rect(ox + q.1, y + q.2, q.3, q.4));
    draw_header::text_m(window, cx, "Picture", ox + pr::TEXT_X, y + pr::TOP + 2.0, T_SM, hex(theme::FG));
    if let Some(b) = at(pr::Part::Cut) {
        window.paint_quad(quad(b, Corners::all(px(theme::R1)), hex(theme::FILL_3_SOLID), Edges::default(), transparent_black(), BorderStyle::default()));
        text(window, cx, &p.cut, f32::from(b.origin.x) + 6.0, f32::from(b.origin.y) + 1.0, T_XS, hex(theme::FG));
        // ▾
        let (cx0, cy0) = (f32::from(b.origin.x) + f32::from(b.size.width) - 9.0, f32::from(b.origin.y) + 7.0);
        let mut pb = gpui::PathBuilder::fill();
        pb.move_to(point(px(cx0 - 3.0), px(cy0)));
        pb.line_to(point(px(cx0 + 3.0), px(cy0)));
        pb.line_to(point(px(cx0), px(cy0 + 3.0)));
        if let Ok(path) = pb.build() { window.paint_path(path, hex(theme::FG_2)); }
    }
    if let Some(b) = at(pr::Part::Chat) {
        draw_header::chat_button(window, cx, (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)), p.chat.0, p.chat.1);
    }
    // The file's name: a button on the page's color that opens the track's menu.
    if let Some(b) = at(pr::Part::Name) {
        window.paint_quad(quad(b, Corners::all(px(theme::R1)), hex(theme::PAGE), Edges::default(), transparent_black(), BorderStyle::default()));
        let words = wrap_lines(window, &p.name, T_XS, f32::from(b.size.width) - 12.0, 1);
        // A name too long for the button is cut at its edge (one line, as Picture.tsx's button).
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            text(window, cx, words.first().map_or("", |s| s.as_str()), f32::from(b.origin.x) + 6.0, f32::from(b.origin.y) + 2.0, T_XS, hex(theme::FG));
        });
    }
    text(window, cx, &p.info, ox + pr::TEXT_X, y + pr::line_y(2) + 3.0, T_XS, hex(theme::FG_2));
    for (k, (s, look, part)) in p.lines.iter().enumerate() {
        let ly = y + pr::line_y(3 + k);
        let col = match look { PicLook::Dim => theme::FG_2, PicLook::Warn => theme::WARNING, PicLook::Add => theme::FG_3 };
        if part.is_some() {
            let bw = (HEADER_W - 6.0 - 2.0 * pr::BOX_W - pr::GAP - pr::TEXT_X - 6.0).max(40.0);
            let b = rect(ox + pr::TEXT_X, ly, bw, pr::LINE - 2.0);
            if *look == PicLook::Add {
                window.paint_quad(quad(b, Corners::all(px(theme::R1)), transparent_black(), Edges::all(px(theme::LINE_W)), hex(theme::PAGE), BorderStyle::default()));
            } else {
                window.paint_quad(quad(b, Corners::all(px(theme::R1)), hex(theme::PAGE), Edges::default(), transparent_black(), BorderStyle::default()));
            }
            let words = wrap_lines(window, s, T_XS, bw - 12.0, 1);
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                text(window, cx, words.first().map_or("", |s| s.as_str()), ox + pr::TEXT_X + 6.0, ly + 2.0, T_XS, hex(col));
            });
        } else {
            text(window, cx, s, ox + pr::TEXT_X, ly + 3.0, T_XS, hex(col));
        }
    }
    // Show and Lock, lit when on; the offset and the Sync box under them.
    let toggle = |window: &mut Window, cx: &mut App, k: pr::Part, s: &str, on: bool| if let Some(b) = at(k) {
        boxed(window, cx, b, if on { hex(theme::ACCENT) } else { hex(theme::FILL_2_TWICE_SOLID) }, s, if on { hex(theme::ON_ACCENT) } else { hex(theme::FG) });
    };
    toggle(window, cx, pr::Part::Show, "Show", p.show);
    toggle(window, cx, pr::Part::Lock, "Lock", p.lock);
    if let Some(b) = at(pr::Part::Offset) {
        window.paint_quad(quad(b, Corners::all(px(theme::R1)), hex(theme::PAGE), Edges::all(px(theme::LINE_W)), hex(theme::FILL_2_SOLID), BorderStyle::default()));
        let tw = text_width(window, &p.offset, T_XS);
        text(window, cx, &p.offset, f32::from(b.origin.x) + (f32::from(b.size.width) - tw) / 2.0, f32::from(b.origin.y) + 2.0, T_XS, hex(theme::FG));
    }
    if let Some(b) = at(pr::Part::Sync) {
        match &p.sync {
            Some((s, PicSync::Off)) => boxed(window, cx, b, hex(theme::DANGER), s, hex(theme::WHITE)),
            Some((s, PicSync::In)) => boxed(window, cx, b, hex(theme::FILL_2_TWICE_SOLID), s, hex(theme::FG)),
            Some((s, PicSync::None)) => boxed(window, cx, b, hex(theme::FILL_2_TWICE_SOLID), s, hex(theme::FG_3)),
            None => boxed(window, cx, b, hex(theme::FILL_2_TWICE_SOLID), "Sync", hex(theme::FG_3)),
        }
    }
    window.paint_quad(fill(rect(ox + hw - 1.0, y, 1.0, p.h), hex(theme::EDGE)));
    window.paint_quad(fill(rect(ox, y + p.h - 1.0, w, 1.0), hex(theme::EDGE)));

    // The lane: the filmstrip from the picture's first frame to its last, a bar over it, the cut marks.
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, y, lw, p.h - 1.0) }), |window| {
        window.paint_quad(fill(rect(lx, y, lw, p.h - 1.0), hex(theme::FILL_1_SOLID)));
        // The overlay's x values are the canvas's own (no origin); the canvas sits at `ox` in the window.
        let (s_x, e_x) = (ox + p.s_x, ox + p.e_x);
        let (x0, x1) = (s_x.max(lx - 2.0), e_x.min(lx + lw + 2.0));
        if x1 <= x0 { return; }
        let sy = y + pr::PAD + pr::HEAD;
        let sh = p.h - 2.0 * pr::PAD - pr::HEAD - 1.0;
        window.paint_quad(fill(rect(x0, y + pr::PAD, x1 - x0, pr::HEAD), hex(theme::FG_2)));
        window.paint_quad(fill(rect(x0, sy, x1 - x0, sh), hex(theme::EDGE)));
        window.with_content_mask(Some(ContentMask { bounds: rect(s_x, sy, (e_x - s_x).max(0.0), sh) }), |window| {
            for (x, img) in &p.tiles {
                let b = rect(ox + *x, sy, p.tile_w - 1.0, sh);
                match img {
                    Some(img) => { let _ = window.paint_image(b, b, Corners::default(), img.clone(), 0, false); }
                    None => window.paint_quad(fill(b, hex(theme::FILL_2_SOLID))),
                }
            }
        });
        for c in p.cuts_x.iter().map(|c| ox + c).filter(|c| *c >= lx - 2.0 && *c <= lx + lw + 2.0) {
            // K5: short yellow ticks at the row's top and bottom, the frames between them untouched.
            let (x, top, bottom) = (c.round() - 1.0, y + pr::PAD, y + p.h - pr::PAD - 1.0);
            window.paint_quad(fill(rect(x, top, 2.0, 6.0), hex(theme::WARNING)));
            window.paint_quad(fill(rect(x, bottom - 6.0, 2.0, 6.0), hex(theme::WARNING)));
        }
        if let Some(t) = &p.text {
            let lines = wrap_lines(window, t, T_SM, (x1 - x0 - 24.0).max(80.0), 2);
            for (k, l) in lines.iter().enumerate() {
                text(window, cx, l, x0.max(lx) + 12.0, sy + sh / 2.0 - 9.0 * lines.len() as f32 + k as f32 * 18.0, T_SM, hex(theme::WHITE));
            }
        }
    });
}

/// The picture's timecode on the ruler's play strip (pictureEdit.ts rulerTc): a faint yellow tick and its label.
pub(super) fn paint_ruler_tc(window: &mut Window, cx: &mut App, p: &PictureOv, ox: f32, lx: f32, rx: f32, oy: f32) {
    let y0 = oy + crate::looping::MARKERS_H;
    for (x, label) in &p.tc {
        let x = &(ox + *x);
        if *x < lx || *x > rx { continue; }
        window.paint_quad(fill(rect(x.round(), y0, 1.0, RULER_H - 1.0 - crate::looping::MARKERS_H), theme::ca(theme::WARNING, 0.35)));
        text(window, cx, label, x.round() + 4.0, y0 + 1.0, T_XS, theme::ca(theme::WARNING, 0.85));
    }
}
