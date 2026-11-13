// The feedback trace (src/trace/trace.ts, issue #218): event lines, the
// flags a reader looks at first, compaction (whole near flags and in the last
// 5 minutes, repeats merged, quiet stretches summed up, size caps), the
// fingerprint, stack frames, the bundle's ring of 200 and name hiding; and
// api paths kept without ids (src/apiPath.ts).
// Usage: node web/scripts/trace-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const load = async (name, out) => {
  const src = readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, code);
  const mod = await import(tmp.href);
  rmSync(tmp);
  return mod;
};
process.env.TZ = "UTC";
const T = await load("trace/trace.ts", "./.trace-test.mjs");
const { pathTemplate } = await load("apiPath.ts", "./.trace-test-path.mjs");

let fails = 0;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) fails++; };

const t0 = Date.UTC(2026, 9, 31, 13, 0, 0);
const ev = (s, k, d = {}) => ({ t: t0 + s * 1000, k, d });

// ---------- Lines ----------
check(T.line(ev(15, "cmd", { id: "crossfade", from: "key", w: 0 }), ["noop"]) === "13:00:15 cmd crossfade key 0w !noop", T.line(ev(15, "cmd", { id: "crossfade", from: "key", w: 0 }), ["noop"]));
check(T.line(ev(0, "step", { name: "Trim Clip End", w: 1, ms: 3.4 })) === '13:00:00 step "Trim Clip End" 1w 3.4ms', "names with spaces are quoted, units follow numbers");
check(T.line(ev(0, "sheet", { id: "export", open: false })) === "13:00:00 sheet export", "a false yes-field prints nothing");
check(T.line(ev(0, "toast", { text: "Gtr is protected by Anna" }), [], (s) => s.replace("Gtr", "<track t1>").replace("Anna", "<person>"))
  === '13:00:00 toast "<track t1> is protected by <person>"', "redact runs on text");
check(Object.keys(T.KINDS).every((k) => T.dictionary().includes(`${k} `)), "the dictionary names every kind");

// ---------- Flags ----------
{
  const evs = [
    ev(0, "cmd", { id: "split", from: "key", w: 1 }),
    ev(2, "undo", { name: "Split" }),
    ev(20, "cmd", { id: "crossfade", from: "key", w: 0 }),
    ev(21, "cmd", { id: "crossfade", from: "key", w: 0 }),
    ev(22, "cmd", { id: "crossfade", from: "key", w: 0 }),
    ev(30, "cmd", { id: "zoom-in", from: "key", w: 0, view: true }),
    ev(31, "cmd", { id: "zoom-in", from: "key", w: 0, view: true }),
    ev(32, "cmd", { id: "zoom-in", from: "key", w: 0, view: true }),
    ev(40, "cmd", { id: "paste", from: "key", off: true }),
    ev(50, "cmd", { id: "export", from: "menu", w: 0 }),
    ev(50.3, "sheet", { id: "export", open: true }),
    ev(60, "api", { method: "POST", path: "/v1/blobs/:id/complete", status: 500, ms: 120 }),
    ev(70, "plugin", { track: "t1", key: "a", status: "stopped" }),
    ev(80, "cmd", { id: "duplicate", from: "key", w: 2 }),
    ev(90, "undo", { name: "Duplicate" }),
  ];
  const f = T.flagsOf(evs);
  check(f[0].includes("quick-undo") && f[1].includes("quick-undo"), "an undo within 5 s marks it and the step it took back");
  check(f[2].includes("noop") && !f[2].includes("retry") && f[4].includes("retry"), "a command that changed nothing; the third in 10 s is a retry");
  check(f[5].length === 0 && f[7].length === 0, "view commands are never noop or retry");
  check(JSON.stringify(f[8]) === '["off"]', "pressed while greyed out");
  check(f[9].length === 0, "a command that opens a dialog isn't a noop");
  check(f[11].includes("error") && f[12].includes("error"), "failed api calls and stopped plug-ins are errors");
  check(!f[14].includes("quick-undo"), "an undo 10 s later isn't quick");
  const g = T.flagsOf([ev(0, "cmd", { id: "new-track", from: "key", w: 3 }), ev(2, "undo", { name: "" }), ev(5, "looks", { problem: "no-edge button \"Solo\"" })]);
  check(g[1].includes("quick-undo") && !g[0].includes("quick-undo"), "an unnamed undo (a write the trace didn't see) isn't pinned on the edit before it");
  check(g[2].includes("layout"), "a layout problem seen before Send is flagged");
}

