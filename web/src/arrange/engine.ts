// Model bridge to the Native engine (ENG-110): builds a playback snapshot from the Loro doc plus local state
// (solo, take audition) and hands it to the app's engine (./native.ts), which plays it. Transport and loop are
// local commands (ENG-117). No audio in JS and no WebAssembly engine (Leo 2026-11-30).

import { ccEvents } from "./ccLanes";
import { roll } from "./midiTools";
import { DEFAULT_FADE_FRAMES, instrumentOf, isWarped, Model, playedIn, type Note, sendKey, shapeCode, type AutoTarget, type Clip, type Fades, type Track } from "./model";
import { dbToPos } from "./values";
import { Media } from "./media";
import { Warps, type RenderSpec } from "./warp";
import { SnapshotWriter } from "./snapshot";
import type { NativeOut } from "./native";
import { uncut, type Piece } from "./launcher";

const PRUNE_AFTER_MS = 30_000; // unused audio is freed after this

export const dbToGain = (db: number) => (db <= -60 ? 0 : Math.pow(10, db / 20));

export type LocalPlayState = {
  solo: Set<string>;                              // local (PUX-121)
  audition: { track: string; lane: string } | null; // one take heard throughout
  /** Launched Session clips (./launcher.ts): their pieces, and the arrangement frames they take over per track. */
  launch?: { pieces: Piece[]; cuts: Map<string, { from: number; to: number }> };
  /** Exports with a tail (./export.ts): clips stop at this timeline frame, so only plug-ins ring on past it. */
  until?: number;
  /** Before / After on an agent's edit (ui/Collab.tsx): these clips play these notes instead, not saved. */
  notesOver?: Map<string, Note[]> | null;
  /** Tracks an agent added and is still building (../agentHold.ts): they play muted for this person until it's done. */
  held?: Set<string>;
};

/** What prepareExport hands the export passes: the snapshot is written, and the app makes every print from it (../nativeExport.ts). */
export type ExportSnapshot = { length: number };

export class Engine {
  /** The engine can take the song (set once the page has started). */
  ready = true;
  /** Native (./native.ts): the song plays in the app's engine; this class writes the snapshots. */
  private native: NativeOut | null = null;
  private lastSong: Uint8Array | null = null;
  private sentSong: Uint8Array | null = null;
  private loopNow: [boolean, number, number] = [false, 0, 0];
  /** Native on (an adapter) or off (null): the transport stops either way. */
  setNative(n: NativeOut | null) {
    if (this.playing()) this.stop();
    this.native?.stop();
    this.native = n;
    this.sentSong = null;
    if (n) {
      n.loop(...this.loopNow);
      n.mono(this.monoOn);
      this.sendSong();
    }
  }
  get nativeOn(): boolean { return !!this.native; }
  /** The last snapshot and which engine source is which file, to the app's engine (when it changed). */
  private sendSong() {
    const b = this.lastSong;
    if (!this.native || !b) return;
    if (this.sentSong && this.sentSong.length === b.length && this.sentSong.every((x, i) => x === b[i])) return;
    this.sentSong = b;
    const keys = [...this.sources.keys()];
    const renders = this.lastMedia ? keys.filter((k) => k.startsWith("warp:")).flatMap((k) => this.warps.renderSpec(this.lastMedia!, k) ?? []) : [];
    const named = (h: string) => this.lastMedia?.nativeHash(h) ?? h;
    this.native.song(b, [...this.sources].map(([hash, v]): [number, string] => [v.id, named(hash)]), renders);
  }
  private trackIndex = new Map<string, number>();
  private returnIndex = new Map<string, number>();
  started = false;
  /** Which roll of the notes' chance and velocity range plays (pick 27); main.tsx play() rolls again. */
  noteSeed = 1;
  reroll() { this.noteSeed = (this.noteSeed * 1664525 + 1013904223) >>> 0; }

  /** Sources are numbered here: only a number, which the app's engine maps to the file (sendSong). */
  private nextSource = 0;

