//! The section notes band's painting (timeline_notes.rs): a "Notes for Agents" header, then in the lanes each section's
//! note wrapped in its width, and sections locked from Claude shaded down every track. A child of draw.rs, so it uses
//! the painter's helpers.
use super::*;
use crate::app::timeline_notes::{band_h, NotesOv, LINE_H, MOST_LINES, PAD};

/// The header and lanes. `y` is the band's top, `w` the canvas's width.
pub(super) fn paint_notes(window: &mut Window, cx: &mut App, p: &NotesOv, v: View, ox: f32, y: f32, w: f32) {
    let h = band_h(p.lines);
    let (lx, lw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    let x_of = |tick: f64| lx + ((tick / project::PPQ - v.x_beats) * v.ppb) as f32;
    window.paint_quad(fill(rect(ox, y, v.lanes_x(), h), hex(theme::FILL_1_SOLID)));
    window.paint_quad(fill(rect(ox, y, 4.0, h), hex(person_color("Claude"))));
    text(window, cx, "Notes for Agents", ox + 12.0, y + PAD, T_XS, hex(theme::FG_2));
    window.paint_quad(fill(rect(ox + v.lanes_x() - 1.0, y, 1.0, h), hex(theme::EDGE)));
    window.paint_quad(fill(rect(ox, y + h - 1.0, w, 1.0), hex(theme::EDGE)));
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, y, lw, h - 1.0) }), |window| {
        window.paint_quad(fill(rect(lx, y, lw, h - 1.0), hex(theme::SUNK_SOLID)));
        for s in &p.secs {
            let (x0, x1) = (x_of(s.s).round(), x_of(s.e).round());
            if x1 < lx || x0 > lx + lw { continue; }
            window.paint_quad(fill(rect(x0, y, 1.0, h - 1.0), hex(theme::FILL_3)));
            if s.text.is_empty() { continue; }
            // Text starts where the section's visible part does, so a long section's note stays in view.
            let tx = x0.max(lx) + 5.0;
            let lines = wrap_lines(window, &s.text, T_XS, (x1.min(lx + lw) - tx - 5.0).max(24.0), MOST_LINES);
            window.with_content_mask(Some(ContentMask { bounds: rect(x0, y, (x1 - x0).max(0.0), h - 1.0) }), |window| {
                for (i, l) in lines.iter().enumerate() {
                    let locked_part = s.locked && i == 0;
                    text(window, cx, l, tx, y + PAD + i as f32 * LINE_H - 1.0, T_XS, hex(if locked_part { theme::FG } else { theme::FG_2 }));
                }
            });
        }
    });
}

/// Sections locked from Claude seen where they matter: a faint shade down every track under the rows and edges at both
/// ends. `top` is where the tracks start.
pub(super) fn paint_note_locks(window: &mut Window, p: &NotesOv, v: View, ox: f32, oy: f32, top: f32, w: f32, h: f32) {
    let (lx, lw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    let x_of = |tick: f64| lx + ((tick / project::PPQ - v.x_beats) * v.ppb) as f32;
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, oy, lw, h) }), |window| {
        for s in p.secs.iter().filter(|s| s.locked) {
            let (x0, x1) = (x_of(s.s).round(), x_of(s.e).round());
            if x1 < lx || x0 > lx + lw { continue; }
            window.paint_quad(fill(rect(x0, top, x1 - x0, oy + h - top), theme::ca(theme::FG, 0.05)));
            window.paint_quad(fill(rect(x0, top, 1.0, oy + h - top), theme::ca(theme::FG, 0.25)));
            window.paint_quad(fill(rect(x1 - 1.0, top, 1.0, oy + h - top), theme::ca(theme::FG, 0.25)));
        }
    });
}
