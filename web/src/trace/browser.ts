// The trace's browser side (issue #218): what any web app gets without
// writing a line, plus the last-session store. Like trace.ts, nothing here
// imports from a Togeda page.
//
// - browserEnv(): browser, OS, screen, cores: no ids, nothing personal.
// - watchErrors(): script errors and rejections nobody caught, with the top
//   stack frames; watchSlow(): the page frozen 200 ms or more (Chromium).
// - watchPopups(): where each menu, list or dialog opened and whether it fit
//   the window (a cut-off menu is a layout bug no event line shows).
// - watchEffects(): what each key, press, command and drag's undo step did, on its own line:
//   the page's glance before and after, where the keyboard went, which list
//   scrolled and how far, what opened, and for any app the states of
//   controls that flipped, elements that came or went, the address and the
//   requests sent; or "nothing changed" (and how many times in a row).
// - layoutLines(): the screen as text when Send Feedback opens: the window,
//   its regions with their boxes, and what looks wrong (text cut off, text
//   over text, things past the window's edge, too faint, faded, squeezed,
//   covered). A wireframe, never pixels. senses.ts adds what canvases drew.
// - SessionStore: every event also goes to IndexedDB, per project, so a
//   session survives a reload or a crash. A session runs from opening the
//   project until 30 minutes without an event; sessions older than 7 days
//   are deleted. Writes are batched every 2 s, off the hot path. Nothing
//   leaves the browser before Send: the session going on now goes with
//   "Where you are and what you just did", an earlier one only when the
//   person ticks "Include an earlier session".