// ---------- Compaction ----------
{
  const now = t0 + 60 * 60_000;
  const evs = [];
  // an hour ago: 40 quiet steps over 10 minutes, then an error, then quiet again, then the last minutes
  for (let i = 0; i < 40; i++) evs.push(ev(i * 15, "step", { name: i % 2 ? "Move Clip" : "Trim Clip End", w: 1 }));
  evs.push(ev(20 * 60, "error", { msg: "TypeError: x is undefined", at: "split@main.js" }));
  for (let i = 0; i < 14; i++) evs.push(ev(20 * 60 + 5 + i, "step", { name: "Nudge", w: 1 }));
  for (let i = 0; i < 30; i++) evs.push(ev(30 * 60 + i * 20, "cmd", { id: "zoom-in", from: "key", w: 0, view: true }));
  for (let i = 0; i < 3; i++) evs.push(ev(57 * 60 + i, "cmd", { id: "play", from: "key", view: true }));
  const out = T.compact(evs, { now });
  check(out[0].startsWith("13:00:00-13:04:45 20 events: ") && out[0].includes('step "Trim Clip End" ×10'), out[0]);
  check(out.some((l) => l === "13:20:00 error \"TypeError: x is undefined\" split@main.js !error"), "the error line is whole");
  check(out.some((l) => l === '13:20:05 step Nudge 1w ×14 to 13:20:18'), "the same line in a row is merged near a flag");
  check(out.some((l) => /^13:30:00-13:34:40 15 events: cmd zoom-in ×15$/.test(l)), "quiet stretches: one line per 5 minutes");
  check(out.at(-1) === "13:57:00 cmd play key view ×3 to 13:57:02", `the last 5 minutes are whole: ${out.at(-1)}`);
  check(out.length < 15, `${evs.length} events in ${out.length} lines`);
  const capped = T.capLines(Array.from({ length: 100 }, (_, i) => `line ${i}`), 100);
  check(capped[0] === "… 88 earlier lines left out" && capped.at(-1) === "line 99", capped[0]);
}

// ---------- Fingerprint and frames ----------
{
  const a = [ev(0, "cmd", { id: "crossfade", from: "key", w: 0 })];
  const b = [ev(500, "cmd", { id: "split", from: "menu", w: 1 }), ev(510, "cmd", { id: "crossfade", from: "menu", w: 0 })];
  check(T.fingerprint(a, "arrange") === T.fingerprint(b, "arrange") && /^[0-9a-f]{8}$/.test(T.fingerprint(a, "arrange")), "the same problem, the same hash");
  check(T.fingerprint(a, "arrange") !== T.fingerprint(a, "session"), "another view, another hash");
  check(T.fingerprint([ev(0, "cmd", { id: "split", w: 1 })], "arrange") === "", "nothing flagged: no fingerprint");
  const err = [...a, ev(9, "error", { msg: "x", at: "f@a" })];
  check(T.fingerprint(err, "arrange") === T.hash("error|f@a|error|arrange"), "an error comes before a noop");
  const chrome = "TypeError: x\n    at splitAt (https://studio.togeda.app/assets/main-Ab3dE9xY.js:1:2345)\n    at https://studio.togeda.app/assets/main-Ab3dE9xY.js:1:99\n    at run (https://studio.togeda.app/assets/undo-QQ12aa_b.js:3:4)\n    at four (x.js:1:1)";
  check(T.frames(chrome) === "splitAt@main.js ?@main.js run@undo.js", T.frames(chrome));
  check(T.frames("splitAt@https://studio.togeda.app/assets/main-Ab3dE9xY.js:1:2345\nrun@https://studio.togeda.app/assets/undo-QQ12aa_b.js:3:4") === "splitAt@main.js run@undo.js", "Safari and Firefox stacks");
}

