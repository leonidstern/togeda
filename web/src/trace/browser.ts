// The trace's browser side (issue #218): what any web app gets without
// writing a line, plus the last-session store. Like trace.ts, nothing here
// imports from a Togeda page.
//
// - browserEnv(): browser, OS, screen, cores: no ids, nothing personal.
// - watchErrors(): script errors and rejections nobody caught, with the top
//   stack frames; watchSlow(): the page frozen 200 ms or more (Chromium).
// - watchPopups(): where each menu, list or dialog opened and whether it fit
//   the window (a cut-off menu is a layout bug no event line shows).
// - layoutLines(): the screen as text when Send Feedback opens: the window,
//   its regions with their boxes, and what looks wrong (text cut off, text
//   over text, things past the window's edge). A wireframe, never pixels.
// - SessionStore: every event also goes to IndexedDB, per project, so "my
//   last session" survives a reload or a crash. A session runs from opening
//   the project until 30 minutes without an event; sessions older than 7
//   days are deleted. Writes are batched every 2 s, off the hot path. It
//   never leaves the browser unless the person ticks "Include my last
//   session" and presses Send.

import { frames, type Env, type Ev, type Trace } from "./trace";

export function browserEnv(): Env {
  const ua = navigator.userAgent;
  const pick = (re: RegExp) => ua.match(re)?.[1];
  const browser = pick(/Edg\/(\d+)/) ? `Edge ${pick(/Edg\/(\d+)/)}` : pick(/Firefox\/(\d+)/) ? `Firefox ${pick(/Firefox\/(\d+)/)}`
    : pick(/Chrome\/(\d+)/) ? `Chrome ${pick(/Chrome\/(\d+)/)}` : pick(/Version\/([\d.]+).*Safari/) ? `Safari ${pick(/Version\/([\d.]+).*Safari/)}` : "other";
  const touch = navigator.maxTouchPoints > 1;
  const os = /iPhone/.test(ua) ? "iPhone" : /iPad/.test(ua) || (/Macintosh/.test(ua) && touch) ? "iPad" : /Mac OS X/.test(ua) ? "macOS"
    : /Windows/.test(ua) ? "Windows" : /Android/.test(ua) ? "Android" : /Linux/.test(ua) ? "Linux" : "other";
  const env: Env = {
    browser, os, touch,
    screen: `${screen.width}x${screen.height}`, window: `${innerWidth}x${innerHeight}`, dpr: devicePixelRatio,
    cores: navigator.hardwareConcurrency || 0, lang: navigator.language, online: navigator.onLine,
    webgpu: "gpu" in navigator, isolated: crossOriginIsolated,
  };
  const mem = (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
  if (mem) env.memoryGB = mem;
  return env;
}

/** Errors nobody caught: message and the top frames. The same message within a second counts once. */
export function watchErrors(t: Trace): () => void {
  let last = "", at = 0;
  const note = (msg: string, stack?: string) => {
    if (/^ResizeObserver loop/.test(msg)) return; // the browser's own, harmless
    const now = Date.now();
    if (msg === last && now - at < 1000) return;
    last = msg; at = now;
    t.event("error", { msg: msg.slice(0, 300), at: frames(stack, 5) });
  };
  const onError = (e: ErrorEvent) => note(e.message || String(e.error), (e.error as Error | undefined)?.stack);
  const onReject = (e: PromiseRejectionEvent) => {
    const r = e.reason as unknown;
    note(r instanceof Error ? `${r.name}: ${r.message}` : `Unhandled rejection: ${String(r)}`, r instanceof Error ? r.stack : undefined);
  };
  addEventListener("error", onError);
  addEventListener("unhandledrejection", onReject);
  return () => { removeEventListener("error", onError); removeEventListener("unhandledrejection", onReject); };
}

/** The page frozen 200 ms or more (long tasks; Chromium only, elsewhere nothing). */
export function watchSlow(t: Trace, minMs = 200): () => void {
  if (typeof PerformanceObserver === "undefined" || !PerformanceObserver.supportedEntryTypes?.includes("longtask")) return () => {};
  const po = new PerformanceObserver((list) => {
    for (const e of list.getEntries()) if (e.duration >= minMs) t.event("slow", { ms: Math.round(e.duration) }, Math.round(performance.timeOrigin + e.startTime));
  });
  po.observe({ type: "longtask", buffered: false });
  return () => po.disconnect();
}

/** What counts as a pop-up: menus, lists (a Select's options) and dialogs, by their ARIA role. */
const POPUP = "[role=menu],[role=listbox],[role=dialog],[role=alertdialog]";
const ROWS = "[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option]";

const PRESSABLE = "button,a[href],[role=button],[role=tab],[role=option],[role=menuitem],[role=switch],[role=checkbox],[role=radio],[role=treeitem],[role=row],[data-item],[data-section]";
/** Words of an element, without any part marked data-trace-private: the app's own labels (ids stand in for names unless they tick names). */
function words(el: Element, max = 40): string {
  if (el.closest("[data-trace-private]")) return "";
  const label = el.getAttribute("aria-label");
  if (label) return label.trim().slice(0, max);
  let out = "";
  const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, { acceptNode: (n) => (n.parentElement?.closest("[data-trace-private]") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT) });
  for (let n = walk.nextNode(); n && out.length < max; n = walk.nextNode()) out += ` ${n.textContent ?? ""}`;
  return out.trim().replace(/\s+/g, " ").slice(0, max);
}
/** What a press was on: its id (not a generated one), else its words, else its tag. */
function pressName(el: Element): string {
  if (el.id && !/^react-aria|^_r_/.test(el.id)) return `#${el.id}`;
  return words(el) || el.getAttribute("role") || el.tagName.toLowerCase();
}
/** The region an element is in: the nearest ancestor with an id of its own. */
const regionOf = (el: Element) => { for (let p = el.parentElement; p; p = p.parentElement) if (p.id && !/^react-aria|^_r_/.test(p.id)) return `#${p.id}`; return undefined; };

