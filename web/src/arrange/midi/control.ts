// MIDI controllers in Togeda (Leo 2026-10-28, through Togeda Bridge): MIDI
// Map mode, the mappings, what a controller's message moves, and feedback
// back out to its LEDs, rings and motor faders.
//
// Mappings are the person's own (Leo: "my own"): those to things in this
// project are saved in the project under their user id (doc map "midi"), so
// they follow them to another computer and never move a collaborator's
// controller; those to things every project has (./targets.ts GLOBAL_KEYS)
// are saved with their account. A move is the same as their mouse: it syncs,
// and in Touch or Latch it writes automation.

import * as z from "zod/mini";
import { supabase, devUser } from "../../account";
import { decode, detectKnob, encode, relStep, sameSrc, srcText, type KnobMode, type Src } from "./decode";
import { target, type MidiHost, type Target } from "./targets";
import { QUIET } from "../undo";
import { appState } from "../../appState";

export type Takeover = "pickup" | "scale" | "none";
export type Mapping = {
  id: string; src: Src; target: string;
  /** The part of the target's travel the control covers, 0..1 each (min above max turns it backwards). */
  min: number; max: number;
  takeover: Takeover; knob: KnobMode;
};
export const TAKEOVERS: { id: Takeover; label: string }[] = [
  { id: "pickup", label: "Pickup" }, { id: "scale", label: "Scale" }, { id: "none", label: "None" },
];

const DOC_MAP = "midi";
const GLOBAL_STORE = "daw.midi";      // dev and signed-out: this browser
const COMMIT_MS = 400;                // a control still for this long has been let go
const QUIET_MS = 300;                 // no feedback to a control moved this recently: it would fight the hand
const TOL = 1.5 / 127;
const MAX_MAPPINGS = 512;

type Run = {
  picked: boolean; prev: number | null; lastSet: number | null;
  seen: number[];            // recent values, to tell an endless encoder (decode.ts detectKnob)
  msb: number | null;        // a 14-bit CC's top half, waiting for its bottom half
  timer: number; movedAt: number; down: boolean;
  settle: (() => void) | null;  // the commit the timer will make, to make now when the mapping goes
  sent: string;              // last feedback, so only changes go out
};

export class MidiControl {
  /** MIDI Map mode is on (the MIDI button, Alt+M). */
  mapping = false;
  /** The control clicked in Map mode, waiting for a controller to move: a target key. */
  learning: string | null = null;
  /** The last mapping a controller moved, for the panel. */
  lastHit: string | null = null;
  onChange: () => void = () => {};

  private project: Mapping[] = [];
  private globals: Mapping[] = [];
  private projectRaw = "";
  private unsub: (() => void) | null = null;
  private runs = new Map<string, Run>();
  private timer = 0;

  constructor(private h: MidiHost) {
    this.readProject();
    this.unsub = h.model.doc.subscribe(() => this.readProject());
    void this.loadGlobals();
    h.bridge.onMidi = (port, d, age) => this.message(port, d, age);
    h.bridge.onMidiChange = () => { this.resend(); this.onChange(); };
    // A click in this tab takes the controllers from another tab (Bridge sends input to one page).
    addEventListener("pointerdown", () => h.bridge.midiFocus(), { capture: true });
    addEventListener("focus", () => h.bridge.midiFocus());
    this.timer = window.setInterval(() => this.feedback(), 50);
  }

  dispose() { clearInterval(this.timer); this.unsub?.(); this.unsub = null; }

  /** Another project opened in this page (switchProject): its mappings and its document, not the last one's. The account's stay. */
  rebind() {
    this.unsub?.();
    for (const m of this.project) this.retire(m.id, false);
    this.project = [];
    this.projectRaw = "";
    this.learning = null;
    this.lastHit = null;
    this.unsub = this.h.model.doc.subscribe(() => this.readProject());
    this.readProject();
    this.onChange();
  }

  /** A mapping's run ends: its pending commit is made now (or dropped), so no timer writes later and no live value stays on. */
  private retire(id: string, settle = true) {
    const r = this.runs.get(id);
    if (!r) return;
    if (r.timer) { clearTimeout(r.timer); r.timer = 0; if (settle) r.settle?.(); }
    r.settle = null;
    this.runs.delete(id);
  }

  /** Every mapping, this project's first. */
  all(): Mapping[] { return [...this.project, ...this.globals]; }
  forTarget(key: string): Mapping | undefined { return this.all().find((m) => m.target === key); }
  /** What a mapping moves, or null when that's gone (a deleted track). */
  target(key: string): Target | null { return target(this.h, key); }
  label(m: Mapping): string { return this.target(m.target)?.label ?? "Gone from this project"; }
  srcText = srcText;