// ---------- The bundle ----------
{
  const tr = T.createTrace(() => ({ browser: "Chrome 141" }), "abc1234");
  for (let i = 0; i < 260; i++) tr.event("step", { name: "Move Clip", w: 1 }, t0 + i * 1000);
  check(tr.recent().length === 200 && tr.recent()[0].t === t0 + 60_000, "the ring keeps the last 200");
  tr.event("toast", { text: "Gtr 1 is protected by Anna" }, t0 + 300_000);
  tr.state(() => ({ view: "arrange", selection: { clips: 2 } }));
  tr.pointer(() => "Gtr 1: Volume");
  tr.pointed("Gtr 1: Volume", t0 + 299_000);
  tr.redact((s) => s.replaceAll("Gtr 1", "<track t1>").replaceAll("Anna", "<person>"));
  tr.names(() => ({ t1: "Gtr 1" }));
  const b = tr.bundle({ now: t0 + 301_000 });
  const text = JSON.stringify(b);
  check(!text.includes("Gtr 1") && !text.includes("Anna") && text.includes("<track t1>"), "without names: names swapped for ids");
  check(b.names === undefined && b.build === "abc1234" && b.env.browser === "Chrome 141" && b.state.view === "arrange", "build, env, state");
  check(b.pointer.now === "<track t1>: Volume" && b.pointer.recent.length === 1, "the pointer's words, redacted");
  const n = tr.bundle({ now: t0 + 301_000, names: true });
  check(JSON.stringify(n).includes("Gtr 1 is protected by Anna") && n.names.t1 === "Gtr 1", "with names: as written, plus the names table");
  check(b.fingerprint === "", "a wish has no fingerprint");
  // a 2-hour session, busy all the way
  const sess = [];
  for (let i = 0; i < 2 * 3600; i += 2) sess.push({ t: t0 + i * 1000, k: i % 7 ? "step" : "cmd", d: i % 7 ? { name: `Move Clip ${i % 13}`, w: 1 } : { id: `zoom-${i % 5}`, from: "key", w: 0, view: true } });
  sess.push({ t: t0 + 3600_000, k: "dropout", d: { cause: "plugins", track: "t2", n: 3 } });
  sess.sort((x, y) => x.t - y.t);
  const withS = tr.bundle({ now: t0 + 2 * 3600_000, session: { from: t0, to: t0 + 2 * 3600_000, events: sess } });
  const size = withS.session.lines.join("\n").length;
  check(withS.session.events === sess.length && size <= 120_000, `${sess.length} session events in ${withS.session.lines.length} lines, ${size} characters`);
  check(withS.session.lines.some((l) => l.includes("dropout plugins t2 3x !dropout")), "the session keeps its dropout whole");
  check(JSON.stringify(withS).length < 192 * 1024, "the whole bundle fits the api's cap");
  // round 8: a problem 5 minutes back has left the last 200 events; this tab's session still has it
  const tab = new T.createTrace(() => ({}), "abc");
  const evs = [];
  tab.sink((e) => evs.push(e));
  tab.event("open", { project: "p1" }, t0);
  tab.event("step", { name: "Move Clip", w: 1 }, t0 + 20_000);
  tab.event("undo", { name: "Move Clip" }, t0 + 21_000);
  for (let i = 0; i < 400; i++) tab.event("cmd", { id: "zoom-out", from: "key", w: 0, view: true }, t0 + 60_000 + i * 1000);
  const ring = tab.bundle({ now: t0 + 470_000 }), whole = tab.bundle({ now: t0 + 470_000, tab: evs });
  check(!ring.events.some((l) => l.includes("Move Clip")), "the last 200 alone lost the early undo");
  check(whole.flags.some((l) => l.includes('undo "Move Clip" !quick-undo')) && whole.whole?.some((l) => l.includes('undo "Move Clip" !quick-undo')), `with this tab's session the flags and whole keep the early undo`);
  // said once (Fable rec 4): the overview keeps only what whole doesn't say
  check(whole.events.length > 0 && whole.events.every((l) => !whole.whole.includes(l)) && whole.events.filter((l) => !/^\d\d:\d\d:\d\d-/.test(l)).length <= 1, `the overview says only the summed-up minutes: ${whole.events.slice(-2).join(" | ")}`);
  check(whole.events.filter((l) => l.includes("zoom-out")).length < 60, "and the rest still sums up");
  check(whole.whole?.[0].startsWith("13:00:00 open p1") && whole.whole.some((l) => l.includes("zoom-out key 0w view ×")), `whole has every line, repeats merged: ${whole.whole?.length} lines`);
  check(ring.whole === undefined, "the last 200 alone has no whole");
  // say it once: a menu's rows twice go in the rows table; a layout problem once; an echo of a view change; play start and stop as one line
  const sq = T.squeeze([
    ev(0, "popup", { role: "menu", label: "Actions", items: "Mute | Solo" }), ev(1, "looks", { problem: "no-edge button \"Solo\" in #h 10,20 40x18: same color" }),
    ev(5, "cmd", { id: "view", from: "key", w: 0, view: true, did: "→ view arrange→session" }), ev(5, "view", { what: "view", to: "session" }),
    ev(6, "play", { to: "start" }), ev(9, "play", { to: "stop" }),
    ev(10, "view", { what: "menu", to: "open" }), ev(10, "popup", { role: "menu", label: "Actions", items: "Mute | Solo" }), ev(11, "looks", { problem: "no-edge button \"Solo\" in #h 10,60 40x18: same color" }),
  ], new Map());
  check(sq.map((e) => T.line(e)).join(" | ") === '13:00:00 popup menu Actions "rows m1" | 13:00:01 looks "no-edge button \\"Solo\\" in #h 10,20 40x18: same color" | 13:00:05 cmd view key 0w view "→ view arrange→session" | 13:00:06 play start 3s by cmd view stop by itself | 13:00:10 popup menu Actions "rows m1"',
    `say it once: ${sq.map((e) => T.line(e)).join(" | ")}`);
  // every state line says its cause (Fable rec 7): a key just before, or in the same moment after; else itself
  const by = T.squeeze([
    ev(20, "play", { to: "start" }), ev(20, "key", { keys: "Space", did: "→ playing false→true" }),
    ev(30, "key", { keys: "Space" }), ev(30, "play", { to: "stop" }),
    ev(40, "play", { to: "start" }), ev(52, "play", { to: "stop" }),
    ev(60, "toast", { text: "Saved" }),
  ], new Map()).filter((e) => e.k !== "key").map((e) => T.line(e)).join(" | ");
  check(by === "13:00:20 play start by key Space | 13:00:30 play stop by key Space | 13:00:40 play start 12s by itself stop by itself | 13:00:60 toast Saved by itself".replace("13:00:60", "13:01:00"), `causes: ${by}`);
  // this tab's 2 hours and an earlier 2 hours together still fit the api's cap
  const busy = (from) => sess.map((e) => ({ ...e, t: e.t - t0 + from }));
  const both = tr.bundle({ now: t0 + 4 * 3600_000, tab: busy(t0 + 2 * 3600_000), session: { from: t0, to: t0 + 2 * 3600_000, events: sess } });
  check(JSON.stringify(both).length < 192 * 1024, `this tab's and an earlier session together: ${JSON.stringify(both).length} characters`);
}