/**
 * Each menu, list or dialog the page opens (React Aria and most kits portal
 * them into body): the last press's height in the window and what it was on,
 * its top, height, rows and their names, the window's height, and whether it
 * scrolls or reaches past an edge. Read a moment after it opens, once it has
 * moved into place; one that is gone by then (it opened again somewhere
 * else) is skipped.
 */
export function watchPopups(t: Trace, settleMs = 250): () => void {
  let press = { y: -1, at: 0, on: "" };
  const onDown = (e: PointerEvent) => {
    const el = e.target instanceof Element ? e.target.closest(PRESSABLE) ?? e.target.closest("[id]") : null;
    press = { y: Math.round(e.clientY), at: Date.now(), on: el ? pressName(el) : "" };
  };
  const look = (el: HTMLElement) => {
    if (!el.isConnected) return;
    const r = el.getBoundingClientRect();
    if (r.height === 0 && r.width === 0) return;
    const scrolls = [el, ...el.querySelectorAll<HTMLElement>("*")].some((x) => x.scrollHeight > x.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(x).overflowY));
    const cut = r.top < -1 || r.left < -1 || r.bottom > innerHeight + 1 || r.right > innerWidth + 1;
    const rows = [...el.querySelectorAll(ROWS)];
    const recent = Date.now() - press.at < 1500;
    t.event("popup", {
      role: el.getAttribute("role") ?? "", label: el.getAttribute("aria-label") ?? undefined,
      at: recent ? press.y : undefined,
      top: Math.round(r.top), h: Math.round(r.height), win: innerHeight,
      rows: rows.length || undefined, scrolls, cut,
      on: recent && press.on ? press.on : undefined,
      items: rows.length ? rows.slice(0, 30).map((x) => words(x, 32) || "?").join(" | ").slice(0, 500) : undefined,
    });
  };
  const mo = new MutationObserver((list) => {
    for (const m of list) for (const n of m.addedNodes) {
      if (!(n instanceof HTMLElement)) continue;
      // A menu or list inside a popover (React Aria wraps it in a dialog) names the pop-up; else the dialog itself.
      const el = n.querySelector<HTMLElement>("[role=menu],[role=listbox]") ?? (n.matches(POPUP) ? n : n.querySelector<HTMLElement>(POPUP));
      if (el) setTimeout(() => look(el), settleMs);
    }
  });
  mo.observe(document.body, { childList: true });
  addEventListener("pointerdown", onDown, true);
  return () => { mo.disconnect(); removeEventListener("pointerdown", onDown, true); };
}