  setMapping(on: boolean) {
    this.mapping = on;
    this.learning = null;
    this.onChange();
  }
  learn(key: string | null) {
    if (key && !this.target(key)) return;
    if (key && !this.target(key)!.global && !this.h.canEdit()) return; // viewers map what's in every project only
    this.learning = key;
    this.onChange();
  }

  /** A mapping's settings, from the panel. */
  update(id: string, patch: Partial<Pick<Mapping, "min" | "max" | "takeover" | "knob">>) {
    const m = this.all().find((x) => x.id === id);
    if (!m) return;
    Object.assign(m, patch);
    this.retire(id);
    this.save(this.isGlobal(m));
  }
  remove(id: string) {
    const m = this.all().find((x) => x.id === id);
    if (!m) return;
    const g = this.isGlobal(m);
    if (g) this.globals = this.globals.filter((x) => x.id !== id);
    else this.project = this.project.filter((x) => x.id !== id);
    this.retire(id);
    this.save(g);
  }

  // ---------- Input ----------

  private message(port: string, d: number[], age = 0) {
    const msg = decode(d);
    if (!msg) return;
    // A 14-bit fader's bottom half: CC 32..63 after its top half.
    if (msg.kind === "cc" && msg.n >= 32 && msg.n < 64) {
      const hi = this.all().find((m) => m.src.hi && m.src.kind === "cc" && m.src.port === port && m.src.ch === msg.ch && m.src.n === msg.n - 32);
      if (hi) {
        // A control being mapped to something else isn't moved by it: both bytes go to learning first.
        const learning = this.mapping && this.learning !== null;
        const r = this.run(hi.id);
        if (!learning && r.msb !== null) this.apply(hi, ((r.msb << 7) | msg.v) / 16383, msg.on, msg.v);
        if (!learning) return;
      }
    }
    if (this.mapping && this.learning) {
      if (!msg.on && msg.kind === "note") return; // a note's release doesn't map
      const src: Src = { port, kind: msg.kind, ch: msg.ch, n: msg.n };
      // A 14-bit pair: CC n+32 right after CC n while learning.
      const just = this.forTarget(this.learning);
      if (msg.kind === "cc" && msg.n >= 32 && msg.n < 64 && just && just.src.kind === "cc" && just.src.port === port && just.src.ch === msg.ch && just.src.n === msg.n - 32) {
        if (!just.src.hi) {
          just.src.hi = true;
          // CC n+32 is this fader's now: a mapping of its own on it is replaced (the control that was just moved is the one that counts).
          const clash = (m: Mapping) => m !== just && clashes(m.src, just.src);
          const gone = this.all().filter(clash);
          this.project = this.project.filter((m) => !clash(m));
          this.globals = this.globals.filter((m) => !clash(m));
          for (const x of gone) this.retire(x.id);
          this.save(this.isGlobal(just));
          if (gone.some((x) => this.isGlobal(x) !== this.isGlobal(just))) this.save(!this.isGlobal(just));
        }
        return;
      }
      if (just && sameSrc(just.src, src)) return;
      this.add(this.learning, src);
      return;
    }
    let mapped = false;
    for (const m of this.all()) {
      if (!sameSrc(m.src, { port, kind: msg.kind, ch: msg.ch, n: msg.n })) continue;
      mapped = true;
      if (m.src.hi && msg.kind === "cc") { this.run(m.id).msb = msg.v; this.apply(m, (msg.v << 7) / 16383, msg.on, msg.v); continue; }
      this.apply(m, msg.kind === "pb" ? msg.v / 16383 : msg.v / 127, msg.on, msg.v);
    }
    // Played, not mapped: notes, controllers and pitch bend for recording and Capture (pick 1).
    if (!mapped && !this.mapping) this.onPlay(d, age);
  }
  /** A controller's note, control change, pressure or pitch bend that moves nothing mapped; ageMs since it came in. */
  onPlay: (data: number[], ageMs: number) => void = () => {};

  private add(key: string, src: Src) {
    const t = this.target(key);
    if (!t) return;
    const g = t.global;
    // One control moves one thing, and one thing has one control (as in Live).
    // A 14-bit fader owns both its bytes (CC n and n+32): mapping either one replaces it.
    const keep = (m: Mapping) => !clashes(m.src, src) && m.target !== key;
    const gone = this.all().filter((m) => !keep(m));
    for (const x of gone) this.retire(x.id);
    this.project = this.project.filter(keep);
    this.globals = this.globals.filter(keep);
    const m: Mapping = { id: Math.random().toString(36).slice(2, 10), src, target: key, min: 0, max: 1, takeover: "pickup", knob: "auto" };
    (g ? this.globals : this.project).push(m);
    if (this.all().length > MAX_MAPPINGS) (g ? this.globals : this.project).shift();
    this.lastHit = m.id;
    if (gone.some((x) => this.isGlobal(x) !== g)) this.save(!g);
    this.save(g);
  }