import { changes, contrast, frames, over, parseColor, type Env, type Ev, type Glance, type Trace } from "./trace";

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
  if (PerformanceObserver.supportedEntryTypes.includes("long-animation-frame")) return () => {}; // watchTiming says it, with the script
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
/** An element's own id, unless a library made it up (React's useId, React Aria, Radix, Base UI, Headless UI, MUI): those change between renders and name nothing. */
const MADE = /^(react-aria|_r_|:r|«r|radix-|base-ui-|headlessui-|mui-)/;
export const ownId = (el: Element) => (el.id && !MADE.test(el.id) ? el.id : "");
/** What a press was on: its id (not a generated one), else its words, else its tag. */
export function pressName(el: Element): string {
  if (ownId(el)) return `#${el.id}`;
  return words(el) || el.getAttribute("role") || el.tagName.toLowerCase();
}
/** The region an element is in: the nearest ancestor with an id of its own. */
export const regionOf = (el: Element) => { for (let p = el.parentElement; p; p = p.parentElement) if (ownId(p)) return `#${p.id}`; return undefined; };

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
  const unsink = t.sink((e) => { if (CAUSES.test(e.k)) n++; });
  const onClick = (e: MouseEvent) => {
    if (!(e.target instanceof Element)) return;
    const el = e.target.closest(PRESSABLE);
    if (el && typing(el)) return;
    // A click on no control at all (a bar, a gap, something drawn over a button) is a press on nothing:
    // said only when nothing else came of it, so a person clicking where a control should be shows up.
    // A click on a canvas (a timeline, a play strip) with no command of its own: where in the window, and the canvas.
    const canvas = !el ? e.target.closest("canvas") : null;
    const bare = !el && !canvas && !e.target.closest("input,textarea,select,[contenteditable],label,[role=slider],[role=grid],[role=application]");
    if (!el && !bare && !canvas) return;
    const what = el ?? canvas ?? e.target.closest("[id]") ?? e.target;
    const name = canvas ? `${pressName(canvas)} at ${Math.round(e.clientX)},${Math.round(e.clientY)}` : pressName(what);
    const before = n, at = Date.now();
    // After every listener has run: only a press that logged nothing else that says what caused it (no cmd, no step).
    setTimeout(() => { if (n === before) t.event("press", { what: name, on: regionOf(what), bare: bare || undefined }, at); }, 0);
  };
  let roll: { el: Element; on?: string; dy: number; from: number; at: number; timer: number; mods?: string } | null = null;
  const flush = () => {
    if (!roll) return;
    const { el, on, dy, from, at, mods } = roll;
    roll = null;
    t.event("scroll", { on, dy: Math.round(dy), moved: Math.round(Math.abs(el.scrollTop - from)), with: mods }, at);
  };
  const onWheel = (e: WheelEvent) => {
    if (!(e.target instanceof Element) || e.target.closest("canvas") || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
    let el: Element | null = e.target;
    while (el && !(el.scrollHeight > el.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(el).overflowY))) el = el.parentElement;
    const box = el ?? e.target.closest("[id]") ?? e.target;
    if (roll && roll.el !== box) { clearTimeout(roll.timer); flush(); }
    if (!roll) roll = { el: box, on: ownId(box) ? `#${box.id}` : regionOf(box) ?? pressName(box), dy: 0, from: box.scrollTop, at: Date.now(), timer: 0 };
    roll.dy += e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
    const mods = [e.shiftKey && "Shift", e.ctrlKey && "Ctrl", e.altKey && "Alt", e.metaKey && "Meta"].filter(Boolean).join("+");
    if (mods) roll.mods = mods;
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
export function watchLayout(t: Trace, gapMs = 4000, read: () => string[] = layoutLines): () => void {
  const seen = new Set<string>();
  let playing = false, timer = 0, last = 0, total = 0;
  const idle = (f: () => void) => ("requestIdleCallback" in window ? requestIdleCallback(f, { timeout: 2000 }) : setTimeout(f, 0));
  const run = () => {
    timer = 0;
    if (document.hidden || playing || total >= 40) return;
    last = Date.now();
    let fresh = 0;
    for (const l of read()) {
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
const PROBLEM = /^(outside|cut-text|overlap|wrapped|no-edge|faint|faded|squeezed|covered|faint-drawn|hidden-drawn) /;

/** Lines that already say what a key or click was (a command, an undo step): another line for the same key or click would repeat it. A play or a toast it caused doesn't. */
const CAUSES = /^(cmd|step|key|press|undo|redo|field)$/;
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
  const unsink = t.sink((e) => { if (CAUSES.test(e.k)) n++; });
  const onKey = (e: KeyboardEvent) => {
    if (e.repeat || typing(e.target) || /^(Shift|Control|Alt|Meta|CapsLock)$/.test(e.key)) return;
    const before = n, at = Date.now();
    // After every listener has run: only a key something acted on, and that logged nothing else.
    setTimeout(() => {
      if (!e.defaultPrevented || n !== before) return;
      const focus = document.activeElement && document.activeElement !== document.body ? document.activeElement : e.target instanceof Element ? e.target : null;
      const on = focus ? (ownId(focus) ? `#${focus.id}` : regionOf(focus)) : undefined;
      t.event("key", { keys: chordOf(e), on }, at);
    }, 0);
  };
  addEventListener("keydown", onKey, true);
  return () => { unsink(); removeEventListener("keydown", onKey, true); };
}

/** An address or request without its query and without ids (long or numbered parts become :id); another site shows as its host. */
export function pathOf(url: string): string {
  try {
    const u = new URL(url, location.href);
    const path = u.pathname.split("/").map((x) => (x.length >= 16 || (x.length >= 6 && /\d/.test(x) && /[a-z]/i.test(x)) || /^\d{3,}$/.test(x) ? ":id" : x)).join("/");
    return u.origin === location.origin ? path : `${u.host}${path}`;
  } catch { return "?"; }
}
/** How a line names a list or panel: its own id, else the region it's in, else its words. */
/** A box a list or a run of rows is in: its id, else its label, role or tag and the region it sits in. Never its text: a list's words are its rows, not its name. */
const boxName = (el: Element) => {
  if (ownId(el)) return `#${el.id}`;
  const what = el.getAttribute("aria-label")?.slice(0, 30) || el.getAttribute("role") || el.tagName.toLowerCase(), on = regionOf(el);
  return on ? `${what} in ${on}` : what;
};

/**
 * What each key, press and command did, as the last word of its own line
 * ("→ slot t2/s1→t2/s2; #session-grid scrolled down 96px", "→ nothing
 * changed"), so a reader needn't open the code to learn it. Before: at the
 * keydown or pointerdown, the page's glance (trace.glance) and where the
 * keyboard is. After: `settleMs` later (past watchPopups' own wait, so a menu
 * it opened has its line), when idle: the glance again, the focus, the lists
 * that scrolled since (a passive scroll listener; no layout is read at a key)
 * and the other lines it caused. The next key or press closes the one before
 * it early. Keys and presses in text fields are never looked at.
 */
export function watchEffects(t: Trace, settleMs = 300): () => void {
  type Probe = { at: number; target: Element | null; focus: Element | null; state: Glance; scrolls: Map<Element, [number, number] | null>; ev: Ev | null; also: string[]; timer: number; url: string; mo: MutationObserver | null; got: MutationRecord[] };
  let cur: Probe | null = null;
  // Any app, with no glance of its own: what the page's elements did (states of controls, rows that came or went),
  // the address, and the requests it sent. A press that did nothing again and again says how many times.
  let dead = { name: "", at: 0, n: 0 };
  const reqs: { at: number; what: string }[] = [];
  let ro: PerformanceObserver | null = null;
  if (typeof PerformanceObserver !== "undefined" && PerformanceObserver.supportedEntryTypes?.includes("resource")) {
    ro = new PerformanceObserver((list) => {
      for (const e of list.getEntries() as (PerformanceResourceTiming & { responseStatus?: number })[]) {
        if (!/^(fetch|xmlhttprequest|beacon)$/.test(e.initiatorType)) continue;
        reqs.push({ at: performance.timeOrigin + e.startTime, what: `${pathOf(e.name)}${e.responseStatus ? ` ${e.responseStatus}` : ""}` });
        if (reqs.length > 40) reqs.shift();
      }
    });
    ro.observe({ type: "resource", buffered: false });
  }
  const href = () => (typeof location === "undefined" ? "" : location.href);
  const STATES = ["aria-pressed", "aria-expanded", "aria-checked", "aria-selected", "aria-current", "aria-disabled", "disabled", "hidden", "open"];
  const domSaid = (p: Probe): string[] => {
    // what the observer was handed as it went (a callback takes its records off the queue), then what is still queued
    const recs = [...p.got, ...(p.mo?.takeRecords() ?? [])];
    p.got = [];
    p.mo?.disconnect();
    p.mo = null;
    const out: string[] = [];
    const flips = new Map<Element, Map<string, [string | null, string | null]>>();
    const rows = new Map<string, [number, number]>();
    for (const m of recs) {
      const el = m.target as Element;
      if (m.type === "attributes" && m.attributeName) {
        const per = flips.get(el) ?? new Map<string, [string | null, string | null]>();
        const had = per.get(m.attributeName);
        per.set(m.attributeName, [had ? had[0] : m.oldValue, el.getAttribute(m.attributeName)]);
        flips.set(el, per);
      } else if (m.type === "childList" && el !== document.body && el !== document.documentElement && !el.closest(POPUP)) {
        const add = [...m.addedNodes].filter((n) => n instanceof Element).length, del = [...m.removedNodes].filter((n) => n instanceof Element).length;
        if (!add && !del) continue;
        const on = boxName(el), had = rows.get(on) ?? [0, 0];
        rows.set(on, [had[0] + add, had[1] + del]);
      }
    }
    const short = (a: string) => a.replace(/^aria-/, "");
    const said = (v: string | null) => (v === null ? "none" : v === "" ? "on" : v);
    let others = 0;
    for (const [el, per] of flips) {
      const real = [...per].filter(([, [a, b]]) => a !== b);
      if (!real.length) continue;
      const mine = p.target && (el === p.target || el.contains(p.target) || p.target.contains(el));
      if (!mine && others++ >= 2) continue;
      out.push(`${mine ? "it" : el.matches(PRESSABLE) ? pressName(el) : boxName(el)} ${real.map(([k, [a, b]]) => `${short(k)} ${said(a)}→${said(b)}`).join(", ")}`);
    }
    for (const [on, [add, del]] of [...rows].sort((a, b) => b[1][0] + b[1][1] - a[1][0] - a[1][1]).slice(0, 2))
      out.push(`${on} ${add ? `+${add}` : ""}${add && del ? " " : ""}${del ? `−${del}` : ""} elements`);
    return out;
  };
  const known = new WeakMap<Element, [number, number]>(); // where each list was at its last scroll
  const idle = (f: () => void) => { if ("requestIdleCallback" in window) requestIdleCallback(f, { timeout: 300 }); else f(); };
  const finish = (p: Probe) => {
    if (cur === p) cur = null;
    clearTimeout(p.timer);
    const e = p.ev;
    p.ev = null;
    if (!e || e.d.did !== undefined) { p.mo?.disconnect(); p.mo = null; return; }
    // A command that wrote says so itself (its w), so its own count of edits isn't news.
    const wrote = (e.k === "cmd" || e.k === "step") && (Number(e.d.w) > 0 || !!e.d.async);
    const parts = changes(p.state, t.glanceNow(), 6).filter((x) => !(wrote && x.startsWith("edits ")));
    const told = new Set(parts.map((x) => x.split(" ")[0]));
    const now = document.activeElement;
    if (now !== p.focus && !(now && p.target && (now === p.target || now.contains(p.target) || p.target.contains(now)))) {
      if (!now || now === document.body) parts.push("focus: none");
      else if (typing(now)) parts.push(`focus: text field${now.getAttribute("aria-label") ? ` ${now.getAttribute("aria-label")!.slice(0, 40)}` : ""}`);
      else { const on = regionOf(now); parts.push(`focus: ${pressName(now)}${on ? ` in ${on}` : ""}`); }
    }
    let lists = 0;
    for (const [el, from] of p.scrolls) {
      if (!el.isConnected || lists >= 2) continue;
      const dx = Math.round(el.scrollLeft - (from?.[0] ?? 0)), dy = Math.round(el.scrollTop - (from?.[1] ?? 0));
      if (!from) { parts.push(`${boxName(el)} scrolled to ${Math.round(el.scrollLeft)},${Math.round(el.scrollTop)}`); lists++; continue; }
      if (!dx && !dy) continue;
      parts.push(`${boxName(el)} scrolled${dy ? ` ${dy > 0 ? "down" : "up"} ${Math.abs(dy)}px` : ""}${dx ? ` ${dx > 0 ? "right" : "left"} ${Math.abs(dx)}px` : ""}`);
      lists++;
    }
    for (const a of p.also) if (!(a.startsWith("view ") && told.has(a.split(" ")[1])) && !parts.includes(a)) parts.push(a);
    // What the page's own elements did, the address and the requests: all a page with no glance has, after what the glance said.
    if (href() !== p.url) parts.push(`address ${pathOf(p.url)}→${pathOf(href())}`);
    for (const x of domSaid(p)) if (parts.length < 6) parts.push(x);
    const sent = reqs.filter((r) => r.at >= p.at - 20);
    if (sent.length && parts.length < 6) parts.push(`sent ${sent.slice(0, 2).map((r) => r.what).join(", ")}${sent.length > 2 ? ` +${sent.length - 2}` : ""}`);
    // "nothing changed" is only for what left no other mark.
    if (!parts.length && wrote) return;
    let none = "nothing changed";
    if (!parts.length) {
      // the same thing pressed again with nothing to show for it: say it was again
      const name = e.k === "key" ? `key ${e.d.keys}` : e.k === "cmd" ? `cmd ${e.d.id}` : p.target ? pressName(p.target.closest(PRESSABLE) ?? p.target) : e.k;
      dead = name === dead.name && p.at - dead.at < 3000 ? { name, at: p.at, n: dead.n + 1 } : { name, at: p.at, n: 1 };
      if (dead.n > 1) none = `nothing changed, ${dead.n} times in a row`;
    } else dead = { name: "", at: 0, n: 0 };
    t.amend(e, { did: `→ ${parts.length ? parts.slice(0, 6).join("; ").slice(0, 240) : none}` });
  };
  const begin = (target: EventTarget | null) => {
    if (cur) finish(cur);
    if (typing(target)) return;
    const got: MutationRecord[] = [];
    const mo = typeof MutationObserver === "undefined" ? null : new MutationObserver((r) => { if (got.length < 4000) got.push(...r); });
    mo?.observe(document.body, { subtree: true, childList: true, attributes: true, attributeOldValue: true, attributeFilter: STATES });
    cur = { at: Date.now(), target: target instanceof Element ? target : null, focus: document.activeElement, state: t.glanceNow(), scrolls: new Map(), ev: null, also: [], timer: 0, url: href(), mo, got };
  };
  let input = 0; // the last key or pointer down
  const onKey = (e: KeyboardEvent) => { input = Date.now(); if (!e.repeat && !/^(Shift|Control|Alt|Meta|CapsLock)$/.test(e.key)) begin(e.target); };
  const onDown = (e: PointerEvent) => { input = Date.now(); begin(e.target); };
  // A control that changes its state with nobody touching anything (an order type that flips back, a tab that switches):
  // one "change" line per burst, the control that turned on first.
  const CONTROL = "[role=tab],[role=radio],[role=checkbox],[role=switch],[role=option],[role=menuitemradio],[role=menuitemcheckbox],[aria-pressed],button";
  let burst: Map<Element, [string, string | null, string | null]> | null = null;
  const own = typeof MutationObserver === "undefined" ? null : new MutationObserver((recs) => {
    if (cur || Date.now() - input < 1500) return;
    for (const m of recs) {
      const el = m.target as Element, k = m.attributeName;
      if (!k || !/^aria-(checked|selected|pressed)$/.test(k) || !el.matches(CONTROL)) continue;
      const now = el.getAttribute(k);
      if (now === m.oldValue) continue;
      if (!burst) {
        burst = new Map();
        setTimeout(() => {
          const b = [...burst!].filter(([, [, a, z]]) => a !== z);
          burst = null;
          if (!b.length || Date.now() - input < 1500) return;
          b.sort((x, y) => Number(y[1][2] === "true") - Number(x[1][2] === "true"));
          const [el0, [k0, a0, z0]] = b[0];
          const rest = b.slice(1, 3).map(([e, [k, a, z]]) => `${pressName(e)} ${k.replace(/^aria-/, "")} ${a ?? "none"}→${z ?? "none"}`);
          t.event("change", { what: pressName(el0), on: regionOf(el0), did: `→ ${k0.replace(/^aria-/, "")} ${a0 ?? "none"}→${z0 ?? "none"}${rest.length ? `; ${rest.join("; ")}` : ""}` });
        }, 100);
      }
      const had = burst.get(el);
      burst.set(el, [k, had ? had[1] : m.oldValue, now]);
    }
  });
  // the document itself: a trace started before the page has an <html> still sees it
  if (typeof document !== "undefined") own?.observe(document, { subtree: true, attributes: true, attributeOldValue: true, attributeFilter: ["aria-checked", "aria-selected", "aria-pressed"] });
  const onScroll = (e: Event) => {
    const el = e.target instanceof Element ? e.target : document.scrollingElement;
    if (!el) return;
    if (cur && !cur.scrolls.has(el)) cur.scrolls.set(el, known.get(el) ?? null);
    known.set(el, [el.scrollLeft, el.scrollTop]);
  };
  const unsink = t.sink((e) => {
    const p = cur;
    // A step after a pointer down is a drag (a clip moved, a fade bent): it can end a while later.
    if (!p || e.t < p.at - 50 || e.t > p.at + (e.k === "step" && !p.ev ? 60_000 : 3000)) return;
    if (!p.ev && /^(key|press|cmd|step)$/.test(e.k) && !e.d.off) {
      p.ev = e;
      p.timer = window.setTimeout(() => idle(() => finish(p)), settleMs);
    } else if (e !== p.ev && p.also.length < 6) {
      const say = e.k === "popup" ? `${e.d.role || "pop-up"}${e.d.label ? ` ${e.d.label}` : ""} opened`
        : e.k === "sheet" ? `sheet ${e.d.id} ${e.d.open ? "opened" : "closed"}`
        : e.k === "view" ? `view ${e.d.what} ${e.d.to}`
        : /^(toast|step|undo|redo|play|error|refused|cmd|press|key)$/.test(e.k) ? `then ${e.k}` : "";
      if (say && !p.also.includes(say)) p.also.push(say);
    }
  });
  // A text field (a rename, a typed fader value): what was typed is never logged, but what it changed is,
  // as one "field" line when they press Enter or leave it (round 8: renames and volume typing left no line).
  const fields = new Map<Element, Glance>();
  const fieldDone = (el: Element) => {
    const before = fields.get(el);
    if (!before) return;
    fields.delete(el);
    // soon, not idle: the app commits on the same blur (its handler runs after ours), and Send Feedback's press is a blur
    window.setTimeout(() => {
      const parts = changes(before, t.glanceNow(), 6);
      if (!parts.length) return;
      const on = regionOf(el);
      t.event("field", { what: el.getAttribute("aria-label")?.slice(0, 40) || nameOf(el), on: on || undefined, did: `→ ${parts.join("; ").slice(0, 240)}` });
    }, Math.min(settleMs, 50));
  };
  const onFocusIn = (e: FocusEvent) => { if (typing(e.target) && e.target instanceof Element && !fields.has(e.target)) fields.set(e.target, t.glanceNow()); };
  const onFocusOut = (e: FocusEvent) => { if (e.target instanceof Element) fieldDone(e.target); };
  const onKeyOrEnter = (e: KeyboardEvent) => { if (e.key === "Enter" && e.target instanceof Element && typing(e.target)) fieldDone(e.target); onKey(e); };
  addEventListener("keydown", onKeyOrEnter, true);
  addEventListener("pointerdown", onDown, true);
  document.addEventListener("scroll", onScroll, { capture: true, passive: true });
  document.addEventListener("focusin", onFocusIn, true);
  document.addEventListener("focusout", onFocusOut, true);
  return () => {
    unsink();
    ro?.disconnect();
    own?.disconnect();
    if (cur) { clearTimeout(cur.timer); cur.mo?.disconnect(); }
    removeEventListener("keydown", onKeyOrEnter, true); removeEventListener("pointerdown", onDown, true);
    document.removeEventListener("scroll", onScroll, true); document.removeEventListener("focusin", onFocusIn, true); document.removeEventListener("focusout", onFocusOut, true);
  };
}

// ---------- The layout as text ----------

const REGION = "[role=dialog],[role=alertdialog],[role=menu],[role=listbox],[role=toolbar],[role=tablist],[role=region],header,nav,aside,main";
const box = (r: DOMRect) => `${Math.round(r.left)},${Math.round(r.top)} ${Math.round(r.width)}x${Math.round(r.height)}`;
const shown = (el: Element, r: DOMRect) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth
  && (typeof el.checkVisibility !== "function" || el.checkVisibility({ opacityProperty: true, visibilityProperty: true }));
/** Its own words: the text nodes directly inside it. */
const ownText = (el: Element) => [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent ?? "").join("").trim().replace(/\s+/g, " ");
/** How a line names an element: #id, else its role and label, else its tag and words. */
/** Words the app wrote on its own controls; anything else (comments, notes, what people typed) shows only as its tag. */
const WORDY = "button,a,label,h1,h2,h3,h4,h5,h6,[role=button],[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option],[role=tab],[role=heading],[role=switch],[role=checkbox],[role=radio]";
export function nameOf(el: Element): string {
  if (ownId(el)) return `#${el.id}`;
  const role = el.getAttribute("role"), label = el.getAttribute("aria-label");
  const own = el.closest(WORDY) && !el.closest("[data-trace-private]") ? ownText(el) : null;
  const words = (label ?? own ?? "").slice(0, 40);
  return `${role ?? el.tagName.toLowerCase()}${words ? ` ${JSON.stringify(words)}` : ""}`;
}
const inside = (el: Element) => { for (let p = el.parentElement; p; p = p.parentElement) if (ownId(p)) return ` in #${p.id}`; return ""; };

/**
 * The screen as lines, for a reader that can't see it: "window 1440x860",
 * one line per region ("#toolbar 0,0 1440x52"), then what looks wrong:
 * "cut-text" (its words don't fit and are clipped), "overlap" (two texts
 * drawn over each other), "outside" (a region past the window's edge),
 * "wrapped" (a row's items dropped onto another line), "no-edge" (a filled
 * button the color of what's behind it), "faint" (words or an icon too close
 * to the color behind them: contrast from computed styles, no pixels),
 * "faded" (a control see-through but not turned off), "squeezed" (a list
 * meant to scroll given almost no height), "covered" (something solid over a
 * control's middle).
 * Drawn things (a canvas) show only as their box; the page's state says
 * what's in them. Words come only from the app's own controls
 * (buttons, menu items, headings), never from what people wrote; mark
 * anything else private with data-trace-private. About 50 elements a millisecond; run it once, on Send.
 */
export function layoutLines(root: Element = document.body, cap = 160): string[] {
  const regions: string[] = [], wrong: string[] = [];
  const texts: { el: Element; r: DOMRect; layer: Element | null }[] = [];
  const controls: { el: Element; r: DOMRect }[] = [];
  const seeing = looking();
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
    // A list meant to scroll that got almost no room (a panel squeezed by its neighbours): its rows can't be reached.
    if (el instanceof HTMLElement && full.width > 0 && full.height < 24 && el.scrollHeight > 40 && el.children.length && wrong.length < 60
      && /auto|scroll/.test(getComputedStyle(el).overflowY) && (typeof el.checkVisibility !== "function" || el.checkVisibility({ visibilityProperty: true }))) {
      wrong.push(`squeezed ${nameOf(el)}${inside(el)} ${box(full)}: shows ${Math.round(full.height)}px of ${el.scrollHeight}px`);
    }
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
      if (el.matches(PRESSABLE) && !el.closest(OFF)) {
        const op = seeing.opacity(el);
        // Faded out but not turned off: it looks off and isn't, or it should look on.
        if (op < 0.35) wrong.push(`faded ${nameOf(el)}${inside(el)} ${box(full)}: opacity ${op.toFixed(2)} but not disabled`);
        else if (r.width >= 4 && r.height >= 4 && (ownId(el) || el.getAttribute("aria-label") || ownText(el))) controls.push({ el, r });
        // A control that is only a drawing (an icon): its lines' color against what's behind it.
        const svg = !el.textContent?.trim() ? el.querySelector("svg") : null;
        if (svg && op >= 0.35) {
          const ratio = seeing.ratio(el, getComputedStyle(svg).color, op);
          if (ratio !== null && ratio < FAINT_ICON) wrong.push(`faint ${nameOf(el)}${inside(el)} ${box(full)}: icon contrast ${ratio.toFixed(1)}:1 ${seeing.say(el, getComputedStyle(svg).color)}`);
        }
      }
      if (el.matches("button,[role=button]")) {
        // A filled button the same color as what's behind it, with no border: its box can't be seen.
        const bg = cs.backgroundColor;
        if (!/^(transparent|rgba\([^)]*, 0\))$/.test(bg) && !(parseFloat(cs.borderTopWidth) > 0 && cs.borderTopColor !== bg)) {
          let up = el.parentElement, under = "";
          while (up && !under) { const b = getComputedStyle(up).backgroundColor; if (!/^(transparent|rgba\([^)]*, 0\))$/.test(b)) under = b; else up = up.parentElement; }
          if (under === bg) wrong.push(`no-edge ${nameOf(el)}${inside(el)} ${box(full)}: same color as ${up ? nameOf(up) : "the page"} behind it (${((c) => (c ? `rgb(${c.slice(0, 3).map(Math.round).join(",")})` : bg))(parseColor(bg))})`);
        }
      }
    }
    // A field's hint that doesn't fit: the browser cuts it with no ellipsis.
    if ((el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) && el.placeholder && !el.value && wrong.length < 60 && full.width >= 24) {
      const cs = getComputedStyle(el);
      const ctx = (measure ??= document.createElement("canvas").getContext("2d"));
      if (ctx) {
        ctx.font = cs.font || `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
        const need = ctx.measureText(el.placeholder).width, has = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
        if (el instanceof HTMLInputElement && need > has + 1) wrong.push(`cut-text placeholder of ${nameOf(el)}${inside(el)} ${box(full)} needs ${Math.ceil(need)}px, has ${Math.floor(has)}px`);
      }
    }
    if ((ownId(el) || el.matches(REGION)) && full.width >= 24 && full.height >= 12) {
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
      // Words too close to the color behind them to read (turned-off controls are meant to be dim).
      if (words && wrong.length < 60 && !el.closest(OFF)) {
        const ratio = seeing.ratio(el, cs.color, seeing.opacity(el));
        if (ratio !== null && ratio < FAINT_TEXT) wrong.push(`faint ${nameOf(el)}${inside(el)} ${box(full)}: contrast ${ratio.toFixed(1)}:1 ${seeing.say(el, cs.color)}`);
      }
      const clips = cs.textOverflow === "ellipsis" || /hidden|clip/.test(cs.overflowX + cs.overflowY);
      // a 1 px box is words for screen readers only, hidden on purpose
      if (clips && full.width > 2 && full.height > 2 && (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)) {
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
    // A control with something solid over its middle (not a menu or dialog, which are meant to cover): it can't be seen or pressed.
    for (const c of controls.slice(0, 300)) {
      if (wrong.length >= cap) break;
      if (c.el.closest(POPUP)) continue;
      const by = coverOf(c.el, c.r);
      if (by) wrong.push(`covered ${nameOf(c.el)}${inside(c.el)} ${box(c.r)}: under ${nameOf(by)}${inside(by)}`);
    }
  } finally {
    document.adoptedStyleSheets = sheets;
    for (const e of inert) e.inert = true;
  }
  const head = [`window ${innerWidth}x${innerHeight}`];
  const rest = cap - head.length - Math.min(wrong.length, 60);
  return [...head, ...wrong.slice(0, 60), ...regions.slice(0, Math.max(0, rest))];
}
/** Controls turned off on purpose: dim is right for them. */
const OFF = "[disabled],[aria-disabled=true],[inert],[data-trace-dim]";
let measure: CanvasRenderingContext2D | null | undefined;
const FAINT_TEXT = 2; // contrast under 2:1 is hard to read for anyone (WCAG asks 4.5 for text, 3 for large; app chrome often sits near 3)
const FAINT_ICON = 1.5;
const clear = (c: [number, number, number, number] | null) => !c || c[3] < 0.02;
/**
 * What shows behind an element and how see-through it is, from computed
 * styles (no pixels): its own and its ancestors' backgrounds laid over each
 * other, and their opacities multiplied. Kept per element for one read.
 */
function looking() {
  const bg = new Map<Element, [number, number, number, number]>(), op = new Map<Element, number>();
  const base = (): [number, number, number, number] => {
    for (const e of [document.body, document.documentElement]) { const c = e && parseColor(getComputedStyle(e).backgroundColor); if (c && !clear(c)) return over(c, [255, 255, 255, 1]); }
    return [255, 255, 255, 1];
  };
  const back = (el: Element | null): [number, number, number, number] => {
    if (!el) return base();
    const had = bg.get(el);
    if (had) return had;
    const c = parseColor(getComputedStyle(el).backgroundColor);
    const out = clear(c) ? back(el.parentElement) : c![3] >= 0.995 ? c! : over(c!, back(el.parentElement));
    bg.set(el, out);
    return out;
  };
  const opacity = (el: Element | null): number => {
    if (!el) return 1;
    const had = op.get(el);
    if (had !== undefined) return had;
    const out = (parseFloat(getComputedStyle(el).opacity) || 0) * opacity(el.parentElement);
    op.set(el, out);
    return out;
  };
  return {
    opacity,
    /** The contrast of `color` drawn at `alpha` in el, against what's behind el. */
    ratio(el: Element, color: string, alpha: number): number | null {
      const fg = parseColor(color);
      if (!fg) return null;
      const under = back(el);
      return contrast(over([fg[0], fg[1], fg[2], fg[3] * alpha], under), under);
    },
    say: (el: Element, color: string) => { const rgb = (c: number[]) => `rgb(${c.slice(0, 3).map(Math.round).join(",")})`, fg = parseColor(color); return `(${fg ? rgb(fg) : color.replace(/\s+/g, "")} on ${rgb(back(el))})`; },
  };
}
/** What shows behind an element, from computed styles: its own background color, else its ancestors'. For a canvas whose background is CSS and not drawn. */
export function behind(el: Element | null): [number, number, number, number] {
  if (!el) return [255, 255, 255, 1];
  const c = parseColor(getComputedStyle(el).backgroundColor);
  return clear(c) ? behind(el.parentElement) : c![3] >= 0.995 ? c! : over(c!, behind(el.parentElement));
}
/** The first solid thing drawn over an element's middle that isn't part of it, a menu or a backdrop; null when nothing covers it. */
function coverOf(el: Element, r: DOMRect): Element | null {
  for (const c of document.elementsFromPoint(r.left + r.width / 2, r.top + r.height / 2)) {
    if (c === el || el.contains(c) || c.contains(el)) return null;
    if (c.closest(POPUP)) return null;
    const cr = c.getBoundingClientRect();
    if (cr.width * cr.height > innerWidth * innerHeight * 0.8) continue; // a backdrop or the page itself
    const bg = parseColor(getComputedStyle(c).backgroundColor);
    if ((bg && bg[3] > 0.5) || c.tagName === "CANVAS" || c.tagName === "IMG" || c.tagName === "VIDEO") return c;
  }
  return null;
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
const HOLD_MS = 1500; // an event is written this long after it happened: what it did (watchEffects) is added to it meanwhile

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
    addEventListener("pagehide", this.flushAll);
  }

  private fresh(now: number): SessionInfo {
    return { id: `${now.toString(36)}-${Math.random().toString(36).slice(2, 8)}`, project: this.project, from: now, to: now, n: 0 };
  }

  /** The session events go to now. */
  get current(): SessionInfo { return this.cur; }

  add(e: Ev) {
    if (this.stopped) return;
    if (this.cur.n > 0 && e.t - this.cur.to > IDLE_MS) { void this.flush(true); this.cur = this.fresh(e.t); }
    if (this.cur.n >= MAX_PER_SESSION) return; // a runaway loop mustn't fill the disk
    this.cur.n++;
    this.cur.to = Math.max(this.cur.to, e.t);
    this.queue.push(e);
    this.timer ??= setTimeout(this.flushNow, FLUSH_MS);
  }

  private flushNow = () => { void this.flush(); };
  private flushAll = () => { void this.flush(true); };

  /** Writes what's queued, in one transaction; without `all`, events of the last moment wait for the next write. */
  async flush(all = false): Promise<void> {
    if (this.timer !== null) { clearTimeout(this.timer); this.timer = null; }
    if (!this.queue.length) return;
    const young = all ? Infinity : Date.now() - HOLD_MS;
    const evs = this.queue.filter((e) => e.t <= young), s = { ...this.cur };
    this.queue = this.queue.filter((e) => e.t > young);
    if (this.queue.length && !this.stopped) this.timer = setTimeout(this.flushNow, FLUSH_MS);
    if (!evs.length) return;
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
    await this.flush(true);
    const db = await open();
    if (!db) return this.cur.n ? [this.cur] : [];
    try {
      const all = await req(db.transaction("sessions").objectStore("sessions").index("project").getAll(this.project)) as SessionInfo[];
      return all.filter((x) => x.n > 0).sort((a, b) => b.from - a.from);
    } catch { return []; }
  }

  /** A session's events, oldest first. */
  async events(id: string): Promise<Ev[]> {
    await this.flush(true);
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
    void this.flush(true);
    this.stopped = true;
    removeEventListener("pagehide", this.flushAll);
  }
}

/** "2 h 14 min", "6 min", "under a minute". */
export function lengthText(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return "under a minute";
  const h = Math.floor(min / 60), m = min % 60;
  return h ? `${h} h${m ? ` ${m} min` : ""}` : `${m} min`;
}

// ---------- The styles on screen, counted ----------

/**
 * A design system's allowed values, to mark what is off it. Colors as CSS
 * colors; sizes in px. `parts`: the design system's part names, so a place
 * is named by its part (Button) rather than the component around it.
 */
export type StyleRules = { colors?: Record<string, string>; type?: string[]; radii?: number[]; parts?: string[] };

// ---------- Which part drew an element ----------

const PART_PROPS = ["variant", "size", "tone", "intent", "kind", "appearance", "shape", "density"];
type Fiber = { type: unknown; return: Fiber | null; memoizedProps?: Record<string, unknown> | null };
const compName = (t: unknown, depth = 0): string => {
  if (depth > 3) return "";
  if (typeof t === "function") return (t as { displayName?: string }).displayName ?? t.name ?? "";
  if (t && typeof t === "object") { const o = t as { displayName?: string; render?: unknown; type?: unknown }; return o.displayName ?? compName(o.render ?? o.type, depth + 1); }
  return "";
};
// a minified name (a, Xe) or a framework's plumbing names nothing
const PLAIN = /^[A-Z][A-Za-z0-9]{2,}$/, PLUMBING = /(Provider|Context|Consumer|Boundary|Slot|Portal|Fragment)$/;
/**
 * The component that drew an element as its own root, with its variant
 * props ("Button variant=tertiary size=xs"): a `data-part` attribute (and
 * `data-variant`, `data-size`) if the app sets one, else React's own
 * component names, which dev builds keep. Only short word-like prop values
 * of the PART_PROPS keys, never text. "" when nothing says.
 */
export function partOf(el: Element, parts?: string[]): string {
  const tag = el.getAttribute("data-part");
  if (tag) return [tag, ...["variant", "size", "tone"].map((k) => el.getAttribute(`data-${k}`)).filter(Boolean).map((v) => String(v).slice(0, 20))].join(" ");
  const key = Object.keys(el).find((k) => k.startsWith("__reactFiber$"));
  if (!key) return "";
  const chain: string[] = [];
  // up from the element to the next element: every component that returned it as its root
  for (let f = ((el as unknown as Record<string, Fiber>)[key])?.return, i = 0; f && typeof f.type !== "string" && i < 16; f = f.return, i++) {
    const name = compName(f.type);
    if (!PLAIN.test(name) || PLUMBING.test(name)) continue;
    const props = PART_PROPS.flatMap((k) => { const v = f!.memoizedProps?.[k]; return (typeof v === "string" || typeof v === "number" || typeof v === "boolean") && /^[\w.-]{1,20}$/.test(String(v)) ? [`${k}=${v}`] : []; });
    chain.push([name, ...props].join(" "));
  }
  if (!chain.length) return "";
  if (parts?.length) { const hit = chain.find((c) => parts.includes(c.split(" ")[0])); if (hit) return hit; }
  return chain.find((c) => c.includes("=")) ?? chain[0];
}

// ---------- What a control looks like hovered, pressed or focused ----------

const STATE_SEL: [string, RegExp][] = [
  ["hover", /:hover|\[data-(hovered|highlighted)(=[^\]]*)?\]/g],
  ["pressed", /:active|\[data-pressed(=[^\]]*)?\]/g],
  ["focus", /:focus-visible|\[data-focus-visible(=[^\]]*)?\]/g],
];
type StateRule = { state: string; base: string; style: CSSStyleDeclaration };
/** Style rules for a state, read from the page's own stylesheets (nested rules and @media included; a sheet from another site can't be read). */
function stateRules(): StateRule[] {
  const out: StateRule[] = [];
  const split = (sel: string) => { const parts: string[] = []; let depth = 0, from = 0; for (let i = 0; i < sel.length; i++) { const c = sel[i]; if (c === "(" || c === "[") depth++; else if (c === ")" || c === "]") depth--; else if (c === "," && !depth) { parts.push(sel.slice(from, i)); from = i + 1; } } parts.push(sel.slice(from)); return parts.map((x) => x.trim()); };
  const walk = (list: CSSRuleList, parent: string) => {
    for (const rule of list) {
      if (out.length > 4000) return;
      if (rule instanceof CSSStyleRule) {
        const sels = split(rule.selectorText).map((x) => (parent ? (x.includes("&") ? x.replaceAll("&", parent) : `${parent} ${x}`) : x));
        for (const sel of sels) {
          for (const [state, re] of STATE_SEL) {
            if (!re.test(sel)) { re.lastIndex = 0; continue; }
            re.lastIndex = 0;
            const base = sel.replace(re, "").trim();
            if (base && !/[>+~]$/.test(base) && rule.style.length) out.push({ state, base, style: rule.style });
          }
        }
        if (rule.cssRules?.length) walk(rule.cssRules, sels.join(", ").length < 400 ? sels[0] : parent);
      } else if ("cssRules" in rule && (rule as CSSGroupingRule).cssRules) walk((rule as CSSGroupingRule).cssRules, parent);
    }
  };
  for (const sheet of document.styleSheets) { try { walk(sheet.cssRules, ""); } catch { /* another site's sheet */ } }
  return out;
}
/** A declared value with its var() filled in from the element's own custom properties. */
function resolveVars(v: string, el: Element): string {
  const cs = getComputedStyle(el);
  for (let i = 0; i < 6 && v.includes("var("); i++) v = v.replace(/var\((--[\w-]+)(?:,\s*([^()]*(?:\([^()]*\))?[^()]*))?\)/g, (_, name: string, fb?: string) => cs.getPropertyValue(name).trim() || (fb ?? "").trim());
  return v.trim();
}

/**
 * Every style the screen uses, counted, for a reader checking a design
 * system without seeing it: text styles ("type 14/500/20 ×38"), text,
 * fill and line colors, corner radii, shadows, and the heights of each
 * kind of control. Each value names up to 3 places (#id or role and the
 * app's own words, with their box). Values that are nearly the same as a
 * more used one are marked "near": two greys 2 steps apart, 13 px next to
 * 14 px text, a 7 px corner next to 8 px; that is where a system drifts.
 * With rules, a value off them says so and names the nearest one. Only on
 * request (a design check), never in a feedback bundle by default.
 */
export function styleLines(rules: StyleRules = {}, root: Element = document.body, cap = 220): string[] {
  type Seen = { n: number; at: string[] };
  const groups = { font: new Map<string, Seen>(), type: new Map<string, Seen>(), text: new Map<string, Seen>(), fill: new Map<string, Seen>(), line: new Map<string, Seen>(), radius: new Map<string, Seen>(), shadow: new Map<string, Seen>(), height: new Map<string, Seen>(), states: new Map<string, Seen>() };
  const partCache = new Map<Element, string>();
  const part = (el: Element) => { let p = partCache.get(el); if (p === undefined) { p = partOf(el, rules.parts); partCache.set(el, p); } return p; };
  const add = (g: Map<string, Seen>, k: string, el: Element, r: DOMRect) => {
    const s = g.get(k) ?? { n: 0, at: [] };
    s.n++;
    if (s.at.length < 3) { const p = part(el); s.at.push(`${nameOf(el)}${p ? ` [${p}]` : ""}${inside(el)} ${box(r)}`); }
    g.set(k, s);
  };
  // each part and variant: the looks it shows; one part in two looks was changed where it's used
  const looks = new Map<string, Map<string, Seen>>();
  const states = stateRules();
  const hex = (c: [number, number, number, number]) => `#${c.slice(0, 3).map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}${c[3] < 0.995 ? Math.round(c[3] * 255).toString(16).padStart(2, "0") : ""}`;
  const colorOf = (css: string) => { const c = parseColor(css); return c && c[3] >= 0.02 ? hex(c) : null; };
  const px = (v: string) => Math.round(parseFloat(v) * 10) / 10;
  const CONTROL = "button,[role=button],[role=tab],[role=radio],[role=checkbox],[role=switch],[role=option],[role=menuitem],input,select,textarea,a[href]";
  const all = [root, ...root.querySelectorAll("*")];
  for (const el of all) {
    if (!(el instanceof HTMLElement || el instanceof SVGElement) || el.closest("[data-trace-private]")) continue;
    const r = el.getBoundingClientRect();
    if (!shown(el, r)) continue;
    const cs = getComputedStyle(el);
    const own = ownText(el);
    if (own && el instanceof HTMLElement) {
      const lh = cs.lineHeight === "normal" ? "normal" : String(px(cs.lineHeight));
      const ls = parseFloat(cs.letterSpacing) ? ` ${px(cs.letterSpacing)}ls` : "";
      add(groups.type, `${px(cs.fontSize)}/${cs.fontWeight}/${lh}${ls}`, el, r);
      add(groups.font, cs.fontFamily.replace(/["']/g, "").replace(/\s*,\s*/g, ", ").slice(0, 90), el, r);
      const t = colorOf(cs.color);
      if (t) add(groups.text, t, el, r);
    }
    if (el instanceof SVGElement && (el.tagName === "path" || el.tagName === "svg")) {
      const f = cs.fill && cs.fill !== "none" ? colorOf(cs.fill) : null, s = cs.stroke && cs.stroke !== "none" ? colorOf(cs.stroke) : null;
      if (el.tagName === "path") { if (f) add(groups.text, `${f} (icon)`, el.closest("svg") ?? el, r); if (s) add(groups.text, `${s} (icon)`, el.closest("svg") ?? el, r); }
      continue;
    }
    const bg = colorOf(cs.backgroundColor);
    if (bg && r.width >= 4 && r.height >= 4) add(groups.fill, bg, el, r);
    for (const side of ["Top", "Right", "Bottom", "Left"] as const) {
      const w = parseFloat(cs.getPropertyValue(`border-${side.toLowerCase()}-width`));
      const c = w > 0 && cs.getPropertyValue(`border-${side.toLowerCase()}-style`) !== "none" ? colorOf(cs.getPropertyValue(`border-${side.toLowerCase()}-color`)) : null;
      if (c) { add(groups.line, `${c} ${px(String(w))}px`, el, r); break; }
    }
    const rad = cs.borderTopLeftRadius;
    if (rad && rad !== "0px" && (bg || parseFloat(cs.borderTopWidth) > 0)) add(groups.radius, /%$/.test(rad) || parseFloat(rad) >= Math.min(r.width, r.height) / 2 ? "full" : `${px(rad)}px`, el, r);
    if (cs.boxShadow && cs.boxShadow !== "none" && !/^(rgba\(0, 0, 0, 0\) 0px 0px 0px 0px(, )?)+$/.test(cs.boxShadow)) add(groups.shadow, cs.boxShadow.replace(/\s+/g, " ").slice(0, 80), el, r);
    if (el.matches(CONTROL) && r.width >= 4 && r.height >= 4) {
      const kind = el.getAttribute("role") ?? (el.tagName === "INPUT" ? `input ${(el as HTMLInputElement).type}` : el.tagName.toLowerCase());
      add(groups.height, `${kind} ${Math.round(r.height)}px`, el, r);
      // what it turns into hovered, pressed or focused, from the page's own rules
      for (const st of states) {
        let hit = false;
        try { hit = el.matches(st.base); } catch { /* a selector this browser can't match */ }
        if (!hit) continue;
        for (const [prop, word] of [["background-color", "fill"], ["color", "text"], ["border-color", "line"]] as const) {
          const raw = st.style.getPropertyValue(prop);
          const c = raw ? colorOf(resolveVars(raw, el)) : null;
          if (c) add(groups.states, `${st.state} ${word} ${c}`, el, r);
        }
      }
    }
    const p = part(el);
    if (p && r.width >= 4 && r.height >= 4 && (bg || el.matches(CONTROL))) {
      const corner = !rad || rad === "0px" ? "0" : /%$/.test(rad) || parseFloat(rad) >= Math.min(r.width, r.height) / 2 ? "full" : String(px(rad));
      const look = `h${Math.round(r.height)} r${corner} fill ${bg ?? "none"}`;
      const m = looks.get(p) ?? new Map<string, Seen>();
      const s = m.get(look) ?? { n: 0, at: [] };
      s.n++;
      if (s.at.length < 2) s.at.push(`${nameOf(el)}${inside(el)} ${box(r)}`);
      m.set(look, s); looks.set(p, m);
    }
  }
  // what the rules allow, and the nearest allowed value
  const ruleColors = Object.entries(rules.colors ?? {}).map(([k, v]) => [k, parseColor(v)] as const).filter((x): x is readonly [string, [number, number, number, number]] => !!x[1]);
  const dist = (a: [number, number, number, number], b: [number, number, number, number]) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2], (a[3] - b[3]) * 255);
  const colorNote = (h: string) => {
    if (!ruleColors.length) return "";
    const c = parseColor(h.split(" ")[0])!;
    let best = ruleColors[0], d = Infinity;
    for (const x of ruleColors) { const e = dist(c, x[1]); if (e < d) { d = e; best = x; } }
    if (d <= 2) return ` = ${best[0]}`;
    // a token at another opacity (a modifier, bg-green-300/20) is the token
    const solid = ruleColors.find((x) => x[1][3] >= 0.995 && Math.hypot(c[0] - x[1][0], c[1] - x[1][1], c[2] - x[1][2]) <= 3);
    if (solid && c[3] < 0.995) return ` = ${solid[0]}/${Math.round(c[3] * 100)}`;
    return ` OFF (nearest ${best[0]}, ${Math.round(d)} away)`;
  };
  const typeNote = (k: string) => (!rules.type?.length ? "" : rules.type.includes(k.split(" ")[0].replace(/ \d.*ls$/, "")) ? "" : " OFF");
  const radiusNote = (k: string) => (!rules.radii?.length || k === "full" ? "" : rules.radii.includes(parseFloat(k)) ? "" : ` OFF (nearest ${rules.radii.reduce((a, b) => (Math.abs(b - parseFloat(k)) < Math.abs(a - parseFloat(k)) ? b : a))}px)`);
  // near: within a small step of a more used value of the same group
  const nearOf = (g: string, k: string, list: [string, Seen][]) => {
    const me = list.find((x) => x[0] === k)!;
    for (const [o, s] of list) {
      if (o === k || s.n < me[1].n) continue;
      if (g === "text" || g === "fill" || g === "line") {
        const a = parseColor(k.split(" ")[0]), b = parseColor(o.split(" ")[0]);
        if (a && b && dist(a, b) > 0 && dist(a, b) <= 12 && k.split(" ").slice(1).join(" ") === o.split(" ").slice(1).join(" ")) return ` near ${o.split(" ")[0]}`;
      } else if (g === "radius" && k !== "full" && o !== "full" && Math.abs(parseFloat(k) - parseFloat(o)) <= 1.5) return ` near ${o}`;
      else if (g === "type") {
        const [a, b] = [k.split(/[/ ]/), o.split(/[/ ]/)];
        if (a[0] !== b[0] && Math.abs(parseFloat(a[0]) - parseFloat(b[0])) <= 1 && a[1] === b[1]) return ` near ${o.split(" ")[0]}`;
        if (a[0] === b[0] && a[1] === b[1] && a[2] !== b[2]) return ` near ${o.split(" ")[0]} (line height)`;
      } else if (g === "height") {
        const [ka, kh] = [k.replace(/ \d+px$/, ""), parseFloat(k.match(/(\d+)px$/)![1])], [oa, oh] = [o.replace(/ \d+px$/, ""), parseFloat(o.match(/(\d+)px$/)![1])];
        if (ka === oa && kh !== oh && Math.abs(kh - oh) <= 4) return ` near ${oh}px`;
      }
    }
    return "";
  };
  const out: string[] = [`styles on screen, window ${innerWidth}x${innerHeight}${rules.colors || rules.type || rules.radii ? ", checked against the design system's values" : ""}`];
  for (const [g, map] of Object.entries(groups)) {
    const list = [...map].sort((a, b) => b[1].n - a[1].n);
    if (!list.length) continue;
    out.push(`${g} (${list.length} values)`);
    for (const [k, s] of list) {
      const note = g === "type" ? typeNote(k) : g === "radius" ? radiusNote(k) : g === "text" || g === "fill" || g === "line" ? colorNote(k) : g === "states" ? colorNote(k.split(" ").slice(2).join(" ")) : "";
      out.push(`  ${k} ×${s.n}${note}${nearOf(g, k, list)}: ${s.at.join("; ")}`);
      if (out.length >= cap) break;
    }
    if (out.length >= cap) break;
  }
  // parts: the same part and variant in more than one look first (changed where it's used)
  const partList = [...looks].sort((a, b) => b[1].size - a[1].size || [...b[1].values()].reduce((n, s) => n + s.n, 0) - [...a[1].values()].reduce((n, s) => n + s.n, 0));
  if (partList.length) {
    out.push(`parts (${partList.length}, by the component that drew them; looks are height, corner, fill)`);
    for (const [p, m] of partList) {
      if (out.length >= cap + 40) break;
      const ls = [...m].sort((a, b) => b[1].n - a[1].n).map(([look, s]) => `${look.replace(/fill (#\w+)/, (_, c: string) => `fill ${c}${colorNote(c)}`)} ×${s.n}${m.size > 1 ? ` (${s.at.join("; ")})` : ""}`);
      out.push(`  ${p}${m.size > 1 ? ` IN ${m.size} LOOKS` : ""}: ${ls.join(" | ")}`);
    }
  }
  // what the layout check finds wrong: buttons that don't show, cut or faint words, things covered
  const problems = layoutLines(root).filter((l) => PROBLEM.test(l));
  if (problems.length) { out.push(`layout problems (${problems.length})`); for (const l of problems.slice(0, 30)) out.push(`  ${l}`); }
  return out;
}