  // Sources by hash: the number and version of the newest copy media has.
  private sources = new Map<string, { version: number; id: number }>();

  /** Warped clips' renders at the project tempo (./warp.ts). */
  readonly warps = new Warps();
  /** Forgets a source nothing plays any more (a stale warp render). */
  private release(key: string) {
    this.sources.delete(key);
  }

  // Audio nothing needs, by hash: since when (N6).
  private unusedSince = new Map<string, number>();
  /**
   * Frees media's copy of files no clip, Session slot or preview uses any more (deleted clips, a deleted track; N6).
   * Waveforms stay. Waits PRUNE_AFTER_MS so undo right after a delete doesn't reload. True when it freed something.
   */
  prune(media: Media, needed: Set<string>, now = performance.now()): boolean {
    let freed = false;
    for (const hash of media.files()) {
      if (needed.has(hash)) { this.unusedSince.delete(hash); continue; }
      const since = this.unusedSince.get(hash) ?? now;
      this.unusedSince.set(hash, since);
      if (now - since < PRUNE_AFTER_MS) continue;
      this.unusedSince.delete(hash);
      this.release(hash);
      media.drop(hash);
      freed = true;
    }
    return freed;
  }

  private source(media: Media, key: string | null): number {
    if (!key) return -1;
    const known = this.sources.get(key);
    if (key.startsWith("warp:")) {
      if (known) return known.id;
      const id = this.nextSource++;
      this.sources.set(key, { version: 1, id });
      return id;
    }
    const m = media.get(key);
    if (!m || !(m.frames > 0)) return -1;
    if (known?.version === m.version) return known.id;
    const id = known?.id ?? this.nextSource++;
    this.sources.set(key, { version: m.version, id });
    return id;
  }

  /**
   * Publishes the whole project. Cheap at MVP sizes; called once per frame at most.
   * linkOf: the bridge link a track plays through (./bridge/client.ts), or -1.
   */
  sync(model: Model, media: Media, local: LocalPlayState,
    liveVol: Map<string, number> = new Map(), livePan: Map<string, number> = new Map(),
    linkOf: (trackId: string) => number = () => -1) {
    const w = model.reading(() => this.fill(model, media, local, (t) => dbToGain(liveVol.get(t.id) ?? t.volumeDb), livePan, linkOf, liveVol));
    w.master(dbToGain(liveVol.get("master") ?? model.master().volumeDb));
    const masterId = model.masterId();
    w.masterLink(masterId ? linkOf(masterId) : -1);
    // Plug-ins hear the tempo and signature where the playhead is (the tempo map changes them along the song).
    this.tempoHere(model, model.framesToTicks(this.position()));
    this.publish(w);
  }
  /**
   * A fader (dB), pan or send (dB) being dragged, heard from the next audio
   * block without publishing the whole project again: Ardour keeps control
   * values apart from the graph, and a drag used to rebuild every clip each
   * frame. The next sync carries the value itself. False when it needs a
   * sync instead (a track the engine doesn't have yet).
   */
  live(id: string, what: "vol" | "pan" | { ret: string }, v: number): boolean {
    const set = (i: number, w: number, x: number) => this.native?.live(i, w, x);
    if (id === "master") {
      if (what !== "vol") return false;
      set(-1, 0, dbToGain(v));
      return true;
    }
    const i = this.trackIndex.get(id);
    if (i === undefined) return false;
    if (what === "vol") set(i, 0, dbToGain(v));
    else if (what === "pan") set(i, 1, v);
    else {
      const r = this.returnIndex.get(what.ret);
      if (r === undefined) return false;
      set(i, 2 + r, dbToGain(v));
    }
    return true;
  }
  /** Plug-ins hear the tempo and signature at tick `at` (the app's host tempo). */
  tempoHere(model: Model, at: number) {
    const [num, den] = model.sigAt(at);
    this.native?.tempo(model.bpmAt(at), num, den);
  }