// ---------- Pop-ups and the screen as text ----------
check(T.line(ev(5, "popup", { role: "menu", label: "Actions", at: 450, top: 13, h: 440, win: 860, rows: 34, scrolls: true, cut: false }))
  === "13:00:05 popup menu Actions 450y-press 13y-top 440h 860win 34rows scrolls", "a pop-up line says where it opened and that it scrolls");
{
  const tr = T.createTrace(() => ({}), "abc");
  tr.layout(() => ["window 1440x860", 'cut-text button "Copy Gtr to Main" in #headers 302,278 50x18 needs 64x18', "#toolbar 0,0 1440x52"]);
  tr.redact((s) => s.replaceAll("Gtr", "<track t1>"));
  check(tr.bundle({ now: t0 }).layout === undefined, "no screen in the bundle until it is kept");
  tr.keepLayout(t0);
  const b = tr.bundle({ now: t0 + 1000 });
  check(b.layout?.lines.length === 3 && b.layout.lines[1].includes("<track t1>"), "the kept screen comes along, names hidden");
  check(tr.bundle({ now: t0 + 31 * 60_000 }).layout === undefined, "a screen read over 30 minutes ago is left out");
  const many = Array.from({ length: 2000 }, (_, i) => `#row${i} 0,${i} 100x20`);
  const cut = T.headLines(many, 8000);
  check(cut[0] === "#row0 0,0 100x20" && /more lines left out$/.test(cut.at(-1)) && cut.join("\n").length < 8100, "a long screen keeps its first lines");
}

