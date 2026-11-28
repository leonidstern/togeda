// The feedback trace (issue #218, Leo 2026-10-31: "no screenshots, i want it
// to be on low level code"): what the person did, from Togeda's own code,
// kept in the browser and sent only when they press Send in Send Feedback.
// No pictures, no recordings, no audio, no text they typed; ids instead of
// names unless they tick "Include names".
//
// Built as a product seam: nothing here imports from arrange/ (or any other
// Togeda page), so it can become a package for other apps later. The page
// tells it what happens (trace.event), how to read where the person is
// (trace.state, trace.pointer) and how to hide names (trace.redact).
//
// - KINDS: every event kind with its fields and one line of meaning. It is
//   the dictionary a reader (the triage session, later Claude) gets once, so
//   events travel as short lines ("13:02:15 cmd crossfade key 0w !noop"),
//   not JSON.
// - flagsOf(): marks what a reader should look at first, in the browser:
//   noop, quick-undo, retry, off, error, refused, dropout, layout.
// - squeeze(): says each thing once: a menu's rows seen again go in a rows
//   table ("rows m1"), a layout problem once, a view change its key already
//   named goes, a play that only started and stopped is one line.
// - compact(): full lines within 30 s of a flag (or of a time the person
//   points at) and for the last 5 minutes; repeats merged ("×14"); the rest
//   as one summary line per 5 minutes; then a size cap. With this tab's
//   session `whole` has every line and the bundle's `events` only what whole
//   doesn't say (a line per quiet minute, lines whole had to leave out).
// - changes(): what a key, press or command did, as words: the page's glance
//   (trace.glance: a few short values a key can change) before and after it.
//   The browser side (watchEffects) adds focus, scrolls and what opened, and
//   puts it on the event's own line as its last word ("→ track t2→t3").
// - fingerprint(): the same problem gives the same short hash, so reports
//   group on /waitlist before anyone reads them.

/** A field of an event kind: its name, and how a line writes it. */
type Field = { name: string; unit?: string; flag?: boolean; pre?: string };
const f = (name: string, unit?: string): Field => ({ name, unit });
/** A field written after words of its own, unquoted ("by key Space"). */
const lead = (name: string, pre: string): Field => ({ name, pre });
const yes = (name: string): Field => ({ name, flag: true });

/** The event dictionary. Fields print in this order; a unit follows the number ("2w"); a yes-field prints its name when true. */
export const KINDS: Record<string, { fields: Field[]; means: string }> = {
  open: { fields: [f("project")], means: "the project opened in this tab: a session starts" },
  cmd: { fields: [f("id"), f("from"), f("w", "w"), yes("view"), yes("async"), yes("off"), f("did")],
    means: "a command ran from a key, a menu or a panel; w = parts of the project it wrote (0w: it changed nothing); view: a command that only changes what's shown; async: it asks or loads first, so its writes come later; off: it was greyed out, so nothing ran; the last word, when there, is what it did (see \"→\" below)" },
  step: { fields: [f("name"), f("w", "w"), f("ms", "ms"), f("did")], means: "an undo step was made (the name Undo says); w = parts of the project it wrote; after a drag, the last word is what it changed (see \"→\" below)" },
  undo: { fields: [f("name"), f("kept", "kept")], means: "Undo ran; kept = values a collaborator changed since, left as they are" },
  redo: { fields: [f("name"), f("kept", "kept")], means: "Redo ran" },
  refused: { fields: [f("track")], means: "an edit was turned away: the track is protected by someone" },
  toast: { fields: [f("text"), lead("by", "by ")], means: "a message the page showed at the bottom; by = what caused it (see \"by\" below)" },
  api: { fields: [f("method"), f("path"), f("status"), f("ms", "ms")], means: "a call to the Togeda api that failed (status 0: no answer) or took over 2 s" },
  sync: { fields: [f("state"), f("why")], means: "the connection that saves edits changed state (saved, connecting, offline, problem)" },
  dropout: { fields: [f("cause"), f("track"), f("n", "x")], means: "the sound dropped out while playing (output, disk, memory or plug-ins)" },
  bridge: { fields: [f("state"), f("version")], means: "the Togeda app (the plug-in host) connected, was lost or changed state" },
  plugin: { fields: [f("track"), f("key"), f("status")], means: "a plug-in's state changed in the Togeda app (failed, stopped, missing, limit, ok)" },
  view: { fields: [f("what"), f("to"), lead("by", "by ")], means: "what's on screen changed: the view (arrange, session), Detail View, a panel; by = what caused it" },
  sheet: { fields: [f("id"), yes("open"), lead("by", "by ")], means: "a dialog opened (open) or closed; by = what caused it" },
  play: { fields: [f("to"), f("secs", "s"), lead("by", "by "), lead("until", "stop by ")], means: "playback started (start) or stopped (stop); by = what caused it; \"start 4s by key Space stop by itself\": it played 4 s and stopped, with nothing in between, started by Space and stopped with no key or click (the song's end, a loop, a fault)" },
  voice: { fields: [f("to"), f("secs", "s")], means: "they started or stopped recording a voice note for the team (what they say about the screen fits the pointer lines at that time)" },
  error: { fields: [f("msg"), f("at")], means: "a script error the page didn't catch; at = the top stack frames" },
  slow: { fields: [f("ms", "ms"), f("in")], means: "the page froze for this long with no key or click waiting on it; in = the script that ran longest (function file:position from what started it)" },
  lag: { fields: [f("on"), f("ms", "ms"), f("wait", "ms-wait"), f("run", "ms-run"), f("block", "ms-block"), f("paint", "ms-paint"), f("in")],
    means: "a key or click took this long (200 ms or more) to show anything: on = the browser's event and what it was on; wait = before the page's code could start (something else was running), run = the page's handler for it, block = script that ran after the handler before anything showed (a timer, a promise, an animation frame callback; \"from TimerHandler\" in in), paint = the browser drawing the result (style, layout, paint); in = the script that ran longest (of the blocking ones when they took most of it)" },
  stutter: { fields: [f("on"), f("n", "frames"), f("secs", "s"), f("worst", "ms-worst"), f("in")], means: "a drag (pointer held and moved) where this many frames took over 50 ms, so it moved in jerks; in = the script that ran longest" },
  key: { fields: [f("keys"), f("on"), f("did")], means: "a key the page acted on that ran no named command (so no cmd line), and where the keyboard was, then what it did (see \"→\" below); keys typed in text fields are never logged" },
  popup: { fields: [f("role"), f("label"), f("at", "y-press"), f("top", "y-top"), f("h", "h"), f("win", "win"), f("rows", "rows"), yes("scrolls"), yes("cut"), f("on"), f("items")],
    means: "a menu, list or dialog opened, in px: y-press = where the press that opened it was (from the window's top), y-top = its top, h = its height, win = the window's height; scrolls: not all its rows show; cut: it reaches past the window's edge; on = what was pressed to open it; items = its rows' names, in order" },
  field: { fields: [f("what"), f("on"), f("did")], means: "they pressed Enter in a text field or left it (a rename, a typed value); never what they typed, only its name, the region and what it changed (see \"→\" below) while they were in it, so a change may have happened before this line's time (arrow keys in a value field change it as they go); no line when it changed nothing" },
  press: { fields: [f("what"), f("on"), yes("bare"), f("did")], means: "they clicked a button, tab or row that ran no named command (so no cmd line); what = its name, on = the region it's in; bare: there was no control where they clicked (a bar, a gap, or something drawn over a control), what = the element hit; a click on a canvas that ran no command says where (\"#canvas at 812,140\", window px); then what it did (see \"→\" below)" },
  scroll: { fields: [f("on"), f("dy", "px-wheel"), f("moved", "px"), lead("with", "with ")], means: "they turned the wheel or swiped over a list or panel; dy = how far they turned it, moved = how far it moved (0: it was already at its end, or doesn't scroll); with = keys held (Shift, Ctrl, Alt, Meta)" },
  change: { fields: [f("what"), f("on"), f("did")], means: "a control the page switched by itself: no key or click in the 1.5 s before it (a tab, toggle, radio, checkbox or option that changed its state on its own); what = the control, did = its state from → to, and other controls that changed with it" },
  looks: { fields: [f("problem")], means: "a layout problem when it first showed on screen, before Send (the same words as the layout lines: outside, cut-text, overlap, wrapped, no-edge, faint, faded, squeezed, covered, faint-drawn, hidden-drawn)" },
};

