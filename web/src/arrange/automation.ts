// Automation lanes in the arrangement (automation.md), with Pro Tools'
// modes: Off and Read are shared (AUT-15); Touch and Latch are mine only and
// record what I move while playing; Write to Selection puts one value across
// a time selection. Volume and pan, on tracks and on Main, and any plug-in
// parameter (Leo 2026-11-28, Pro Tools' plug-in automation): target
// `fx:<slot key>:<parameter id>` (as DAWproject import writes them; a "/"
// or "%" in the id is written %2F, %25, since a lane ref ends at its "/"),
// values 0..1 as the plug-in's own, played by the plug-in host (Bridge
// Chain::setAutomation) live, in prints and in bounces.

import { autoClamp, autoValueAt, type AutoPt, type AutoTarget, type Model } from "./model";
import { dbToPos, fmtDb, fmtPan, posToDb } from "./values";

export const AUTO_H = 44;
/** My recording mode for a track's lanes (local, PUX 1.1). Off is the shared Read switch. */
export type AutoMode = "read" | "touch" | "latch";
export const TARGETS: AutoTarget[] = ["vol", "pan"];
/** A plug-in parameter's lane target. */
export const fxTarget = (slot: string, param: string) => `fx:${slot}:${param.replace(/%/g, "%25").replace(/\//g, "%2F")}`;
/** The slot and parameter of a plug-in lane, or null for Volume and Pan. */
export function parseFxTarget(t: string): { slot: string; param: string } | null {
  if (!t.startsWith("fx:")) return null;
  const at = t.indexOf(":", 3);
  if (at < 0) return null;
  return { slot: t.slice(3, at), param: t.slice(at + 1).replace(/%2F/g, "/").replace(/%25/g, "%") };
}
/** A plug-in lane's name, as the page knows it ("Pro-Q 3 Gain"): main.tsx sets it from the model and the plug-in host. */
export const fxNames: { name: (node: string | null, t: string) => string | null } = { name: () => null };
export const targetName = (t: string, node: string | null = null) =>
  t === "vol" ? "Volume" : t === "pan" ? "Pan" : fxNames.name(node, t) ?? (parseFxTarget(t)?.param ?? t);

/** Where a value sits in a lane: 0 at the bottom, 1 at the top (volume on the fader law, pan centre in the middle, plug-in values as they are). */
export const toFrac = (target: string, v: number) => (target === "vol" ? dbToPos(v) : target === "pan" ? (v + 1) / 2 : v);
export function fromFrac(target: string, f: number): number {
  f = Math.max(0, Math.min(1, f));
  return autoClamp(target, target === "vol" ? posToDb(f) : target === "pan" ? f * 2 - 1 : f);
}
export const fmtAuto = (target: string, v: number) => (target === "vol" ? fmtDb(v) : target === "pan" ? fmtPan(v) : `${Math.round(v * 100)}%`);

type FxAuto = Record<string, Record<string, [number, number][]>>;
/** fxAutomation's answers, every node's at once, kept while the lanes and the tempo map read the same. */
const fxAutoMade = new WeakMap<object, { map: object; nodes: Map<string, FxAuto> }>();
/**
 * The plug-in lanes a chain plays (Read, with points), for the plug-in host:
 * per slot, each parameter's points as [timeline frame, value]. Slots with
 * none are left out. Kept until a lane or the tempo changes (each Togeda
 * Bridge sync asks for every track's, a knob move included): don't change
 * what it returns.
 */
export function fxAutomation(model: Model, node: string): FxAuto {
  const key = model.autoLanesKey(), map = model.tempoMap();
  let made = fxAutoMade.get(key);
  if (!made || made.map !== map) {
    made = { map, nodes: new Map() };
    for (const l of model.autoLanes().values()) {
      if (!l.read || !l.pts.length) continue;
      const t = parseFxTarget(l.target);
      if (!t) continue;
      let out = made.nodes.get(l.node);
      if (!out) made.nodes.set(l.node, (out = {}));
      (out[t.slot] ??= {})[t.param] = l.pts.map((p) => [model.ticksToFrames(p.tick), Math.round(p.v * 1e5) / 1e5]);
    }
    fxAutoMade.set(key, made);
  }
  return made.nodes.get(node) ?? {};
}

