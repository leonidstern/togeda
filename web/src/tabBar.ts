// The tab row of the Togeda window on a Mac (Leo 2026-11-30, "tabs like in
// figma for projects", picks: the row above the toolbar, no Home tab, the
// recommended keys, sound and memory rules). One tab per open project, each
// its own page (native/old_app/mac/Studio.mm keeps the list and sends it to
// every page); every page draws the same row, so switching shows no seam.
// The window buttons sit at its left; its empty space drags the window
// (app.ts). Full names, wrapping to two lines, never "…"; every tab shows its
// close button, not only under the pointer. When the tabs don't fit they
// shrink to 120 px, the row scrolls, and "N more" lists them all.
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
};

const X = '<svg class="icon stroke" width="9" height="9" viewBox="0 0 9 9" fill="none" stroke="currentColor" aria-hidden="true"><path d="M1 1l7 7M8 1L1 8"/></svg>';
const PLUS = '<svg class="icon stroke" width="11" height="11" viewBox="0 0 11 11" fill="none" stroke="currentColor" aria-hidden="true"><path d="M5.5 0.5v10M0.5 5.5h10"/></svg>';
const PLAY = '<svg width="7" height="8" viewBox="0 0 7 8" aria-hidden="true"><path d="M0 0l7 4-7 4z" fill="currentColor"/></svg>';

export function mountTabBar(o: Opts): void {
  const bar = document.createElement("div");
  bar.id = "tabbar";
  bar.innerHTML = `<div class="tabbar-tabs" role="tablist" aria-label="Projects"></div>
    <button type="button" class="tabbar-new" aria-label="New Project" data-info="New Project: a new project in a new tab (Cmd+N).">${PLUS}</button>
    <button type="button" class="tabbar-more" hidden></button>`;
  document.body.prepend(bar);
  const row = bar.querySelector<HTMLElement>(".tabbar-tabs")!;
  const more = bar.querySelector<HTMLButtonElement>(".tabbar-more")!;
  bar.querySelector<HTMLButtonElement>(".tabbar-new")!.addEventListener("click", () => o.newProject());

  let list: AppTab[] = [];
  const menuFor = (t: AppTab): MenuEntry[] => {
    const at = list.indexOf(t);
    return [
      { id: "tab-close", label: "Close Tab", keys: "Cmd+W", run: () => tabs.close(t.id) },
      { id: "tab-close-others", label: "Close Other Tabs", disabled: list.length < 2, run: () => tabs.closeOthers(t.id) },
      { id: "tab-close-right", label: "Close Tabs to the Right", disabled: at === list.length - 1, run: () => tabs.closeRight(t.id) },
      { id: "tab-reopen", label: "Reopen Closed Tab", keys: "Cmd+Shift+T", run: () => tabs.reopen() },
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
      el.innerHTML = `${t.playing ? `<span class="tab-play">${PLAY}</span>` : ""}<span class="tab-name"></span>${t.asleep ? '<span class="tab-state">Asleep</span>' : ""}${t.changed ? '<span class="tab-dot"></span>' : ""}<button type="button" class="tab-x" aria-label="Close Tab" data-info="Close Tab (Cmd+W)">${X}</button>`;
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
    keepFront();
  };
  // Scrolls the row (only the row) so the front tab shows whole. "N more" showing or going narrows the row, so
  // count, scroll, then count again.
  const keepFront = () => {
    fit();
    const f = row.querySelector<HTMLElement>(".tab.front");
    if (f) {
      const r = f.getBoundingClientRect(), b = row.getBoundingClientRect();
      if (r.left < b.left) row.scrollLeft -= b.left - r.left;
      else if (r.right > b.right) row.scrollLeft += Math.min(r.right - b.right, r.left - b.left);
    }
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
  new ResizeObserver(keepFront).observe(row);

  const refresh = () => { list = tabs.list(); draw(); };
  window.addEventListener("togeda:tabs", refresh);
  refresh();
}
