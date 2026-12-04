//! The lab's pages: the design system's foundations (tokens) and every control of `src/kit/`, each in the states its
//! API has. Hover and pressed are live in the window; the pictures show what the API sets (tone, off, working, sizes)
//! and, on Focus ring, the keyboard's ring.
use super::{Grid, Group, Lab, Page, say, section};
use crate::kit::{self, Push, Seg, Select, Tone, Tool, icon::Icon, menu::{MenuItem, Swatch}, theme};
use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, canvas, div, prelude::*, px};

pub static PAGES: &[Page] = &[
    Page { name: "Colors", group: Group::Foundations, covers: &["theme"], keys: "",
        about: "Every color token from design/tokens.json: hard surfaces, soft fills over the page, text, status, the timeline's own, and the track colors with their dark label.", draw: colors },
    Page { name: "Type and sizes", group: Group::Foundations, covers: &["theme"], keys: "",
        about: "One font, six sizes, Regular and Medium only, tabular digits and the true minus; control heights, corners, spacing steps and the two shadows.", draw: type_sizes },
    Page { name: "Lines", group: Group::Foundations, covers: &["line"], keys: "",
        about: "The line system: seven roles, every one 1 pt in a line token, drawn through kit::line. Each on the page and on a fill, then six times as big.", draw: super::lines::lines },
    Page { name: "Text styles", group: Group::Foundations, covers: &[], keys: "",
        about: "Named text styles: size, weight and line height together, each with two lines of words.", draw: super::semantic::text_styles },
    Page { name: "Spacing", group: Group::Foundations, covers: &[], keys: "",
        about: "Spacing by purpose: each role and three controls that far apart; then the four insets, one per kind of box.", draw: super::semantic::spacing },
    Page { name: "Parts", group: Group::Foundations, covers: &[], keys: "",
        about: "One control's own sizes: knobs, icons, panels, columns and the timeline's marks, each drawn at its size.", draw: super::semantic::parts },
    Page { name: "Opacity, motion and layers", group: Group::Foundations, covers: &[], keys: "",
        about: "Dimming strengths on a button, durations, what draws over what, and the theme's track color uses.", draw: super::semantic::motion_layers },
    Page { name: "Icons", group: Group::Foundations, covers: &["icon", "glyph"], keys: "",
        about: "The icon set (1 px line drawings, filled for the transport) and the small glyphs of cards, plain, lit and grey.", draw: icons },
    Page { name: "Push", group: Group::Kit, covers: &["button"], keys: "Space or Return presses it once Tab reached it; Return presses a sheet's Main",
        about: "A text button. Plain, Lit (a toggle that is on), Main (the one blue action of a sheet), Danger (red words).", draw: push },
    Page { name: "Tool", group: Group::Kit, covers: &["button"], keys: "Space or Return",
        about: "A small square button with a glyph, and its full name beside it when there is room.", draw: tool },
    Page { name: "Checkbox", group: Group::Kit, covers: &["check"], keys: "Space",
        about: "A box and its label; the label clicks it too.", draw: checkbox },
    Page { name: "Seg", group: Group::Kit, covers: &["seg"], keys: "Left and Right pick the next item",
        about: "A segmented control: one of a few, all visible. The picked item is lighter, never blue.", draw: seg },
    Page { name: "Select", group: Group::Kit, covers: &["select"], keys: "Space or Return opens it",
        about: "A drop-down. In the Mac app it opens the Mac's own menu under it, at least as wide, with a check on the pick; here the kit's drawn menu.", draw: select },
    Page { name: "Text field", group: Group::Kit, covers: &["field"], keys: "Return sends, Esc cancels, Option and Cmd arrows, Cmd+A, Cmd+Z",
        about: "A one-line field: placeholder, typed text, a selection, a refused value, a number, a name longer than the field.", draw: field },
    Page { name: "Menu", group: Group::Kit, covers: &["menu"], keys: "Arrows, Return, Esc",
        about: "Menu rows as MenuItem builds them. The Mac app shows them as the Mac's NSMenu; Linux and tests draw this one.", draw: menu },
    Page { name: "List rows", group: Group::Kit, covers: &["row"], keys: "",
        about: "A list row (title, second line, right words, color, indent, selected, dim) and a group's open or closed head.", draw: rows },
    Page { name: "Sheet", group: Group::Kit, covers: &["sheet"], keys: "Return presses Main, Esc closes, Tab stays inside",
        about: "A dialog over the window: float grey, 2 px corners, the sheet shadow, its title in Title size Medium, labeled rows.", draw: sheet },
    Page { name: "Knob", group: Group::Kit, covers: &["knob"], keys: "Up and Down step, Shift finer, Home and End (on a focused knob in the app; here, drag)",
        about: "The one knob drawing of the mixer and plug-in cards: a 270° arc, the accent from its zero to the value. Drag the live one.", draw: knob },
    Page { name: "Meter", group: Group::Kit, covers: &["meter"], keys: "",
        about: "Two bars in the meter well, green to the level, red above 0 dB, on the fader's scale.", draw: meter },
    Page { name: "M and S boxes", group: Group::Kit, covers: &["toggle"], keys: "",
        about: "The activator (the track's number: lit while it plays, grey when muted) and S (solo for this person, a ring when Solo Safe).", draw: toggles },
    Page { name: "Wait", group: Group::Kit, covers: &["wait"], keys: "",
        about: "Work in progress: nothing for the first 150 ms, then a line runs along the bottom edge and stays at least 400 ms.", draw: wait },
    Page { name: "Value", group: Group::Kit, covers: &["value"], keys: "",
        about: "A read-only value: a dim label and the value in white tabular digits in a near-black box, never blue.", draw: value },
    Page { name: "Scroll bar", group: Group::Kit, covers: &["scroll"], keys: "",
        about: "A list's 4 px square bar at its right edge, only when the list holds more than it shows: how much shows and where.", draw: scroll_bar },
    Page { name: "States", group: Group::Kit, covers: &["states", "fader"], keys: "",
        about: "Every kit control in every state of the state contract (kit/states.rs): rest, hover, pressed, focus (Tab only), disabled, selected or on, and mixed where a value can differ across a selection. Each cell is the control drawn in that state; every state draws from the state tokens only.", draw: super::states_page::states },
    Page { name: "Focus ring", group: Group::Kit, covers: &["focus"], keys: "Tab and Shift+Tab move, Space or Return press",
        about: "With the Mac's Keyboard Navigation on, Tab reaches every control and a 1 px accent ring shows on it; a mouse press never takes the keyboard.", draw: focus },
    Page { name: "Waveforms", group: Group::Timeline, covers: &[], keys: "",
        about: "Clips as the arrangement paints them (app/draw.rs), from made-up sounds at 120 BPM: the track colors, a clip's states and track heights.", draw: super::waves::waveforms },
    Page { name: "Waveform options", group: Group::Timeline, covers: &[], keys: "",
        about: "Proposals to pick from: zoom scales and ink colors for the waveforms, drawn from the same made-up sounds. Z1 and C1 are today's.", draw: super::waves::waveform_options },
    Page { name: "Ruler options", group: Group::Timeline, covers: &[], keys: "",
        about: "Proposals to pick from: how the ruler marks its bar numbers (N1-N6) and how the picture's cut marks are drawn (K1-K6). N1 and K1 are today's.", draw: super::ruler_opts::ruler_options },
    Page { name: "Line options", group: Group::Timeline, covers: &[], keys: "",
        about: "Proposals to pick from: fades (F), clip gain and automation lines (G) and the tempo track's line (T), each with today's look first.", draw: super::line_opts::line_options },
    Page { name: "Toolbar options", group: Group::Timeline, covers: &[], keys: "",
        about: "Proposals to pick from: the toolbar's displays (D) and an icon for Automation (A). D1 and A1 are today's.", draw: super::bar_opts::toolbar_options },
    Page { name: "Track color options", group: Group::Timeline, covers: &[], keys: "",
        about: "Track palettes to pick from, as swatches and as clips with their waveforms. P1 is today's.", draw: super::color_opts::color_options },
    Page { name: "Piano roll options", group: Group::Timeline, covers: &[], keys: "",
        about: "The piano roll's parts to pick from: note shapes (N-), velocity lane shades (V-), grid (G-), left panel (L), keys (K), grid (G), notes (N), velocity lane (V). The first of each is today's.", draw: super::roll_opts::roll_options },
    Page { name: "Roll parts", group: Group::Timeline, covers: &[], keys: "",
        about: "The two drawings the piano roll and Clip View add to the card system's parts (pick 17): Keys (44 pt; pads 76 on a drum track) and the Brace (the loop as a 4 pt filled strip).", draw: roll_parts },
    Page { name: "Session View options", group: Group::Timeline, covers: &[], keys: "",
        about: "The Session View smaller and with thin lines, to pick from. S1 is today's.", draw: super::sess_opts::session_options },
    Page { name: "Canvas options", group: Group::Timeline, covers: &[], keys: "",
        about: "The arrangement's canvas (lanes, lines, grid) to pick from, behind the same clips. C1 is today's.", draw: super::canvas_opts::canvas_options },
    Page { name: "MIDI Map options", group: Group::Timeline, covers: &[], keys: "",
        about: "The MIDI menu's Map tab packed tighter, to pick from. MP1 is today's, MP6 Live's MIDI Map Mode.", draw: super::map_opts::map_options },
    Page { name: "Debossed lines", group: Group::Timeline, covers: &[], keys: "",
        about: "Where the editor's solid black lines could be debossed like the line between tracks: each place now, then debossed, each beside a 6x magnifier.", draw: super::line_deboss::line_deboss },
    Page { name: "Clip selection options", group: Group::Timeline, covers: &[], keys: "",
        about: "Ways to draw a selected clip, to pick from: an audio and a MIDI clip selected beside the same clips not selected. S1 is today's.", draw: super::select_opts::select_options },
    Page { name: "Playhead options", group: Group::Timeline, covers: &[], keys: "",
        about: "Playhead designs to pick from, over the arrangement and the piano roll. PH1 is today's.", draw: super::playhead_opts::playhead_options },
    Page { name: "Track header options", group: Group::Timeline, covers: &[], keys: "",
        about: "Track header redesigns with fewer black lines, to pick from: Drums, Bass (MIDI) and Keys in each, at real size and twice as big. H1 is today's.", draw: super::header_opts::header_options },
    Page { name: "Overview box options", group: Group::Timeline, covers: &[], keys: "",
        about: "Colors for the overview's view box to pick from, each the whole strip at real size. O1 is today's blue.", draw: super::overview_opts::overview_box_options },
    Page { name: "Browser row options", group: Group::Timeline, covers: &[], keys: "",
        about: "List rows for the browser to pick from, on Projects (with a short Plug-ins list) and Sections at the panel's real width. R1 is today's.", draw: super::browser_rows::browser_row_options },
    Page { name: "Lighter panels", group: Group::Timeline, covers: &[], keys: "",
        about: "Panels that still have the heavy look the track headers lost with H6, each part now and then lighter: no black inside, fields fill-3 with no frame, lists on fill-1 rows, dividers debossed.", draw: super::panels_light::panels_light },
    Page { name: "Plug-in card system", group: Group::Timeline, covers: &[], keys: "",
        about: "One anatomy for every plug-in card (title bar, sound line, a body of 56 pt units, foot) with kit controls only: six ways to lay cards out (CA-CF) for an EQ, compressor, reverb, synth, kit and user device, and five ways for Ask Agent to build a look (AA-AE).", draw: super::card_system::card_system },
];

