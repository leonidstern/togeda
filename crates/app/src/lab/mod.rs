//! The component lab (Leo 2026-12-02, "lets build our storybook like for ds"): every design-system control of the
//! native app on a page of its own, in every state its kit API has, side by side. A window to try them (`lab`), the
//! same pages drawn offscreen as pictures (`lab --shots DIR`) and as words (`lab --words`), so a PR that touches a
//! control shows all of it at once. Pages are the real kit controls, never copies: what the lab shows is what the app
//! draws. docs/dev/native.md "Component lab".
//!
//! A page is a `Page` in `PAGES`: its name, group, the kit files it covers (a test fails a kit file no page covers),
//! one line on what it is, the keys it takes, and `draw`. `draw` lays its states out with `Grid`, which also writes
//! each cell's words ("Push · Main · Off") for `--words` and for agents that check without pixels.
mod pages;
mod states_page;
pub(super) mod waves;
mod ruler_opts;
mod line_opts;
mod bar_opts;
mod color_opts;
mod roll_opts;
mod sess_opts;
mod canvas_opts;
mod map_opts;
mod line_deboss;
mod select_opts;
mod playhead_opts;
mod header_opts;
mod overview_opts;
mod browser_rows;
mod panels_light;
mod card_system;
mod lines;
mod semantic;

use crate::kit::theme::UiType;
use crate::kit::{self, theme};
use gpui::{AnyElement, Context, Entity, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*, px};

pub use pages::PAGES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group { Foundations, Kit, Timeline }
impl Group {
    pub fn name(self) -> &'static str { match self { Group::Foundations => "Foundations", Group::Kit => "Kit", Group::Timeline => "Timeline parts" } }
}

/// One page of the lab.
pub struct Page {
    pub name: &'static str,
    pub group: Group,
    /// The kit files (under `src/kit/`) whose controls this page shows.
    pub covers: &'static [&'static str],
    pub about: &'static str,
    /// The keys it takes ("" when it takes none).
    pub keys: &'static str,
    pub draw: fn(&mut Lab, &mut Window, &mut Context<Lab>) -> AnyElement,
}

impl Page {
    /// The page's name as a file name and a `--page` argument: "Text field" → "text-field".
    pub fn slug(&self) -> String { self.name.to_lowercase().replace([' ', '/'], "-").replace("--", "-") }
}

/// The lab's window: the page list on the left, the open page on the right, its keys and the info bar's words under it.
pub struct Lab {
    pub page: usize,
    /// What the open page's cells say, written while it draws.
    pub said: Vec<String>,
    /// The text fields of the Text field page (fields keep state, so they live here).
    pub fields: Vec<(&'static str, Entity<kit::TextField>)>,
    /// The States page's text fields, one per state.
    pub state_fields: Vec<Entity<kit::TextField>>,
    /// Checkboxes, segments and selects that change when clicked.
    pub checks: [bool; 4],
    pub seg: SharedString,
    pub select: SharedString,
    pub knob: f32,
    /// Where a drag on the live knob began: (pointer y, value then), so the drag moves from there.
    pub knob_from: Option<(f32, f32)>,
    /// Drawn for a picture: the page grows instead of scrolling and the keys line is left out (the gallery says them).
    pub fit: bool,
}

impl Lab {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let field = |cx: &mut Context<Self>, text: &str, f: fn(&mut kit::TextField, &mut Context<kit::TextField>)| {
            let text = text.to_string();
            cx.new(move |cx| { let mut t = kit::TextField::new("Search plug-ins", cx); if !text.is_empty() { t.set_text(text, cx); } f(&mut t, cx); t })
        };
        let fields = vec![
            ("Empty", field(cx, "", |_, _| {})),
            ("Filled", field(cx, "Vocal take 3", |_, _| {})),
            ("Selected", field(cx, "Vocal take 3", |t, cx| t.select_whole(cx))),
            ("Refused", field(cx, "Bass/", |t, cx| t.set_error(Some("A name can't have /".into()), cx))),
            ("Number", cx.new(|cx| { let mut t = kit::TextField::number(cx); t.set_text("120", cx); t })),
            // A lighter panel's field (Clip View, Export, the roll; Leo 2026-12-03): fill-3, no frame at rest.
            ("Light", field(cx, "Vocal take 3", |t, _| t.light = true)),
            ("Long", field(cx, "Bring Back Tracks from Before Anna's notes, version 3", |_, _| {})),
        ];
        cx.observe_global::<crate::info::Info>(|_, cx| cx.notify()).detach();
        let state_fields = states_page::fields(cx);
        Lab { page: 0, said: vec![], fields, state_fields, checks: [false, true, false, true], seg: "16".into(), select: "Bar".into(), knob: 0.35, knob_from: None, fit: false }
    }

