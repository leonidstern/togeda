//! The Plan row's painting (canvas.ts drawPlan and drawPlanLocks, Headers.tsx PlanRow): its header, then in the lanes the
//! phrase lines, locked bars, the selected bars, the tension line with its points, the sections with their vibe words
//! and the marks. A child of draw.rs, so it uses the painter's helpers.
use super::*;
use crate::plan_row as pr;

/// The header and lanes. `y` is the row's top, `w` the canvas's width.
pub(super) fn paint_plan(window: &mut Window, cx: &mut App, p: &crate::app::PlanOv, v: View, ox: f32, y: f32, w: f32) {
    let (lx, lw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    let x_of = |tick: f64| lx + ((tick / project::PPQ - v.x_beats) * v.ppb) as f32;
    let claude = person_color("Claude");
    // The header: Claude's color down its edge, the name and the project's key.
    window.paint_quad(fill(rect(ox, y, v.lanes_x(), pr::H), hex(theme::FILL_1_SOLID)));
    window.paint_quad(fill(rect(ox, y, 4.0, pr::H), hex(claude)));
    text(window, cx, "Plan", ox + 12.0, y + 6.0, T_SM, hex(theme::FG));
    if let Some(k) = &p.key {
        let nw = text_width(window, "Plan", T_SM);
        text(window, cx, k, ox + 12.0 + nw + 8.0, y + 7.0, T_XS, hex(theme::FG_2));
    }
    window.paint_quad(fill(rect(ox + v.lanes_x() - 1.0, y, 1.0, pr::H), hex(theme::EDGE)));
    window.paint_quad(fill(rect(ox, y + pr::H - 1.0, w, 1.0), hex(theme::EDGE)));

    let yl = |lv: f64| y + pr::level_y(lv);
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, y, lw, pr::H - 1.0) }), |window| {
        window.paint_quad(fill(rect(lx, y, lw, pr::H - 1.0), hex(theme::SUNK_SOLID)));
        for &t in &p.phrase_ticks {
            let x = x_of(t).round();
            if x < lx - 1.0 || x > lx + lw { continue; }
            window.paint_quad(fill(rect(x, y, 1.0, pr::H - 1.0), hex(theme::FILL_3)));
        }
        for &(s, e) in &p.locks {
            let (x0, x1) = (x_of(s), x_of(e));
            if x1 < lx || x0 > lx + lw { continue; }
            window.paint_quad(fill(rect(x0, y, x1 - x0, pr::H - 1.0), hex(theme::FILL_1)));
            window.paint_quad(fill(rect(x0, y, x1 - x0, 2.0), hex(theme::FG_3)));
            text(window, cx, "Locked from Claude", x0.max(lx) + 5.0, y + pr::H - 20.0, T_XS, hex(theme::FG_2));
        }
        // Selected bars: light blue thin enough that the phrase lines, words and line stay readable through it.
        if let Some((s, e)) = p.sel { let (x0, x1) = (x_of(s), x_of(e)); window.paint_quad(fill(rect(x0, y, x1 - x0, pr::H - 1.0), theme::ca(theme::SEL_TIME, 0.3))); }
        // The tension line: filled under, points as squares.
        if !p.line.is_empty() {
            // What the mix did when Claude last checked: dashed and faint under the plan, until the next edit.
            if p.heard.len() > 1 {
                let mut dash = |a: (f32, f32), b: (f32, f32)| {
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let len = dx.hypot(dy);
                    let mut s = 0.0;
                    while s < len {
                        let mut seg = gpui::PathBuilder::stroke(px(theme::LINE_W));
                        let e = (s + 3.0).min(len);
                        seg.move_to(point(px(a.0 + dx * s / len), px(a.1 + dy * s / len)));
                        seg.line_to(point(px(a.0 + dx * e / len), px(a.1 + dy * e / len)));
                        if let Ok(path) = seg.build() { window.paint_path(path, theme::ca(theme::FG, 0.55)); }
                        s += 5.0;
                    }
                };
                for w in p.heard.windows(2) {
                    let (a, b) = ((x_of(w[0].0), yl(w[0].1)), (x_of(w[1].0), yl(w[1].1)));
                    if a.0 != b.0 || a.1 != b.1 { dash(a, b); }
                }
            }
            let bottom = y + pr::H - pr::BOTTOM + 4.0;
            let mut shade = gpui::PathBuilder::fill();
            let mut stroke = gpui::PathBuilder::stroke(px(theme::RING_W));
            for (i, &(t, lv)) in p.line.iter().enumerate() {
                let pt = point(px(x_of(t)), px(yl(lv)));
                if i == 0 { shade.move_to(point(pt.x, px(bottom))); shade.line_to(pt); stroke.move_to(pt); } else { shade.line_to(pt); stroke.line_to(pt); }
            }
            shade.line_to(point(px(x_of(p.line[p.line.len() - 1].0)), px(bottom)));
            shade.close();
            if let Ok(path) = shade.build() { window.paint_path(path, theme::ca(claude, 0.12)); }
            if let Ok(path) = stroke.build() { window.paint_path(path, hex(claude)); }
            for &(t, lv, hov, drag) in &p.pts {
                let x = x_of(t);
                if x < lx - 6.0 || x > lx + lw + 6.0 { continue; }
                let s = if hov || drag { 7.0 } else { 5.0 };
                window.paint_quad(fill(rect((x - s / 2.0).round(), (yl(lv) - s / 2.0).round(), s, s), hex(if drag { theme::FG } else { crate::kit::theme::Col::solid(claude) })));
                // While dragging, its value beside it.
                if drag { text(window, cx, &format!("{} / 10", pr::fmt(lv)), x + 8.0, yl(lv) - 8.0, T_XS, hex(theme::FG)); }
            }
        }
        // Sections and vibe words: the name, the words beside it when they fit whole, else on a second line.
        for (s, e, name, vibe) in &p.sections {
            let (x0, x1) = (x_of(*s), x_of(*e).min(lx + lw));
            if x1 < lx || x0 > lx + lw { continue; }
            window.paint_quad(fill(rect(x0.round(), y + 2.0, 1.0, 24.0), hex(theme::FG_2)));
            let at = x0.max(lx) + 5.0;
            let room = x1 - at - 6.0;
            let (l1, l2) = (y + 4.0, y + pr::SECS - 12.0);
            text(window, cx, name, at, l1, T_XS, hex(theme::FG));
            if vibe.is_empty() { continue; }
            let nw = text_width(window, name, T_XS);
            let vibe_col = hex(theme::TRACK[8]);
            if text_width(window, &format!("· {vibe}"), T_XS) <= room - nw - 4.0 {
                text(window, cx, &format!("· {vibe}"), at + nw + 4.0, l1, T_XS, vibe_col);
            } else {
                let mut words: Vec<&str> = vibe.split(' ').collect();
                let mut one: Vec<&str> = vec![];
                while !words.is_empty() && text_width(window, &format!("· {}", [one.clone(), vec![words[0]]].concat().join(" ")), T_XS) <= room - nw - 4.0 { one.push(words.remove(0)); }
                if !one.is_empty() { text(window, cx, &format!("· {}", one.join(" ")), at + nw + 4.0, l1, T_XS, vibe_col); }
                if !words.is_empty() { text(window, cx, &words.join(" "), at, l2, T_XS, vibe_col); }
            }
        }
        // Marks are pins: a square on the bar line, its words beside it only when they fit whole before the next pin.
        for (i, (t, words, miss)) in p.marks.iter().enumerate() {
            let x = x_of(*t).round();
            let next = p.marks.get(i + 1).map_or(lx + lw, |m| x_of(m.0));
            if next < lx || x > lx + lw { continue; }
            // A mark the mix missed when Claude last checked is in the warning color.
            let col = hex(if *miss { theme::WARNING } else { theme::FG_2 });
            let words = if *miss { format!("{words} · not heard") } else { words.clone() };
            window.paint_quad(fill(rect(x, y + pr::SECS + 2.0, 1.0, 12.0), col));
            window.paint_quad(quad(rect(x, y + pr::MARKS - pr::PIN, pr::PIN, pr::PIN), Corners::all(px(theme::R1)), col, Edges::default(), transparent_black(), BorderStyle::default()));
            if text_width(window, &words, T_XS) <= next - x - pr::PIN - 10.0 { text(window, cx, &words, x + pr::PIN + 4.0, y + pr::MARKS - 11.0, T_XS, col); }
        }
        // Claude at work: its color glowing over the asked bars, a dashed line where its edit lands, the timer.
        for k in &p.work {
            let (x0, x1) = (x_of(k.s), x_of(k.e));
            if x1 < lx || x0 > lx + lw { continue; }
            window.paint_quad(fill(rect(x0, y, x1 - x0, pr::H - 1.0), theme::ca(claude, 0.16)));
            window.paint_quad(fill(rect(x0, y, 1.0, pr::H - 1.0), hex(claude)));
            window.paint_quad(fill(rect(x1 - 1.0, y, 1.0, pr::H - 1.0), hex(claude)));
            let lxp = k.land.map_or(x1, |t| x_of(t));
            if k.land.is_some() { let mut yy = y; while yy < y + pr::H - 1.0 { window.paint_quad(fill(rect(lxp.round(), yy, 1.0, 3.0), hex(claude))); yy += 5.0; } }
            let tw = text_width(window, &k.label, T_XS) + 8.0;
            window.paint_quad(fill(rect(lxp + 2.0, y + pr::H - 17.0, tw, 13.0), hex(theme::SUNK_SOLID)));
            text(window, cx, &k.label, lxp + 6.0, y + pr::H - 16.0, T_XS, hex(claude));
        }
    });
}