fn ink() -> gpui::Hsla { theme::c(theme::FG_2) }
fn small(s: impl Into<String>) -> gpui::Div { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.into()) }
fn wrap() -> gpui::Div { div().flex().flex_wrap().gap(theme::sp(3.)) }

// Foundations

/// WCAG contrast of two colors (track colors against the page's dark ink).
fn contrast(a: u32, b: u32) -> f32 {
    let lum = |c: u32| {
        let ch = |v: u32| { let s = v as f32 / 255.0; if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) } };
        0.2126 * ch((c >> 16) & 255) + 0.7152 * ch((c >> 8) & 255) + 0.0722 * ch(c & 255)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn swatch(lab: &mut Lab, name: &'static str, col: theme::Col, what: &'static str) -> AnyElement {
    let ok = theme::OKLCH.iter().find(|o| o.0 == name).map(|o| if o.2.is_empty() { format!(" · {}", o.1) } else { format!(" · {} · P3 {}", o.1, o.2) }).unwrap_or_default();
    say(lab, format!("Colors · {name} · {}{ok}", if col.a < 1.0 { format!("{} {:.0} %", if col.rgb == 0 { "black" } else { "white" }, col.a * 100.0) } else { format!("#{:06x}", col.rgb) }));
    div().flex().flex_col().gap(theme::sp(1.)).w(px(theme::H_TRACK * 2.0))
        .child(div().h(px(theme::H_BAR)).rounded(px(theme::R2)).bg(theme::c(theme::PAGE)).border_1().border_color(theme::c(theme::EDGE))
            .child(div().size_full().rounded(px(theme::R2)).bg(theme::c(col))))
        .child(div().text_size(px(theme::T_XS)).child(name))
        .child(small(if col.a < 1.0 { format!("{} {:.0} %", if col.rgb == 0 { "black" } else { "white" }, col.a * 100.0) } else { format!("#{:06x}", col.rgb) }))
        .children(theme::OKLCH.iter().find(|o| o.0 == name).map(|o| small(o.1)))
        .children(theme::OKLCH.iter().find(|o| o.0 == name && !o.2.is_empty()).map(|o| small(format!("P3 screens: {}", o.2))))
        .child(small(what))
        .into_any_element()
}