/**
 * Presses that left no line of their own (a button that isn't a named
 * command: "+ Return", a panel's section, a tab), by name and region, and
 * wheel or swipe scrolls over lists and panels, one line a gesture with how
 * far the list moved (0: at its end, or it doesn't scroll). A drawn canvas
 * is left out: the page's own commands say what its wheel did.
 */
export function watchPresses(t: Trace, idleMs = 500): () => void {
  let n = 0;
  const unsink = t.sink(() => { n++; });
  const onClick = (e: MouseEvent) => {
    const el = e.target instanceof Element ? e.target.closest(PRESSABLE) : null;
    if (!el || typing(el)) return;
    const before = n, at = Date.now();
    // After every listener has run: only a press that logged nothing else (no cmd, no step).
    setTimeout(() => { if (n === before) t.event("press", { what: pressName(el), on: regionOf(el) }, at); }, 0);
  };
  let roll: { el: Element; on?: string; dy: number; from: number; at: number; timer: number } | null = null;
  const flush = () => {
    if (!roll) return;
    const { el, on, dy, from, at } = roll;
    roll = null;
    t.event("scroll", { on, dy: Math.round(dy), moved: Math.round(Math.abs(el.scrollTop - from)) }, at);
  };
  const onWheel = (e: WheelEvent) => {
    if (!(e.target instanceof Element) || e.target.closest("canvas") || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
    let el: Element | null = e.target;
    while (el && !(el.scrollHeight > el.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(el).overflowY))) el = el.parentElement;
    const box = el ?? e.target.closest("[id]") ?? e.target;
    if (roll && roll.el !== box) { clearTimeout(roll.timer); flush(); }
    if (!roll) roll = { el: box, on: box.id && !/^react-aria|^_r_/.test(box.id) ? `#${box.id}` : regionOf(box) ?? pressName(box), dy: 0, from: box.scrollTop, at: Date.now(), timer: 0 };
    roll.dy += e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
    clearTimeout(roll.timer);
    roll.timer = window.setTimeout(flush, idleMs);
  };
  addEventListener("click", onClick, true);
  addEventListener("wheel", onWheel, { capture: true, passive: true });
  return () => { unsink(); removeEventListener("click", onClick, true); removeEventListener("wheel", onWheel, true); };
}

/**
 * Layout problems as they first show, not only at Send: after something
 * happens on screen (a pop-up, a view, a press, a command), when the page is
 * idle, at most once every few seconds and never while playing, the layout
 * check runs and each problem not seen before in this page is one "looks"
 * line (3 a look, 40 a page).
 */
export function watchLayout(t: Trace, gapMs = 4000): () => void {
  const seen = new Set<string>();
  let playing = false, timer = 0, last = 0, total = 0;
  const idle = (f: () => void) => ("requestIdleCallback" in window ? requestIdleCallback(f, { timeout: 2000 }) : setTimeout(f, 0));
  const run = () => {
    timer = 0;
    if (document.hidden || playing || total >= 40) return;
    last = Date.now();
    let fresh = 0;
    for (const l of layoutLines()) {
      if (!PROBLEM.test(l)) continue;
      const key = l.replace(/-?\d+/g, "#");
      if (seen.has(key)) continue;
      seen.add(key);
      if (fresh++ < 3 && total++ < 40) t.event("looks", { problem: l.slice(0, 240) });
    }
  };
  const unsink = t.sink((e) => {
    if (e.k === "play") playing = e.d.to === "start";
    if (timer || e.k === "looks" || !/^(open|popup|view|sheet|press|cmd|step|key|scroll|undo|redo|toast)$/.test(e.k)) return;
    timer = window.setTimeout(() => idle(run), Math.max(800, last + gapMs - Date.now()));
  });
  return () => { unsink(); clearTimeout(timer); };
}
const PROBLEM = /^(outside|cut-text|overlap|wrapped|no-edge) /;