  private run(id: string): Run {
    let r = this.runs.get(id);
    if (!r) this.runs.set(id, r = { picked: false, prev: null, lastSet: null, seen: [], msb: null, timer: 0, movedAt: 0, down: false, settle: null, sent: "" });
    return r;
  }

  /** x: the control's position 0..1; raw: its 7-bit value (encoders count steps in it). */
  private apply(m: Mapping, x: number, on: boolean, raw: number) {
    const t = this.target(m.target);
    if (!t) return;
    const r = this.run(m.id);
    r.movedAt = performance.now();
    this.lastHit = m.id;
    if (t.kind !== "cont") {
      // A press: a note on, or a CC rising through 64 (a button's release sends 0).
      const was = r.down;
      // Pitch Bend has no release of its own: it's pressed in the upper quarter of its travel and released below it.
      if (m.src.kind === "pb") on = x > 0.75;
      r.down = on;
      if (on && !was && this.allowed(t)) t.set(1, true);
      this.onChange();
      return;
    }
    if (!this.allowed(t)) return;
    const lo = Math.min(m.min, m.max), hi = Math.max(m.min, m.max), span = m.max - m.min;
    const cur = t.get();
    if (m.src.kind === "note") {
      if (!on) return;
      return this.move(t, r, Math.abs(cur - m.max) < Math.abs(cur - m.min) ? m.min : m.max, true);
    }
    // Endless encoders: steps from where the target is.
    let mode = m.knob;
    if (mode === "auto" && m.src.kind === "cc" && !m.src.hi) {
      r.seen.push(raw);
      if (r.seen.length > 8) r.seen.shift();
      const found = detectKnob(r.seen);
      if (found && found !== "abs") { m.knob = mode = found; this.save(this.isGlobal(m)); }
    }
    if (mode !== "auto" && mode !== "abs" && m.src.kind === "cc") {
      const step = relStep(mode, raw) / 127;
      return this.move(t, r, Math.max(lo, Math.min(hi, cur + step * Math.sign(span || 1))), false);
    }
    const want = m.min + span * x;
    // Takeover: a knob that isn't where the target is doesn't make it jump.
    if (r.lastSet !== null && Math.abs(cur - r.lastSet) > TOL) r.picked = false; // moved elsewhere since
    if (!r.picked && m.takeover !== "none" && Math.abs(want - cur) > TOL * Math.max(0.05, Math.abs(span))) {
      const prevT = r.prev === null ? null : m.min + span * r.prev;
      r.prev = x;
      if (prevT === null) return;
      if ((prevT - cur) * (want - cur) > 0) {
        if (m.takeover === "pickup") return; // not crossed yet
        // Scale: move toward the knob, so both meet at the end of its travel.
        const room = want > prevT ? hi - prevT : prevT - lo;
        if (room <= 1e-6) return;
        const next = cur + (want - prevT) * ((want > prevT ? hi - cur : cur - lo) / room);
        return this.move(t, r, Math.max(lo, Math.min(hi, next)), false);
      }
    }
    r.picked = true;
    r.prev = x;
    this.move(t, r, Math.max(lo, Math.min(hi, want)), false);
  }

  private move(t: Target, r: Run, v: number, once: boolean) {
    r.lastSet = v;
    t.set(v, once);
    if (once) return;
    clearTimeout(r.timer);
    r.settle = () => { t.set(v, true); r.lastSet = t.get(); };
    r.timer = window.setTimeout(() => { r.timer = 0; const f = r.settle; r.settle = null; f?.(); }, COMMIT_MS);
  }

  private allowed(t: Target) { return t.global ? true : this.h.canEdit(); }

  // ---------- Feedback ----------