/// Bars locked from Claude seen where they matter: a faint shade down every track under the rows, edges at both ends,
/// and a padlock in the ruler's markers strip at the lock's start. `oy` is the canvas top, `top` where the tracks start.
pub(super) fn paint_plan_locks(window: &mut Window, p: &crate::app::PlanOv, v: View, ox: f32, oy: f32, top: f32, w: f32, h: f32) {
    let (lx, lw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    let x_of = |tick: f64| lx + ((tick / project::PPQ - v.x_beats) * v.ppb) as f32;
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, oy, lw, h) }), |window| {
        for &(s, e) in &p.locks {
            let (x0, x1) = (x_of(s).round(), x_of(e).round());
            if x1 < lx || x0 > lx + lw { continue; }
            window.paint_quad(fill(rect(x0, top, x1 - x0, oy + h - top), theme::ca(theme::FG, 0.05)));
            window.paint_quad(fill(rect(x0, top, 1.0, oy + h - top), theme::ca(theme::FG, 0.25)));
            window.paint_quad(fill(rect(x1 - 1.0, top, 1.0, oy + h - top), theme::ca(theme::FG, 0.25)));
            // The padlock: a 7 x 5 body under a 5 px shackle, clear of the bar numbers.
            let (px0, py0) = (x0.max(lx) + 4.0, oy + crate::looping::MARKERS_H - 8.0);
            window.paint_quad(fill(rect(px0, py0, 7.0, 5.0), hex(theme::FG_2)));
            window.paint_quad(gpui::outline(rect(px0 + 1.5, py0 - 3.5, 4.0, 4.0), hex(theme::FG_2), BorderStyle::default()));
        }
    });
}
