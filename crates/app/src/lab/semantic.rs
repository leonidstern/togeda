//! The semantic tokens beyond colors (Leo 2026-12-04, "do all" on the semantic tokens page): text styles, spacing by
//! purpose, part sizes, opacities, motion and layers, each from design/tokens.json and drawn at its size.
use super::{Lab, say, section};
use crate::kit::theme::{self, TextStyled};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};

fn small(s: impl Into<String>) -> gpui::Div {
    div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.into())
}
fn named(name: &str, what: impl Into<String>) -> gpui::Div {
    div().w(px(theme::P_PANEL_SM)).flex_none().flex().flex_col()
        .child(div().text_style(theme::TS_NAME).text_color(theme::c(theme::FG)).child(name.to_string()))
        .child(small(what))
}

pub fn text_styles(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use theme::*;
    let mut col = div().flex().flex_col().gap(px(SPACE_GAP));
    for (n, t, what) in [("body", TS_BODY, "sentences"),
        ("name", TS_NAME, "a track, plug-in or clip's name"), ("label", TS_LABEL, "a field's label and value"), ("caption", TS_CAPTION, "small notes")] {
        say(lab, format!("Text styles · {n} · {} px · {} · lead {}", t.size, if t.medium { "Medium" } else { "Regular" }, t.lead));
        col = col.child(div().flex().items_start().gap(px(SPACE_GAP))
            .child(named(n, format!("{} px · {} · lead {} · {what}", t.size, if t.medium { "Medium" } else { "Regular" }, t.lead)))
            .child(div().w(px(P_PANEL)).text_style(t).text_color(theme::c(FG)).child("Bring the plug-ins you already own. Two lines show the lead.")));
    }
    section("Text styles: size, weight and line height together (theme::TS_*, .text_style())", col)
}

pub fn spacing(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use theme::*;
    let mut col = div().flex().flex_col().gap(px(SPACE_GAP));
    for (n, v, what) in [("inline", SPACE_INLINE, "inside a control: an icon and its word"), ("tight", SPACE_TIGHT, "between parts of one control group"),
        ("gap", SPACE_GAP, "between controls"), ("section", SPACE_SECTION, "between sections, a sheet's sides"),
        ("row-y", SPACE_ROW_Y, "a list row's top and bottom"), ("pad-panel", SPACE_PAD_PANEL, "inside a panel or sheet")] {
        say(lab, format!("Spacing · {n} · {v} px"));
        col = col.child(div().flex().items_center().gap(px(SPACE_GAP)).child(named(n, format!("{v} px · {what}")))
            .child(div().flex().gap(px(v)).children((0..3).map(|_| div().w(px(H_CTL)).h(px(H_CTL)).rounded(px(R2)).bg(theme::c(FILL_3))))));
    }
    // Insets (Leo 2026-12-04, margin system): one per kind of box, set in its kit container; each box drawn with a title
    // row and a button row, its inset on every side.
    let mut boxes = div().flex().flex_wrap().items_start().gap(px(SPACE_SECTION));
    for (n, v, what) in [("sheet", INSET_SHEET, "sheets, the Settings window"), ("panel", INSET_PANEL, "floating and side panels"),
        ("pop", INSET_POP, "Audio/MIDI menus, the plug-in picker, the pin card"), ("card", INSET_CARD, "a plug-in card's bars, across")] {
        say(lab, format!("Insets · {n} · {v} px"));
        boxes = boxes.child(div().flex().flex_col().gap(px(SPACE_TIGHT)).child(named(n, format!("{v} px · {what}")))
            .child(div().w(px(P_PANEL_SM)).flex().flex_col().gap(px(SPACE_GAP)).p(px(v)).rounded(px(R2)).bg(theme::c(FLOAT))
                .border_1().border_color(crate::kit::line::outline())
                .child(div().text_style(TS_NAME).child("Title"))
                .child(div().flex().justify_end().gap(px(SPACE_GAP)).children((0..2).map(|_| div().w(px(P_NUM)).h(px(H_CTL)).rounded(px(R2)).bg(theme::c(FILL_3)))))));
    }
    div().flex().flex_col().gap(px(SPACE_SECTION))
        .child(section("Spacing by purpose (theme::SPACE_*), on the 2 px grid", col))
        .child(section("Insets: one per kind of box (theme::INSET_*), set in the kit container", boxes))
        .into_any_element()
}