fn colors(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use theme::*;
    let groups: [(&str, &[(&'static str, Col, &'static str)]); 10] = [
        ("Hard surfaces", &[("page", PAGE, "the page, lanes, fields"), ("float", FLOAT, "menus, pop-ups, sheets"), ("edge", EDGE, "lines between parts")]),
        ("Soft fills, over the page", &[("fill-1", FILL_1, "browser, take lanes, ruler"), ("fill-2", FILL_2, "toolbar, headers, a selected row"), ("fill-3", FILL_3, "buttons"), ("fill-4", FILL_4, "a picked segment, a lit toggle"), ("sunk", SUNK, "meters, Main's lane")]),
        ("Text", &[("fg", FG, "words"), ("fg-2", FG_2, "secondary words"), ("fg-3", FG_3, "tertiary, placeholders")]),
        ("Status", &[("accent", ACCENT, "on or selected, nothing else"), ("level", LEVEL, "meters"), ("warning", WARNING, "problems, squash"), ("danger", DANGER, "problems; Delete, End")]),
        ("Timeline", &[("ruler-tick", RULER_TICK, "the ruler"), ("ruler-text", RULER_TEXT, "the ruler's numbers"), ("sel-time", SEL_TIME, "selected time"), ("insert", INSERT, "the insert line"), ("fade-handle", FADE_HANDLE, "fade handles")]),
        ("Solid twins, for what is drawn over content", &[("sunk-solid", SUNK_SOLID, ""), ("fill-1-solid", FILL_1_SOLID, ""), ("fill-2-solid", FILL_2_SOLID, ""), ("fill-2-twice", FILL_2_TWICE_SOLID, "a segment track on a panel"), ("fill-3-solid", FILL_3_SOLID, "a button on a panel"), ("fill-4-solid", FILL_4_SOLID, "a picked segment on its track")]),
        ("States (S1)", &[("hover", HOVER, "a control or row under the pointer"), ("pressed", PRESSED, "being pressed"), ("row-hover", ROW_HOVER, "a list row"), ("zebra", ZEBRA, "every other bar")]),
        ("Accent and signal washes (S3)", &[("accent-wash", ACCENT_WASH, "a selected row or cell"), ("accent-pick", ACCENT_PICK, "can be picked or mapped, a selected key"), ("accent-strong", ACCENT_STRONG, "picked and held"), ("warning-wash", WARNING_WASH, "behind a warning"), ("warning-mark", WARNING_MARK, "a warning's mark"), ("sel-wash", SEL_WASH, "selected time over a lane"), ("sel-edge", SEL_EDGE, "its edge")]),
        ("Scrims (S4) and veils (S8)", &[("scrim", SCRIM, "behind a sheet, outside what is seen"), ("on-picture", ON_PICTURE, "under words over video"), ("halo", HALO, "under a mark or curve"), ("veil", VEIL, "over a muted clip")]),
        ("Meter zones (S13)", &[("meter", METER, "a level"), ("meter-clip", METER_CLIP, "above 0 dB")]),
    ];
    let mut out = div().flex().flex_col();
    for (title, toks) in groups {
        let mut w = wrap();
        for (n, c, what) in toks.iter() { w = w.child(swatch(lab, n, *c, what)); }
        out = out.child(section(title, w));
    }
    // Track colors: each with the page's dark label, its contrast, and whether a menu still offers it.
    let mut w = wrap();
    for (i, rgb) in TRACK.iter().enumerate() {
        let kept = project::KEPT.contains(&(i as i64));
        let k = contrast(*rgb, PAGE.rgb);
        say(lab, format!("Colors · track {} · #{rgb:06x} · {k:.1}:1{}", i + 1, if kept { "" } else { " · retired" }));
        w = w.child(div().flex().flex_col().gap(theme::sp(1.)).w(px(H_TRACK * 2.0))
            .child(div().h(px(H_CTL)).px(theme::sp(1.5)).flex().items_center().rounded(px(R2)).bg(theme::c(*rgb)).text_color(theme::c(PAGE)).text_size(px(T_XS)).child(format!("Audio {}", i + 1)))
            .child(small(format!("#{rgb:06x} · {k:.1}:1")))
            .child(small(if kept { "in the menus" } else { "retired: shows as slate blue" })));
    }
    out.child(section("Track colors with the dark label (4.5:1 or better)", w)).into_any_element()
}