export type Data = Record<string, string | number | boolean | null | undefined>;
/** One event: when (ms since 1970), its kind, its fields. */
export type Ev = { t: number; k: string; d: Data };
export type Flag = "noop" | "quick-undo" | "retry" | "off" | "error" | "refused" | "dropout" | "layout" | "lag" | "again";

const RING = 200;
/** Lines that say what the person did (a key, a click, a command, an undo step): what causes a play, view, sheet or toast. */
const CAUSE_KINDS = /^(cmd|step|key|press|undo|redo|field)$/;
const QUICK_UNDO_MS = 5000;
const RETRY_MS = 10_000;
const AROUND_MS = 30_000;
const LAST_MS = 5 * 60_000;
const BUCKET_MS = 5 * 60_000;

// ---------- Lines ----------

const pad = (n: number) => String(n).padStart(2, "0");
/** HH:MM:SS in the person's own time (the bundle says the offset). */
export function clock(t: number): string {
  const d = new Date(t);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}
const word = (v: string) => (v === "" || /[\s"]/.test(v) ? JSON.stringify(v) : v);

/** An event's fields as words, without the time. */
export function body(e: Ev, redact: (s: string) => string = (s) => s): string {
  const kind = KINDS[e.k];
  const out = [e.k];
  const fields = kind ? kind.fields : Object.keys(e.d).map((name) => f(name));
  for (const fd of fields) {
    const v = e.d[fd.name];
    if (v === undefined || v === null || v === false) continue;
    if (fd.flag) { if (v) out.push(fd.name); continue; }
    if (fd.pre) { out.push(`${fd.pre}${redact(String(v))}`); continue; }
    out.push(typeof v === "number" ? `${Math.round(v * 100) / 100}${fd.unit ?? ""}` : word(redact(String(v))));
  }
  return out.join(" ");
}

/** One line: time, kind, fields, then its flags ("!noop"). */
export function line(e: Ev, flags: Flag[] = [], redact?: (s: string) => string): string {
  return `${clock(e.t)} ${body(e, redact)}${flags.map((x) => ` !${x}`).join("")}`;
}

// ---------- What a key or press did ----------

/** A few short values a key, press or command can change (the selection, the view, the playhead): cheap to read at every key. */
export type Glance = Record<string, string | number | boolean | null | undefined>;

/** What differs between two glances, as "track t2→t3" (a value that came or went shows as "none"); at most `max`, then "+N more". */
export function changes(before: Glance, after: Glance, max = 4): string[] {
  const out: string[] = [];
  const show = (v: Glance[string]) => (v === undefined || v === null || v === "" ? "none" : String(v).slice(0, 48));
  for (const k of new Set([...Object.keys(before), ...Object.keys(after)])) {
    const a = show(before[k]), b = show(after[k]);
    if (a !== b) out.push(`${k} ${a}→${b}`);
  }
  return out.length > max ? [...out.slice(0, max), `+${out.length - max} more`] : out;
}

// ---------- Flags ----------

/** What a reader should look at first, per event (same order as `evs`). */
export function flagsOf(evs: Ev[]): Flag[][] {
  const out: Flag[][] = evs.map(() => []);
  const add = (i: number, x: Flag) => { if (!out[i].includes(x)) out[i].push(x); };
  const runs = new Map<string, number[]>(); // command id → times it ran lately
  let lastEdit = -1; // the last step or command that wrote
  for (let i = 0; i < evs.length; i++) {
    const e = evs[i], d = e.d;
    if (e.k === "error") add(i, "error");
    else if (e.k === "refused") add(i, "refused");
    else if (e.k === "dropout") add(i, "dropout");
    else if (e.k === "api" || (e.k === "sync" && d.state === "problem")) add(i, "error");
    else if (e.k === "plugin" && (d.status === "failed" || d.status === "stopped")) add(i, "error");
    else if (e.k === "cmd") {
      if (d.off) add(i, "off");
      // a dialog opening right after it is where its work goes on
      else if (d.w === 0 && !d.view && !d.async && !(evs[i + 1]?.k === "sheet" && evs[i + 1].d.open && evs[i + 1].t - e.t < 1000)) add(i, "noop");
      const id = String(d.id);
      const times = (runs.get(id) ?? []).filter((t) => e.t - t <= RETRY_MS);
      times.push(e.t);
      runs.set(id, times);
      if (times.length >= 3 && !d.view) add(i, "retry");
    }
    if ((e.k === "step" || e.k === "cmd") && Number(d.w) > 0) lastEdit = i;
    if (e.k === "looks") add(i, "layout");
    if ((e.k === "lag" && Number(d.ms) >= 500) || e.k === "stutter" || (e.k === "slow" && Number(d.ms) >= 1000)) add(i, "lag");
    if (/nothing changed, \d+ times in a row/.test(String(d.did ?? "")) && Number(String(d.did).match(/(\d+) times/)![1]) >= 3) add(i, "again");
    if (e.k === "undo" && lastEdit >= 0 && e.t - evs[lastEdit].t <= QUICK_UNDO_MS) {
      add(i, "quick-undo");
      // An unnamed Undo undid a write the trace didn't see (no step): don't pin it on an older edit.
      if (d.name) add(lastEdit, "quick-undo");
      lastEdit = -1;
    }
  }
  return out;
}

// ---------- Compaction ----------

/**
 * Says each thing once (round 8: an 8-minute session was mostly the same
 * menu's rows and the same layout problem again; research: PostHog's aliases,
 * dictionary encoding): a layout problem already seen goes, a pop-up with the
 * same rows as before says so by time, a view change the line before already
 * names goes, a menu's "open" goes when its pop-up line follows, and a play
 * that only started and stopped is one line. Nothing a reader needs is lost.
 */
export function squeeze(evs: Ev[], rows: Map<string, string> = new Map()): Ev[] {
  const looks = new Set<string>();
  // What caused a play, view, sheet or toast line: the nearest key, click or command just before it (or in the same
  // moment after it: a key line is written once the key is handled), else "itself" (round 10: a stop with no cause
  // read as "stopped by itself" only when the reader guessed it).
  const causeOf = (i: number, within: number): string => {
    const at = evs[i].t;
    let best: Ev | null = null;
    for (let j = i + 1; j < evs.length && evs[j].t <= at + 50; j++) if (CAUSE_KINDS.test(evs[j].k)) { best = evs[j]; break; }
    for (let j = i - 1; !best && j >= 0 && evs[j].t >= at - within; j--) if (CAUSE_KINDS.test(evs[j].k)) best = evs[j];
    if (!best) return "itself";
    const d = best.d;
    return best.k === "key" ? `key ${d.keys}` : best.k === "cmd" ? `cmd ${d.id}` : best.k === "press" ? `press ${d.what}`
      : best.k === "step" ? `step ${d.name}` : best.k === "field" ? `field ${d.what}` : best.k;
  };
  const caused = (e: Ev, i: number): Ev => (/^(play|view|sheet|toast)$/.test(e.k) && e.d.by === undefined ? { ...e, d: { ...e.d, by: causeOf(i, e.k === "toast" ? 3000 : 1500) } } : e);
  // a pop-up's rows seen twice or more go in the rows table once (m1, m2…), the lines name them
  const uses = new Map<string, number>();
  for (const e of evs) if (e.k === "popup" && typeof e.d.items === "string" && e.d.items) uses.set(e.d.items, (uses.get(e.d.items) ?? 0) + 1);
  const out: Ev[] = [];
  let said = { t: 0, did: "" }; // the last key, press, cmd or step line's "→ …"
  for (let i = 0; i < evs.length; i++) {
    const e = caused(evs[i], i), next = evs[i + 1];
    if (/^(key|press|cmd|step)$/.test(e.k)) said = { t: e.t, did: String(e.d.did ?? "") };
    if (e.k === "view" && e.t - said.t <= 1000 && said.did.includes(`${e.d.what} `) && said.did.includes(`→${e.d.to}`)) continue;
    if (e.k === "view" && e.d.what === "menu" && e.d.to === "open" && next?.k === "popup" && next.t - e.t <= 1000) continue;
    if (e.k === "play" && e.d.to === "start" && next?.k === "play" && next.d.to === "stop" && next.t - e.t <= 60_000) {
      out.push({ ...e, d: { ...e.d, secs: Math.max(1, Math.round((next.t - e.t) / 1000)), until: causeOf(i + 1, 1500) } });
      i++;
      continue;
    }
    if (e.k === "looks") {
      const p = String(e.d.problem ?? "").replace(/ \d+,\d+ \d+x\d+/, ""); // the same problem where it moved a little
      if (looks.has(p)) continue;
      looks.add(p);
    } else if (e.k === "popup" && typeof e.d.items === "string" && (uses.get(e.d.items) ?? 0) > 1) {
      let key = [...rows].find(([, v]) => v === e.d.items)?.[0];
      if (!key) { key = `m${rows.size + 1}`; rows.set(key, e.d.items); }
      out.push({ ...e, d: { ...e.d, items: `rows ${key}` } });
      continue;
    }
    out.push(e);
  }
  return out;
}

export type CompactOpts = {
  /** The time the bundle is made: the last 5 minutes before it stay whole. */
  now: number;
  /** Times the person points at (words like "this" in what they said); full detail around them too. */
  focus?: number[];
  /** Most characters for all lines together; the oldest go first. */
  cap?: number;
  /** How far back from `now` every line stays whole (5 minutes; Infinity: all), and the length of a summed-up stretch (5 minutes). */
  last?: number; bucket?: number;
  redact?: (s: string) => string;
};

/**
 * The events as lines a reader can take in: whole within 30 s of a flag or a
 * focus time and in the last 5 minutes, the same line in a row merged
 * ("×14 to 13:02:40"), anything else one summary line per 5 minutes.
 */
export function compact(evs: Ev[], o: CompactOpts): string[] {
  const flags = flagsOf(evs);
  const hot = [...evs.flatMap((e, i) => (flags[i].length ? [e.t] : [])), ...(o.focus ?? [])].sort((a, b) => a - b);
  const near = (t: number) => {
    // hot is sorted: find the nearest with a binary search
    let lo = 0, hi = hot.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (Math.abs(hot[mid] - t) <= AROUND_MS) return true;
      if (hot[mid] < t) lo = mid + 1; else hi = mid - 1;
    }
    return false;
  };
  const last = o.last ?? LAST_MS, bucketMs = o.bucket ?? BUCKET_MS;
  const keep = (e: Ev) => o.now - e.t <= last || near(e.t);
  const lines: string[] = [];
  let i = 0;
  while (i < evs.length) {
    if (keep(evs[i])) {
      // whole lines, the same one in a row merged
      const text = body(evs[i], o.redact), fl = flags[i];
      let j = i + 1;
      while (j < evs.length && keep(evs[j]) && !flags[j].length && !fl.length && body(evs[j], o.redact) === text) j++;
      const n = j - i;
      lines.push(line(evs[i], fl, o.redact) + (n > 1 ? ` ×${n} to ${clock(evs[j - 1].t)}` : ""));
      i = j;
      continue;
    }
    // a summary line for the quiet stretch, one per bucket
    const start = evs[i].t, end = start - (start % bucketMs) + bucketMs;
    const counts = new Map<string, number>();
    let j = i;
    for (; j < evs.length && !keep(evs[j]) && evs[j].t < end; j++) {
      const e = evs[j];
      // A step's name can be a track's or clip's: it goes through the same hiding as a full line.
      const what = e.k === "cmd" ? `cmd ${e.d.id}` : e.k === "step" || e.k === "undo" || e.k === "redo" ? `${e.k} ${word((o.redact ?? ((x: string) => x))(String(e.d.name ?? "")))}` : e.k;
      counts.set(what, (counts.get(what) ?? 0) + 1);
    }
    const top = [...counts].sort((a, b) => b[1] - a[1]);
    const shown = top.slice(0, 5).map(([w, n]) => (n > 1 ? `${w} ×${n}` : w));
    if (top.length > 5) shown.push(`${top.length - 5} more kinds`);
    lines.push(`${clock(start)}-${clock(evs[j - 1].t)} ${j - i} events: ${shown.join(", ")}`);
    i = j;
  }
  return capLines(lines, o.cap ?? Infinity);
}

/** Drops the oldest lines past `cap` characters and says how many went. */
export function capLines(lines: string[], cap: number): string[] {
  let size = 0, from = lines.length;
  while (from > 0 && size + lines[from - 1].length + 1 <= cap) size += lines[--from].length + 1;
  return from === 0 ? lines : [`… ${from} earlier lines left out`, ...lines.slice(from)];
}

/** Keeps the first lines up to `cap` characters (they come most important first) and says how many went. */
export function headLines(lines: string[], cap: number): string[] {
  let size = 0, to = 0;
  while (to < lines.length && size + lines[to].length + 1 <= cap) size += lines[to++].length + 1;
  return to === lines.length ? lines : [...lines.slice(0, to), `… ${lines.length - to} more lines left out`];
}

// ---------- Colors (the visibility checks) ----------

/** A CSS color as computed ("rgb(1, 2, 3)", "rgba(1, 2, 3, 0.5)", "color(srgb 0.1 0.2 0.3 / 0.5)") as [r, g, b, a] in 0-255 and 0-1; null when it can't be read. */
export function parseColor(css: string): [number, number, number, number] | null {
  let m = css.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/);
  if (m) return [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : m[4].endsWith("%") ? parseFloat(m[4]) / 100 : +m[4]];
  m = css.match(/^color\(srgb\s+([\d.]+)\s+([\d.]+)\s+([\d.]+)(?:\s*\/\s*([\d.]+%?))?\s*\)$/);
  if (m) return [+m[1] * 255, +m[2] * 255, +m[3] * 255, m[4] === undefined ? 1 : m[4].endsWith("%") ? parseFloat(m[4]) / 100 : +m[4]];
  m = css.match(/^#([0-9a-f]{3,8})$/i);
  if (m && [3, 4, 6, 8].includes(m[1].length)) {
    const h = m[1].length <= 4 ? [...m[1]].map((x) => x + x).join("") : m[1];
    return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16), h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1];
  }
  return painted(css);
}
/**
 * Any other CSS color (lab(), oklch(), color(display-p3 …), a named color):
 * the browser paints one pixel of it off screen and we read it back. Kept per
 * string. Without a document (a test in Node) there is nothing to paint on.
 */