pub fn parts(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use theme::*;
    let mut col = div().flex().flex_col().gap(px(SPACE_TIGHT));
    let groups: [(&str, &[(&str, f32, &str)]); 3] = [
        ("Knobs and icons (S7)", &[("knob", P_KNOB, "a card's knob face"), ("knob-lg", P_KNOB_LG, "a pad's Level"), ("knob-box", P_KNOB_BOX, "a knob's hit box"),
            ("knob-col", P_KNOB_COL, "a card's knob column"), ("icon", P_ICON, "icons"), ("icon-lg", P_ICON_LG, "large icons")]),
        ("Panels and columns (S9)", &[("panel-sm", P_PANEL_SM, "a narrow panel or pop-up"), ("panel", P_PANEL, "a side panel"), ("panel-lg", P_PANEL_LG, "a tool window"), ("sheet", P_SHEET, "a wide sheet"),
            ("label", P_LABEL, "a label column"), ("label-lg", P_LABEL_LG, "a long label column"), ("field", P_FIELD, "a field"), ("num", P_NUM, "a number")]),
        ("Timeline marks (S12)", &[("mark", P_MARK, "an automation point"), ("mark-hot", P_MARK_HOT, "under the pointer"), ("pin", P_PIN, "a comment pin's radius"), ("grab", P_GRAB, "a grab strip"),
            ("flag-w", P_FLAG_W, "a Clip View flag"), ("flag-h", P_FLAG_H, ""), ("loop-strip", P_LOOP_STRIP, "the roll's loop strip"), ("scrollbar", P_SCROLLBAR, ""), ("meter", P_METER, "a card's meter"), ("strip", P_STRIP, "a folded device")]),
    ];
    for (title, items) in groups {
        let mut g = div().flex().flex_col().gap(px(SPACE_TIGHT));
        for (n, v, what) in items.iter() {
            say(lab, format!("Parts · {n} · {v} px"));
            let bar = div().h(px(v.min(H_TRACK))).w(px(*v)).flex_none().rounded(px(R1)).bg(theme::c(FILL_3));
            g = g.child(div().flex().items_center().gap(px(SPACE_GAP)).child(named(n, format!("{v} px{}{what}", if what.is_empty() { "" } else { " · " }))).child(bar));
        }
        col = col.child(section(title, g));
    }
    col.into_any_element()
}

pub fn motion_layers(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use theme::*;
    let mut o = div().flex().flex_col().gap(px(SPACE_TIGHT));
    for (n, v, what) in [("disabled", O_DISABLED, "a control that can't run"), ("dim", O_DIM, "bypassed, stopped, quiet"), ("quiet", O_QUIET, "notes under a name"), ("hover", O_HOVER, "a picture under the pointer")] {
        say(lab, format!("Opacity · {n} · {v}"));
        o = o.child(div().flex().items_center().gap(px(SPACE_GAP)).child(named(n, format!("{v} · {what}")))
            .child(div().opacity(v).px(px(SPACE_GAP)).h(px(H_CTL)).flex().items_center().rounded(px(R2)).bg(theme::c(FILL_3)).text_style(TS_LABEL).text_color(theme::c(FG)).child("Render")));
    }
    let mut m = div().flex().flex_col().gap(px(SPACE_TIGHT));
    for (n, d, what) in [("fast", M_FAST, "a wait shows after"), ("base", M_BASE, "a launching clip blinks"), ("slow", M_SLOW, "a wait stays at least"),
        ("pulse", M_PULSE, "an agent's edit pulses, a wait sweeps")] {
        say(lab, format!("Motion · {n} · {} ms", d.as_millis()));
        m = m.child(named(n, format!("{} ms{}{what}", d.as_millis(), if what.is_empty() { "" } else { " · " })));
    }
    let mut z = div().flex().flex_col().gap(px(SPACE_TIGHT));
    for (n, v, what) in [("float", Z_FLOAT, "the picture window, plug-in pickers"), ("pop", Z_POP, "menus, inline fields"), ("sheet", Z_SHEET, "sheets")] {
        say(lab, format!("Layers · {n} · {v}"));
        z = z.child(named(n, format!("{v} · {what}")));
    }
    let t = theme::theme();
    let uses = named("track uses", format!("ink {} toward the edge · picked {} toward white ({})", t.ink, t.picked, t.name));
    say(lab, format!("Track uses · ink {} · picked {}", t.ink, t.picked));
    div().flex().flex_col()
        .child(section("Opacities (theme::O_*)", o))
        .child(section("Motion (theme::M_*)", m))
        .child(section("Layers (theme::Z_*), lowest first", z))
        .child(section("Track color uses (S8, per theme)", uses))
        .into_any_element()
}
