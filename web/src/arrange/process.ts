// Process Clip (Pro Tools' AudioSuite, Leo 2026-10-28, design
// https://claude.ai/artifact/GymfzmbrvWuqgLUPipBLhE): a plug-in rendered onto
// a clip's audio through Togeda Bridge, so everyone hears it without the
// plug-in or Bridge. Each Process adds a step on top of the one playing; the
// original is always kept. A step remembers its plug-in and settings, so
// Change renders it again and Remove takes it out, and the steps after it
// render again from the new audio. Clips cut or copied from one recording
// carry the same steps and are processed together (model.ts ClipProc).

import type { BridgeClient, RenderSlot } from "./bridge/client";
import { wav } from "./commit";
import { loadFxState, storeFxState } from "./fxstates";
import { SILENT } from "./ringout";
import { RATE, type Media } from "./media";
import { procAt, type Clip, type ClipProc, type Model, type ProcStep } from "./model";
import type { Undo } from "./undo";
import { BRIDGE, BRIDGE_START, CONNECT_BRIDGE } from "./bridge/name";
import { appMakesAudio, processInApp } from "./nativeExport";

/** Audio around the clip processed too, so it can still be trimmed and faded (Pro Tools' handles). */
export const HANDLE = 2 * RATE;
/** At the file's end the plug-in rings out over silence (at most this), cut where it falls silent. */
const TAIL = 10 * RATE;
/** Frames faded off the end of a tail, so its last sample doesn't click (2 ms). */
const END_FADE = 96;
/** Settings this small stay in the project when the bucket can't take them. */
const INLINE_STATE = 64 << 10;

export type ProcPlugin = ProcStep["p"];
/** What a step renders with: the plug-in and its settings (base64) and values. */
export type ProcSettings = { plugin: ProcPlugin; state: string | null; params: Record<string, number> };

export type ProcDeps = {
  model: Model; media: Media; bridge: BridgeClient; project: string;
  undo: Pick<Undo, "step">;
  signal?: AbortSignal;
  /** 0 to 1 over everything the call renders. */
  progress?(done: number): void;
};

const same = (a: Clip, b: Clip) => a.blob === b.blob && a.ch === b.ch && JSON.stringify(a.pv) === JSON.stringify(b.pv);
/** The clips that play the same audio with the same steps as `c`: split pieces and copies, `c` first. */
export function sharing(model: Model, c: Clip): Clip[] {
  return [c, ...model.clips().filter((x) => x.id !== c.id && same(x, c))];
}

/** The plug-ins rendered into the version playing, in order ("" for the original): the clip shows "Bass (Test Gain)". */
export function versionLabel(pv: ClipProc | null): string {
  return pv ? pv.steps.slice(0, pv.on).map((s) => s.p.name).join(", ") : "";
}

/** Why these clips can't be processed now, or null. */
export function processProblem(bridge: BridgeClient, clips: Clip[]): string | null {
  if (!clips.length) return "Select a clip to render.";
  if (clips.some((c) => !c.blob)) return "That clip has no audio yet.";
  if (bridge.state !== "ready") return `${CONNECT_BRIDGE} to render clips: it runs the plug-in.`;
  return null;
}

async function channels(d: ProcDeps, hash: string, ch: number | null | undefined): Promise<Float32Array[]> {
  await d.media.ensure(hash);
  const all = await d.media.pcm(hash);
  if (!all?.length) throw new Error("The clip's audio isn't loaded yet. Try again in a moment.");
  return ch != null ? [all[ch] ?? all[0]] : all.slice(0, 2);
}

/**
 * The audio through one plug-in, in as many channels as went in: the same
 * length, or with `tail` (the audio ends where the file does) longer by
 * where the plug-in's reverb or delay falls silent, faded off at the end.
 */