fn type_sizes(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use theme::*;
    let mut t = div().flex().flex_col().gap(theme::sp(2.));
    for (name, sz) in [("base", T_BASE), ("xs", T_XS), ("micro", T_MICRO), ("nano", T_NANO)] {
        for (wn, w) in [("Regular", FontWeight::NORMAL), ("Medium", FontWeight::MEDIUM)] {
            say(lab, format!("Type · {name} {sz} px · {wn}"));
            t = t.child(div().flex().items_baseline().gap(theme::sp(3.))
                .child(div().w(px(H_TRACK * 1.5)).flex_none().child(small(format!("{name} · {sz} · {wn}"))))
                .child(div().text_size(px(sz)).font_weight(w).child("Bring the plug-ins you already own. 1:04.250")));
        }
    }
    let nums = div().flex().flex_col().gap(theme::sp(1.)).text_size(px(T_BASE))
        .child(div().font_features(gpui::FontFeatures::default()).child("Proportional  111.11  −6.0 dB  120 BPM  (not used)")) // ds-ok: the proportional digits the lab compares with
        .child(div().child("Tabular        111.11  −6.0 dB  120 BPM"))
        .child(div().child("Tabular        888.88  +0.1 dB  088 BPM"));
    let mut heights = div().flex().items_end().gap(theme::sp(3.));
    for (n, h) in [("ctl-xs", H_CTL_XS), ("ctl-sm", H_CTL_SM), ("ctl", H_CTL), ("bar", H_BAR), ("toolbar", H_TOOLBAR), ("ruler", H_RULER), ("track", H_TRACK)] {
        say(lab, format!("Sizes · height {n} · {h} px"));
        heights = heights.child(div().flex().flex_col().gap(theme::sp(1.)).child(div().w(px(H_BAR)).h(px(h)).bg(theme::c(FILL_3)).rounded(px(R2))).child(small(format!("{n} {h}"))));
    }
    let corner = |b: gpui::Div, n: &'static str| div().flex().items_center().gap(theme::sp(2.)).child(b.bg(theme::c(FILL_4))).child(small(n));
    let corners = div().flex().gap(theme::sp(4.))
        .child(corner(div().size(px(H_CTL_XS)).rounded(px(R1)), "R1 · parts 20 px and under"))
        .child(corner(div().size(px(H_CTL)).rounded(px(R2)), "R2 · controls, menus, clips"))
        .child(corner(div().size(px(H_CTL_SM)).rounded(theme::round(H_CTL_SM)), "round · avatars, dots"));
    let mut steps = div().flex().flex_col().gap(theme::sp(1.));
    for s in [0.5f32, 1., 1.5, 2., 3., 4., 6., 8.] {
        steps = steps.child(div().flex().items_center().gap(theme::sp(2.)).child(div().w(px(H_TRACK)).child(small(format!("sp({s}) · {} px", s * 4.0)))).child(div().h(px(H_CTL_XS / 2.0)).w(theme::sp(s)).bg(theme::c(ACCENT))));
    }
    let shadows = div().flex().gap(theme::sp(8.)).p(theme::sp(4.)).bg(theme::c(PAGE))
        .child(div().w(px(H_TRACK * 2.0)).h(px(H_TRACK)).rounded(px(R2)).bg(theme::c(FLOAT)).border_1().border_color(theme::ca(WHITE, 0.08)).shadow(theme::shadow_pop()).p(theme::sp(2.)).child(small("pop: menus")))
        .child(div().w(px(H_TRACK * 2.0)).h(px(H_TRACK)).rounded(px(R2)).bg(theme::c(FLOAT)).border_1().border_color(theme::ca(WHITE, 0.08)).shadow(theme::shadow_sheet()).p(theme::sp(2.)).child(small("sheet: dialogs")));
    div().flex().flex_col()
        .child(section(&format!("Type: {}", theme::font_family()), t))
        .child(section("Every number uses tabular digits and a true minus sign", nums))
        .child(section("Heights", heights))
        .child(section("Corners", corners))
        .child(section("Spacing (4 px a step)", steps))
        .child(section("Shadows", shadows))
        .into_any_element()
}

const ICONS: &[Icon] = &[
    Icon::Play, Icon::Stop, Icon::Record, Icon::Loop, Icon::Comment, Icon::History, Icon::Share, Icon::Export, Icon::Import, Icon::Bug,
    Icon::Sidebar, Icon::Gauge, Icon::Midi, Icon::Keyboard, Icon::ViewArrange, Icon::ViewSession, Icon::UpDown, Icon::Chevron, Icon::Headphones,
    Icon::Projects, Icon::Wave, Icon::Mic, Icon::Plug, Icon::Section, Icon::Library, Icon::Folder, Icon::Close, Icon::Dots, Icon::Pin,
    Icon::Search, Icon::PlaySm, Icon::StopSm, Icon::Sparkle,
];

fn icons(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let mut w = wrap();
    for (i, ic) in ICONS.iter().enumerate() {
        say(lab, format!("Icons · {}", ic.name()));
        w = w.child(div().flex().flex_col().items_center().gap(theme::sp(1.)).w(px(theme::H_TRACK * 1.25))
            .child(div().flex().gap(theme::sp(1.))
                .child(kit::icon::button(("lab-icon", i), *ic, ic.name(), false, false))
                .child(kit::icon::button(("lab-icon-on", i), *ic, ic.name(), true, false))
                .child(div().size(px(theme::H_CTL_SM)).flex().items_center().justify_center().text_color(theme::c(theme::FG_3)).child(kit::icon::glyph(*ic, 16))))
            .child(small(ic.name())));
    }
    let mut g = wrap();
    for (n, gl, turn) in [("chevron", Icon::Chevron, 0.0), ("chevron right", Icon::Chevron, -90.0), ("swap", Icon::Swap, 0.0), ("dots", Icon::Dots, 0.0), ("info", Icon::Info, 0.0), ("save", Icon::Save, 0.0), ("plus", Icon::Plus, 0.0)] {
        say(lab, format!("Icons · glyph {n}"));
        g = g.child(div().flex().flex_col().items_center().gap(theme::sp(1.)).w(px(theme::H_TRACK * 1.25))
            .child(div().flex().gap(theme::sp(2.)).child(kit::icon::turned(gl, 16, turn).text_color(ink())).child(kit::icon::turned(gl, 16, turn).text_color(theme::c(theme::WARNING))))
            .child(small(n)));
    }
    let mut big = div().flex().gap(theme::sp(3.)).items_center();
    for ic in [Icon::Play, Icon::Stop, Icon::Record, Icon::Loop] { big = big.child(div().text_color(ink()).child(kit::icon::glyph(ic, 20))); }
    div().flex().flex_col()
        .child(section("Icons: tool button, lit, and the bare 16 px drawing", w))
        .child(section("At 20 px (the transport)", big))
        .child(section("Glyphs: plain and in a status color", g))
        .into_any_element()
}

