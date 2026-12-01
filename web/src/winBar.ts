// The Togeda window's menu row on Windows (Leo 2026-11-10, rec 2a of the
// Windows spec): the window has no Windows title bar, so this row is it. The
// menus (the Mac menu bar's, from main.tsx), the project's name, and
// minimize, maximize and close. Its empty space drags the window, snaps it and
// double-clicks to maximize (CSS app-region, WebView2's non-client regions;
// win/Studio.cpp on the park/windows branch). Alt or F10 opens File from the keyboard, as in
// any Windows app; Ctrl+N, Ctrl+O and F11 are the window's own keys.
//
// Plain DOM, outside React like the timeline: it is up before the song loads.

import { onAppEvent, win, windowState } from "./app";
import type { MenuEntry } from "./arrange/ui/ctx";

type Menus = {
  /** The menus as they are now: each a submenu entry ("File" and its items). */
  menus: () => MenuEntry[];
  /** Opens a menu's items under its title (the page's own menus, ui/ContextMenu.tsx). */
  open: (x: number, y: number, items: MenuEntry[], keyboard: boolean) => void;
  isOpen: () => boolean;
  close: () => void;
  /** Ctrl+N: the File menu's New Project. */
  newProject: () => void;
};

const ICON = {
  minimize: '<path d="M0.5 5.5h10" />',
  maximize: '<rect x="0.5" y="0.5" width="10" height="10" />',
  restore: '<rect x="0.5" y="2.5" width="8" height="8" /><path d="M2.5 2.5v-2h8v8h-2" />',
  close: '<path d="M0.5 0.5l10 10M10.5 0.5l-10 10" />',
};
const svg = (d: string) => `<svg class="icon stroke" width="11" height="11" viewBox="0 0 11 11" fill="none" stroke="currentColor" aria-hidden="true">${d}</svg>`;