/** A chord as words: "Ctrl+Alt+Shift+Meta+D", "ArrowDown". */
export function chordOf(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): string {
  const k = e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  const shift = e.shiftKey && (e.key.length > 1 || /[a-z]/i.test(e.key)); // "?" already says Shift
  return `${e.ctrlKey ? "Ctrl+" : ""}${e.altKey ? "Alt+" : ""}${shift ? "Shift+" : ""}${e.metaKey ? "Meta+" : ""}${k}`;
}
const typing = (el: EventTarget | null) => el instanceof HTMLElement && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName));
/**
 * Keys the page acted on (it called preventDefault) that left no line of
 * their own, such as a list's arrows: the chord and where the keyboard was.
 * Keys pressed in a text field are never logged, so typing never is.
 */
export function watchKeys(t: Trace): () => void {
  let n = 0;
  const unsink = t.sink(() => { n++; });
  const onKey = (e: KeyboardEvent) => {
    if (e.repeat || typing(e.target) || /^(Shift|Control|Alt|Meta|CapsLock)$/.test(e.key)) return;
    const before = n, at = Date.now();
    // After every listener has run: only a key something acted on, and that logged nothing else.
    setTimeout(() => {
      if (!e.defaultPrevented || n !== before) return;
      const focus = document.activeElement && document.activeElement !== document.body ? document.activeElement : e.target instanceof Element ? e.target : null;
      const on = focus?.closest("[id]")?.id;
      t.event("key", { keys: chordOf(e), on: on ? `#${on}` : undefined }, at);
    }, 0);
  };
  addEventListener("keydown", onKey, true);
  return () => { unsink(); removeEventListener("keydown", onKey, true); };
}

// ---------- The layout as text ----------

const REGION = "[id],[role=dialog],[role=alertdialog],[role=menu],[role=listbox],[role=toolbar],[role=tablist],[role=region],header,nav,aside,main";
const box = (r: DOMRect) => `${Math.round(r.left)},${Math.round(r.top)} ${Math.round(r.width)}x${Math.round(r.height)}`;
const shown = (el: Element, r: DOMRect) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth
  && (typeof el.checkVisibility !== "function" || el.checkVisibility({ opacityProperty: true, visibilityProperty: true }));
/** Its own words: the text nodes directly inside it. */
const ownText = (el: Element) => [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent ?? "").join("").trim().replace(/\s+/g, " ");
/** How a line names an element: #id, else its role and label, else its tag and words. */
/** Words the app wrote on its own controls; anything else (comments, notes, what people typed) shows only as its tag. */
const WORDY = "button,a,label,h1,h2,h3,h4,h5,h6,[role=button],[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option],[role=tab],[role=heading],[role=switch],[role=checkbox],[role=radio]";
function nameOf(el: Element): string {
  if (el.id) return `#${el.id}`;
  const role = el.getAttribute("role"), label = el.getAttribute("aria-label");
  const own = el.closest(WORDY) && !el.closest("[data-trace-private]") ? ownText(el) : null;
  const words = (label ?? own ?? "").slice(0, 40);
  return `${role ?? el.tagName.toLowerCase()}${words ? ` ${JSON.stringify(words)}` : ""}`;
}
const inside = (el: Element) => { for (let p = el.parentElement; p; p = p.parentElement) if (p.id) return ` in #${p.id}`; return ""; };

/**
 * The screen as lines, for a reader that can't see it: "window 1440x860",
 * one line per region ("#toolbar 0,0 1440x52"), then what looks wrong:
 * "cut-text" (its words don't fit and are clipped), "overlap" (two texts
 * drawn over each other), "outside" (a region past the window's edge),
 * "wrapped" (a row's items dropped onto another line), "no-edge" (a filled
 * button the color of what's behind it).
 * Drawn things (a canvas) show only as their box; the page's state says
 * what's in them. Words come only from the app's own controls
 * (buttons, menu items, headings), never from what people wrote; mark
 * anything else private with data-trace-private. About 50 elements a millisecond; run it once, on Send.
 */