/** A lane's points as the model has them (empty when it has none yet). */
export const lanePts = (model: Model, node: string, target: string): AutoPt[] => model.autoLane(node, target)?.pts ?? [];

/**
 * Replaces the points in [s, e] with `pts` (ticks inside the range), in one
 * commit. With `keep`, two edge points hold the line outside the range
 * where it was (AUT-52); `base` is the value of a lane with no points yet.
 */
export function replaceRange(model: Model, node: string, target: string, s: number, e: number,
  pts: { tick: number; v: number }[], keep: boolean, base: number): boolean {
  const old = lanePts(model, node, target);
  // Just outside the range, so a jump at an edge counts from its outer side.
  const outer = (t: number) => (old.length ? autoValueAt(old, target, t) : base);
  const put: { tick: number; v: number; sub: number }[] = [];
  const add = (tick: number, v: number) => {
    const prev = put.at(-1);
    put.push({ tick, v, sub: prev?.tick === tick ? Math.min(3, prev.sub + 1) : 0 });
  };
  if (keep) add(s, outer(s - 0.001));
  for (const p of pts) add(p.tick, p.v);
  if (keep) add(e, outer(e + 0.001));
  return model.editAuto(node, target, { remove: old.filter((p) => p.tick >= s && p.tick <= e).map((p) => p.id), put, range: [s, e] });
}

/** Thins recorded moves (AUT-53): keeps a point when the value moved enough and 10 ms have passed, and always the last. */
export function thin(target: string, pts: { tick: number; v: number }[], minTicks: number): { tick: number; v: number }[] {
  const tol = target === "vol" ? 0.1 : 0.005;
  const out: { tick: number; v: number }[] = [];
  for (const [i, p] of pts.entries()) {
    const last = out.at(-1);
    if (!last || (Math.abs(p.v - last.v) >= tol && p.tick - last.tick >= minTicks)) {
      // The last sample of a held value stays, so playback holds up to the move instead of ramping from the first one.
      const prev = pts[i - 1];
      if (last && prev && prev !== last && prev.tick > last.tick && Math.abs(prev.v - last.v) < tol && Math.abs(p.v - prev.v) >= tol) out.push(prev); // not on a slow ramp, where every sample would stay
      out.push(p);
    }
    else if (out.length > 1 && p.tick - out[out.length - 2].tick < minTicks) out[out.length - 1] = p;
  }
  const end = pts.at(-1);
  if (end && out.at(-1) !== end) out.push(end);
  return out;
}

type Pass = { node: string; target: AutoTarget; mode: AutoMode; base: number; t0: number; pts: { tick: number; v: number }[]; held: boolean };

/**
 * Touch and Latch recording (AUT-53). Values are stamped at the heard
 * playhead. Touch ends on release, Latch keeps writing the last value until
 * the transport stops; either way the line then returns to the old one over
 * 100 ms. A loop wrap ends the pass at the loop end and starts a new one.
 */
export class AutoRecorder {
  private passes = new Map<string, Pass>();
  constructor(private model: Model, private returnTicks: () => number, private minTicks: () => number) {}