  /**
   * Builds the export snapshot: shared state only (saved faders without the
   * master, shared mute, no local solo or audition, PUX-152) for the app's export (../nativeExport.ts).
   */
  prepareExport(model: Model, media: Media, until?: number): ExportSnapshot {
    const w = model.reading(() => this.fill(model, media, { solo: new Set(), audition: null, until }, (t) => dbToGain(t.volumeDb), new Map()));
    this.exportIndex = new Map(this.trackIndex);
    // The snapshot's bytes, which source is which file, warped renders.
    const keys = [...this.sources.keys()];
    this.exportSnap = {
      snap: w.bytes().slice(),
      sources: [...this.sources].map(([hash, v]): [number, string] => [v.id, media.nativeHash(hash)]),
      renders: keys.filter((k) => k.startsWith("warp:")).flatMap((k) => this.warps.renderSpec(media, k) ?? []),
    };
    return { length: model.ticksToFrames(model.songEndTick()) };
  }
  /** The last prepareExport's snapshot as the app's export takes it (bridge exportRun). */
  exportSnap: { snap: Uint8Array; sources: [number, string][]; renders: RenderSpec[] } | null = null;
  trackIndexOf(trackId: string): number | undefined { return this.trackIndex.get(trackId); }
  /** Where a track is in the export snapshot: playback rebuilds trackIndex while a long export or commit runs. */
  private exportIndex = new Map<string, number>();
  exportIndexOf(trackId: string): number | undefined { return this.exportIndex.get(trackId); }

