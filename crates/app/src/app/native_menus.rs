//! The Mac menu bar's own parts, in Apple's layout (Leo 2026-12-01, "use apple macos app guidelines"): the
//! Togeda menu (About, Check for Updates…, Settings… ⌘,, Services, Hide ⌘H, Hide Others ⌥⌘H, Show All, Quit ⌘Q),
//! File's Open… ⌘O and Open Recent (with Clear Menu), the Window menu (Minimize, Zoom, Enter Full Screen ⌃⌘F,
//! Bring All to Front) and Help, plus the Dock menu (recent projects). The editor's own menus (Edit, Clip, Track,
//! View, Transport...) go between File and Window: `set_editor_menus`. Togeda's commands never take ⌘Q, ⌘H, ⌥⌘H,
//! ⌘, or ⌃⌘F. ⌘M is MIDI Map Mode, as in Live (Leo 2026-12-02, MP6), except with Logic keys, where it is Minimize (2026-12-11).
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{actions, App, Global, KeyBinding, Menu, MenuItem, SystemMenuType};
use macshell::mac;

actions!(
    togeda_app,
    [
        About,
        CheckForUpdates,
        HideApp,
        HideOthers,
        ShowAll,
        QuitApp,
        OpenProject,
        /// File > New Project (Cmd+N): an empty project in Music › Togeda, opened as File › Open… opens one.
        NewProject,
        /// Window > Togeda (Cmd+0): brings the window forward, or opens the last project again after Close Window.
        ShowTogeda,
        ClearRecent,
        /// File › New from Template ▸ (editor_core::templates): a new project from the template in that place.
        Template0, Template1, Template2, Template3, Template4, Template5, Template6, Template7, Template8, Template9,
        /// File › New from Template › Default for New Projects ▸: New Project starts from that template, or the empty project.
        DefaultNone, Default0, Default1, Default2, Default3, Default4, Default5, Default6, Default7, Default8, Default9,
        Recent0,
        Recent1,
        Recent2,
        Recent3,
        Recent4,
        Recent5,
        Recent6,
        Recent7,
        Recent8,
        Recent9,
        Minimize,
        Zoom,
        ToggleFullScreen,
        BringAllToFront,
        TogedaHelp,
    ]
);

/// Where an opened project file goes (the engine in this process: Bridge::offerFile).
pub type Open = Arc<dyn Fn(PathBuf) + Send + Sync>;

struct Menus {
    open: Open,
    recent: Vec<PathBuf>,
    /// The templates in New from Template, in order (at most 10).
    templates: Vec<PathBuf>,
    /// Builds the editor's menus each time the bar is rebuilt (GPUI menus aren't Clone).
    editor: Option<Arc<dyn Fn() -> Vec<Menu>>>,
}
impl Global for Menus {}

/// Opens `path` as File › Open… does (the save question first); false when the menus aren't installed.
pub fn open_project(cx: &App, path: PathBuf) -> bool {
    match cx.try_global::<Menus>() { Some(m) => { (m.open.clone())(path); true } None => false }
}

const DOCS: &str = "https://togeda.app/docs";

/// The Mac's own keys (hide, quit, open...), in every key set.
pub fn bind_keys(cx: &mut App) {
    // Hide and Hide Others are the Mac's alone (Linux has no hiding apps; Ctrl+H stays free there).
    if !super::linux_bar::ON {
        cx.bind_keys([KeyBinding::new("alt-cmd-h", HideOthers, None)]);
    }
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-o", OpenProject, None),
        KeyBinding::new("cmd-n", NewProject, None),
        KeyBinding::new("cmd-0", ShowTogeda, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
    ]);
    // Logic's Cmd+M is Minimize Window; the other key sets give Cmd+M to MIDI Map Mode.
    if crate::commands::KeySet::saved() == crate::commands::KeySet::Logic { cx.bind_keys([KeyBinding::new("cmd-m", Minimize, None)]); }
    // Pro Tools' Cmd+H is Heal Separation; the other key sets keep the Mac's Hide.
    if crate::commands::KeySet::saved() != crate::commands::KeySet::ProTools && !super::linux_bar::ON { cx.bind_keys([KeyBinding::new("cmd-h", HideApp, None)]); }
}

