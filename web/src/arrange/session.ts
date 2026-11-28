// Session View data (clip launcher, product-ux.md 19.1; Leo 2026-10-27,
// design https://claude.ai/artifact/XGbvbL9JeMq6gDUoKy3YJA). Scenes are the
// rows: their order is the root MovableList `scenes`, their names the root
// map `sceneData`. A Session clip is a clip of kind "session" in `clips`,
// whose span names a track and a scene instead of a time, so the timeline,
// the engine's arrangement playback and export never see it (they read
// kind "audio" only). Its place is part of the clip, so a move is one write
// and nothing else has to agree with it. If two people put clips in one slot
// at the same time, the clip made first keeps the slot and the other one's
// author moves theirs to the next free slot below (CD-35), so both stay
// visible. `len` is the loop length in ticks; launching (step 2) uses it.

import * as z from "zod/mini";
import { LoroMap, type LoroMovableList } from "loro-crdt/web";
import * as peer from "./peer";
import { markersOf, newId, PPQ, readWarp, warpValue, type Clip, type Model, type Warp, type Warpable } from "./model";
import type { WarpMarker } from "./warpmap";

export type SceneRow = { id: string; name: string };
export type SessionClip = {
  id: string; track: string; scene: string; o: number; n: number; name: string; blob: string | null;
  ch: number | null; gainDb: number; ct: number; by: string; len: number;
  loop: boolean;  // false: plays once when launched
  lq: string;     // launch quantise: "global" or a LAUNCH_Q value
  warp: Warp | null; wb: number | null; wm: WarpMarker[]; // warping, as on arrangement clips (o and n are source frames)
};
const sspan = z.object({ t: z.string(), sc: z.string(), o: z.number().check(z.gte(0)), n: z.number().check(z.gt(0)) });
const sceneInfo = z.object({ name: z.string() });

/** Global launch quantise (ENG-30), shared like the tempo (meta.launchQ). */
export const LAUNCH_Q: { v: string; label: string }[] = [
  { v: "none", label: "None" }, { v: "1/16", label: "1/16" }, { v: "1/8", label: "1/8" }, { v: "1/4", label: "1/4" },
  { v: "1/2", label: "1/2" }, { v: "1", label: "1 Bar" }, { v: "2", label: "2 Bars" }, { v: "4", label: "4 Bars" }, { v: "8", label: "8 Bars" },
];
const slotKey = (track: string, scene: string) => `${track}/${scene}`;

export class Session {
  private list: LoroMovableList;
  private data: LoroMap;

  constructor(readonly model: Model, readonly user: string) {
    this.list = model.doc.getMovableList("scenes");
    this.data = model.doc.getMap("sceneData");
  }

  // Reads are kept until the doc changes (as Model does).
  private memo = new Map<string, unknown>();
  private memoAt = "";
  private cached<T>(name: string, make: () => T): T {
    if (this.model.doc.getPendingTxnLength() > 0) return make();
    const at = this.model.stamp();
    if (at !== this.memoAt) { this.memo.clear(); this.memoAt = at; }
    if (!this.memo.has(name)) this.memo.set(name, make());
    return this.memo.get(name) as T;
  }

  scenes(): SceneRow[] {
    return this.cached("scenes", () => {
      const seen = new Set<string>();
      const out: SceneRow[] = [];
      for (const v of this.list.toArray()) {
        if (typeof v !== "string" || seen.has(v)) continue;
        seen.add(v);
        out.push({ id: v, name: peer.or(sceneInfo, this.data.get(v), { name: "" }).name });
      }
      return out;
    });
  }

  clips(): SessionClip[] {
    return this.cached("clips", () => {
      const out: SessionClip[] = [];
      for (const id of this.model.clipMap.keys()) {
        const c = this.model.clip(id);
        if (!c || c.get("deleted") || c.get("kind") !== "session") continue;
        const span = peer.valid(sspan, c.get("span"), `session clip ${id}`);
        if (!span) continue;
        out.push({
          id, track: span.t, scene: span.sc, o: span.o, n: span.n,
          name: peer.or(peer.str, c.get("name"), ""), blob: peer.or(peer.str, c.get("blob"), null),
          ch: peer.or(peer.int, c.get("ch"), null), gainDb: peer.or(peer.num, c.get("gainDb"), 0),
          ct: peer.or(peer.num, c.get("ct"), 0), by: peer.or(peer.str, c.get("by"), ""),
          len: 0,
          loop: peer.or(peer.bool, c.get("loop"), true),
          warp: readWarp(c.get("warp")), wb: peer.or(peer.bpm, c.get("wb"), null), wm: markersOf(c),
          lq: ((v) => v === "global" || LAUNCH_Q.some((q) => q.v === v) ? v : "global")(peer.or(peer.str, c.get("lq"), "global")),
        });
        const x = out[out.length - 1];
        x.len = peer.or(z.number().check(z.gt(0)), c.get("len"), 0) || this.loopLength(x.n, x, x.o);
      }
      return out.sort((a, b) => a.ct - b.ct || (a.id < b.id ? -1 : 1));
    });
  }