  // Audio tracks, then the return tracks (ENG-24: A to D), each with the
  // tracks' sends to them and Audio To. Gains here leave out the master volume.
  /** Where each track's sound goes (its Output, its sends' returns, Main), from the last pass. */
  private into = new Map<string, string[]>();
  /** The tracks a change on these tracks is heard through: themselves and every one they play or send into, down to
   *  Main (a fader into a plug-in on a return or Main is heard through that plug-in; live edits 2). */
  downstream(tracks: Iterable<string>): Set<string> {
    const out = new Set<string>(), todo = [...tracks];
    for (let t = todo.pop(); t !== undefined; t = todo.pop()) {
      if (out.has(t)) continue;
      out.add(t);
      todo.push(...(this.into.get(t) ?? []));
    }
    return out;
  }
  /** The media store the last pass read, for render recipes (sendSong). */
  private lastMedia: Media | null = null;
  private fill(model: Model, media: Media, local: LocalPlayState,
    gain: (t: Track) => number, livePan: Map<string, number>, linkOf: (trackId: string) => number = () => -1,
    liveVol: Map<string, number> = new Map()): SnapshotWriter {
    const sw = this.writer;
    const tracks = model.tracks();
    const returns = model.returns();
    const clips = model.clips();
    this.trackIndex = new Map([...tracks, ...returns].map((t, i) => [t.id, i]));
    this.returnIndex = new Map(returns.map((r, i) => [r.id, i]));
    sw.begin(tracks.length + returns.length, clips.length);
    // A VCA mutes, solos and turns its tracks (Pro Tools' VCA Master); it plays nothing itself.
    const byId = new Map(tracks.map((t) => [t.id, t]));
    const vcaOf = (t: Track) => { const v = t.vcaOf ? byId.get(t.vcaOf) : undefined; return v?.vca ? v : undefined; };
    // Solo Safe: while a track (or a return) is soloed, a safe one of the same kind plays as if soloed too.
    const soloT = tracks.some((t) => !t.off && local.solo.has(t.id)), soloR = returns.some((t) => !t.off && local.solo.has(t.id));
    [...tracks, ...returns].forEach((t, i) => {
      const v = vcaOf(t);
      // An inactive track (Make Inactive) plays nothing and can't solo.
      sw.track(i, t.vca ? 0 : gain(t), livePan.get(t.id) ?? t.pan, !!(t.mute || t.off || v?.mute || local.held?.has(t.id)),
        !t.off && (local.solo.has(t.id) || (!!v && !v.off && local.solo.has(v.id)) || (!!t.safe && (t.kind === "return" ? soloR : soloT))), linkOf(t.id));
      if (v) sw.vca(i, gain(v));
    });
    returns.forEach((r, ri) => {
      sw.ret(tracks.length + ri, ri);
      tracks.forEach((t, i) => {
        const s = t.sends[r.id];
        if (s) sw.send(i, ri, dbToGain(liveVol.get(sendKey(t.id, r.id)) ?? s[0]), !!s[1]);
      });
    });
    // Automation (AUT-30): lanes in Read with points, unless I'm holding that
    // control (an override or a touch I hear live, AUT-54).
    const auto = (i: number, kind: number, node: string, target: AutoTarget, held: boolean) => {
      const l = held ? undefined : model.autoPlays(node, target);
      if (!l?.pts.length) return;
      sw.auto(i, kind, l.pts.length, (k) => [model.ticksToFrames(l.pts[k].tick), target === "vol" ? dbToPos(l.pts[k].v) : l.pts[k].v]);
    };
    [...tracks, ...returns].forEach((t, i) => {
      auto(i, 0, t.id, "vol", liveVol.has(t.id));
      auto(i, 1, t.id, "pan", livePan.has(t.id));
      const v = vcaOf(t);
      if (v) auto(i, 2, v.id, "vol", liveVol.has(v.id));
    });
    const mainId = model.masterId();
    if (mainId) auto(-1, 0, mainId, "vol", liveVol.has("master"));
    const into = new Map<string, string[]>();
    returns.forEach((r) => tracks.forEach((t) => { if (t.sends[r.id]) (into.get(t.id) ?? into.set(t.id, []).get(t.id)!).push(r.id); }));
    for (const [id, r] of model.routes(tracks, returns)) {
      const i = this.trackIndex.get(id), to = r.to === null ? undefined : this.trackIndex.get(r.to);
      if (i !== undefined && to !== undefined) sw.out(i, to);
      if (mainId || r.to !== null) (into.get(id) ?? into.set(id, []).get(id)!).push(r.to ?? mainId!);
    }
    this.into = into;

    // Spans, fades and offsets are in the clip's source frames. A warped clip
    // plays its render at the project tempo (./warp.ts), which says where in
    // it each source frame is heard (`at`); anything else plays its source.
    this.warps.begin();
    this.lastMedia = media;
    const same = (f: number) => f;
    // The 4 ms declick (PUX-69) goes only on edges that cut into the audio,
    // so a kick on the file's first sample plays and exports untouched.
    const declick = (key: string | null, offset: number, length: number): [number, number] => {
      const frames = key ? media.get(key)?.frames ?? Infinity : Infinity;
      return [offset > 0 ? DEFAULT_FADE_FRAMES : 0, offset + length < frames ? DEFAULT_FADE_FRAMES : 0];
    };
    const cuts = local.launch?.cuts;
    const envs = new Map<string, number>();
    // Clips are gathered first, so a crossfade can reach into both of its clips.
    type Part = { ti: number; a: number; len: number; src: number; fo: number; c: Clip; f: Fades; d: [number, number];
      x: number; env: (() => number) | null;
      head: boolean; tail: boolean; pre: number; after: number };
    const pieces: Part[] = [];
    // A MIDI clip's notes between ticks s and e, each as the engine's test tone (stage 1).
    const rate = model.rate(), fpt = model.midiFramesPerTick();
    const midiNotes = (ti: number, c: Clip, s: number, e: number) => {
      const tr = model.track(c.span.t), inst = !!tr && !!instrumentOf(tr);
      const quiet = inst ? model.quietPads(c.span.t) : null; // a kit's muted pads, or the ones a solo leaves out
      const o = c.span.o / fpt, a = o + (s - c.span.s), b = Math.min(o + c.span.n / fpt, o + (e - c.span.s));
      for (const n of playedIn(c, a, b)) {
        // Chance and velocity range (pick 27): rolled again on each play (Engine.reroll), the same within one.
        if (n.off || (n.c !== undefined && roll(this.noteSeed, n.id, n.t) >= n.c)) continue; // deactivated (pick 40), or not this time
        if (quiet?.(n.p)) continue;
        const v = n.r ? Math.max(1, n.v - Math.round(roll(this.noteSeed ^ 0x5bd1e995, n.id, n.t) * n.r)) : n.v;
        const t0 = c.span.s + Math.max(n.t, a) - o, t1 = c.span.s + Math.min(n.t + n.d, b) - o;
        const f0 = model.ticksToFrames(t0), f1 = model.ticksToFrames(t1);
        // With an instrument first on the track, its chain plays the note (note on/off); else the test tone.
        if (f1 > f0) sw.note(ti, f0, f1 - f0, 440 * Math.pow(2, (n.p - 69) / 12) / rate, 0.3 * (v / 127), n.p, v, inst);
      }
      // Controller lanes (pick 2, ccLanes.ts): only an instrument hears them, at most one change a lane every 2 ms.
      if (inst && c.cc) for (const x of ccEvents(c, a, b, (0.002 * rate) / fpt)) sw.ctrl(ti, model.ticksToFrames(c.span.s + x.t - o), x.st, x.d1, x.d2);
    };
    const push = (ti: number, c: (typeof clips)[number], s: number, e: number) => {
      if (c.mute) return; // Clip Mute: on the timeline, not heard or exported
      if (c.notes) { // a MIDI clip: its notes (an instrument's, else the test tone)
        const played = local.notesOver?.has(c.id) ? { ...c, notes: local.notesOver.get(c.id)! } : c;
        const cut = cuts?.get(c.span.t);
        if (!cut) { midiNotes(ti, played, s, e); return; }
        // Bars a launched Session clip takes over are left out, as on audio.
        const f0 = model.ticksToFrames(s), f1 = model.ticksToFrames(e);
        for (const [a, b] of uncut(f0, f1 - f0, cut)) midiNotes(ti, played, a === f0 ? s : model.framesToTicks(a), b === f1 ? e : model.framesToTicks(b));
        return;
      }
      // A Time clip's start to the frame (model.ts Clip.tf).
      const start = s === c.span.s ? model.clipFrame(c) : model.ticksToFrames(s);
      const bpm = isWarped(c) ? model.warpTempo(c, media.get(c.blob!)?.frames ?? c.span.o + c.span.n) : 0;
      const w = isWarped(c) ? this.warps.play(media, c, bpm) : null;
      const key = w?.key ?? c.blob, played = w?.at ?? same;
      // While a warped clip's new render is made, the app's engine streams it itself (no page-side live warp).
      const at = played;
      const o = c.span.o, so = o + model.ticksToSrc(c, s - c.span.s);
      const r0 = Math.round(at(so)), f0 = Math.round(played(so));
      // To the clip's end: all of its audio (a Time clip's frame isn't its tick's); a piece of it: to the tick it ends on.
      const toEnd = e >= c.span.s + model.lengthTicks(c);
      const length = Math.min(Math.round(at(o + c.span.n)) - r0, toEnd ? Infinity : model.ticksToFrames(e) - start);
      if (length <= 0) return;
      // Saved fades, measured where they sit in the render.
      const fin = c.fades ? Math.round(at(o + c.fades[0]) - at(o)) : 0;
      const fout = c.fades ? Math.round(at(o + c.span.n) - at(o + c.span.n - c.fades[1])) : 0;
      // The clip's gain line at the timeline frames its points are heard on,
      // made once and shared by the clip's pieces.
      // Pieces of one clip split apart share it (same points, same sound at the same
      // place), so the player sees them as seamless and puts no declick at the cut.
      const envKey = `${key}|${Math.round(start - at(so))}|${JSON.stringify(c.gp)}`;
      const env = () => {
        let i = envs.get(envKey);
        if (i === undefined) {
          i = sw.env(c.gp.length, (k) => [start + at(c.gp[k][0]) - at(so), c.gp[k][1]]);
          envs.set(envKey, i);
        }
        return i;
      };
      // Frames a launched Session clip takes over are left out, with declicks on the new edges.
      const keyFrames = (key && media.get(key)?.frames) || Infinity;
      for (const [a, b] of uncut(start, length, cuts?.get(c.span.t))) {
        const fo = f0 + (a - start), d = declick(key, fo, b - a);
        // The saved fades belong to the clip's own edges; a comp piece cut inside the clip takes the cut's fade there.
        const head = a === start && s === c.span.s && c.fades, tail = b === start + length && toEnd && c.fades;
        const f: Fades = [head ? fin : d[0], tail ? fout : d[1], head ? c.fades![2] : "lin", tail ? c.fades![3] : "lin"];
        // A crossfade's part before the edit, as far as the audio reaches back.
        const whole = a === start && s === c.span.s;
        const pre = whole && c.xf !== null ? Math.min(fo, Math.round(at(o) - at(Math.max(0, o - c.xf)))) : 0;
        pieces.push({ ti, a, len: b - a, src: this.source(media, key), fo, c, f, d, x: 0, env: c.gp.length ? env : null,
          head: whole, tail: b === start + length && e === c.span.s + model.lengthTicks(c), pre, after: keyFrames - (fo + b - a) });
      }
    };
    // An inactive track's clips aren't read at all (its CPU is free).
    const off = new Set(tracks.filter((t) => t.off).map((t) => t.id));
    for (const c of clips) {
      const ti = this.trackIndex.get(c.span.t);
      if (ti === undefined || c.lane || off.has(c.span.t)) continue; // lane clips play through the comp below
      push(ti, c, c.span.s, c.span.s + model.lengthTicks(c));
    }
    for (const t of tracks) {
      if (t.off) continue;
      const audition = local.audition?.track === t.id ? local.audition.lane : null;
      for (const p of model.compPieces(t, clips, audition)) push(this.trackIndex.get(t.id)!, p.clip, p.s, p.e);
    }
    // Crossfades (model.ts Clip.xf): the clip after the edit starts early by
    // the part before it and fades in over the whole crossfade; the clip
    // before plays on to the end of it, fading out. Each reaches only as far
    // as its audio does.
    const ends = new Map<string, Part>();
    for (const p of pieces) if (p.tail) ends.set(`${p.ti}:${p.a + p.len}`, p);
    for (const b of pieces) {
      if (!b.head || b.c.xf === null) continue;
      // Split pieces can be a frame apart once ticks are rounded to frames.
      const near = (d: number) => ends.get(`${b.ti}:${b.a + d}`);
      const a = near(0) ?? near(-1) ?? near(1) ?? near(-2) ?? near(2);
      const pre = a && a !== b ? Math.min(b.pre, a.len) : 0;
      const post = a && a !== b ? Math.min(b.c.fades ? b.f[0] : 0, a.after, b.len) : 0;
      if (!a || pre + post <= 0) {
        b.f[0] = Math.max(b.f[0], b.d[0]); // no clip to cross into: declick as any edit
        continue;
      }
      // Equal power, but equal gain across a cut in one recording, where both sides are the same sound and would add up louder.
      // A cut in one recording: equal gain, and the two sides lined up to the frame so
      // the blend isn't a copy one or two samples late (as model.crossfades draws it).
      // The Fades dialog can set the link (Clip.xs).
      const same = a.c.blob === b.c.blob && a.c.ch === b.c.ch && !isWarped(a.c) && !isWarped(b.c) && Math.abs(a.fo + a.len - b.fo) <= 2;
      if (same) b.fo = a.fo + a.len;
      const shape = b.c.xs ?? (same ? "lin" : "eqp");
      b.a -= pre; b.len += pre; b.fo -= pre;
      b.f[0] = pre + post; b.f[2] = shape; b.x |= 1;
      a.len += post; a.f[1] = pre + post; a.f[3] = shape; a.x |= 2;
    }
    for (const p of pieces) {
      if (local.until !== undefined) { // a tail: the clip stops at the end, with the declick of any cut
        if (p.a >= local.until) continue;
        if (p.a + p.len > local.until) { p.len = local.until - p.a; p.f[1] = Math.min(p.len, DEFAULT_FADE_FRAMES); p.f[3] = "lin"; p.x &= ~2; }
      }
      sw.clip(p.ti, p.a, p.len, p.src, p.fo, p.c.ch ?? -1, dbToGain(p.c.gainDb), p.f[0], p.f[1], shapeCode(p.f[2]), shapeCode(p.f[3]),
        p.c.ct, p.env ? p.env() : -1, p.x, -1, 0);
    }
    for (const p of local.launch?.pieces ?? []) {
      const ti = this.trackIndex.get(p.track);
      if (ti === undefined || off.has(p.track)) continue;
      if (p.notes) {
        // A launched MIDI clip: this pass's notes, as if a MIDI clip sat on the timeline from the piece's start.
        const s = model.framesToTicks(p.start), e = model.framesToTicks(p.start + p.length);
        const at = { id: p.id, notes: p.notes, ...(p.ml ? { ml: p.ml } : {}), span: { t: p.track, s, o: p.offset, n: (e - s) * fpt } } as unknown as Clip;
        if (e > s) midiNotes(ti, at, s, e);
        continue;
      }
      const w = isWarped(p) ? this.warps.play(media, p, model.bpmAt(model.framesToTicks(p.start))) : null;
      const key = w?.key ?? p.blob, ro = Math.round((w?.at ?? same)(p.offset));
      const d = declick(key, ro, p.length);
      sw.clip(ti, p.start, p.length, this.source(media, key), ro, p.ch ?? -1, dbToGain(p.gainDb), d[0], d[1], 0, 0, p.order);
    }
    this.warps.end((key) => this.release(key));
    return sw;
  }