/// Once, inside `application().run`: keys, handlers, the menu bar and the Dock menu.
pub fn install(cx: &mut App, open: Open) {
    bind_keys(cx);
    cx.on_action(|_: &About, _| mac::about());
    cx.on_action(|_: &CheckForUpdates, _| {
        mac::check_for_updates();
    });
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    // On a Mac NSApp asks the Quit hook itself; elsewhere the hook is asked here (macshell `request_quit`).
    cx.on_action(|_: &QuitApp, cx| if !mac::request_quit() { cx.quit() });
    cx.on_action(|_: &OpenProject, cx| {
        let open = cx.global::<Menus>().open.clone();
        mac::open_panel(move |path| {
            if let Some(p) = path {
                mac::note_recent(&p);
                open(p);
            }
        });
    });
    cx.on_action(|_: &NewProject, cx| new_project(cx));
    cx.on_action(|_: &ShowTogeda, cx| show_togeda(cx));
    cx.on_action(|_: &ClearRecent, cx| {
        mac::clear_recent();
        refresh(cx);
    });
    macro_rules! recent {
        ($($a:ident = $i:expr),*) => {$(
            cx.on_action(|_: &$a, cx| open_recent(cx, $i));
        )*};
    }
    macro_rules! template {
        ($($a:ident = $i:expr),*) => {$(
            cx.on_action(|_: &$a, cx| new_from_template(cx, $i));
        )*};
    }
    template!(Template0 = 0, Template1 = 1, Template2 = 2, Template3 = 3, Template4 = 4, Template5 = 5, Template6 = 6, Template7 = 7, Template8 = 8, Template9 = 9);
    macro_rules! default {
        ($($a:ident = $i:expr),*) => {$(
            cx.on_action(|_: &$a, cx| set_default(cx, $i));
        )*};
    }
    default!(DefaultNone = usize::MAX, Default0 = 0, Default1 = 1, Default2 = 2, Default3 = 3, Default4 = 4, Default5 = 5, Default6 = 6, Default7 = 7, Default8 = 8, Default9 = 9);
    recent!(Recent0 = 0, Recent1 = 1, Recent2 = 2, Recent3 = 3, Recent4 = 4, Recent5 = 5, Recent6 = 6, Recent7 = 7, Recent8 = 8, Recent9 = 9);
    cx.on_action(|_: &Minimize, cx| with_window(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_window(cx, |w| w.zoom_window()));
    cx.on_action(|_: &ToggleFullScreen, cx| with_window(cx, |w| w.toggle_fullscreen()));
    cx.on_action(|_: &BringAllToFront, _| mac::bring_all_to_front());
    cx.on_action(|_: &TogedaHelp, cx| cx.open_url(DOCS));
    cx.on_action(|_: &crate::commands::InfoBarHelp, cx| { crate::info::toggle_help(cx); refresh(cx); });
    mac::updates_start();
    // No `refresh` here: the editor's menus come right after (`set_editor_menus`) and build the bar once.
    cx.set_global(Menus { open, recent: Vec::new(), templates: Vec::new(), editor: None });
}

/// File › New Project: "Untitled" (" 2" and on) in ~/Music/Togeda, from the default template when one is set, else
/// with one empty Audio 1 track; opened like File › Open….
pub fn new_project(cx: &mut App) {
    made(cx, editor_core::templates::create_new(&crate::panels::state::Library::projects_root()));
}

fn made(cx: &mut App, file: anyhow::Result<PathBuf>) {
    match file {
        Ok(file) => {
            mac::note_recent(&file);
            if let Some(m) = cx.try_global::<Menus>() { (m.open.clone())(file); }
        }
        Err(e) => mac::confirm("Couldn’t make a new project.", &e.to_string(), "OK", "Cancel", |_| {}),
    }
}

fn new_from_template(cx: &mut App, i: usize) {
    let Some(t) = cx.try_global::<Menus>().and_then(|m| m.templates.get(i).cloned()) else { return };
    made(cx, editor_core::templates::new_from(&t, &crate::panels::state::Library::projects_root(), None));
}

/// Default for New Projects: template `i`, or none (usize::MAX).
fn set_default(cx: &mut App, i: usize) {
    let t = cx.try_global::<Menus>().and_then(|m| m.templates.get(i).cloned());
    editor_core::templates::set_default(t.as_deref());
    refresh(cx);
}

/// Window › Togeda, and a click on the Dock icon: the window forward, or, after Close Window, the last project again.
pub fn show_togeda(cx: &mut App) {
    if cx.windows().is_empty() {
        return super::native::reopen_closed(cx);
    }
    cx.activate(true);
    with_window(cx, |w| w.activate_window());
}

/// The editor's menus (Edit, Clip, Track, View, Transport...), placed between File and Window.
pub fn set_editor_menus(cx: &mut App, menus: Arc<dyn Fn() -> Vec<Menu>>) {
    if !cx.has_global::<Menus>() {
        return; // --no-app and --bench never install the bar
    }
    cx.global_mut::<Menus>().editor = Some(menus);
    refresh(cx);
}

/// Rebuilds the bar and the Dock menu (after a project opens or Clear Menu).
pub fn refresh(cx: &mut App) {
    if !cx.has_global::<Menus>() {
        return;
    }
    let recent: Vec<PathBuf> = mac::recent().into_iter().take(10).collect();
    let editor = cx.global::<Menus>().editor.clone();
    cx.global_mut::<Menus>().recent = recent.clone();
    let templates: Vec<PathBuf> = editor_core::templates::list(&crate::panels::state::Library::projects_root()).into_iter().take(10).map(|t| t.file).collect();
    cx.global_mut::<Menus>().templates = templates.clone();
    let mut file = file_menu(&recent, &templates);
    let mut bar = vec![app_menu()];
    let mut rest = Vec::new();
    for m in editor.map(|e| e()).unwrap_or_default() {
        match m.name.as_ref() {
            // The editor's File items go under the shell's, after a line.
            "File" => {
                if !m.items.is_empty() {
                    file.items.push(MenuItem::separator());
                    file.items.extend(m.items);
                }
            }
            // The shell owns these.
            "Togeda" | "Window" | "Help" => {}
            _ => rest.push(m),
        }
    }
    bar.push(file);
    bar.extend(rest);
    bar.push(window_menu());
    let help_on = cx.try_global::<crate::info::Info>().is_some_and(|i| i.help());
    bar.push(Menu { name: "Help".into(), items: vec![MenuItem::action("Togeda Help", TogedaHelp), MenuItem::separator(),
        MenuItem::Action { name: "Info Bar Help".into(), action: Box::new(crate::commands::InfoBarHelp), os_action: None, checked: help_on, disabled: false },
        MenuItem::action("Keyboard Shortcuts", crate::commands::KeyboardShortcuts),
        MenuItem::separator(), MenuItem::action("Send Feedback…", crate::commands::SendFeedback)], disabled: false });
    // Linux draws these in the window (linux_bar.rs), in its own places.
    let bar = if super::linux_bar::ON { linux_menus(bar) } else { bar };
    cx.set_menus(bar);
    mac::menus_set();
    let mut dock = recent_items(&recent);
    if !dock.is_empty() {
        dock.push(MenuItem::separator());
    }
    dock.push(MenuItem::action("New Project", NewProject));
    cx.set_dock_menu(dock);
}

/// The Mac's bar in Linux's places: no Togeda menu (Linux apps have none), so Quit ends File, Settings… ends Edit, and
/// About and Check for Updates… end Help; the Window menu keeps Minimize, Maximize and Full Screen (no Bring All to
/// Front, no hiding apps). The rows and their actions are the Mac's.
fn linux_menus(bar: Vec<Menu>) -> Vec<Menu> {
    let line = MenuItem::separator;
    bar.into_iter()
        .filter(|m| m.name.as_ref() != "Togeda")
        .map(|mut m| {
            match m.name.as_ref() {
                "File" => m.items.extend([line(), MenuItem::action("Quit", QuitApp)]),
                "Edit" => m.items.extend([line(), MenuItem::action("Settings…", crate::commands::AppSettings)]),
                "Window" => m.items = vec![MenuItem::action("Minimize", Minimize), MenuItem::action("Maximize", Zoom),
                    MenuItem::action("Full Screen", ToggleFullScreen), line(), MenuItem::action("Togeda", ShowTogeda)],
                "Help" => m.items.extend([line(), MenuItem::action("Check for Updates…", CheckForUpdates), MenuItem::action("About Togeda", About)]),
                _ => {}
            }
            m
        })
        .collect()
}

fn app_menu() -> Menu {
    Menu {
        name: "Togeda".into(),
        items: vec![
            MenuItem::action("About Togeda", About),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("Settings…", crate::commands::AppSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Togeda", HideApp),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Togeda", QuitApp),
        ],
        disabled: false,
    }
}

fn file_menu(recent: &[PathBuf], templates: &[PathBuf]) -> Menu {
    let mut open_recent = recent_items(recent);
    if !open_recent.is_empty() {
        open_recent.push(MenuItem::separator());
    }
    open_recent.push(MenuItem::action("Clear Menu", ClearRecent));
    Menu {
        name: "File".into(),
        items: vec![
            MenuItem::action("New Project", NewProject),
            MenuItem::submenu(Menu { name: "New from Template".into(), items: template_items(templates), disabled: false }),
            MenuItem::action("Open…", OpenProject),
            MenuItem::submenu(Menu { name: "Open Recent".into(), items: open_recent, disabled: false }),
        ],
        disabled: false,
    }
}

/// New from Template's items: the templates, then Default for New Projects ▸ (None, or one of them, ticked).
fn template_items(templates: &[PathBuf]) -> Vec<MenuItem> {
    if templates.is_empty() {
        return vec![MenuItem::Action { name: "No Templates: File › Save as Template…".into(), action: Box::new(NewProject), os_action: None, checked: false, disabled: true }];
    }
    let pick = |i: usize| -> Box<dyn gpui::Action> {
        match i { 0 => Box::new(Template0), 1 => Box::new(Template1), 2 => Box::new(Template2), 3 => Box::new(Template3), 4 => Box::new(Template4),
            5 => Box::new(Template5), 6 => Box::new(Template6), 7 => Box::new(Template7), 8 => Box::new(Template8), _ => Box::new(Template9) }
    };
    let def = |i: usize| -> Box<dyn gpui::Action> {
        match i { 0 => Box::new(Default0), 1 => Box::new(Default1), 2 => Box::new(Default2), 3 => Box::new(Default3), 4 => Box::new(Default4),
            5 => Box::new(Default5), 6 => Box::new(Default6), 7 => Box::new(Default7), 8 => Box::new(Default8), _ => Box::new(Default9) }
    };
    let now = editor_core::templates::default_template();
    let mut items: Vec<MenuItem> = templates.iter().enumerate().map(|(i, t)| MenuItem::Action { name: recent_name(t).into(), action: pick(i), os_action: None, checked: false, disabled: false }).collect();
    let mut defaults = vec![MenuItem::Action { name: "None".into(), action: Box::new(DefaultNone), os_action: None, checked: now.is_none(), disabled: false }, MenuItem::separator()];
    defaults.extend(templates.iter().enumerate().map(|(i, t)| MenuItem::Action { name: recent_name(t).into(), action: def(i), os_action: None, checked: now.as_deref() == Some(t.as_path()), disabled: false }));
    items.push(MenuItem::separator());
    items.push(MenuItem::submenu(Menu { name: "Default for New Projects".into(), items: defaults, disabled: false }));
    items
}

fn window_menu() -> Menu {
    Menu {
        name: "Window".into(),
        items: vec![
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::separator(),
            MenuItem::action("Enter Full Screen", ToggleFullScreen),
            MenuItem::separator(),
            MenuItem::action("Bring All to Front", BringAllToFront),
            MenuItem::separator(),
            MenuItem::action("Togeda", ShowTogeda),
        ],
        disabled: false,
    }
}

/// A project's name in Open Recent and the Dock menu: its file name without .togeda.
pub fn recent_name(p: &std::path::Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn recent_items(recent: &[PathBuf]) -> Vec<MenuItem> {
    recent
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = recent_name(p);
            match i {
                0 => MenuItem::action(name, Recent0),
                1 => MenuItem::action(name, Recent1),
                2 => MenuItem::action(name, Recent2),
                3 => MenuItem::action(name, Recent3),
                4 => MenuItem::action(name, Recent4),
                5 => MenuItem::action(name, Recent5),
                6 => MenuItem::action(name, Recent6),
                7 => MenuItem::action(name, Recent7),
                8 => MenuItem::action(name, Recent8),
                _ => MenuItem::action(name, Recent9),
            }
        })
        .collect()
}

fn open_recent(cx: &mut App, i: usize) {
    let (open, path) = {
        let m = cx.global::<Menus>();
        (m.open.clone(), m.recent.get(i).cloned())
    };
    if let Some(p) = path {
        mac::note_recent(&p);
        open(p);
        refresh(cx);
    }
}

fn with_window(cx: &mut App, f: impl FnOnce(&gpui::Window)) {
    if let Some(w) = cx.active_window() {
        let _ = w.update(cx, |_, window, _| f(window));
    }
}