  /** The clip in each slot ("track/scene"); the first one made wins a slot two people filled at once. */
  slots(): Map<string, SessionClip> {
    return this.cached("slots", () => {
      const scenes = new Set(this.scenes().map((s) => s.id));
      const m = new Map<string, SessionClip>();
      for (const c of this.clips()) {
        const k = slotKey(c.track, c.scene);
        if (scenes.has(c.scene) && !m.has(k)) m.set(k, c);
      }
      return m;
    });
  }
  at(track: string, scene: string): SessionClip | undefined { return this.slots().get(slotKey(track, scene)); }

  launchQ(): string {
    const v = peer.or(peer.str, this.model.meta.get("launchQ"), "1");
    return LAUNCH_Q.some((q) => q.v === v) ? v : "1";
  }

  /** A loop length for `frames` of source audio: whole bars, or beats when it is shorter than most of a bar. */
  loopLength(frames: number, warp: Warpable = { warp: null, wb: null }, from = 0): number {
    const t = this.model.srcToTicks(warp, frames, from), bar = this.model.ticksPerBar(), beat = (PPQ * 4) / this.model.sig()[1];
    return t >= bar * 0.75 ? Math.max(1, Math.round(t / bar)) * bar : Math.max(1, Math.round(t / beat)) * beat;
  }

  // ---------- Editing (each one commit, so one undo step) ----------

  addScene(name = "", at = this.list.length, commit = true): string {
    const id = newId();
    this.list.insert(Math.max(0, Math.min(at, this.list.length)), id);
    this.data.set(id, { name: name.slice(0, 64) });
    if (commit) this.model.doc.commit();
    return id;
  }
  renameScene(id: string, name: string) {
    this.data.set(id, { name: name.slice(0, 64) });
    this.model.doc.commit();
  }
  /** Removes scenes and the clips in them. */
  deleteScenes(ids: string[]) {
    // A scene holding a clip on a protected track stays, with its clips: removing only the row would hide them for good.
    const clips = this.clips(), gone = new Set(ids.filter((id) => !clips.some((c) => c.scene === id && this.model.shut(c.track))));
    for (let i = this.list.length - 1; i >= 0; i--) if (gone.has(this.list.get(i) as string)) this.list.delete(i, 1);
    this.deleteClips(clips.filter((c) => gone.has(c.scene)).map((c) => c.id), false);
    this.model.doc.commit();
  }
  moveScene(id: string, to: number) {
    const from = this.list.toArray().indexOf(id);
    if (from < 0) return;
    this.list.move(from, Math.max(0, Math.min(to, this.list.length - 1)));
    this.model.doc.commit();
  }

  addClip(c: { track: string; scene: string; blob: string | null; frames: number; name: string; offset?: number;
    ch?: number | null; gainDb?: number; len?: number; loop?: boolean; lq?: string; warp?: Warp | null; wb?: number | null;
    wm?: readonly WarpMarker[] }, commit = true): string {
    const id = newId();
    if (this.model.shut(c.track) || this.model.track(c.track)?.midi) return id; // Protect Track: no clip; Session View clips are audio, never on a MIDI track
    const m = this.model.clipMap.setContainer(id, new LoroMap());
    m.set("kind", "session");
    m.set("span", { t: c.track, sc: c.scene, o: c.offset ?? 0, n: c.frames });
    m.set("name", c.name.slice(0, 64));
    m.set("blob", c.blob);
    if (c.ch != null) m.set("ch", c.ch);
    if (c.loop === false) m.set("loop", false);
    if (c.warp) m.set("warp", warpValue(c.warp));
    if (c.wb) m.set("wb", c.wb);
    for (const w of c.wm ?? []) m.set(`wm:${w.f}`, w.b);
    if (c.lq && c.lq !== "global") m.set("lq", c.lq);
    m.set("gainDb", c.gainDb ?? 0);
    m.set("len", Math.round(c.len ?? this.loopLength(c.frames, { warp: c.warp ?? null, wb: c.wb ?? null, wm: c.wm }, c.offset ?? 0)));
    m.set("by", this.user);
    m.set("ct", Math.max(Date.now(), ...this.clips().map((x) => x.ct + 1)));
    m.set("deleted", null);
    if (commit) this.model.doc.commit();
    return id;
  }
  /**
   * Moves a clip to another slot, or copies it there. A clip already in that slot swaps places with
   * a moved one (Leo 2026-10-28) and is replaced by a copy.
   */
  place(id: string, track: string, scene: string, copy: boolean): string | null {
    const c = this.clips().find((x) => x.id === id);
    if (!c || (c.track === track && c.scene === scene)) return null;
    const there0 = this.at(track, scene);
    if (this.model.track(track)?.midi || this.model.shut(track) || (!copy && this.model.shut(c.track)) || (there0 && this.model.shut(there0.track))) return null;
    const there = this.at(track, scene);
    if (there && copy) this.deleteClips([there.id], false);
    else if (there) {
      const m = this.model.clip(there.id)!;
      m.set("span", { t: c.track, sc: c.scene, o: there.o, n: there.n });
      m.set("by", this.user);
    }
    let out = id;
    if (copy) {
      out = this.addClip({ track, scene, blob: c.blob, frames: c.n, name: c.name, offset: c.o, ch: c.ch, gainDb: c.gainDb, len: c.len, loop: c.loop, lq: c.lq, warp: c.warp, wb: c.wb, wm: c.wm }, false);
    } else {
      const m = this.model.clip(id)!;
      m.set("span", { t: track, sc: scene, o: c.o, n: c.n });
      m.set("by", this.user);
    }
    this.model.doc.commit();
    return out;
  }
  deleteClips(ids: string[], commit = true) {
    ids = ids.filter((id) => !this.model.shut(this.clips().find((x) => x.id === id)?.track));
    for (const id of ids) this.model.clip(id)?.set("deleted", { by: this.user, at: Date.now() }); // soft (CD-24)
    if (commit) this.model.doc.commit();
  }
  /** Loop, loop length (ticks) and launch quantise, from the Clip View. */
  setClip(id: string, f: { loop?: boolean; len?: number; lq?: string }) {
    if (this.model.shut(this.clips().find((x) => x.id === id)?.track)) return;
    const m = this.model.clip(id);
    if (!m) return;
    if (f.loop !== undefined) m.set("loop", f.loop);
    if (f.len !== undefined && f.len > 0) m.set("len", Math.round(f.len));
    if (f.lq !== undefined) m.set("lq", f.lq);
    this.model.doc.commit();
  }
  /** The quantise a clip launches with, in ticks (0: right away). */
  quantTicks(lq: string): number {
    const v = lq === "global" ? this.launchQ() : lq;
    if (v === "none") return 0;
    if (v.startsWith("1/")) return (PPQ * 4) / Number(v.slice(2));
    return Number(v) * this.model.ticksPerBar();
  }
  renameClip(id: string, name: string) {
    this.model.clip(id)?.set("name", name.slice(0, 64));
    this.model.doc.commit();
  }
  setLaunchQ(v: string) {
    this.model.meta.set("launchQ", v);
    this.model.doc.commit();
  }