export function layoutLines(root: Element = document.body, cap = 160): string[] {
  const regions: string[] = [], wrong: string[] = [];
  const texts: { el: Element; r: DOMRect; layer: Element | null }[] = [];
  const clipOf = new Map<Element, DOMRect | null>();
  /** The part of the window an element can show in: its scrolling and clipping ancestors cut it (null: none of it). */
  const room = (el: Element | null): DOMRect | null => {
    if (!el || el === document.documentElement) return new DOMRect(0, 0, innerWidth, innerHeight);
    if (clipOf.has(el)) return clipOf.get(el)!;
    const up = room(el.parentElement);
    let out = up;
    if (up && el instanceof HTMLElement && !/visible/.test(getComputedStyle(el).overflow)) out = cross(up, el.getBoundingClientRect());
    clipOf.set(el, out);
    return out;
  };
  const all = root.querySelectorAll("*");
  for (let i = 0; i < all.length && i < 8000; i++) {
    const el = all[i];
    if (el.closest("svg") && el.tagName.toLowerCase() !== "svg") continue;
    const full = el.getBoundingClientRect();
    if (!shown(el, full)) continue;
    const space = room(el.parentElement);
    const r = space && cross(space, full);
    if (!r) continue; // scrolled or clipped out of sight
    if (el instanceof HTMLElement && wrong.length < 60) {
      const cs = getComputedStyle(el);
      if (/flex/.test(cs.display) && cs.flexWrap === "wrap") {
        // A row whose items went onto more than one line: which ones dropped.
        const kids = [...el.children].map((c) => ({ c, r: c.getBoundingClientRect() })).filter((k) => k.r.width > 0 && k.r.height > 0);
        const top = Math.min(...kids.map((k) => k.r.top));
        const down = kids.filter((k) => k.r.top >= top + Math.max(4, kids[0]?.r.height ?? 0) * 0.75 && k.c.matches(`${WORDY},[id],[aria-label]`));
        if (kids.length > 1 && down.length) wrong.push(`wrapped ${nameOf(el)}${inside(el)} ${box(full)}: ${down.slice(0, 3).map((k) => nameOf(k.c)).join(", ")} dropped to the next line`);
      }
      if (el.matches("button,[role=button]")) {
        // A filled button the same color as what's behind it, with no border: its box can't be seen.
        const bg = cs.backgroundColor;
        if (!/^(transparent|rgba\([^)]*, 0\))$/.test(bg) && !(parseFloat(cs.borderTopWidth) > 0 && cs.borderTopColor !== bg)) {
          let up = el.parentElement, under = "";
          while (up && !under) { const b = getComputedStyle(up).backgroundColor; if (!/^(transparent|rgba\([^)]*, 0\))$/.test(b)) under = b; else up = up.parentElement; }
          if (under === bg) wrong.push(`no-edge ${nameOf(el)}${inside(el)} ${box(full)}: same color as ${up ? nameOf(up) : "the page"} behind it (${bg})`);
        }
      }
    }
    if (el.matches(REGION) && full.width >= 24 && full.height >= 12) {
      regions.push(`${nameOf(el)} ${box(full)}`);
      // Past the window where no list scrolls to it (a column scrolled out of a list is fine) and nothing clips it first.
      const W = innerWidth, H = innerHeight;
      const scrolls = (axis: "overflowX" | "overflowY") => { for (let p = el.parentElement; p; p = p.parentElement) if (/auto|scroll/.test(getComputedStyle(p)[axis])) return true; return false; };
      if ((((full.top < -1 && space!.top <= 1) || (full.bottom > H + 1 && space!.bottom >= H - 1)) && !scrolls("overflowY"))
        || (((full.left < -1 && space!.left <= 1) || (full.right > W + 1 && space!.right >= W - 1)) && !scrolls("overflowX"))) wrong.push(`outside ${nameOf(el)} ${box(full)} window ${W}x${H}`);
    }
    if (!ownText(el)) continue;
    // The words' own box (not the element's), cut to what shows.
    const range = document.createRange();
    const nodes = [...el.childNodes].filter((n) => n.nodeType === 3 && n.textContent?.trim());
    range.setStartBefore(nodes[0]); range.setEndAfter(nodes[nodes.length - 1]);
    const words = cross(r, range.getBoundingClientRect());
    if (words) texts.push({ el, r: words, layer: el.closest(POPUP) });
    if (el instanceof HTMLElement) {
      const cs = getComputedStyle(el);
      const clips = cs.textOverflow === "ellipsis" || /hidden|clip/.test(cs.overflowX + cs.overflowY);
      if (clips && (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)) {
        wrong.push(`cut-text ${nameOf(el)}${inside(el)} ${box(full)} needs ${el.scrollWidth}x${el.scrollHeight}`);
      }
    }
  }
  // Words over words: two texts' boxes crossing by more than 3 px, neither inside the other.
  // Only words that show: under anything opaque drawn on top (a pinned row, a sheet, the other's own button), they can't clash.
  const showing = (el: Element, r: DOMRect) => {
    for (const c of document.elementsFromPoint(r.left + r.width / 2, r.top + r.height / 2)) {
      if (c === el || el.contains(c) || c.contains(el)) return true;
      if (!/^(transparent|rgba\([^)]*, 0\))$/.test(getComputedStyle(c).backgroundColor)) return false;
    }
    return true;
  };
  // A modal menu makes the page behind it inert, and hit tests skip inert elements and ones with
  // pointer events off; for this look only (synchronous, nothing paints in between) every element counts.
  const peek = new CSSStyleSheet();
  peek.replaceSync("* { pointer-events: auto !important; }");
  const sheets = [...document.adoptedStyleSheets];
  document.adoptedStyleSheets = [...sheets, peek];
  const inert = [...document.querySelectorAll<HTMLElement>("[inert]")];
  for (const e of inert) e.inert = false;
  const n = Math.min(texts.length, 700);
  try {
    for (let a = 0; a < n && wrong.length < cap; a++) {
      for (let b = a + 1; b < n; b++) {
        const A = texts[a], B = texts[b];
        const x = cross(A.r, B.r);
        // Only within one layer: a menu or dialog drawn over the page is meant to cover it.
        if (x && x.width > 3 && x.height > 3 && A.layer === B.layer && !A.el.contains(B.el) && !B.el.contains(A.el)
          && showing(A.el, A.r) && showing(B.el, B.r)) wrong.push(`overlap ${nameOf(A.el)} ${box(A.r)} / ${nameOf(B.el)} ${box(B.r)}`);
      }
    }
  } finally {
    document.adoptedStyleSheets = sheets;
    for (const e of inert) e.inert = true;
  }
  const head = [`window ${innerWidth}x${innerHeight}`];
  const rest = cap - head.length - Math.min(wrong.length, 60);
  return [...head, ...wrong.slice(0, 60), ...regions.slice(0, Math.max(0, rest))];
}
/** Where two boxes cross, or null. */
function cross(a: DOMRect, b: DOMRect): DOMRect | null {
  const l = Math.max(a.left, b.left), t = Math.max(a.top, b.top), r = Math.min(a.right, b.right), btm = Math.min(a.bottom, b.bottom);
  return r > l && btm > t ? new DOMRect(l, t, r - l, btm - t) : null;
}

