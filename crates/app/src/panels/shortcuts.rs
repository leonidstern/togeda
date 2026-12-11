//! Help › Keyboard Shortcuts (Cmd+/; web arrange/ui/Shortcuts.tsx, PUX-167): every command with its keys, from the
//! same table the keyboard and the menu bar use (commands.rs), in the key set the person picks, then the
//! mouse gestures. Picking a set puts the keyboard and the menus on it at once and remembers it. Menus are the groups (File, Edit, Clip, Track, View, Transport, Audio); a command with no key in
//! the set isn't listed. 
use crate::kit::ScrollBar;
use crate::commands::{shortcut_sections, KeySet};
use crate::kit::{sheet, theme, Push, Seg, Tone};
use gpui::{App, Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px};

#[derive(Clone, Debug, PartialEq)]
pub enum ShortcutsEvent { Close, /// The key set was changed (it is already in use and saved): the window may keep it with the account.
    Keys(KeySet) }

pub struct ShortcutsSheet {
    set: KeySet,
    focus: FocusHandle,
}

impl EventEmitter<ShortcutsEvent> for ShortcutsSheet {}

impl ShortcutsSheet {
    pub fn new(cx: &mut Context<Self>) -> Self { ShortcutsSheet { set: KeySet::saved(), focus: cx.focus_handle() } }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
}

impl Render for ShortcutsSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let mut sets = Seg::new("key-set", self.set.code());
        for k in KeySet::ALL { sets = sets.item(k.code(), k.name()); }
        let sets = sets.on_change(move |v: &SharedString, _, cx: &mut App| {
            let k = KeySet::from_code(v);
            crate::commands::use_keys(k, cx);
            view.update(cx, |m, cx| { m.set = k; cx.emit(ShortcutsEvent::Keys(k)); cx.notify(); }).ok();
        });
        let row = |name: &str, keys: String| div().flex().items_start().gap(theme::sp(3.))
            // Keys up to KEYS_ONE_LINE characters stay on one line; longer ones (Linux's "Ctrl+Shift+F or Alt+Shift+F")
            // put each "or" on a line of its own, every key whole (never "Backspac e"); the name wraps between words.
            .child(div().flex_1().min_w_0().child(name.to_string()))
            .child(div().flex_none().flex().flex_col().items_end().text_color(theme::c(theme::FG_2)).children(key_lines(&keys).into_iter().map(|l| div().whitespace_nowrap().child(l))));
        let group = |title: &str, rows: Vec<gpui::Div>| div().flex().flex_col().gap(theme::sp(1.))
            .child(div().pb(theme::sp(1.)).mb(theme::sp(1.)).border_b_1().border_color(crate::kit::line::edge_color()).font_weight(gpui::FontWeight::NORMAL).child(title.to_string()))
            .children(rows);
        // Three columns by length: the longer groups first so none runs far past the others.
        let mut cols: [Vec<gpui::Div>; 3] = Default::default();
        let mut fill = [0usize; 3];
        let mut sections = shortcut_sections(self.set);
        sections.sort_by_key(|(_, r)| std::cmp::Reverse(r.len()));
        for (menu, rows) in sections {
            let c = (0..3).min_by_key(|i| fill[*i]).unwrap_or(0);
            fill[c] += rows.len() + 2;
            let rs = rows.into_iter().map(|(n, k)| row(n, mac_symbols(&keys_line(&k)))).collect();
            cols[c].push(group(menu, rs));
        }
        let mouse = div().flex().flex_col().gap(theme::sp(1.))
            .child(div().pb(theme::sp(1.)).mb(theme::sp(1.)).border_b_1().border_color(crate::kit::line::edge_color()).font_weight(gpui::FontWeight::NORMAL).child("Mouse"))
            .children(editor_core::shortcuts::GESTURES.iter().map(|(what, how)| div().flex().items_baseline().gap(theme::sp(3.))
                .child(div().w(px(theme::P_PANEL)).flex_none().child(what.to_string()))
                .child(div().flex_1().min_w_0().text_color(theme::c(theme::FG_2)).child(mac_symbols(how)))));
        let body = div().flex().flex_col().gap(theme::sp(3.))
            .child(div().flex().items_center().gap(theme::sp(3.)).child(div().text_color(theme::c(theme::FG_2)).child("Key set")).child(sets)
                .child(div().text_color(theme::c(theme::FG_3)).text_size(px(theme::T_XS)).child(format!("Your keys follow {}.", self.set.name()))))
            .child(div().text_color(theme::c(theme::FG_2)).child(mac_symbols(editor_core::shortcuts::set_note(self.set.code()))))
            .child(div().id("shortcuts-list").max_h(theme::sp(150.)).overflow_y_scroll().flex().flex_col().gap(theme::sp(5.))
                .child(div().flex().gap(theme::sp(8.)).pr(theme::sp(2.)).children(cols.into_iter().map(|c| div().flex().flex_col().flex_1().min_w_0().gap(theme::sp(5.)).children(c))))
                .child(mouse).scroll_bar(format!("shortcuts-list-{}", cx.entity_id())))
            .child(div().flex().justify_end().child(Push::new("shortcuts-done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(ShortcutsEvent::Close)))));
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(ShortcutsEvent::Close) }))
            .child(sheet::sheet("Keyboard Shortcuts", theme::P_SHEET_LG, body))
    }
}