check(T.line(ev(6, "key", { keys: "ArrowDown", on: "#session" })) === "13:00:06 key ArrowDown #session", "a key the page acted on says which and where");
check(/wrapped: a row's items dropped/.test(T.dictionary()) && /no-edge/.test(T.dictionary()), "the dictionary explains the layout's flags");

// ---------- What a key or press did ----------
check(T.line(ev(6, "key", { keys: "ArrowDown", on: "#session", did: "→ slot t2/s1→t2/s2; #session-grid scrolled down 96px" }))
  === '13:00:06 key ArrowDown #session "→ slot t2/s1→t2/s2; #session-grid scrolled down 96px"', "a key line ends with what it did");
check(T.line(ev(6, "cmd", { id: "track-down", from: "key", view: true, did: "→ track t1→t2" })) === '13:00:06 cmd track-down key view "→ track t1→t2"', "a command line too, after its flags");
check(JSON.stringify(T.changes({ track: "t1", clips: null, view: "arrange", zoom: 1 }, { track: "t2", clips: "c1,c2", view: "arrange", zoom: 1 })) === '["track t1→t2","clips none→c1,c2"]', "changes: only what differs, none for nothing");
check(T.changes({}, { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6 }).at(-1) === "+2 more" && T.changes({ a: 1 }, { a: 1 }).length === 0, "changes: at most four, and none when the same");
check(/→ …/.test(T.dictionary()) && /nothing changed/.test(T.dictionary()) && /focus: X/.test(T.dictionary()), "the dictionary explains what a key did");
{
  const tr = T.createTrace(() => ({}), "abc");
  tr.redact((s) => s.replaceAll("Gtr", "<track t1>"));
  let n = 0;
  tr.sink(() => { n++; });
  const e = tr.event("press", { what: "+ Return", on: "#session" }, t0);
  tr.amend(e, { did: "→ focus: Gtr in #headers" });
  check(n === 1 && tr.bundle({ now: t0 + 1000 }).events[0] === '13:00:00 press "+ Return" #session "→ focus: <track t1> in #headers"', "amend adds to the line (names hidden), sinks hear the event once");
  check(JSON.stringify(tr.glanceNow()) === "{}", "no glance until the page gives one");
  tr.glance(() => { throw new Error("x"); });
  check(JSON.stringify(tr.glanceNow()) === "{}", "a glance that fails is empty");
}
// The browser side (watchEffects), on a few stand-ins for the DOM: no browser needed.
{
  const src = readFileSync(new URL("../src/trace/browser.ts", import.meta.url), "utf8");
  const { code: tcode } = await transformWithEsbuild(readFileSync(new URL("../src/trace/trace.ts", import.meta.url), "utf8"), "trace.ts", { loader: "ts", format: "esm" });
  const { code } = await transformWithEsbuild(src, "browser.ts", { loader: "ts", format: "esm" });
  const a = new URL("./.trace-test-t.mjs", import.meta.url), b = new URL("./.trace-test-b.mjs", import.meta.url);
  writeFileSync(a, tcode);
  writeFileSync(b, code.replace('"./trace"', '"./.trace-test-t.mjs"'));
  const heard = { win: {}, doc: {} };
  class Element {
    constructor(id, parent = null, tag = "DIV") { this.id = id; this.parentElement = parent; this.tagName = tag; this.scrollLeft = 0; this.scrollTop = 0; this.isConnected = true; this.label = null; this.text = ""; }
    getAttribute(n) { return n === "aria-label" ? this.label : null; }
    closest(sel) { for (let p = this; p; p = p.parentElement) { if (sel === "[data-trace-private]" || sel.startsWith("[role=menu],")) { if (sel === "[data-trace-private]" && p.private) return p; continue; } if (sel === "[id]" ? p.id : true) return p; } return null; }
    contains(x) { for (let p = x; p; p = p.parentElement) if (p === this) return true; return false; }
  }
  class HTMLElement extends Element {}
  const body = new HTMLElement("");
  const session = new HTMLElement("session", body), grid = new HTMLElement("session-grid", session), slot = new HTMLElement("slot-b", grid), field = new HTMLElement("name", body, "INPUT");
  const say = new HTMLElement("", session, "BUTTON"); say.label = "Stop All Clips";
  Object.assign(globalThis, { Element, HTMLElement, window: globalThis,
    addEventListener: (k, f) => { heard.win[k] = f; }, removeEventListener: () => {},
    document: { body, activeElement: body, scrollingElement: body, addEventListener: (k, f) => { heard.doc[k] = f; }, removeEventListener: () => {},
      createTreeWalker: () => ({ nextNode: () => null }) }, NodeFilter: { SHOW_TEXT: 4 } });
  // a stand-in observer: the test queues the records the page "made"
  const muts = [];
  globalThis.MutationObserver = class { observe() {} disconnect() {} takeRecords() { return muts.splice(0); } };
  const B = await import(b.href);
  rmSync(a); rmSync(b);
  const t = T.createTrace(() => ({}), "abc");
  let state = { view: "session", slot: "t2/s1", track: "t2" };
  t.glance(() => state);
  const stop = B.watchEffects(t, 10);
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const keydown = (key, target = body) => heard.win.keydown({ key, repeat: false, target });
  // An arrow that moved the slot and scrolled the grid.
  keydown("ArrowDown");
  state = { ...state, slot: "t2/s2" };
  grid.scrollTop = 96; heard.doc.scroll({ target: grid });
  let e = t.event("key", { keys: "ArrowDown", on: "#session" });
  await wait(40);
  check(e.d.did === "→ slot t2/s1→t2/s2; #session-grid scrolled to 0,96", `first scroll of a list: ${e.d.did}`);
  keydown("ArrowDown");
  state = { ...state, slot: "t2/s3" };
  grid.scrollTop = 192; heard.doc.scroll({ target: grid });
  e = t.event("key", { keys: "ArrowDown", on: "#session" });
  await wait(40);
  check(e.d.did === "→ slot t2/s2→t2/s3; #session-grid scrolled down 96px", `a key says what moved and how far: ${e.d.did}`);
  // A key that did nothing.
  keydown("ArrowDown");
  e = t.event("key", { keys: "ArrowDown", on: "#session" });
  await wait(40);
  check(e.d.did === "→ nothing changed", `a key that changed nothing says so: ${e.d.did}`);
  // The same key doing nothing again: it says how many times, and the third is flagged.
  keydown("ArrowDown");
  const again2 = t.event("key", { keys: "ArrowDown", on: "#session" });
  keydown("ArrowDown");
  const again3 = t.event("key", { keys: "ArrowDown", on: "#session" });
  await wait(40);
  check(again2.d.did === "→ nothing changed, 2 times in a row" && again3.d.did === "→ nothing changed, 3 times in a row", `again: ${again2.d.did} / ${again3.d.did}`);
  check(JSON.stringify(T.flagsOf([again2, again3])) === '[[],["again"]]', "the third time is flagged !again");
  // A press that moved the keyboard and opened a menu.
  heard.win.pointerdown({ target: slot });
  document.activeElement = say;
  e = t.event("press", { what: "#slot-b", on: "#session-grid" });
  t.event("popup", { role: "menu", label: "Actions" });
  await wait(40);
  check(e.d.did === "→ focus: Stop All Clips in #session; menu Actions opened", `focus and what opened: ${e.d.did}`);
  // A press whose own button took the focus: not worth a word.
  heard.win.pointerdown({ target: slot });
  document.activeElement = slot;
  e = t.event("press", { what: "#slot-b", on: "#session-grid" });
  await wait(40);
  check(e.d.did === "→ nothing changed", "focus on the pressed thing itself isn't a change");
  // A command that wrote: no "nothing changed"; one that didn't: says so; a greyed-out one: left alone.
  keydown("D");
  const wrote = t.event("cmd", { id: "duplicate", from: "key", w: 2 });
  keydown("F");
  const noop = t.event("cmd", { id: "crossfade", from: "key", w: 0 });
  keydown("V");
  const off = t.event("cmd", { id: "paste", from: "key", off: true });
  await wait(40);
  check(wrote.d.did === undefined && noop.d.did === "→ nothing changed" && off.d.did === undefined, "commands: only one that wrote nothing can say nothing changed");
  // Round 8: a drag's step says where the clip went; a writing step's own edit count isn't news; a mute shows on its track.
  state = { ...state, at: "t3 13.1.1", edits: 40, "mix t3": "0dB C" };
  heard.win.pointerdown({ target: grid });
  document.activeElement = body;
  state = { ...state, at: "t6 13.1.2", edits: 41 };
  const drag = t.event("step", { name: "Move Clip", w: 1, ms: 2 });
  await wait(40);
  check(drag.d.did === "→ at t3 13.1.1→t6 13.1.2", `a drag's step: ${drag.d.did}`);
  check(T.line(drag) .endsWith('step "Move Clip" 1w 2ms "→ at t3 13.1.1→t6 13.1.2"'), "and its line ends with it");
  heard.win.pointerdown({ target: say });
  state = { ...state, "mix t3": "0dB C M", edits: 42 };
  const mute = t.event("press", { what: "Mute", on: "#headers" });
  await wait(40);
  check(mute.d.did === "→ edits 41→42; mix t3 0dB C→0dB C M", `a mute press: ${mute.d.did}`);
  // A rename in a text field: no keys logged, one field line with what it changed when they press Enter.
  heard.doc.focusin({ target: field });
  state = { ...state, names: "b2c3d4e5" };
  heard.win.keydown({ key: "Enter", repeat: false, target: field });
  await wait(40);
  const fl = t.recent().filter((x) => x.k === "field");
  check(fl.length === 1 && T.line(fl[0]).endsWith('field #name "→ names none→b2c3d4e5"'), `a rename's field line: ${fl.length && T.line(fl[0])}`);
  heard.doc.focusout({ target: field });
  await wait(40);
  check(t.recent().filter((x) => x.k === "field").length === 1, "leaving it after Enter adds nothing");
  // The next key closes the one before it, with the state as it was then.
  keydown("ArrowUp");
  state = { ...state, track: "t1" };
  const first = t.event("cmd", { id: "track-up", from: "key", view: true });
  keydown("ArrowUp");
  check(first.d.did === "→ track t2→t1", `the next key closes the one before: ${first.d.did}`);
  // Text fields: a key there is never looked at, and focus going to one never shows its words.
  let reads = 0;
  t.glance(() => { reads++; return state; });
  keydown("a", field);
  check(reads === 0, "a key in a text field reads nothing");
  heard.win.pointerdown({ target: slot });
  field.text = "my secret"; field.label = "Track Name";
  document.activeElement = field;
  e = t.event("press", { what: "#slot-b", on: "#session-grid" });
  await wait(40);
  check(e.d.did === "→ focus: text field Track Name", `focus in a text field: ${e.d.did}`);
  // No key or click before it: not looked at.
  await wait(10);
  e = t.event("cmd", { id: "midi-thing", from: "panel", w: 0 }, Date.now() + 10_000);
  await wait(40);
  check(e.d.did === undefined, "a command with no key or click before it has no word");
  // Elements added: said when the page added them, not when the trace's own hidden element got them (a press that runs the style census).
  const priv = new HTMLElement("", body); priv.private = true;
  heard.win.pointerdown({ target: slot });
  document.activeElement = slot;
  muts.push({ type: "childList", target: grid, addedNodes: [new HTMLElement("", grid), new HTMLElement("", grid)], removedNodes: [] });
  e = t.event("press", { what: "#slot-b", on: "#session-grid" });
  await wait(40);
  check(e.d.did === "→ #session-grid +2 elements", `rows a press added: ${e.d.did}`);
  heard.win.pointerdown({ target: slot });
  for (let i = 0; i < 208; i++) muts.push({ type: "childList", target: i % 2 ? priv : new HTMLElement("", priv), addedNodes: [new HTMLElement("", priv)], removedNodes: [] });
  e = t.event("press", { what: "#slot-b", on: "#session-grid" });
  await wait(40);
  check(e.d.did === "→ nothing changed", `a press that ran the style census (its hidden elements) changed nothing: ${e.d.did}`);
  stop();
  // Cascade order for the census's state colors.
  check(B.specificity("#nav a:hover") === 1001001 && B.specificity(".btn.primary:hover") === 3000 && B.specificity(":where(.a, #b) .c") === 1000 && B.specificity(":is(.a, #b) > li::before") === 1000002
    && B.specificity(".hover\\:bg-red:hover") === 2000 && B.specificity("button:not(.x, [disabled]):nth-child(2n+1)") === 2001, "specificity: ids, classes and types; :where() nothing, :is() its most specific branch");
  // The style census's pure parts: shadows as layers, a control's state, font stacks, the census written out and merged.
  const sh = B.shadowLayers("rgba(0, 0, 0, 0) 0px 0px 0px 0px, rgb(255, 255, 255) 0px 0px 0px 2px, rgba(0, 0, 0, 0.1) 0px 4px 6px -1px, rgba(0, 0, 0, 0.8) 8px 16px 60px 0px inset");
  check(JSON.stringify(sh) === '{"rings":["#ffffff 2px (ring)"],"rest":["0 4px 6px -1px #0000001a","8px 16px 60px 0 #000000cc inset"]}', `shadow layers: empty ones dropped, a ring apart: ${JSON.stringify(sh)}`);
  check(B.shadowLayers("8px 16px 60px 0 rgba(0, 0, 0, 0.8)").rest[0] === "8px 16px 60px 0 #000000cc" && !B.shadowLayers("none").rest.length, "a shadow as a rule writes it (color last) reads like a computed one");
  const ctl = (attrs, disabled = false) => ({ disabled, getAttribute: (k) => attrs[k] ?? null });
  check(B.stateOf(ctl({})) === "" && B.stateOf(ctl({ "aria-selected": "true" })) === "selected" && B.stateOf(ctl({ "aria-pressed": "false", "aria-expanded": "true" })) === "open"
    && B.stateOf(ctl({ "aria-checked": "true" }, true)) === "disabled selected" && B.stateOf(ctl({ "data-state": "open", "aria-disabled": "true" })) === "disabled open", "a control's state from ARIA, data-state and disabled");
  check(B.fontDiff("SF Pro Display, -apple-system, Inter, system-ui, sans-serif", "-apple-system, Inter, Ubuntu, sans-serif") === "the first stack plus SF Pro Display (in front), system-ui minus Ubuntu", `a font stack against the first: ${B.fontDiff("SF Pro Display, -apple-system, Inter, system-ui, sans-serif", "-apple-system, Inter, Ubuntu, sans-serif")}`);
  check(B.fontDiff("Source Code Pro, Menlo, monospace", "Inter, system-ui, sans-serif") === "Source Code Pro, Menlo, monospace", "a stack with little in common is said whole");
  const look = (state, shape, fill, n) => ({ state, shape, skin: `${shape} fill ${fill}`, say: `${shape} fill ${fill} text white-100`, n, at: ["button 1,2 3x4"] });
  const head = "styles on screen, window 100x100";
  const pageA = { head, groups: [{ name: "fill", rows: [{ key: "surface-1", n: 3, at: ["div 0,0 9x9"] }, { key: "#123456", n: 1, note: " OFF", at: ["span 1,1 2x2"] }] },
    { name: "parts", what: "by part", rows: [{ key: "Button size=xs", n: 3, at: [], flag: true, looks: [look("", "h34 r6", "surface-2", 2), look("selected", "h34 r6", "white-5", 1)] }] }] };
  const pageB = { head, groups: [{ name: "fill", rows: [{ key: "surface-1", n: 2, at: ["div 0,0 9x9", "p 5,5 1x1"] }], more: 2 },
    { name: "parts", what: "by part", rows: [{ key: "Button size=xs", n: 1, at: [], flag: true, looks: [look("", "h32 r6", "surface-2", 1)] }] }] };
  const one = B.censusLines(pageA);
  check(one[1] === "fill (2 values)" && one[2] === "  surface-1 ×3: div 0,0 9x9" && one[3] === "  #123456 ×1 OFF: span 1,1 2x2" && one[4] === "parts (1, by part)"
    && one[5] === "  Button size=xs: h34 r6 fill surface-2 text white-100 ×2 (button 1,2 3x4) ; selected: h34 r6 fill white-5 text white-100 ×1 (button 1,2 3x4)", `a census as lines; a selected look is not a second look: ${one.slice(1).join(" / ")}`);
  const both = B.censusLines(B.mergeCensus({ a: pageA, b: pageB }));
  check(both[0] === `${head}; pages: a, b` && both[1] === "fill (4 values)" && both[2] === "  surface-1 ×5 (all): [a] div 0,0 9x9; [b] p 5,5 1x1" && both[3] === "  #123456 ×1 OFF (a): [a] span 1,1 2x2" && both[4] === "  ... 2 more",
    `pages merged: a value said once, with its pages and a place from each: ${both.slice(0, 5).join(" / ")}`);
  check(both[6] === "  Button size=xs IN 2 LOOKS (all): h34 r6 fill surface-2 text white-100 ×2 ([a] button 1,2 3x4) | h32 r6 fill surface-2 text white-100 ×1 ([b] button 1,2 3x4) ; selected: h34 r6 fill white-5 text white-100 ×1 ([a] button 1,2 3x4)",
    `merged, one part in two heights is two looks: ${both[6]}`);
}

// ---------- More senses: colors, canvas words, timing flags ----------
{
  const white = T.parseColor("rgb(255, 255, 255)"), black = T.parseColor("rgba(0, 0, 0, 1)"), grey = T.parseColor("rgb(58, 58, 60)");
  check(Math.round(T.contrast(white, black)) === 21 && T.contrast(grey, grey) === 1, "contrast: white on black 21:1, a color on itself 1:1");
  const faintGrey = T.over(T.parseColor("rgba(255, 255, 255, 0.07)"), grey);
  check(T.contrast(faintGrey, grey) < 1.5 && T.hexOf([28 / 255, 28 / 255, 30 / 255, 0.1], 1) === "#1c1c1e1a", `see-through white over grey is faint: ${T.contrast(faintGrey, grey).toFixed(2)}`);
  check(JSON.stringify(T.parseColor("#ff000080")) === "[255,0,0,0.5019607843137255]" && JSON.stringify(T.parseColor("#fff")) === "[255,255,255,1]", "hex colors read");
  check(JSON.stringify(T.parseColor("color(srgb 1 0 0 / 0.5)")) === "[255,0,0,0.5]" && T.parseColor("oklch(0.5 0.1 20)") === null, "srgb colors read, others left");
  const redact = (s) => s.replace("Drums", "<track t1>");
  check(T.drawnWord("2026-11-13 13:36") === '"2026-11-13 13:36"' && T.drawnWord("1 024") === '"1 024"', "a date and time drawn as one piece stays one word with its space");
  const drawn = `  words y 164 x 546-900: 13 ${T.drawnWord("Drums")} ${T.drawnWord("Take 2")} ${T.drawnWord("-6 dB")} ${T.drawnWord("1:02.5")}`;
  check(T.canvasWords(drawn, false, redact) === "  words y 164 x 546-900: 13 <track t1> ‹6› -6dB 1:02.5", `canvas words without names: ${T.canvasWords(drawn, false, redact)}`);
  check(T.canvasWords(drawn, true, redact) === '  words y 164 x 546-900: 13 "Drums" "Take 2" -6dB 1:02.5', "with names they show");
  const lag = ev(5, "lag", { on: "click #split", ms: 640, wait: 20, run: 580, paint: 40, in: "fill canvas.ts:88 from FrameRequestCallback" });
  check(T.line(lag) === '13:00:05 lag "click #split" 640ms 20ms-wait 580ms-run 40ms-paint "fill canvas.ts:88 from FrameRequestCallback"', T.line(lag));
  check(JSON.stringify(T.flagsOf([lag, ev(6, "lag", { ms: 250 }), ev(7, "stutter", { n: 4 })])) === '[["lag"],[],["lag"]]', "lag of 0.5 s or more and stutter are flagged");
  // The layout's canvas words go through the bundle's hiding.
  const tr = T.createTrace(() => ({}), "abc");
  tr.redact(redact);
  tr.layout(() => ["window 100x100", drawn]);
  tr.event("cmd", { id: "x", w: 0 });
  tr.keepLayout(t0);
  check(tr.bundle({ now: t0 + 1000 }).layout.lines[1].includes("<track t1> ‹6›"), "a bundle hides a canvas's words");
  check(T.dictionary().includes("canvas #id") && T.dictionary().includes("faint:"), "the dictionary explains canvases and the new checks");
}

// ---------- Api paths ----------
check(pathTemplate("/v1/projects/0b3c6f0e-1a2b-4c3d-8e9f-001122334455/invites/anna%40example.com") === "/v1/projects/:id/invites/:id", "ids and emails go");
check(pathTemplate("/v1/review/abcdefghijklmnop/voice/9f86d081884c7d65/complete") === "/v1/review/:id/voice/:id/complete", "tokens and hashes go");
check(pathTemplate("/v1/projects?filter=mine") === "/v1/projects", "the query goes");
check(pathTemplate("/v1/links/my-song") === "/v1/links/:id", "a song name in a link goes");

console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);