// Kit

fn push(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let words = [(Tone::Plain, "Plain", "Cancel"), (Tone::Lit, "Lit", "Loop"), (Tone::Main, "Main", "Export"), (Tone::Danger, "Danger", "Delete")];
    let mut g = Grid::new(lab, "Push", &["Rest", "Small", "Off", "Working", "Text", "Quiet"]);
    for (i, (t, name, w)) in words.into_iter().enumerate() {
        g = g.row(name, vec![
            Push::new(("p-rest", i), w).tone(t).on_click(|_, _, _| {}).into_any_element(),
            Push::new(("p-small", i), w).tone(t).small().on_click(|_, _, _| {}).into_any_element(),
            Push::new(("p-off", i), w).tone(t).disabled(true).into_any_element(),
            Push::new(("p-work", i), w).tone(t).pending(true).into_any_element(),
            Push::new(("p-text", i), w).tone(t).text().on_click(|_, _, _| {}).into_any_element(),
            Push::new(("p-quiet", i), w).tone(t).quiet().on_click(|_, _, _| {}).into_any_element(),
        ]);
    }
    let grid = g.done();
    say(lab, "Push · Long name · Full width");
    let long = div().flex().flex_col().items_start().gap(theme::sp(2.)).w(px(theme::W_SIDE))
        .child(Push::new("p-long", "Bring Back Tracks…").on_click(|_, _, _| {}))
        .child(Push::new("p-full", "Combine 4 Tracks into Kit").full().on_click(|_, _, _| {}));
    div().flex().flex_col().child(section("Tones and states (hover and press: point and click)", grid)).child(section("Long words, and full width", long)).into_any_element()
}

fn tool(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let mut g = Grid::new(lab, "Tool", &["Off", "On", "Named off", "Named on"]);
    for (i, (gl, name)) in [("⌕", "Search"), ("+", "Add Track"), ("···", "More")].into_iter().enumerate() {
        g = g.row(name, vec![
            Tool::new(("t-off", i), gl).on_click(|_, _, _| {}).into_any_element(),
            Tool::new(("t-on", i), gl).on(true).on_click(|_, _, _| {}).into_any_element(),
            Tool::new(("t-noff", i), gl).named(name).on_click(|_, _, _| {}).into_any_element(),
            Tool::new(("t-non", i), gl).named(name).on(true).on_click(|_, _, _| {}).into_any_element(),
        ]);
    }
    section("Glyph alone, lit, and with its full name", g.done())
}

fn checkbox(lab: &mut Lab, _: &mut Window, cx: &mut Context<Lab>) -> AnyElement {
    let c = lab.checks;
    let tick = |i: usize, label: &'static str, cx: &mut Context<Lab>| kit::Checkbox::new(("c", i), label, c[i]).on_toggle({ let me = cx.entity().downgrade(); move |on, _, cx| { me.update(cx, |l, cx| { l.checks[i] = on; cx.notify(); }).ok(); } }).into_any_element();
    let g = Grid::new(lab, "Checkbox", &["Off", "On"])
        .row("Short", vec![tick(0, "Snap", cx), tick(1, "Snap", cx)])
        .row("Long", vec![tick(2, "Include history", cx), tick(3, "Include an earlier session", cx)])
        .row("No label", vec![kit::Checkbox::new("c-n0", "", false).name("Track 1").into_any_element(), kit::Checkbox::new("c-n1", "", true).name("Track 2").into_any_element()])
        .done();
    section("Click any of them", g)
}

fn seg(lab: &mut Lab, _: &mut Window, cx: &mut Context<Lab>) -> AnyElement {
    let v = lab.seg.clone();
    let mk = |id: &'static str, small: bool, cx: &mut Context<Lab>| {
        let mut s = Seg::new(id, v.clone()).item("2", "2").item("4", "4").item("8", "8").item("12", "12").item("16", "16")
            .on_change(cx.listener(|me, v: &gpui::SharedString, _, cx| { me.seg = v.clone(); cx.notify(); }));
        if small { s = s.small(); }
        s.into_any_element()
    };
    let g = Grid::new(lab, "Seg", &["Regular", "Small"]).cell_w(theme::H_TRACK * 3.5)
        .row("Five items", vec![mk("s-5", false, cx), mk("s-5s", true, cx)])
        .row("Two items", vec![Seg::new("s-2", "mix").item("mix", "Mix").item("stems", "Stems").into_any_element(), Seg::new("s-2s", "mix").item("mix", "Mix").item("stems", "Stems").small().into_any_element()])
        .row("One off", vec![Seg::new("s-off", "song").item("song", "Project").item("sel", "Selection").item_off("loop", "Loop", true).into_any_element()])
        .done();
    say(lab, "Seg · Fill · Full width");
    let fill = div().w(px(theme::W_SIDE)).flex().flex_col().gap(theme::sp(2.))
        .child(Seg::new("s-fill", "48").item("44.1", "44.1 kHz").item("48", "48 kHz").fill())
        .child(Seg::new("s-fill4", "48").item("44.1", "44.1 kHz").item("48", "48 kHz").item("88.2", "88.2 kHz").item("96", "96 kHz").fill());
    div().flex().flex_col().child(section("Picked, sizes, an item that can't be picked", g)).child(section("Filling its column (Export)", fill)).into_any_element()
}