// ---------- The last-session store ----------

export type SessionInfo = { id: string; project: string; from: number; to: number; n: number };

const DB = "togeda-trace";
const IDLE_MS = 30 * 60_000;
const KEEP_MS = 7 * 24 * 3600_000;
const FLUSH_MS = 2000;
const MAX_PER_SESSION = 20_000;

let dbp: Promise<IDBDatabase | null> | null = null;
function open(): Promise<IDBDatabase | null> {
  dbp ??= new Promise((resolve) => {
    try {
      const r = indexedDB.open(DB, 1);
      r.onupgradeneeded = () => {
        const db = r.result;
        db.createObjectStore("events", { autoIncrement: true }).createIndex("s", "s");
        db.createObjectStore("sessions", { keyPath: "id" }).createIndex("project", "project");
      };
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => resolve(null); // a private window: no store, the rest works
    } catch { resolve(null); }
  });
  return dbp;
}
const done = (tx: IDBTransaction) => new Promise<void>((res, rej) => { tx.oncomplete = () => res(); tx.onerror = tx.onabort = () => rej(tx.error); });
const req = <T>(r: IDBRequest<T>) => new Promise<T>((res, rej) => { r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });

export class SessionStore {
  private queue: Ev[] = [];
  private timer: ReturnType<typeof setTimeout> | null = null;
  private cur: SessionInfo;
  private stopped = false;