async function run(d: ProcDeps, input: Float32Array[], s: ProcSettings, share: [number, number], tail = false): Promise<Float32Array[]> {
  const len = input[0].length, frames = len + (tail ? TAIL : 0);
  const l = new Float32Array(frames), r = new Float32Array(frames);
  const slot: RenderSlot = { key: "p", plugin: s.plugin.id, state: s.state, params: s.params, by: "" };
  const take = (x: Float32Array, pos: number, n: number) => {
    if (pos + n <= len) return x.subarray(pos, pos + n);
    const o = new Float32Array(n); // past the file: silence
    if (pos < len) o.set(x.subarray(pos, len));
    return o;
  };
  await d.bridge.render("process", frames, {
    tail: 0, bpm: d.model.bpm(), sigNum: d.model.sig()[0], sigDen: d.model.sig()[1], signal: d.signal,
    chain: { name: s.plugin.name, slots: [slot] },
    read: (pos, n) => [take(input[0], pos, n), take(input[1] ?? input[0], pos, n)],
    write: (pos, a, b) => { l.set(a, pos); r.set(b, pos); },
    onProgress: (done) => d.progress?.(share[0] + (done / frames) * (share[1] - share[0])),
  });
  let n = frames;
  if (tail) {
    while (n > len && Math.abs(l[n - 1]) < SILENT && Math.abs(r[n - 1]) < SILENT) n--;
    const f = Math.min(END_FADE, n);
    for (let i = 0; i < f; i++) { const g = i / f; l[n - 1 - i] *= g; r[n - 1 - i] *= g; }
  }
  if (input.length === 2) return [l.slice(0, n), r.slice(0, n)];
  for (let i = 0; i < n; i++) l[i] = (l[i] + r[i]) / 2;
  return [l.slice(0, n)];
}

/** The original's length in frames. */
async function fileFrames(d: ProcDeps, hash: string): Promise<number> {
  await d.media.ensure(hash);
  return d.media.get(hash)?.frames ?? Infinity;
}

/**
 * Uploads a step's audio, time stamped where its first frame (`at` in the
 * original file) plays in the song (bwf.ts); resolves to its file's hash.
 */
async function save(d: ProcDeps, audio: Float32Array[], name: string, c: Clip, pv: ClipProc | null, at: number): Promise<Saved> {
  const stamp = Math.max(0, d.model.startSeconds() + (d.model.ticksToFrames(c.span.s) - (c.span.o + procAt(pv) - at)) / RATE);
  const info = await d.media.importFile(wav(audio, `${name.slice(0, 60)}.wav`, stamp));
  return { b: info.hash, stamp };
}
/** A rendered file and its time stamp, which apply() writes in the step (nothing waits unsaved across a render). */
type Saved = { b: string; stamp: number };

const inAppRender = (d: ProcDeps, s: ProcSettings) => appMakesAudio(d.bridge) && !s.plugin.id.startsWith("Hardware:");
/** A stretch of a file of the project: what a step renders from. */
type Src = { hash: string; ch: number | null; from: number; to: number };
/**
 * In the Togeda window (Leo 2026-11-30, rec 4): the app renders the step from the file in the project's folder
 * into its Audio Files (./nativeExport.ts processInApp), and it comes into Project Audio from there. Null: the
 * page renders it (not the window, outboard gear, the file not in the folder yet).
 */
async function runInApp(d: ProcDeps, src: Src, at: number, s: ProcSettings, share: [number, number], tail: boolean, name: string,
  c: Clip, pv: ClipProc | null): Promise<{ saved: Saved; n: number } | null> {
  if (!inAppRender(d, s)) return null;
  // As save(): stamped where its first frame (`at` in the original) plays in the song.
  const stamp = Math.max(0, d.model.startSeconds() + (d.model.ticksToFrames(c.span.s) - (c.span.o + procAt(pv) - at)) / RATE);
  const made = await processInApp(d.bridge, d.model, { ...src, tail, name: name.slice(0, 60), stampAt: stamp,
    chain: { name: s.plugin.name, slots: [{ key: "p", plugin: s.plugin.id, state: s.state, params: s.params, by: "" }] } },
    (p) => d.progress?.(share[0] + p * (share[1] - share[0])), d.signal);
  if (!made) return null;
  const info = await d.media.importFile(made.file);
  return { saved: { b: info.hash, stamp }, n: info.frames };
}