const paints = new Map<string, [number, number, number, number] | null>();
let paintCtx: CanvasRenderingContext2D | null | undefined;
function painted(css: string): [number, number, number, number] | null {
  if (!/^[a-z(]/i.test(css) || css.length > 240) return null;
  const had = paints.get(css);
  if (had !== undefined) return had;
  if (paintCtx === undefined) {
    try {
      const c = typeof document === "undefined" ? null : document.createElement("canvas");
      if (c) { c.width = c.height = 1; }
      paintCtx = c?.getContext("2d", { willReadFrequently: true }) ?? null;
    } catch { paintCtx = null; }
  }
  let out: [number, number, number, number] | null = null;
  // First ask CSS to say it in sRGB (color-mix gives "color(srgb r g b / a)" at full precision);
  // a painted pixel loses precision at low alpha (a 10% red reads back as another red).
  try {
    if (typeof document !== "undefined" && document.body) {
      const probe = document.createElement("i");
      probe.style.color = `color-mix(in srgb, ${css} 100%, transparent)`;
      if (probe.style.color) {
        probe.style.display = "none";
        document.body.append(probe);
        const said = getComputedStyle(probe).color;
        probe.remove();
        const m = said.match(/^color\(srgb\s+([-\d.e]+)\s+([-\d.e]+)\s+([-\d.e]+)(?:\s*\/\s*([\d.e]+))?\s*\)$/);
        if (m) out = [Math.min(255, Math.max(0, +m[1] * 255)), Math.min(255, Math.max(0, +m[2] * 255)), Math.min(255, Math.max(0, +m[3] * 255)), m[4] === undefined ? 1 : +m[4]];
      }
    }
  } catch { out = null; }
  try {
    if (!out && paintCtx) {
      paintCtx.clearRect(0, 0, 1, 1);
      paintCtx.fillStyle = "#000";
      paintCtx.fillStyle = css;
      // an unknown color leaves fillStyle as it was, so it paints nothing new
      if (paintCtx.fillStyle !== "#000000" || /^(#0{3,8}|black|rgba?\(0[,\s]+0[,\s]+0\)?)/i.test(css)) {
        paintCtx.fillRect(0, 0, 1, 1);
        const d = paintCtx.getImageData(0, 0, 1, 1).data;
        out = [d[0], d[1], d[2], d[3] / 255];
      }
    }
  } catch { out = null; }
  if (paints.size < 200) paints.set(css, out);
  return out;
}
/** `top` drawn over `under` (opaque): what shows. */
export function over(top: [number, number, number, number], under: [number, number, number, number]): [number, number, number, number] {
  const a = top[3];
  return [top[0] * a + under[0] * (1 - a), top[1] * a + under[1] * (1 - a), top[2] * a + under[2] * (1 - a), 1];
}
const lum = (c: [number, number, number, number]) => {
  const ch = (v: number) => { const x = v / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2]);
};
/** WCAG contrast ratio of two opaque colors, 1 (none) to 21. */
export function contrast(a: [number, number, number, number], b: [number, number, number, number]): number {
  const x = lum(a), y = lum(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
/** A color as #rrggbb, or #rrggbbaa when see-through. */
export function hexOf(c: ArrayLike<number>, unit = 255): string {
  const h = (v: number) => Math.max(0, Math.min(255, Math.round((v / unit) * 255))).toString(16).padStart(2, "0");
  const a = c[3] ?? unit;
  return `#${h(c[0])}${h(c[1])}${h(c[2])}${a < unit * 0.995 ? h(a) : ""}`;
}

// ---------- Words a canvas drew ----------

/**
 * Words a canvas drew travel as ‹…› until a bundle is made, because the
 * page can't tell its own labels from someone's clip name there: numbers
 * show as they are (bar numbers, timecode, dB); with "Include names" the
 * words show; else an id when the page knows one (a track's name), else
 * only how many letters ("‹6›").
 */
export function canvasWords(s: string, names: boolean, redact: (s: string) => string): string {
  return s.replace(/‹([^›]*)›/g, (_, escaped: string) => {
    const w = unescapeWord(escaped);
    if (names) return JSON.stringify(w);
    const r = redact(w);
    return r !== w ? r : `‹${w.length}›`;
  });
}
/** How a word a canvas drew is kept: numbers as they are, anything else wrapped for canvasWords. */
export const drawnWord = (w: string) => {
  if (/^-?[\d.]+\s?(dB|ms|s|Hz|kHz|bpm|%)$/.test(w)) return w.replace(/\s+/g, "");
  // numbers drawn as one piece with spaces in it (a date and a time) stay one quoted word, never run together
  if (/^[\d\s.,:;+\-−–/%|×xX()#]*$/.test(w)) { const t = w.trim().replace(/\s+/g, " "); return t.includes(" ") ? JSON.stringify(t) : t; }
  return `‹${escapeWord(w.slice(0, 40))}›`;
};
// A word may hold ‹ or ›: they are written as %XXXX (and % too), so no word can close its own marker early and leave a tail showing.
const escapeWord = (w: string) => w.replace(/[%‹›]/g, (c) => `%${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const unescapeWord = (w: string) => w.replace(/%([0-9a-f]{4})/gi, (_, h: string) => String.fromCharCode(parseInt(h, 16)));

// ---------- Fingerprint ----------

/** FNV-1a, 32 bits, as 8 hex digits. */
export function hash(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 0x01000193); }
  return (h >>> 0).toString(16).padStart(8, "0");
}

const ORDER: Flag[] = ["error", "refused", "dropout", "off", "retry", "again", "noop", "quick-undo", "lag", "layout"];

/**
 * The same problem, the same hash: the most telling flagged event's kind,
 * command or cause, flag and top stack frames, plus the view. "" when
 * nothing is flagged (a wish, not a problem).
 */
export function fingerprint(evs: Ev[], view: string): string {
  const flags = flagsOf(evs);
  for (const x of ORDER) {
    for (let i = evs.length - 1; i >= 0; i--) {
      if (!flags[i].includes(x)) continue;
      const e = evs[i];
      const what = e.k === "cmd" ? e.d.id : e.k === "dropout" ? e.d.cause : e.k === "api" ? `${e.d.method} ${e.d.path} ${e.d.status}`
        : e.k === "error" ? e.d.at : e.k === "plugin" ? e.d.status : e.k === "step" ? e.d.name : e.k === "sync" ? e.d.why : e.k === "looks" ? String(e.d.problem ?? "").split(" ").slice(0, 2).join(" ") : /^(lag|stutter|slow)$/.test(e.k) ? e.d.in : "";
      return hash(`${e.k}|${what ?? ""}|${x}|${view}`);
    }
  }
  return "";
}

/** The top frames of a stack as "function@file", without hosts, hashes or positions (they change with each build). */
export function frames(stack: string | undefined, n = 3): string {
  if (!stack) return "";
  const out: string[] = [];
  for (const raw of stack.split("\n")) {
    // Chrome: "    at fn (https://host/assets/main-abc123.js:1:2)"; Firefox and Safari: "fn@https://host/…:1:2"
    const m = raw.match(/^\s*at (?:(.+?) \()?(.+?)(?::\d+)?(?::\d+)?\)?$/) ?? raw.match(/^(.*?)@(.+?)(?::\d+)?(?::\d+)?$/);
    if (!m) continue;
    const file = (m[2].split(/[?#]/)[0].split("/").pop() ?? "").replace(/-[\w-]{6,}(?=\.\w+$)/, "");
    out.push(`${m[1] || "?"}@${file}`);
    if (out.length === n) break;
  }
  return out.join(" ");
}

// ---------- The trace ----------

export type Env = Record<string, string | number | boolean>;
export type Bundle = {
  v: 1;
  /** When it was made, and the person's offset from UTC in minutes (times in lines are theirs). */
  at: number; tz: number;
  build: string;
  env: Env;
  state: Record<string, unknown>;
  /** What the pointer was over (the info bar's words): now and the last changes. */
  pointer: { now: string; recent: string[] };
  /** The flagged lines first, for a reader in a hurry. */
  flags: string[];
  events: string[];
  session?: { from: number; to: number; events: number; lines: string[] };
  /**
   * Every line of this tab's session, when `events` sums some of it up
   * (research option 3, "overview first"). Then `events` keeps only what this
   * doesn't say (a line per quiet minute, lines left out here), so nothing
   * is sent twice: flags first, the summed-up minutes, then every line.
   */
  whole?: string[];
  /** A pop-up's rows that showed more than once, written once: a popup line says "rows m1". */
  rows?: Record<string, string>;
  /** The screen as text (layoutLines), kept when Send Feedback opened: what looked wrong first, then the regions. */
  layout?: { at: number; lines: string[] };
  /** Names for the ids in the lines, only when the person ticked "Include names". */
  names?: Record<string, string>;
  fingerprint: string;
};

export type BundleOpts = {
  /** "Include names": names stay in the text and a names table comes along. */
  names?: boolean;
  /** This tab's session in this project (the session store's events): the lines start where it began, not 200 events back. */
  tab?: Ev[] | null;
  /** "Include an earlier session": its events, compacted. */
  session?: { from: number; to: number; events: Ev[] } | null;
  now?: number;
};

const LIMIT = 32_000; // characters for the last 200 events alone (no session store)
const SESSION_LIMIT = 96_000; // every line of a 2-hour session in about 20 to 30k tokens; with an earlier session too, this tab's gets 2/5 and that one 3/5
const OVERVIEW_LIMIT = 24_000; // this tab's session summed up: what a reader takes first
const LAYOUT_LIMIT = 12_000; // the screen as text, with what the canvases drew: about 3k tokens
const LAYOUT_MS = 30 * 60_000; // a screen read longer ago than this is left out

export function createTrace(env: () => Env = () => ({}), build = "dev") {
  const ring: Ev[] = [];
  const pointers: { t: number; text: string }[] = [];
  let stateFn: () => Record<string, unknown> = () => ({});
  let pointerFn: () => string = () => "";
  let redactFn: (s: string) => string = (s) => s;
  let namesFn: () => Record<string, string> = () => ({});
  let layoutFn: () => string[] = () => [];
  let glanceFn: () => Glance = () => ({});
  let kept: { at: number; lines: string[] } | null = null;
  const sinks = new Set<(e: Ev) => void>();
  let lastPointer = "";

  const t = {
    /** Something happened: kept in memory (the last 200) and handed to the session store. */
    event(k: string, d: Data = {}, at = Date.now()) {
      const e: Ev = { t: at, k, d };
      ring.push(e);
      if (ring.length > RING) ring.splice(0, ring.length - RING);
      for (const s of sinks) { try { s(e); } catch { /* a store that fails mustn't break the page */ } }
      return e;
    },
    /** Adds fields to an event already made (what a key did, known a moment later). Sinks aren't told again: a store writes its events a moment late to take them. */
    amend(e: Ev, d: Data) { Object.assign(e.d, d); },
    /** A few short values a key or press can change (ids and positions, no names): read before and after each one, so it must cost next to nothing. */
    glance(fn: () => Glance) { glanceFn = fn; },
    /** The glance now ({} when the page gave none, or it fails). */
    glanceNow(): Glance { try { return glanceFn(); } catch { return {}; } },
    /** Where the person is: called only when a bundle is made. Ids and kinds, no names. */
    state(fn: () => Record<string, unknown>) { stateFn = fn; },
    /** The words for what's under the pointer (the info bar's). */
    pointer(fn: () => string) { pointerFn = fn; },
    /** The pointer moved to something else: kept (last 30) to match words like "this button" later. */
    pointed(text: string, at = Date.now()) {
      if (!text || text === lastPointer) return;
      lastPointer = text;
      pointers.push({ t: at, text });
      if (pointers.length > 30) pointers.shift();
    },
    /** Replaces names in free text (toasts, the info bar's words, errors) with ids. */
    redact(fn: (s: string) => string) { redactFn = fn; },
    /** Names for ids (tracks, the selected clips, the project), when the person ticks "Include names". */
    names(fn: () => Record<string, string>) { namesFn = fn; },
    /** How to read the screen as lines (layoutLines in the browser). */
    layout(fn: () => string[]) { layoutFn = fn; },
    /** Reads the screen now, before a sheet covers it (Send Feedback opening); the next bundle takes it. */
    keepLayout(at = Date.now()) { try { kept = { at, lines: layoutFn() }; } catch { kept = null; } },
    /** Each new event goes here too (the session store). */
    sink(fn: (e: Ev) => void) { sinks.add(fn); return () => { sinks.delete(fn); }; },
    recent: (): readonly Ev[] => ring,
    clear() { ring.length = 0; pointers.length = 0; lastPointer = ""; kept = null; },

    bundle(o: BundleOpts = {}): Bundle {
      const now = o.now ?? Date.now();
      const redact = o.names ? (s: string) => s : (s: string) => { try { return redactFn(s); } catch { return s; } };
      let state: Record<string, unknown> = {};
      try { state = stateFn(); } catch (e) { state = { error: String(e) }; }
      let here = "";
      try { here = pointerFn(); } catch { /* none */ }
      // A freeze is stamped when it began, and arrives after. This tab's session (round 8: a problem 5 minutes
      // back had left the last 200) gives what came before the ring; the ring's own events carry what they did.
      const live = [...ring].sort((a, b) => a.t - b.t), first = live.length ? live[0].t : Infinity;
      const before = (o.tab ?? []).filter((e) => e.t < first).sort((a, b) => a.t - b.t);
      const rows = new Map<string, string>();
      const evs = squeeze([...before, ...live], rows);
      const fl = flagsOf(evs);
      const b: Bundle = {
        v: 1, at: now, tz: -new Date(now).getTimezoneOffset(), build, env: env(), state,
        pointer: { now: redact(here), recent: pointers.slice(-10).map((p) => `${clock(p.t)} ${redact(p.text)}`) },
        flags: capLines(evs.flatMap((e, i) => (fl[i].length ? [line(e, fl[i], redact)] : [])), 4000),
        // With this tab's session: an overview (whole near flags and in the last 2 minutes, a line per quiet minute), every line in `whole`.
        events: before.length ? compact(evs, { now, cap: OVERVIEW_LIMIT, last: 2 * 60_000, bucket: 60_000, redact }) : compact(evs, { now, cap: LIMIT, redact }),
        fingerprint: fingerprint(evs, String(state.view ?? "")),
      };
      if (before.length) {
        const whole = compact(evs, { now, cap: o.session?.events.length ? SESSION_LIMIT * 2 / 5 : SESSION_LIMIT, last: Infinity, redact });
        if (whole.length !== b.events.length || whole.some((x, i) => x !== b.events[i])) {
          b.whole = whole;
          // Said once (round 9: 94 to 98% of the overview was also in whole): the overview keeps only what whole
          // doesn't say, the summed-up minutes and anything whole had to leave out; flags stay on top.
          const has = new Set(whole);
          b.events = b.events.filter((x) => !has.has(x));
        }
      }
      if (o.session && o.session.events.length) {
        b.session = { from: o.session.from, to: o.session.to, events: o.session.events.length,
          lines: compact(squeeze([...o.session.events].sort((a, c) => a.t - c.t), rows), { now: o.session.to, cap: before.length ? SESSION_LIMIT * 3 / 5 : SESSION_LIMIT, redact }) };
      }
      if (rows.size) b.rows = Object.fromEntries([...rows].map(([k, v]) => [k, redact(v)]));
      if (kept && now - kept.at < LAYOUT_MS && kept.lines.length) b.layout = { at: kept.at, lines: headLines(kept.lines.map((x) => redact(canvasWords(x, !!o.names, redactFn))), LAYOUT_LIMIT) };
      if (o.names) { try { b.names = namesFn(); } catch { /* none */ } }
      return b;
    },
  };
  return t;
}

export type Trace = ReturnType<typeof createTrace>;

/** The words a reader gets once with every report: each kind and its fields (the cached part of a prompt). */
export function dictionary(): string {
  return Object.entries(KINDS).map(([k, v]) => `${k} ${v.fields.map((x) => (x.flag ? `[${x.name}]` : `<${x.name}${x.unit ? `>${x.unit}` : ">"}`)).join(" ")}: ${v.means}`).join("\n")
    + "\nFlags after a line: !noop (a command that changed nothing), !quick-undo (undone within 5 s; also on the edit when the Undo names it), !retry (the same command 3 times in 10 s),"
    + " !off (pressed while greyed out), !error, !refused, !dropout, !layout (a layout problem showed), !lag (a key or click took 0.5 s or more to show anything, a drag stuttered, or the page froze 1 s),"
    + " !again (the same press or key did nothing 3 or more times in a row). A line ending \"×N to HH:MM:SS\" is the same line N times in a row."
    + " \"by key Space\", \"by cmd x\", \"by press y\" on a play, view, sheet or toast line: the key, click or command just before it that caused it; \"by itself\": none came in the 1.5 s before (3 s for a toast), so the page did it on its own (the song or a loop ended, something finished loading, a collaborator, a fault)."
    + " A line \"HH:MM:SS-HH:MM:SS N events: …\" sums up a quiet stretch. A popup line ending \"rows m1\": its rows are under m1 in rows (a menu that opened more than once)."
    + "\n\"→ …\" as the last word of a key, press, cmd or step line: what changed in the 0.3 s after it, parts split by \"; \":"
    + " \"name a→b\" (a value of the page's own state: the selected track, clips, slot or range, the insert line, the playhead, the view, a scroll position, the open panel;"
    + " \"mix t2\" a track's fader, pan and mute (M); soloed: the soloed tracks; names: a hash of the track names (a rename); edits: the person's own writes to the project so far; ids, not names),"
    + " \"focus: X in #region\" (the keyboard moved there), \"#list scrolled down 96px\" (a list or grid moved; \"to x,y\" when where it was isn't known),"
    + " \"it pressed false→true\" (the pressed control's own state: pressed, expanded, checked, selected, current, disabled, hidden, open; another control's says its name),"
    + " \"#panel +12 −3 elements\" (things that came into or went from that region), \"address /a→/b\", \"sent /v1/x 500\" (requests it made, with the answer's status),"
    + " \"menu opened\", \"sheet export opened\", \"then toast\" (other lines it caused, which follow it), or \"nothing changed\": none of these changed, so the key or press did nothing a person could see (\"nothing changed, 3 times in a row\": the same press again). What a line doesn't name didn't change: a selection that moved with no \"scrolled\" means no list followed it."
    + " A cmd line that wrote (1w or more) has it only when something else changed too. No \"→\": it wasn't looked at (no key or click came before it)."
    + "\nlayout: the window as text when Send Feedback was pressed, in px from its top left: \"window WxH\", then what looks wrong"
    + " (outside: past the window's edge; cut-text: words clipped; overlap: two texts over each other; wrapped: a row's items dropped to another line;"
    + " no-edge: a filled button the color of what's behind it; faint: words or an icon too close to the color behind them, with the contrast (1:1 is invisible, 4.5:1 is what text should have) and both colors;"
    + " faded: a control drawn see-through though it isn't turned off; squeezed: a list meant to scroll given almost no height; covered: something solid over a control's middle, so it can't be seen or pressed;"
    + " faint-drawn: a thin shape or words a canvas drew in nearly the color under them, with the contrast and the color under;"
    + " hidden-drawn: a thin shape or words a canvas drew and then covered with a solid fill; both only when every shape of that kind and color is unseen),"
    + " then each region as \"#id x,y wxh\"."
    + " Then what each canvas on screen drew in a frame shortly before (a canvas's insides aren't elements): \"canvas #id x,y wxh, N s before: N shapes\","
    + " its shapes grouped as \"fill|line kind color ×count in x,y wxh, rows y 166-226 230-290\" (the box they cover together, window px, and the bands of height they're in, so a row with none shows as a gap;"
    + " kinds: rect, rounded rect, path, mesh (a waveform's fill), circle, line, image, text (words, in their color);"
    + " colors #rrggbb, #rrggbbaa when see-through), most first, then the words it wrote by row: \"words y 61 x 12-1400: 1 5 9 13\" (numbers as drawn; \"‹6›\" is a word of 6 letters"
    + " that may be someone's name, shown only with names; \"no words\": it wrote none). Compare what's drawn with what should be there: a row of bar numbers that isn't there, an outline in an odd color, a shape with no fill.";
}