fn select(lab: &mut Lab, _: &mut Window, cx: &mut Context<Lab>) -> AnyElement {
    let v = lab.select.clone();
    let opts = |s: Select| s.option("Bar", "Bar").option("1/2", "1/2").option("1/4", "1/4").option("1/8", "1/8").option("1/16", "1/16");
    let live = opts(Select::new("sel-live", v.clone())).width(theme::H_TRACK * 1.5).on_change(cx.listener(|me, v: &gpui::SharedString, _, cx| { me.select = v.clone(); cx.notify(); })).into_any_element();
    let g = Grid::new(lab, "Select", &["Regular", "Small", "Off", "Fit, prefix"]).cell_w(theme::H_TRACK * 2.5)
        .row("Snap", vec![
            live,
            opts(Select::new("sel-s", v.clone())).small().width(theme::H_TRACK * 1.5).into_any_element(),
            opts(Select::new("sel-off", v.clone())).disabled(true).width(theme::H_TRACK * 1.5).into_any_element(),
            opts(Select::new("sel-fit", v.clone())).fit().prefix("Snap").into_any_element(),
        ])
        .row("Long", vec![Select::new("sel-long", "o").option("o", "Built-in Output (MacBook Pro Speakers)").width(theme::H_TRACK * 2.0).into_any_element()])
        .done();
    section("Click the first one to open it", g)
}

fn field(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let mut col = div().flex().flex_col().gap(theme::sp(2.));
    let fields = lab.fields.clone();
    for (name, f) in fields {
        say(lab, format!("Text field · {name}"));
        col = col.child(div().flex().items_center().gap(theme::sp(4.)).child(div().w(px(theme::H_TRACK * 1.5)).child(small(name))).child(div().w(px(theme::W_SIDE)).child(f)));
    }
    say(lab, "Text field · In a sheet's row");
    let row = kit::sheet::field_row("Start", theme::H_TRACK * 1.5, div().w(px(theme::H_TRACK * 2.0)).child(Push::new("fr", "Pick…").small()), Some("Where the picture's first frame sits".into()));
    div().flex().flex_col().child(section("Click one and type", col)).child(section("A labeled row with a line under it", row)).into_any_element()
}

fn menu(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let n = |s: &str| MenuItem::new(s.to_string(), |_, _| {});
    let colors = kit::theme::TRACK.iter().enumerate().filter(|(i, _)| project::KEPT.contains(&(*i as i64))).map(|(i, c)| Swatch::new(Some(*c), i == 0, |_, _| {})).collect();
    let items = vec![
        MenuItem::Heading("Clip".into()),
        n("Split").local_key("Cmd+E"),
        n("Duplicate").local_key("Cmd+D"),
        n("Mute Clip").checked(true),
        n("Consolidate").disabled(true),
        MenuItem::Divider,
        MenuItem::sub("Fades", vec![n("Fade In"), n("Fade Out"), n("Crossfade").local_key("F")]),
        MenuItem::colors("Clip Color", colors),
        MenuItem::Divider,
        n("Add Comment…"),
        n("Ask Agent…"),
    ];
    for it in &items {
        if let MenuItem::Item { label, .. } | MenuItem::Sub { label, .. } = it { say(lab, format!("Menu · {label}")); }
    }
    let id: gpui::ElementId = ("lab-menu", 0usize).into();
    section("Heading, keys, a check, a greyed row, a submenu (point at Fades), a color row", div().w(px(theme::W_HEADER)).child(kit::Menu::new(id, items).min_w(theme::W_HEADER * 0.85)))
}

fn rows(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use kit::{GroupRow, ListRow};
    let list = div().w(px(theme::W_BROWSER)).flex().flex_col().bg(theme::c(theme::FILL_1))
        .child(GroupRow::new("g-open", "Projects", true).count("4"))
        .child(ListRow::new("r1", "Calm My Thoughts").sub("Today, 18:40").selected(true))
        .child(ListRow::new("r2", "Heart Coherence").sub("Yesterday").right("2 alternatives"))
        .child(ListRow::new("r3", "Slower Intro").indent(1).dim(true))
        .child(ListRow::new("r4", "07 Heart Coherence (Claude cut), the version Anna sent back").color(theme::TRACK[1]))
        .child(GroupRow::new("g-closed", "Trash", false).count("2"));
    for w in ["Group · open · 4", "Row · selected · second line", "Row · right words", "Row · indented · dim", "Row · color · long title wraps", "Group · closed · 2"] { say(lab, format!("List rows · {w}")); }
    // R5 (Leo 2026-12-03): the browser's pills, a step apart; point at one for its lift.
    let pills = div().w(px(theme::W_BROWSER)).flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).bg(theme::c(theme::FILL_1))
        .child(ListRow::new("p1", "Demo Song").sub("Edited now").color(theme::TRACK[0]).pill())
        .child(ListRow::new("p2", "Wedding Edit").sub("Edited now").color(theme::TRACK[6]).pill().selected(true))
        .child(ListRow::new("p3", "Chorus").right("Bar 13").color(theme::TRACK[2]).pill())
        .child(ListRow::new("p4", "Pro-Q 4").right("FabFilter").pill().tall(true))
        .child(ListRow::new("p5", "Kick 01.wav").glyph("∿").pill().dim(true));
    for w in ["Pill · color bar · second line", "Pill · selected · blue bar", "Pill · right words", "Pill · no color · tall", "Pill · glyph · dim"] { say(lab, format!("List rows · {w}")); }
    // Live's dense lines (Leo 2026-12-03, "list should be much smaller"): the browser's rows since then.
    let compact = div().w(px(theme::W_BROWSER - crate::panels::browser::W_SIDEBAR)).flex().flex_col().p(theme::sp(1.)).bg(theme::c(theme::FILL_1))
        .child(GroupRow::new("c-g", "FabFilter", true).compact().count("3"))
        .child(ListRow::new("c1", "Pro-Q 4").compact().indent(1).color(theme::TRACK[0]))
        .child(ListRow::new("c2", "Pro-C 2").compact().indent(1).selected(true))
        .child(ListRow::new("c3", "Decapitator").compact().indent(1).right("VST3"))
        .child(ListRow::new("c4", "Verse").compact().right("Bar 5").sub("dark, sparse").color(theme::TRACK[2]))
        .child(ListRow::new("c5", "Kick 01").compact().glyph("∿").right("0:01.2").dim(true));
    for w in ["Compact · group", "Compact · color bar", "Compact · selected", "Compact · right words", "Compact · second line", "Compact · glyph · dim"] { say(lab, format!("List rows · {w}")); }
    div().flex().flex_col().gap(theme::sp(4.))
        .child(section("The kit's plain rows", list))
        .child(section("The browser panel's rows (compact, Live)", compact))
        .child(section("Pills (R5, the browser's until 2026-12-03)", pills))
        .into_any_element()
}