  private writer = new SnapshotWriter();
  /** Hands the written snapshot to the app's engine (when it changed). */
  private publish(w: SnapshotWriter) {
    this.lastSong = w.bytes().slice();
    this.sendSong();
  }

  /** The frame the last Play or jump started from. */
  from = 0;
  play(fromFrame: number) {
    if (!this.native) return;
    this.from = fromFrame;
    this.native.play(fromFrame);
  }
  /** Play (from `at`) or Stop that the Togeda app did itself on a key (./appKeys.ts). */
  appDid(playing: boolean, at: number) {
    if (!this.native) return;
    if (playing) this.from = at;
    this.native.did(playing, at);
  }
  stop() { this.native?.stop(); }
  setLoop(on: boolean, start: number, end: number) {
    this.loopNow = [on, start, end];
    this.native?.loop(on, start, end);
  }
  playing(): boolean { return this.native?.playing() ?? false; }
  position(): number { return this.native ? this.native.position() : this.from; }
  /** Main's loudness while playing (LUFS; true peak in dBTP), -Infinity before there is any. reset: integrated and true peak start again. */
  loudness(reset = false): { momentary: number; shortTerm: number; integrated: number; truePeak: number } | null {
    return this.native?.loudness(reset) ?? null; // measured in the app's engine
  }
  /** Main folded to mono, for me only (a mono check). */
  setMono(on: boolean) { this.monoOn = on; this.native?.mono(on); }
  private monoOn = false;
  /** Peak since the last call, linear. null id is the master. */
  peak(trackId: string | null): number {
    if (!this.native) return 0;
    if (trackId === null) return this.native.peak(-1);
    const i = this.trackIndex.get(trackId);
    return i === undefined ? 0 : this.native.peak(i);
  }
}