  /**
   * Scenes from Sections: a scene per song section, named after it, with
   * each audio track's clip that plays there (for takes, the chosen take),
   * cut to the section. The loop is the section's length. Returns how many
   * scenes it made. One commit.
   */
  fromSections(): number {
    const m = this.model;
    const clips = m.clips();
    const songEnd = m.songEndTick();
    let made = 0;
    for (const sec of m.sections()) {
      const s0 = sec.start, e0 = Math.min(sec.end, songEnd);
      if (e0 <= s0) continue;
      const scene = this.addScene(sec.key === "all" ? "Whole Project" : sec.name, this.list.length, false);
      made++;
      for (const t of m.tracks()) {
        // What plays on this track in the section: comp pieces for takes, else its clips.
        const parts: { clip: Clip; s: number; e: number }[] = t.lanes.length
          ? m.compPieces(t, clips).filter((p) => p.section.key === sec.key)
          : clips.filter((c) => c.span.t === t.id && !c.lane).map((c) => ({ clip: c, s: Math.max(s0, c.span.s), e: Math.min(e0, c.span.s + m.lengthTicks(c)) }));
        const best = parts.filter((p) => p.e > p.s).sort((a, b) => (b.e - b.s) - (a.e - a.s))[0];
        if (!best) continue;
        const c = best.clip;
        // Spans are source frames: a warped clip's ticks map through its own tempo (wb).
        const o = c.span.o + m.ticksToSrc(c, best.s - c.span.s);
        const n = Math.min(m.ticksToSrc(c, best.e - best.s, o), c.span.o + c.span.n - o);
        if (n <= 0) continue;
        this.addClip({ track: t.id, scene, blob: c.blob, frames: n, name: c.name || t.name, offset: o, ch: c.ch, gainDb: c.gainDb, len: e0 - s0,
          warp: c.warp, wb: c.wb, wm: c.wm }, false);
      }
    }
    if (made) m.doc.commit();
    return made;
  }

  /**
   * My clips that lost their slot to an earlier one (CD-35) move to the next
   * free slot below on the same track, in a new scene at the end if none is
   * free. Only the author moves a clip, so it happens once.
   */
  settle(): boolean {
    const scenes = this.scenes();
    if (!scenes.length) return false;
    const slots = this.slots();
    const order = scenes.map((s) => s.id);
    const losers = this.clips().filter((c) => c.by === this.user && order.includes(c.scene) && slots.get(slotKey(c.track, c.scene))?.id !== c.id);
    if (!losers.length) return false;
    const taken = new Set(slots.keys());
    for (const c of losers) {
      let target = order.slice(order.indexOf(c.scene) + 1).find((sc) => !taken.has(slotKey(c.track, sc)));
      if (!target) { target = this.addScene("", this.list.length, false); order.push(target); }
      taken.add(slotKey(c.track, target));
      this.model.clip(c.id)?.set("span", { t: c.track, sc: target, o: c.o, n: c.n });
    }
    this.model.doc.commit();
    return true;
  }
}
