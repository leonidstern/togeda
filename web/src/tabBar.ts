// The tab row of the Togeda window (Leo 2026-11-30, "tabs like in
// figma for projects", picks: the row above the toolbar, no Home tab, the
// recommended keys, sound and memory rules). One tab per open project, each
// its own page (bridge/src/mac/Studio.mm keeps the list and sends it to
// every page); every page draws the same row, so switching shows no seam.
// The window buttons sit at its left; its empty space drags the window
// (app.ts). Full names, wrapping to two lines, never "…"; every tab shows its
// close button, not only under the pointer. When the tabs don't fit they
// shrink to 120 px, the row scrolls, and "N more" lists them all.
//
// On Windows the tabs sit in the window's menu row (./winBar.ts), between the
// menus and the window's buttons, where the project's name was; the row has
// no menu bar to hold the tab keys, so this listens for them (Ctrl+W,
// Ctrl+Shift+T, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+1-8).
//
// Plain DOM, outside React like the timeline: it is up before the project loads.

import { tabs, type AppTab } from "./app";
import type { MenuEntry } from "./arrange/ui/ctx";

type Opts = {
  /** Opens one of the page's own menus (ui/ContextMenu.tsx) at a point. */
  open: (x: number, y: number, items: MenuEntry[]) => void;
  /** + : a new project in a new tab (File › New Project). */
  newProject: () => void;
  /** A tab's own items (Show in Finder, Copy Link for Agent), for its project. */
  extra: (t: AppTab) => MenuEntry[];
  /** Windows: the menu row's slot the tabs take, and the tab keys are this row's to catch. */
  into?: HTMLElement;
};

const X = '<svg class="icon stroke" width="9" height="9" viewBox="0 0 9 9" fill="none" stroke="currentColor" aria-hidden="true"><path d="M1 1l7 7M8 1L1 8"/></svg>';
const PLUS = '<svg class="icon stroke" width="11" height="11" viewBox="0 0 11 11" fill="none" stroke="currentColor" aria-hidden="true"><path d="M5.5 0.5v10M0.5 5.5h10"/></svg>';
const PLAY = '<svg width="7" height="8" viewBox="0 0 7 8" aria-hidden="true"><path d="M0 0l7 4-7 4z" fill="currentColor"/></svg>';