/** A step's settings for the project: by hash in the bucket, else inline when small. */
async function keep(d: ProcDeps, state: string | null): Promise<{ sh: string | null; st: string | null }> {
  if (!state) return { sh: null, st: null };
  try { return { sh: await storeFxState(d.project, state), st: null }; }
  catch {
    if (state.length <= INLINE_STATE) return { sh: null, st: state };
    // Neither the bucket nor the step itself can hold them: the step would be a render nobody can redo. It isn't made.
    throw new Error("The plug-in's settings couldn't be saved with this step. Check your connection and try again; the clip stays as it was.");
  }
}

/** A saved step's settings, to render it again. */
export async function stepSettings(project: string, s: ProcStep): Promise<ProcSettings> {
  const state = s.sh ? (await loadFxState(project, s.sh)) ?? s.st : s.st;
  return { plugin: s.p, state, params: s.v };
}

function missing(bridge: BridgeClient, steps: ProcStep[]): string | null {
  const gone = steps.find((s) => !bridge.installed(s.p.id));
  return gone ? `${gone.p.name} isn't among the plug-ins ${BRIDGE} lists, so the steps after it can't render again.` : null;
}

/** The original's frames the clips need, with handles. */
function region(clips: Clip[], origFrames: number, at: number): [number, number] {
  let lo = Infinity, hi = 0;
  for (const c of clips) { lo = Math.min(lo, c.span.o + at); hi = Math.max(hi, c.span.o + c.span.n + at); }
  return [Math.max(0, lo - HANDLE), Math.min(origFrames, hi + HANDLE)];
}

/** Writes the clips' new steps and which plays, moving them onto that file, and the new files' stamps. One undo step. */
function apply(d: Pick<ProcDeps, "model" | "undo">, name: string, clips: Clip[], before: ClipProc | null, pv: ClipProc, saved: Saved[] = []) {
  const blob = pv.on === 0 ? pv.ob : pv.steps[pv.on - 1].b;
  const shift = procAt(before) - procAt(pv);
  d.undo.step(name, () => {
    for (const x of saved) d.model.setFileStamp(x.b, x.stamp, false);
    d.model.setClipAudio(clips.map((c) => c.id), blob, shift, pv, pv.on > 0 ? null : pv.ch ?? null);
  });
}

/**
 * Renders the clips' audio (as it plays now, with handles) through the
 * plug-in and plays the result: a new step on top of the one playing. Steps
 * after the one playing are dropped (undo brings them back).
 */
export async function processClips(d: ProcDeps, clips: Clip[], s: ProcSettings, by: string): Promise<void> {
  const problem = processProblem(d.bridge, clips);
  if (problem) throw new Error(problem);
  const c = clips[0], pv = c.pv;
  const ob = pv?.ob ?? c.blob!, ch = pv ? pv.ch ?? null : c.ch;
  if (inAppRender(d, s)) {
    const top = pv && pv.on > 0 ? pv.steps[pv.on - 1] : null, end = await fileFrames(d, ob);
    const [lo, hi] = top ? [0, top.n] : region(clips, end, 0);
    const src: Src = { hash: top ? top.b : ob, ch: top ? null : ch, from: lo, to: hi };
    const at = top ? top.at : lo;
    const kept = await keep(d, s.state);
    const made = await runInApp(d, src, at, s, [0, 0.9], at + (hi - lo) >= end, `${c.name} ${s.plugin.name}`, c, pv ?? null);
    if (made) {
      d.progress?.(1);
      const step: ProcStep = { b: made.saved.b, at, n: made.n, p: s.plugin, ...kept, v: s.params, by, t: Date.now() };
      const steps = [...(pv ? pv.steps.slice(0, pv.on) : []), step];
      apply(d, "Render with Plug-in", clips, pv, { ob, ch, on: steps.length, steps }, [made.saved]);
      return;
    }
  }
  let input: Float32Array[], at: number;
  if (!pv || pv.on === 0) {
    const orig = await channels(d, ob, ch);
    const [lo, hi] = region(clips, orig[0].length, 0);
    at = lo;
    input = orig.map((x) => x.subarray(lo, hi));
  } else {
    const top = pv.steps[pv.on - 1];
    input = await channels(d, top.b, null);
    at = top.at;
  }
  const out = await run(d, input, s, [0, 0.9], at + input[0].length >= await fileFrames(d, ob));
  const kept = await keep(d, s.state); // before the render is saved: a refusal leaves no file behind
  const saved = await save(d, out, `${c.name} ${s.plugin.name}`, c, pv ?? null, at);
  d.progress?.(1);
  const step: ProcStep = { b: saved.b, at, n: out[0].length, p: s.plugin, ...kept, v: s.params, by, t: Date.now() };
  const steps = [...(pv ? pv.steps.slice(0, pv.on) : []), step];
  apply(d, "Render with Plug-in", clips, pv, { ob, ch, on: steps.length, steps }, [saved]);
}