export function mountWinBar(m: Menus): void {
  const bar = document.createElement("div");
  bar.id = "winbar";
  bar.setAttribute("role", "menubar");
  bar.setAttribute("aria-label", "Togeda");
  bar.innerHTML = `<img class="winbar-mark" src="/favicon.svg" alt="" draggable="false"><div class="winbar-menus"></div>
    <div class="winbar-title" aria-hidden="true"></div>
    <div class="winbar-caption">
      <button type="button" data-cap="minimize" aria-label="Minimize" tabindex="-1">${svg(ICON.minimize)}</button>
      <button type="button" data-cap="maximize" aria-label="Maximize" tabindex="-1">${svg(ICON.maximize)}</button>
      <button type="button" data-cap="close" aria-label="Close" tabindex="-1">${svg(ICON.close)}</button>
    </div>`;
  document.body.prepend(bar);
  const row = bar.querySelector<HTMLElement>(".winbar-menus")!;
  const title = bar.querySelector<HTMLElement>(".winbar-title")!;
  const max = bar.querySelector<HTMLButtonElement>("[data-cap=maximize]")!;

  // The titles, from the menus (their words don't change while the window is open).
  let shown: string | null = null; // the menu open from this row
  const titles = (): HTMLButtonElement[] => [...row.querySelectorAll<HTMLButtonElement>("button")];
  const openAt = (id: string, keyboard: boolean) => {
    const entry = m.menus().find((e): e is Extract<MenuEntry, { items: MenuEntry[] }> => e !== "-" && "items" in e && e.id === id);
    const b = titles().find((t) => t.dataset.menu === id);
    if (!entry || !b) return;
    const r = b.getBoundingClientRect();
    shown = id;
    for (const t of titles()) t.classList.toggle("on", t === b);
    m.open(r.left, r.bottom - 2, entry.items, keyboard);
  };
  const build = () => {
    row.replaceChildren(...m.menus().flatMap((e) => {
      if (e === "-" || !("items" in e)) return [];
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = e.label;
      b.dataset.menu = e.id;
      b.setAttribute("role", "menuitem");
      b.setAttribute("aria-haspopup", "menu");
      b.tabIndex = -1;
      b.addEventListener("pointerdown", (ev) => {
        if (ev.button !== 0) return;
        ev.preventDefault();
        if (shown === e.id && m.isOpen()) { m.close(); shown = null; sync(); return; }
        openAt(e.id, false);
      });
      return [b];
    }));
  };
  build();

  // The lit title follows the open menu; it goes out when the menu closes.
  const sync = () => {
    if (shown && !m.isOpen()) shown = null;
    for (const t of titles()) t.classList.toggle("on", t.dataset.menu === shown);
  };
  setInterval(sync, 150);
  // With a menu open, pointing at another title opens that one (the open menu covers the page, so by position).
  addEventListener("pointermove", (ev) => {
    if (!shown || !m.isOpen() || ev.clientY > bar.getBoundingClientRect().bottom) return;
    const over = titles().find((t) => { const r = t.getBoundingClientRect(); return ev.clientX >= r.left && ev.clientX < r.right; });
    if (over && over.dataset.menu !== shown) openAt(over.dataset.menu!, false);
  }, true);

  // Left and Right move between menus, as in a menu bar (not out of a submenu, not into one).
  addEventListener("keydown", (ev) => {
    if (!shown || !m.isOpen() || (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight")) return;
    const focused = document.activeElement as HTMLElement | null;
    if (ev.key === "ArrowRight" && focused?.getAttribute("aria-haspopup")) return;
    if (ev.key === "ArrowLeft" && document.querySelectorAll("[role=menu]").length > 1) return;
    const list = titles(), at = list.findIndex((t) => t.dataset.menu === shown);
    const next = list[(at + (ev.key === "ArrowRight" ? 1 : list.length - 1)) % list.length];
    ev.preventDefault();
    ev.stopPropagation();
    if (next) openAt(next.dataset.menu!, true);
  }, true);

  // Alt alone (pressed and let go with nothing between) or F10: File, from the keyboard.
  let altAlone = false;
  addEventListener("keydown", (ev) => {
    if (ev.key === "Alt") { altAlone = !ev.repeat && !ev.ctrlKey && !ev.shiftKey && !ev.metaKey; return; }
    altAlone = false;
    const plain = !ev.altKey && !ev.shiftKey && !ev.metaKey;
    let run: (() => void) | null = null;
    if (ev.key === "F10" && plain && !ev.ctrlKey) run = () => { const first = titles()[0]; if (first) openAt(first.dataset.menu!, true); };
    else if (ev.key === "F11" && plain && !ev.ctrlKey) run = win.fullScreen;
    else if (ev.ctrlKey && plain && ev.code === "KeyN") run = m.newProject;
    else if (ev.ctrlKey && plain && ev.code === "KeyO") run = win.openDialog;
    if (!run) return;
    ev.preventDefault();
    ev.stopPropagation();
    run();
  }, true);
  addEventListener("keyup", (ev) => {
    if (ev.key !== "Alt" || !altAlone) return;
    altAlone = false;
    ev.preventDefault();
    if (m.isOpen()) { m.close(); shown = null; sync(); return; }
    const first = titles()[0];
    if (first) openAt(first.dataset.menu!, true);
  }, true);
  for (const t of ["pointerdown", "wheel", "blur"]) addEventListener(t, () => { altAlone = false; }, true);

  // The project's name in the middle (the page's title without "· Togeda").
  const name = () => { title.textContent = document.title.replace(/\s*·\s*Togeda$/, ""); };
  name();
  new MutationObserver(name).observe(document.head, { subtree: true, childList: true, characterData: true });

  // The window's buttons.
  bar.querySelector("[data-cap=minimize]")!.addEventListener("click", win.minimize);
  max.addEventListener("click", win.maximize);
  bar.querySelector("[data-cap=close]")!.addEventListener("click", win.close);
  const state = () => {
    const s = windowState();
    max.innerHTML = svg(s.maximized ? ICON.restore : ICON.maximize);
    max.setAttribute("aria-label", s.maximized ? "Restore" : "Maximize");
    document.documentElement.classList.toggle("win-max", s.maximized);
    document.documentElement.classList.toggle("full-screen", s.fullScreen);
  };
  state();
  onAppEvent((e) => { if (e.t === "window") state(); });
}