/// A command's keys as one line that wraps only before an "or" and keeps the key after it on its line: "Delete or Forward
/// Delete or ⌘B" never leaves "⌘B" alone (non-breaking spaces inside each key and after each "or").
fn keys_line(keys: &[impl AsRef<str>]) -> String {
    keys.iter().map(|k| k.as_ref().replace(' ', "\u{a0}")).collect::<Vec<_>>().join(" or\u{a0}")
}

/// Control, Option, Shift and Cmd as the Mac's symbols (Leo 2026-12-02, "control, option cmd as icons pls", "shift too").
/// Off a Mac the keys stay words, as Linux's menus show them ("Ctrl+Shift+P", not "Ctrl+⇧P"), and the mouse
/// gestures' Mac words become Linux's (Cmd is Ctrl, Option Alt, Control Super: commands::label).
/// Longest keys line that stays one line on the sheet.
const KEYS_ONE_LINE: usize = 20;
/// A row's keys as lines: one, or one an "or" when they run past KEYS_ONE_LINE characters.
fn key_lines(keys: &str) -> Vec<String> {
    if keys.chars().count() <= KEYS_ONE_LINE { return vec![keys.to_string()]; }
    keys.split(" or\u{a0}").enumerate().map(|(i, k)| if i == 0 { k.to_string() } else { format!("or {k}") }).collect()
}
fn mac_symbols(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        keys.replace("Control-click", "⌃-click").replace("Option+click", "⌥-click").replace("Control+", "⌃").replace("Option+", "⌥").replace("Shift+", "⇧").replace("Cmd+", "⌘")
    } else {
        keys.replace("Control-click", "Super-click").replace("Control+", "Super+").replace("Option", "Alt").replace("Cmd", "Ctrl")
    }
}

#[cfg(test)]
mod symbol_tests {
    #[test]
    #[cfg(target_os = "macos")]
    fn modifier_words_become_the_macs_symbols() {
        assert_eq!(super::mac_symbols("Cmd+Shift+Z or Control+Option+."), "⌘⇧Z or ⌃⌥.");
    }
    #[test]
    fn long_keys_take_a_line_an_or() {
        assert_eq!(super::key_lines("Backspace or\u{a0}Delete"), vec!["Backspace or\u{a0}Delete"]);
        assert_eq!(super::key_lines("Ctrl+Shift+F or\u{a0}Alt+Shift+F"), vec!["Ctrl+Shift+F", "or Alt+Shift+F"]);
    }
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn off_a_mac_keys_stay_words_in_linuxs_names() {
        assert_eq!(super::mac_symbols("Ctrl+Shift+Z or Super+Alt+."), "Ctrl+Shift+Z or Super+Alt+.");
        assert_eq!(super::mac_symbols("Option-drag to copy, Cmd off the grid, Control-click"), "Alt-drag to copy, Ctrl off the grid, Super-click");
    }
    #[test]
    fn a_wrapped_key_line_keeps_or_with_the_key_after_it() {
        assert_eq!(super::keys_line(&["Delete", "Forward Delete", "Cmd+B"]), "Delete or\u{a0}Forward\u{a0}Delete or\u{a0}Cmd+B");
    }
}