/**
 * The clip's own audio as it goes into a new step (`k` null: on top of the
 * version playing) or into step `k` when it is changed, at most `max` frames:
 * what Preview plays through the plug-in.
 */
export async function previewInput(d: ProcDeps, c: Clip, k: number | null, max = 30 * RATE,
  part: { o: number; n: number } = { o: 0, n: c.span.n }): Promise<Float32Array[]> {
  const pv = c.pv, under = k === null ? pv?.on ?? 0 : k - 1;
  const file = !pv || under === 0 ? { b: pv?.ob ?? c.blob!, at: 0, ch: pv ? pv.ch ?? null : c.ch }
    : { b: pv.steps[under - 1].b, at: pv.steps[under - 1].at, ch: null };
  const all = await channels(d, file.b, file.ch);
  // `part`: frames from the clip's start (a time selection inside it), else the whole clip.
  const from = Math.max(0, Math.min(all[0].length, c.span.o + part.o + procAt(pv) - file.at));
  return all.map((x) => x.subarray(from, Math.min(x.length, from + Math.min(part.n, max))));
}
/** That audio through the plug-in. */
export const previewRender = (d: ProcDeps, input: Float32Array[], s: ProcSettings) => run(d, input, s, [0, 1]);

/** Plays version `on` (0: the original). Throws when a clip reaches past what that version covers. */
export function playVersion(d: Pick<ProcDeps, "model" | "media" | "undo">, clips: Clip[], on: number) {
  const pv = clips[0].pv;
  if (!pv || on < 0 || on > pv.steps.length || on === pv.on) return;
  const next = { ...pv, on };
  const shift = procAt(pv) - procAt(next);
  const len = on === 0 ? d.media.get(pv.ob)?.frames ?? Infinity : pv.steps[on - 1].n;
  const out = clips.find((c) => c.span.o + shift < 0 || c.span.o + shift + c.span.n > len);
  if (out) throw new Error(`${out.name} now reaches past what step ${on} covers. Use Edit Settings on version 1 to render the versions for its new length.`);
  apply(d, "Play Version", clips, pv, next);
}

/**
 * Renders steps again from step `from` (1-based) on: with `first` as that
 * step's settings when given (Change), else each with its own. `drop` takes
 * step `from` out instead (Remove). Step 1 is cut again to the clips' length
 * now, with handles.
 */