export function mountTabBar(o: Opts): void {
  const bar = document.createElement("div");
  bar.id = "tabbar";
  if (o.into) bar.className = "inline";
  bar.innerHTML = `<div class="tabbar-tabs" role="tablist" aria-label="Projects"></div>
    <button type="button" class="tabbar-new" aria-label="New Project" data-info="New Project: a new project in a new tab (${o.into ? "Ctrl" : "Cmd"}+N).">${PLUS}</button>
    <button type="button" class="tabbar-more" hidden></button>`;
  if (o.into) o.into.replaceWith(bar);
  else document.body.prepend(bar);
  const row = bar.querySelector<HTMLElement>(".tabbar-tabs")!;
  const more = bar.querySelector<HTMLButtonElement>(".tabbar-more")!;
  bar.querySelector<HTMLButtonElement>(".tabbar-new")!.addEventListener("click", () => o.newProject());

  let list: AppTab[] = [];
  const mod = o.into ? "Ctrl" : "Cmd";
  const menuFor = (t: AppTab): MenuEntry[] => {
    const at = list.indexOf(t);
    return [
      { id: "tab-close", label: "Close Tab", keys: `${mod}+W`, run: () => tabs.close(t.id) },
      { id: "tab-close-others", label: "Close Other Tabs", disabled: list.length < 2, run: () => tabs.closeOthers(t.id) },
      { id: "tab-close-right", label: "Close Tabs to the Right", disabled: at === list.length - 1, run: () => tabs.closeRight(t.id) },
      { id: "tab-reopen", label: "Reopen Closed Tab", keys: `${mod}+Shift+T`, run: () => tabs.reopen() },
      ...(o.extra(t).length ? ["-" as const, ...o.extra(t)] : []),
    ];
  };

  // Dragging a tab along the row reorders it; a 1 px mark shows where it goes.
  let drag: { id: string; x0: number; on: boolean; to: number } | null = null;
  const mark = document.createElement("div");
  mark.className = "tabbar-mark";
  const slotAt = (x: number): number => {
    const els = [...row.querySelectorAll<HTMLElement>(".tab")];
    let i = 0;
    for (const el of els) { const r = el.getBoundingClientRect(); if (x > r.left + r.width / 2) i++; }
    return i;
  };

  const draw = () => {
    row.replaceChildren(...list.map((t) => {
      const el = document.createElement("div");
      el.className = `tab${t.front ? " front" : ""}${t.asleep ? " asleep" : ""}`;
      el.setAttribute("role", "tab");
      el.setAttribute("aria-selected", String(t.front));
      el.dataset.id = t.id;
      const name = t.name || "Opening…";
      el.dataset.info = `${name}${t.asleep ? ": asleep, its plug-ins unloaded. Click to open it again." : t.front ? "" : ": click to bring it to the front."}`;
      el.innerHTML = `${t.playing ? `<span class="tab-play">${PLAY}</span>` : ""}<span class="tab-name"></span>${t.asleep ? '<span class="tab-state">Asleep</span>' : ""}${t.changed ? '<span class="tab-dot"></span>' : ""}<button type="button" class="tab-x" aria-label="Close Tab" data-info="Close Tab (${mod}+W)">${X}</button>`;
      el.querySelector<HTMLElement>(".tab-name")!.textContent = name;
      const dot = el.querySelector<HTMLElement>(".tab-dot");
      if (dot) { dot.style.background = t.color || "var(--color-accent)"; dot.title = "Changed since you last looked"; }
      el.querySelector(".tab-x")!.addEventListener("click", (e) => { e.stopPropagation(); tabs.close(t.id); });
      el.addEventListener("pointerdown", (e) => {
        if (e.button !== 0 || (e.target as Element).closest(".tab-x")) return;
        drag = { id: t.id, x0: e.clientX, on: false, to: list.indexOf(t) };
        el.setPointerCapture(e.pointerId);
      });
      el.addEventListener("pointermove", (e) => {
        if (!drag || drag.id !== t.id) return;
        if (!drag.on && Math.abs(e.clientX - drag.x0) < 4) return;
        drag.on = true;
        drag.to = slotAt(e.clientX);
        const els = [...row.querySelectorAll<HTMLElement>(".tab")];
        const ref = els[drag.to]?.getBoundingClientRect() ?? els.at(-1)?.getBoundingClientRect();
        if (!ref) return;
        const x = els[drag.to] ? ref.left : ref.right;
        mark.style.left = `${x - bar.getBoundingClientRect().left}px`;
        if (!mark.isConnected) bar.append(mark);
      });
      el.addEventListener("pointerup", () => {
        const d = drag;
        drag = null;
        mark.remove();
        if (!d || d.id !== t.id) return;
        if (!d.on) { if (!t.front) tabs.select(t.id); return; }
        const from = list.indexOf(t);
        const to = d.to > from ? d.to - 1 : d.to;
        if (to !== from) tabs.move(t.id, to);
      });
      el.addEventListener("pointercancel", () => { drag = null; mark.remove(); });
      // A middle click closes, as in any browser.
      el.addEventListener("auxclick", (e) => { if (e.button === 1) { e.preventDefault(); tabs.close(t.id); } });
      el.addEventListener("contextmenu", (e) => { e.preventDefault(); o.open(e.clientX, e.clientY, menuFor(t)); });
      return el;
    }));
    // Each tab is never narrower than its name in two lines (never cut off; up to 480 px): a long name makes its tab
    // wider, and the tabs shrink only down to that before the row scrolls.
    for (const name of row.querySelectorAll<HTMLElement>(".tab-name")) {
      const tab = name.parentElement!;
      tab.style.flexShrink = "0";
      let w = 120;
      for (; w < 480; w += 20) {
        tab.style.width = tab.style.maxWidth = `${w}px`;
        if (name.scrollHeight <= name.clientHeight + 1) break;
      }
      tab.style.width = tab.style.flexShrink = "";
      tab.style.minWidth = `${w}px`;
      tab.style.maxWidth = `${Math.max(w, 220)}px`;
    }
    // The front tab in view; the tabs out of view counted on "N more".
    row.querySelector<HTMLElement>(".tab.front")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    fit();
  };
  const fit = () => {
    const box = row.getBoundingClientRect();
    const hidden = [...row.querySelectorAll<HTMLElement>(".tab")].filter((el) => {
      const r = el.getBoundingClientRect();
      return r.left < box.left - 1 || r.right > box.right + 1;
    }).length;
    more.hidden = hidden === 0;
    more.textContent = `${hidden} more`;
  };
  more.addEventListener("click", () => {
    const r = more.getBoundingClientRect();
    o.open(r.left, r.bottom, list.map((t): MenuEntry => ({
      id: `tab-go-${t.id}`, label: t.name || "Opening…", checked: t.front, hint: t.asleep ? "Asleep" : undefined, run: () => tabs.select(t.id),
    })));
  });
  row.addEventListener("scroll", fit, { passive: true });
  row.addEventListener("wheel", (e) => { if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) { row.scrollLeft += e.deltaY; e.preventDefault(); } }, { passive: false });
  new ResizeObserver(fit).observe(row);

  // Windows: the tab keys (the Mac's menu bar has them as its own items).
  if (o.into) addEventListener("keydown", (e) => {
    if (!e.ctrlKey || e.altKey || e.metaKey) return;
    const me = list.findIndex((t) => t.front);
    let run: (() => void) | null = null;
    if (e.code === "KeyW" && !e.shiftKey) run = () => { const t = list[me]; if (t) tabs.close(t.id); };
    else if (e.code === "KeyT" && e.shiftKey) run = tabs.reopen;
    else if (e.key === "Tab" && list.length > 1) run = () => { const t = list[(me + (e.shiftKey ? list.length - 1 : 1)) % list.length]; if (t) tabs.select(t.id); };
    else if (!e.shiftKey && /^Digit[1-8]$/.test(e.code)) run = () => { const t = list[Number(e.code.slice(5)) - 1]; if (t && !t.front) tabs.select(t.id); };
    if (!run) return;
    e.preventDefault();
    e.stopPropagation();
    run();
  }, true);

  const refresh = () => { list = tabs.list(); draw(); };
  window.addEventListener("togeda:tabs", refresh);
  refresh();
}