fn sheet(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    say(lab, "Sheet · Export · Main and Cancel");
    let body = div().flex().flex_col().gap(theme::sp(3.))
        .child(kit::sheet::field_row("Format", theme::H_TRACK * 1.25, Seg::new("sh-f", "24").item("16", "16-bit").item("24", "24-bit").item("32", "32-bit float").small(), None))
        .child(kit::sheet::field_row("Rate", theme::H_TRACK * 1.25, Seg::new("sh-r", "48").item("44.1", "44.1 kHz").item("48", "48 kHz").small(), Some("Plug-ins print through the app".into())))
        .child(div().flex().justify_end().gap(theme::sp(2.))
            .child(Push::new("sh-c", "Cancel").on_click(|_, _, _| {}))
            .child(Push::new("sh-m", "Export").tone(Tone::Main).on_click(|_, _, _| {})));
    let stage = div().relative().h(px(theme::H_TRACK * 5.0)).w_full().max_w(px(theme::W_BROWSER * 2.5)).bg(theme::c(theme::PAGE)).border_1().border_color(theme::c(theme::EDGE)).overflow_hidden()
        .child(kit::sheet::sheet("Export", theme::W_BROWSER * 1.4, body));
    section("Over a dimmed window", stage)
}

fn knob(lab: &mut Lab, _: &mut Window, cx: &mut Context<Lab>) -> AnyElement {
    let k = |v: f32, zero: f32, off: bool| div().flex().flex_col().items_center().gap(theme::sp(1.))
        .child(canvas(|_, _, _| (), move |b, _, window, _| kit::knob::paint(window, b, v, zero, off)).size(px(theme::H_CTL - 2.0)))
        .into_any_element();
    let g = Grid::new(lab, "Knob", &["Min", "Quarter", "Center", "Max", "Off"])
        .row("From the left", vec![k(0.0, 0.0, false), k(0.25, 0.0, false), k(0.5, 0.0, false), k(1.0, 0.0, false), k(0.6, 0.0, true)])
        .row("Pan (from center)", vec![k(0.0, 0.5, false), k(0.25, 0.5, false), k(0.5, 0.5, false), k(1.0, 0.5, false), k(0.3, 0.5, true)])
        .done();
    let v = lab.knob;
    say(lab, format!("Knob · Live · {:.0} %", v * 100.0));
    let live = div().id("lab-knob").flex().items_center().gap(theme::sp(3.)).cursor(gpui::CursorStyle::ResizeUpDown)
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|me, ev: &gpui::MouseDownEvent, _, _| me.knob_from = Some((f32::from(ev.position.y), me.knob))))
        .on_mouse_up(gpui::MouseButton::Left, cx.listener(|me, _: &gpui::MouseUpEvent, _, _| me.knob_from = None))
        .on_mouse_move(cx.listener(|me, ev: &gpui::MouseMoveEvent, _, cx| {
            // The kit's own drag: from where it was pressed, 150 px the whole travel, Shift finer.
            if let (Some(gpui::MouseButton::Left), Some((y0, v0))) = (ev.pressed_button, me.knob_from) {
                me.knob = kit::knob::drag(v0, y0 - f32::from(ev.position.y), ev.modifiers.shift); cx.notify();
            }
        }))
        .child(canvas(|_, _, _| (), move |b, _, window, _| kit::knob::paint(window, b, v, 0.0, false)).size(px(theme::H_BAR)))
        .child(small(format!("{:.0} %, held and moved up or down", v * 100.0)));
    div().flex().flex_col().child(section("Values", g)).child(section("Live", live)).into_any_element()
}

fn meter(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let m = |db: f64| {
        let lv = if db <= -100.0 { 0.0 } else { kit::meter::level(10f64.powf(db / 20.0)) };
        div().flex().flex_col().items_center().gap(theme::sp(1.))
            .child(canvas(|_, _, _| (), move |b, _, window, _| kit::meter::paint(window, b, (lv, lv * 0.92))).w(theme::sp(2.)).h(px(theme::H_TRACK * 1.5)))
            .into_any_element()
    };
    let g = Grid::new(lab, "Meter", &["Silent", "−24 dB", "−12 dB", "−6 dB", "0 dB", "+3 dB"])
        .row("Two bars", vec![m(-120.0), m(-24.0), m(-12.0), m(-6.0), m(0.0), m(3.0)])
        .done();
    section("Levels on the fader's scale", g)
}

fn toggles(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let b = |f: fn(&mut Window, &mut gpui::App, gpui::Bounds<gpui::Pixels>)| canvas(|_, _, _| (), move |bb, _, window, cx| f(window, cx, bb)).size(px(theme::H_CTL_XS)).into_any_element();
    let g = Grid::new(lab, "M and S boxes", &["On", "Off", "Off, dimmed", "Safe"])
        .row("Activator", vec![
            b(|w, cx, bb| kit::toggle::activator(w, cx, bb, "1", true, false)),
            b(|w, cx, bb| kit::toggle::activator(w, cx, bb, "1", false, false)),
            b(|w, cx, bb| kit::toggle::activator(w, cx, bb, "7", true, true)),
        ])
        .row("Return", vec![b(|w, cx, bb| kit::toggle::activator(w, cx, bb, "A", true, false)), b(|w, cx, bb| kit::toggle::activator(w, cx, bb, "A", false, false))])
        .row("Solo", vec![
            b(|w, cx, bb| kit::toggle::solo(w, cx, bb, true, false)),
            b(|w, cx, bb| kit::toggle::solo(w, cx, bb, false, false)),
            div().into_any_element(),
            b(|w, cx, bb| kit::toggle::solo(w, cx, bb, false, true)),
        ])
        .done();
    section("As on track headers and Session View strips", g)
}