async function rerender(d: ProcDeps, clips: Clip[], from: number, first: ProcSettings | null, drop: boolean, by: string): Promise<void> {
  const pv = clips[0].pv;
  if (!pv || from < 1 || from > pv.steps.length) return;
  if (d.bridge.state !== "ready" && !(drop && from === pv.steps.length)) throw new Error(`${CONNECT_BRIDGE}: it renders the versions again.`);
  const later = pv.steps.slice(drop ? from : from - 1);
  const todo = first && !drop ? later.slice(1) : later;
  const problem = missing(d.bridge, todo);
  if (problem) throw new Error(problem);
  const kept = pv.steps.slice(0, from - 1);
  const jobs: { s: ProcSettings; by: string; t: number }[] = [];
  if (first && !drop) jobs.push({ s: first, by, t: Date.now() });
  for (const s of todo) jobs.push({ s: await stepSettings(d.project, s), by: s.by, t: s.t });
  let steps = [...kept];
  const saved: Saved[] = [];
  const done = () => {
    d.progress?.(1);
    // The same version keeps playing: one step fewer above a removed one.
    const on = Math.min(drop && pv.on >= from ? pv.on - 1 : pv.on, steps.length);
    if (!steps.length) { removeLater(d, clips, true); return; }
    apply(d, drop ? "Remove Plug-in Step" : "Change Plug-in Settings", clips, pv, { ...pv, on, steps }, saved);
  };
  // In the Togeda window the app renders each step from the one before, file to file (runInApp).
  if (jobs.length && jobs.every((j) => inAppRender(d, j.s))) {
    const end = await fileFrames(d, pv.ob);
    const prev = kept[kept.length - 1];
    const [lo, hi] = from === 1 ? region(clips, end, procAt(pv)) : [0, prev.n];
    let src: Src = from === 1 ? { hash: pv.ob, ch: pv.ch ?? null, from: lo, to: hi } : { hash: prev.b, ch: null, from: 0, to: prev.n };
    const at = from === 1 ? lo : prev.at;
    for (const [i, j] of jobs.entries()) {
      const keptState = await keep(d, j.s.state);
      const made = await runInApp(d, src, at, j.s, [i / jobs.length, (i + 0.9) / jobs.length], at + (src.to - src.from) >= end,
        `${clips[0].name} ${j.s.plugin.name}`, clips[0], pv);
      if (!made) {
        if (i > 0) throw new Error(`${BRIDGE_START} lost a version it had just made. Try again.`);
        break; // the page renders them all
      }
      saved.push(made.saved);
      steps.push({ b: made.saved.b, at, n: made.n, p: j.s.plugin, ...keptState, v: j.s.params, by: j.by, t: j.t });
      src = { hash: made.saved.b, ch: null, from: 0, to: made.n };
    }
    if (saved.length === jobs.length) return done();
    steps = [...kept];
  }
  let input: Float32Array[] = [], at = 0;
  if (!jobs.length) { /* the last step removed: nothing to render */ }
  else if (from === 1) {
    const orig = await channels(d, pv.ob, pv.ch);
    const [lo, hi] = region(clips, orig[0].length, procAt(pv));
    at = lo;
    input = orig.map((x) => x.subarray(lo, hi));
  } else {
    const prev = kept[kept.length - 1];
    input = await channels(d, prev.b, null);
    at = prev.at;
  }
  const end = jobs.length ? await fileFrames(d, pv.ob) : Infinity;
  for (const [i, j] of jobs.entries()) {
    input = await run(d, input, j.s, [i / jobs.length, ((i + 0.9) / jobs.length)], at + input[0].length >= end);
    const kept = await keep(d, j.s.state); // before the render is saved: a refusal leaves no file behind
    const x = await save(d, input, `${clips[0].name} ${j.s.plugin.name}`, clips[0], pv, at);
    saved.push(x);
    steps.push({ b: x.b, at, n: input[0].length, p: j.s.plugin, ...kept, v: j.s.params, by: j.by, t: j.t });
  }
  done();
}

/** Change: step `k` with new settings, and the steps after it again. */
export const changeStep = (d: ProcDeps, clips: Clip[], k: number, s: ProcSettings, by: string) => rerender(d, clips, k, s, false, by);
/** Remove: step `k` out, and the steps after it again without it. */
export const removeStep = (d: ProcDeps, clips: Clip[], k: number, by: string) => rerender(d, clips, k, null, true, by);

/** Drops the steps above the one playing (their files stay in Project Audio). */
export function removeLater(d: Pick<ProcDeps, "model" | "undo">, clips: Clip[], all = false) {
  const pv = clips[0].pv;
  if (!pv || (!all && pv.on >= pv.steps.length)) return;
  // none left: a plain clip on its original again
  const next = pv.on === 0 || all ? null : { ...pv, steps: pv.steps.slice(0, pv.on) };
  d.undo.step("Remove Later Versions", () => d.model.setClipAudio(clips.map((c) => c.id), next ? clips[0].blob! : pv.ob, next ? 0 : procAt(pv), next,
    next && next.on > 0 ? null : pv.ch ?? null));
}