  recording(node: string, target: string): boolean { return this.passes.has(`${node}/${target}`); }
  /** A value I set while playing, in Touch or Latch. */
  move(node: string, target: AutoTarget, mode: AutoMode, tick: number, v: number, base: number) {
    const key = `${node}/${target}`;
    let p = this.passes.get(key);
    if (p && tick < (p.pts.at(-1)?.tick ?? p.t0)) { this.finish(key, p.pts.at(-1)!.tick, false); p = undefined; } // loop wrap
    if (!p) this.passes.set(key, (p = { node, target, mode, base, t0: tick, pts: [], held: true }));
    p.held = true;
    p.pts.push({ tick, v });
  }
  /** Released: Touch writes now; Latch goes on with the last value. */
  release(node: string, target: string, tick: number) {
    const key = `${node}/${target}`, p = this.passes.get(key);
    if (!p) return;
    p.held = false;
    if (p.mode === "touch") this.finish(key, tick, true);
    else this.hold(p, tick); // a Stop right after the release ends the pass here, not at the last move
  }
  /** The value goes on to `tick` (a held control that isn't moving still writes, as in Pro Tools). */
  private hold(p: Pass, tick: number) {
    const last = p.pts.at(-1);
    if (last && tick > last.tick) p.pts.push({ tick, v: last.v });
  }
  /** Each frame while playing: held controls and latched passes write on; a pass that wrapped round the loop. */
  tick(tick: number) {
    for (const [key, p] of this.passes) {
      const last = p.pts.at(-1)?.tick ?? p.t0;
      if (tick < last) {
        const v = p.pts.at(-1)?.v ?? p.base;
        this.finish(key, last, false);
        if (p.mode === "latch" || p.held) this.passes.set(key, { ...p, t0: tick, pts: [{ tick, v }] });
      } else if (p.held || p.mode === "latch") {
        // Only moves wrote points while a control was held still, so a ride held from one
        // move to Stop ended at that move, unless a frame came between release and Stop
        // (scenarios LP-08 and MX-07, about half the runs).
        this.hold(p, tick);
      }
    }
  }
  /** The transport stopped: every pass ends where it got to. */
  stop() { for (const [key, p] of [...this.passes]) this.finish(key, p.pts.at(-1)?.tick ?? p.t0, true); }
  /** Esc or a lost pointer: drops what isn't written yet. */
  cancel() { this.passes.clear(); }

  private finish(key: string, end: number, ret: boolean) {
    const p = this.passes.get(key);
    this.passes.delete(key);
    if (!p || !p.pts.length) return;
    const pts = thin(p.target, p.pts.filter((q) => q.tick <= end), this.minTicks());
    if (!pts.length) return;
    const last = pts.at(-1)!;
    if (last.tick < end) pts.push({ tick: end, v: last.v });
    const e = ret ? end + this.returnTicks() : end;
    if (!replaceRange(this.model, p.node, p.target, p.t0, e, pts, true, p.base))
      console.warn("Too many automation points on this lane");
  }
}

/**
 * Hold (Bitwig's Toggle Hold, Leo 2026-10-31): a point keeps its value until
 * the next point, then the line jumps. Written with what lanes already have
 * for a jump: a second point at the next point's time (one `sub` before it),
 * so nothing new reaches the engine or other people's pages.
 */
function nextOf(pts: readonly AutoPt[], id: string): { i: number; p: AutoPt; q: AutoPt } | null {
  const i = pts.findIndex((x) => x.id === id);
  const q = i >= 0 ? pts[i + 1] : undefined;
  return q && q.tick > pts[i].tick ? { i, p: pts[i], q } : null;
}
/** Whether the point holds: the next point has its value and the line jumps right there. */
export function isHeld(pts: readonly AutoPt[], id: string): boolean {
  const n = nextOf(pts, id);
  return !!n && Math.abs(n.q.v - n.p.v) < 1e-6 && pts[n.i + 2]?.tick === n.q.tick;
}
/** A point can hold when a later point follows it. */
export const canHold = (pts: readonly AutoPt[], id: string) => !!nextOf(pts, id);
/** Turns Hold on for the points that don't hold and off for those that do (all off when all hold), in one commit. */
export function toggleHold(model: Model, node: string, target: string, ids: string[]): boolean {
  const pts = lanePts(model, node, target);
  const off = ids.every((id) => isHeld(pts, id));
  const remove: string[] = [], put: { id?: string; tick: number; v: number; sub: number }[] = [];
  for (const id of ids) {
    const n = nextOf(pts, id);
    if (!n) continue;
    if (off) {
      if (!isHeld(pts, id)) continue;
      remove.push(n.q.id);
      // the points after it at that time move back up a step
      for (const x of pts) if (x.tick === n.q.tick && x.sub > n.q.sub) put.push({ id: x.id, tick: x.tick, v: x.v, sub: x.sub - 1 });
      continue;
    }
    if (isHeld(pts, id) || n.q.sub >= 3) continue;
    // the points at the jump's time move one step later, so the new one comes first
    for (const x of pts) if (x.tick === n.q.tick && x.sub >= n.q.sub) put.push({ id: x.id, tick: x.tick, v: x.v, sub: Math.min(3, x.sub + 1) });
    put.push({ tick: n.q.tick, v: n.p.v, sub: n.q.sub });
  }
  return remove.length + put.length > 0 && model.editAuto(node, target, { remove, put });
}