  constructor(readonly project: string, now = Date.now()) {
    this.cur = this.fresh(now);
    void this.prune(now);
    addEventListener("pagehide", this.flushNow);
  }

  private fresh(now: number): SessionInfo {
    return { id: `${now.toString(36)}-${Math.random().toString(36).slice(2, 8)}`, project: this.project, from: now, to: now, n: 0 };
  }

  /** The session events go to now. */
  get current(): SessionInfo { return this.cur; }

  add(e: Ev) {
    if (this.stopped) return;
    if (this.cur.n > 0 && e.t - this.cur.to > IDLE_MS) { void this.flush(); this.cur = this.fresh(e.t); }
    if (this.cur.n >= MAX_PER_SESSION) return; // a runaway loop mustn't fill the disk
    this.cur.n++;
    this.cur.to = Math.max(this.cur.to, e.t);
    this.queue.push(e);
    this.timer ??= setTimeout(this.flushNow, FLUSH_MS);
  }

  private flushNow = () => { void this.flush(); };

  /** Writes what's queued, in one transaction. */
  async flush(): Promise<void> {
    if (this.timer !== null) { clearTimeout(this.timer); this.timer = null; }
    if (!this.queue.length) return;
    const evs = this.queue, s = { ...this.cur };
    this.queue = [];
    const db = await open();
    if (!db) return;
    try {
      const tx = db.transaction(["events", "sessions"], "readwrite");
      const store = tx.objectStore("events");
      for (const e of evs) store.add({ s: s.id, t: e.t, k: e.k, d: e.d });
      tx.objectStore("sessions").put(s);
      await done(tx);
    } catch { /* full or blocked: the in-memory trace still works */ }
  }

  /** This project's sessions in this browser, newest first. */
  async sessions(): Promise<SessionInfo[]> {
    await this.flush();
    const db = await open();
    if (!db) return this.cur.n ? [this.cur] : [];
    try {
      const all = await req(db.transaction("sessions").objectStore("sessions").index("project").getAll(this.project)) as SessionInfo[];
      return all.filter((x) => x.n > 0).sort((a, b) => b.from - a.from);
    } catch { return []; }
  }

  /** A session's events, oldest first. */
  async events(id: string): Promise<Ev[]> {
    await this.flush();
    const db = await open();
    if (!db) return [];
    try {
      const rows = await req(db.transaction("events").objectStore("events").index("s").getAll(id)) as (Ev & { s: string })[];
      return rows.map(({ t, k, d }) => ({ t, k, d }));
    } catch { return []; }
  }

  /** Deletes sessions (any project) that ended over 7 days ago. */
  async prune(now = Date.now()): Promise<number> {
    const db = await open();
    if (!db) return 0;
    try {
      const old = (await req(db.transaction("sessions").objectStore("sessions").getAll()) as SessionInfo[]).filter((x) => now - x.to > KEEP_MS);
      for (const x of old) {
        const tx = db.transaction(["events", "sessions"], "readwrite");
        const keys = await req(tx.objectStore("events").index("s").getAllKeys(x.id));
        for (const k of keys) tx.objectStore("events").delete(k);
        tx.objectStore("sessions").delete(x.id);
        await done(tx);
      }
      return old.length;
    } catch { return 0; }
  }

  /** Another project opens in this page: write what's left and stop. */
  stop() {
    void this.flush();
    this.stopped = true;
    removeEventListener("pagehide", this.flushNow);
  }
}

/** "2 h 14 min", "6 min", "under a minute". */
export function lengthText(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return "under a minute";
  const h = Math.floor(min / 60), m = min % 60;
  return h ? `${h} h${m ? ` ${m} min` : ""}` : `${m} min`;
}