    pub fn open(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let want = name.to_lowercase();
        match PAGES.iter().position(|p| p.slug() == want || p.name.to_lowercase() == want) {
            Some(i) => { self.page = i; cx.notify(); true }
            None => false,
        }
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().id("lab-list").flex().flex_col().w(px(theme::W_HEADER * 0.75)).flex_none().h_full().overflow_y_scroll()
            .bg(theme::c(theme::FILL_1)).border_r_1().border_color(theme::c(theme::EDGE)).py(theme::sp(1.5));
        let mut group = None;
        for (i, p) in PAGES.iter().enumerate() {
            if group != Some(p.group) {
                group = Some(p.group);
                col = col.child(div().px(theme::sp(3.)).pt(theme::sp(2.)).pb(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(p.group.name()));
            }
            col = col.child(kit::ListRow::new(("lab-page", i), p.name).selected(i == self.page)
                .on_click(cx.listener(move |me, _, _, cx| { me.page = i; cx.notify(); })));
        }
        col.into_any_element()
    }
}

impl Render for Lab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        kit::focus::keep_focus_near(window, cx);
        let page = &PAGES[self.page.min(PAGES.len() - 1)];
        self.said.clear();
        let body = (page.draw)(self, window, cx);
        let info = cx.try_global::<crate::info::Info>().map(|i| i.text().to_string()).unwrap_or_default();
        let covers = page.covers.iter().map(|f| format!("kit/{f}.rs")).collect::<Vec<_>>().join(", ");
        div().size_full().flex().bg(theme::c(theme::PAGE)).text_color(theme::c(theme::FG)).ui_type()
            .line_height(gpui::relative(theme::LEADING)).text_size(px(theme::T_BASE))
            .child(self.list(cx))
            .child(div().flex().flex_col().flex_1().min_w_0().h_full()
                .child(div().flex().flex_none().items_center().justify_between().gap(theme::sp(3.)).h(px(theme::H_BAR)).px(theme::sp(4.))
                    .bg(theme::c(theme::FILL_2)).border_b_1().border_color(theme::c(theme::EDGE))
                    .child(div().text_size(px(theme::T_BASE)).font_weight(FontWeight::MEDIUM).child(page.name))
                    .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(covers)))
                .child(div().px(theme::sp(4.)).pt(theme::sp(3.)).text_color(theme::c(theme::FG_2)).text_size(px(theme::T_XS)).child(page.about))
                .child(div().id("lab-page").when(!self.fit, |d| d.flex_1().min_h_0().overflow_y_scroll()).p(theme::sp(4.)).child(body))
                .when(!self.fit, |d| d.child(div().flex().flex_none().flex_wrap().gap_x(theme::sp(4.)).px(theme::sp(4.)).py(theme::sp(1.5))
                    .bg(theme::c(theme::FILL_2)).border_t_1().border_color(theme::c(theme::EDGE)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                    .when(!page.keys.is_empty(), |d| d.child(format!("Keys: {}", page.keys)))
                    .child(if info.is_empty() { "Point at a control: the info bar's words show here".to_string() } else { info }))))
    }
}

/// A grid of states: columns across, kinds down. Each cell's words go into `Lab::said` as "Page · Row · Column".
pub struct Grid<'a> {
    lab: &'a mut Lab,
    page: &'static str,
    cols: Vec<&'static str>,
    rows: Vec<AnyElement>,
    w: f32,
}

impl<'a> Grid<'a> {
    pub fn new(lab: &'a mut Lab, page: &'static str, cols: &[&'static str]) -> Self { Grid { lab, page, cols: cols.to_vec(), rows: vec![], w: theme::H_TRACK * 2.0 } }
    /// Wider columns, for controls longer than a button (a five-part Seg).
    pub fn cell_w(mut self, w: f32) -> Self { self.w = w; self }

    /// A row named `kind`, one cell per column (fewer leave the rest empty).
    pub fn row(mut self, kind: &str, cells: Vec<AnyElement>) -> Self {
        let mut r = div().flex().items_center().gap(theme::sp(4.)).min_h(px(theme::H_BAR)).border_b_1().border_color(theme::c(theme::FILL_2))
            .child(label(kind));
        for (i, c) in cells.into_iter().enumerate() {
            let col = self.cols.get(i).copied().unwrap_or("");
            self.lab.said.push([self.page, kind, col].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · "));
            r = r.child(cell(c, self.w));
        }
        self.rows.push(r.into_any_element());
        self
    }

    pub fn done(self) -> AnyElement {
        let mut head = div().flex().gap(theme::sp(4.)).pb(theme::sp(1.)).child(label(""));
        for c in &self.cols { head = head.child(cell(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(*c).into_any_element(), self.w)); }
        div().flex().flex_col().child(head).children(self.rows).into_any_element()
    }
}

fn label(s: &str) -> gpui::Div {
    div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string())
}
fn cell(e: AnyElement, w: f32) -> gpui::Div { div().w(px(w)).flex_none().flex().items_center().child(e) }

/// A titled block of a page, for parts that aren't a grid.
pub fn section(title: &str, body: impl IntoElement) -> AnyElement {
    div().flex().flex_col().gap(theme::sp(2.)).pb(theme::sp(6.))
        .child(div().text_size(px(theme::T_XS)).font_weight(FontWeight::MEDIUM).text_color(theme::c(theme::FG_2)).child(title.to_string()))
        .child(body).into_any_element()
}

/// Puts the page's words on the list without a grid (a swatch, a type sample).
pub fn say(lab: &mut Lab, words: impl Into<String>) { lab.said.push(words.into()); }

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kit file with a control in it has a page: a new control can't land without one.
    #[test]
    fn every_kit_control_has_a_lab_page() {
        // Not controls: the token values (Colors and Type show them), accessibility helpers and the icon drawings' data.
        let skip = ["mod", "access", "icon_svgs"];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/kit");
        let mut missing = vec![];
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            if p.extension().is_none_or(|x| x != "rs") || skip.contains(&stem.as_str()) { continue; }
            if !PAGES.iter().any(|pg| pg.covers.contains(&stem.as_str())) { missing.push(stem); }
        }
        assert!(missing.is_empty(), "kit files with no lab page (add one to src/lab/pages.rs): {missing:?}");
    }

    #[test]
    fn page_names_are_unique_as_file_names() {
        let mut s: Vec<String> = PAGES.iter().map(|p| p.slug()).collect();
        s.sort();
        let n = s.len();
        s.dedup();
        assert_eq!(n, s.len(), "two lab pages save to the same picture");
    }
}