fn wait(lab: &mut Lab, window: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    say(lab, format!("Wait · shows after {} ms · stays {} ms", kit::wait::SHOW_AFTER.as_millis(), kit::wait::STAY_AT_LEAST.as_millis()));
    let g = Grid::new(lab, "Wait", &["Working", "Done"])
        .row("Push", vec![Push::new("w-p", "Upload").pending(true).into_any_element(), Push::new("w-d", "Upload").on_click(|_, _, _| {}).into_any_element()])
        .row("Main", vec![Push::new("w-m", "Put Online").tone(Tone::Main).pending(true).into_any_element(), Push::new("w-md", "Put Online").tone(Tone::Main).on_click(|_, _, _| {}).into_any_element()])
        .done();
    let bar = div().relative().w(px(theme::W_SIDE)).h(px(theme::H_BAR)).bg(theme::c(theme::FILL_2)).rounded(px(theme::R2)).px(theme::sp(3.)).flex().items_center()
        .child(small("Loading plug-ins: 7 of 17 (Omnisphere)")).child(kit::wait::bar("w-bar".into(), window));
    div().flex().flex_col()
        .child(section(&format!("A button's work in progress (nothing for {} ms, then at least {} ms)", kit::wait::SHOW_AFTER.as_millis(), kit::wait::STAY_AT_LEAST.as_millis()), g))
        .child(section("The line under any part", bar))
        .into_any_element()
}

fn value(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    say(lab, "Value · white digits in the well");
    let g = Grid::new(lab, "Value", &["One value", "Mixed", "Long"])
        .row("Row", vec![kit::value_row("Velocity", "96").into_any_element(), kit::value_row("Chance", "Mixed").into_any_element(), kit::value_row("Pitch Bend", "−8191").into_any_element()])
        .row("Box", vec![kit::value_box("1.1.1").into_any_element(), kit::value_box("Mixed").into_any_element(), kit::value_box("00:01:02:12").into_any_element()])
        .done();
    section("On the piano roll's lanes bar and its row", g)
}

fn roll_parts(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use crate::roll::layout::{KEYS, PAD_KEYS};
    say(lab, format!("Keys {KEYS} pt · pads {PAD_KEYS} pt · brace 4 pt"));
    let row_h = theme::H_CTL_XS;
    let key = |name: Option<&str>, black: bool, w: f32| div().h(px(row_h)).flex().items_center().child(
        div().h(px(row_h - 2.0)).w(px(if black { (w * 0.6).round() } else { w - 5.0 })).ml(theme::sp(0.5)).rounded(px(theme::R2))
            .bg(theme::c(if black { theme::SUNK_SOLID } else { theme::FILL_3_SOLID }))
            .flex().items_center().justify_end().pr(theme::sp(1.)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2))
            .children(name.map(str::to_string)));
    let piano = div().w(px(KEYS)).flex().flex_col().bg(theme::c(theme::PAGE))
        .children([("C4", false), ("", true), ("A#3", false), ("", true), ("G#3", false), ("", true), ("F3", false), ("E3", false)]
            .map(|(n, b)| key((!n.is_empty()).then_some(n), b, KEYS)));
    let pad = |name: &str| div().h(px(row_h)).flex().items_center().child(div().h(px(row_h - 2.0)).w(px(PAD_KEYS - 5.0)).ml(theme::sp(0.5)).rounded(px(theme::R2))
        .bg(theme::c(theme::FILL_3_SOLID)).flex().items_center().pl(theme::sp(1.)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2)).child(name.to_string()));
    let pads = div().w(px(PAD_KEYS)).flex().flex_col().bg(theme::c(theme::PAGE)).children(["Open Hat", "Hat", "Clap", "Snare", "Rim", "Kick"].map(pad));
    let brace = div().w(theme::sp(60.)).h(px(theme::H_CTL_XS + 4.0)).relative().bg(theme::c(theme::WELL))
        .child(div().absolute().left(theme::sp(16.)).w(theme::sp(30.)).bottom(theme::sp(0.25)).h(theme::sp(1.)).bg(theme::c(theme::SEL_TIME)));
    let g = Grid::new(lab, "Roll parts", &["Keys", "Pads", "Brace"])
        .row("Part", vec![piano.into_any_element(), pads.into_any_element(), brace.into_any_element()])
        .done();
    section("Drawn by the roll's painter; here at their sizes", g)
}

fn scroll_bar(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    use kit::ScrollBar;
    say(lab, "Scroll bar · 4 px · only when it overflows");
    let list = |id: &'static str, n: usize| {
        let rows = (1..=n).map(|i| kit::ListRow::new(gpui::SharedString::from(format!("{id}-{i}")), format!("{i:02} Track {i}.wav")).into_any_element());
        div().id(id).flex().flex_col().w(px(theme::W_SIDE)).max_h(theme::sp(40.)).overflow_y_scroll().bg(theme::c(theme::FILL_1)).children(rows).scroll_bar(id)
    };
    div().flex().flex_col()
        .child(section("More than it shows", list("sb-long", 14)))
        .child(section("All of it shows: no bar", list("sb-short", 3)))
        .into_any_element()
}

fn focus(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    for w in ["Push", "Main", "Tool", "Checkbox", "Seg", "Select"] { say(lab, format!("Focus ring · {w}")); }
    let row = div().flex().flex_wrap().items_center().gap(theme::sp(3.))
        .child(Push::new("f-push", "Cancel").on_click(|_, _, _| {}))
        .child(Push::new("f-main", "Export").tone(Tone::Main).on_click(|_, _, _| {}))
        .child(Tool::new("f-tool", "+").named("Add Track").on_click(|_, _, _| {}))
        .child(kit::Checkbox::new("f-check", "Snap", true).on_toggle(|_, _, _| {}))
        .child(Seg::new("f-seg", "4").item("2", "2").item("4", "4").item("8", "8").on_change(|_, _, _| {}))
        .child(Select::new("f-sel", "Bar").option("Bar", "Bar").option("Beat", "Beat").width(theme::H_TRACK * 1.25).on_change(|_, _, _| {}));
    section("Press Tab: the ring goes from one control to the next", row)
}