  /** Sends each mapped control its value when it changed (LEDs, rings, motor faders). */
  private feedback() {
    const b = this.h.bridge;
    if (b.state !== "ready" || !b.midiMine) return;
    const now = performance.now();
    const out = new Map<string, number[]>();
    for (const m of this.all()) {
      const port = this.outFor(m.src.port);
      if (!port || (m.knob !== "auto" && m.knob !== "abs")) continue; // an encoder's ring needs a surface (step 2)
      const r = this.run(m.id);
      if (now - r.movedAt < QUIET_MS) continue;
      const t = this.target(m.target);
      if (!t) continue;
      const span = m.max - m.min;
      const v = t.kind === "cont" ? (span ? (t.get() - m.min) / span : 0) : t.get();
      const msg = encode(m.src, v), sig = `${port}|${msg.join(",")}`;
      if (sig === r.sent) continue;
      r.sent = sig;
      (out.get(port) ?? out.set(port, []).get(port)!).push(...msg);
    }
    for (const [port, d] of out) b.midiOut(port, d);
  }

  /** Everything again: a port opened, or this tab took the controllers. */
  private resend() { for (const r of this.runs.values()) r.sent = ""; }

  /** The output that goes with an input: the same name, or one that contains it ("MIDIOUT2 (X-Touch)" on Windows). */
  private outFor(input: string): string | null {
    const outs = this.h.bridge.midiOuts.filter((o) => o.open);
    const base = input.replace(/ \d+$/, "").toLowerCase();
    return outs.find((o) => o.name === input)?.name
      ?? outs.find((o) => o.name.toLowerCase().includes(base) || base.includes(o.name.toLowerCase()))?.name ?? null;
  }

  // ---------- Saving ----------

  private isGlobal(m: Mapping) { return this.globals.includes(m); }

  private readProject() {
    const raw = (this.h.model.doc.getMap(DOC_MAP).get(this.h.model.user) as string | undefined) ?? "";
    if (raw === this.projectRaw) return;
    this.projectRaw = raw;
    const next = parse(raw);
    for (const m of this.project) if (!next.some((x) => x.id === m.id)) this.retire(m.id);
    this.project = next;
    this.onChange();
  }

  private async loadGlobals() {
    let raw = "";
    const sb = devUser() ? null : supabase();
    if (sb) {
      const { data } = await sb.auth.getUser();
      raw = (data.user?.user_metadata as { togedaMidi?: string } | undefined)?.togedaMidi ?? "";
    }
    if (!raw) try { raw = appState.getItem(GLOBAL_STORE) ?? ""; } catch { /* private window */ }
    // Mapped while this loaded: keep those too.
    this.globals = [...parse(raw).filter((g) => !this.globals.some((x) => sameSrc(x.src, g.src) || x.target === g.target)), ...this.globals];
    this.onChange();
  }

  private save(global: boolean) {
    this.onChange();
    if (global) {
      const raw = JSON.stringify(this.globals);
      try { appState.setItem(GLOBAL_STORE, raw); } catch { /* private window */ }
      const sb = devUser() ? null : supabase();
      if (sb) void sb.auth.updateUser({ data: { togedaMidi: raw } });
      return;
    }
    if (!this.h.canEdit()) return;
    const raw = JSON.stringify(this.project);
    this.projectRaw = raw;
    this.h.model.doc.commit(); // an edit still pending stays undoable
    this.h.model.doc.getMap(DOC_MAP).set(this.h.model.user, raw);
    this.h.model.doc.commit({ origin: QUIET.midiMap }); // not a step for Undo (../undo.ts)
  }
}

/** Two sources that can't both be mapped: the same control, or a 14-bit fader's other byte. */
function clashes(a: Src, b: Src): boolean {
  if (sameSrc(a, b)) return true;
  if (a.kind !== "cc" || b.kind !== "cc" || a.port !== b.port || a.ch !== b.ch) return false;
  return (!!a.hi && a.n + 32 === b.n) || (!!b.hi && b.n + 32 === a.n);
}

// Saved mappings come from the project (anyone with edit access can write
// to it) or the account, so each is checked; one that doesn't match is left out.
const unit = z.number().check(z.gte(0), z.lte(1));
const mapping = z.object({
  id: z.string().check(z.maxLength(40)),
  src: z.object({
    port: z.string().check(z.maxLength(300)), kind: z.enum(["cc", "note", "pb"]),
    ch: z.int().check(z.gte(0), z.lte(15)), n: z.int().check(z.gte(0), z.lte(127)), hi: z.optional(z.boolean()),
  }),
  target: z.string().check(z.maxLength(400)),
  min: unit, max: unit,
  takeover: z.enum(["pickup", "scale", "none"]),
  knob: z.enum(["auto", "abs", "rel2c", "relbin", "relsign"]),
});

function parse(raw: string): Mapping[] {
  let list: unknown;
  try { list = JSON.parse(raw); } catch { return []; }
  if (!Array.isArray(list)) return [];
  return list.slice(0, MAX_MAPPINGS).flatMap((m) => { const r = mapping.safeParse(m); return r.success ? [r.data] : []; });
}
