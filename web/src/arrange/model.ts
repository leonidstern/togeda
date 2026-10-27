// Project model helpers for the arrangement view (collab-data.md CD-8 to
// CD-28). Reads the Loro doc and writes edits, one commit per user action so
// each is one undo step (CD-39).
//
// Takes (MVP decision, Leo 2026-10-26 11:46): a track can hold take lanes.
// Lane metadata lives in the track's data map under flat keys `lane:<id>`;
// clips in a lane carry `lane: <id>`. Markers split the song into sections,
// and the track key `comp:<sectionKey>` names the lane that plays there
// (default: the first lane). Flat keys keep concurrent choices conflict-free.

import { LoroDoc, LoroMap, LoroTree } from "loro-crdt/web";

export const PPQ = 960;
export const DEFAULT_FADE_FRAMES = 192; // 4 ms at 48 kHz (PUX-69)

export type Span = { t: string; s: number; o: number; n: number }; // ticks, frames, frames
export type FadeShape = "lin" | "eqp";
export type Fades = [number, number, FadeShape, FadeShape];

export type Lane = { id: string; name: string; by: string; src: string; n: number };
/**
 * One insert on a track, run by DAW Bridge (bridge/). The chain is the track
 * key `fx`, top to bottom, written whole (last writer wins). `state` is the
 * plug-in's own settings blob, base64, capped at MAX_FX_STATE; `by` is who
 * saved it last, which the bridge shows before it loads the plug-in.
 */
export type FxSlot = {
  key: string; plugin: string; name: string; vendor: string; format: string;
  bypass: boolean; state: string | null; by: string;
};
export const MAX_FX_STATE = 1_400_000; // base64 chars, about 1 MB
export type Track = {
  id: string; name: string; color: number; volumeDb: number; pan: number; mute: boolean;
  lanes: Lane[]; comp: Record<string, string>; fx: FxSlot[];
};
export type Clip = {
  id: string; span: Span; name: string; blob: string | null; ch: number | null;
  gainDb: number; fades: Fades | null; ct: number; lane: string | null;
};
export type Marker = { id: string; tick: number; name: string };

/**
 * An automation lane being written whole (automation.md AUT-10, AUT-11): the
 * lane key `auto:<target>` on the track gets `meta`, each point goes to the
 * root `autoPts` as [laneRef, tick, value, sub].
 */
export type ImportLane = { target: string; meta: Record<string, unknown>; points: [number, number, number][] };
/** What a DAWproject import writes (dawproject/apply.ts). Sends name their return by index into `tracks`. */
export type ImportTrack = {
  kind: "audio" | "return"; name: string; color: number; volumeDb: number; pan: number; mute: boolean;
  fx: FxSlot[];
  sends: { to: number; db: number; pre: boolean }[];
  clips: { tick: number; blob: string; frames: number; offset: number; name: string; fades: Fades | null }[];
  auto: ImportLane[];
};
export type ImportSpec = {
  bpm: number | null; sig: [number, number] | null;
  /** Soft-deletes the project's tracks that hold no clips (a new project's starter tracks). */
  clearEmpty: boolean;
  tracks: ImportTrack[];
  master: { volumeDb: number; auto: ImportLane[] } | null;
  markers: { tick: number; name: string }[];
};
/** One sync message is at most 256 KiB (CD-50); an import commits in pieces below this. */
const IMPORT_COMMIT_BYTES = 150_000;
export type Section = { key: string; start: number; end: number; name: string };

export function newId(): string {
  const b = crypto.getRandomValues(new Uint8Array(12));
  return btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_");
}

export class Model {
  readonly tree: LoroTree;
  readonly clipMap: LoroMap;
  readonly markerMap: LoroMap;
  readonly meta: LoroMap;

  constructor(readonly doc: LoroDoc, readonly user: string) {
    this.tree = doc.getTree("structure");
    this.clipMap = doc.getMap("clips");
    this.markerMap = doc.getMap("markers");
    this.meta = doc.getMap("meta");
  }

  // ---------- Reading ----------

  bpm(): number { return (this.meta.get("bpm") as number) ?? 120; }
  rate(): number { return (this.meta.get("rate") as number) ?? 48000; }
  sig(): [number, number] { return (this.meta.get("sig") as [number, number]) ?? [4, 4]; }
  ticksPerBar(): number { const [n, d] = this.sig(); return (PPQ * 4 * n) / d; }
  framesToTicks(n: number): number { return (n / this.rate()) * (this.bpm() / 60) * PPQ; }
  ticksToFrames(t: number): number { return Math.round((t / PPQ) * (60 / this.bpm()) * this.rate()); }

  tracks(): Track[] {
    return this.tree.roots()
      .filter((n) => n.data.get("kind") === "audio" && !n.data.get("deleted"))
      .map((n) => {
        const d = n.data;
        const lanes: Lane[] = [];
        const comp: Record<string, string> = {};
        for (const k of d.keys()) {
          if (k.startsWith("lane:")) {
            const v = d.get(k) as Omit<Lane, "id"> | null;
            if (v) lanes.push({ id: k.slice(5), ...v });
          } else if (k.startsWith("comp:")) {
            comp[k.slice(5)] = d.get(k) as string;
          }
        }
        lanes.sort((a, b) => a.n - b.n || (a.id < b.id ? -1 : 1));
        return {
          id: n.id, name: (d.get("name") as string) ?? "Track", color: (d.get("color") as number) ?? 0,
          volumeDb: (d.get("volumeDb") as number) ?? 0, pan: (d.get("pan") as number) ?? 0,
          mute: !!d.get("mute"), lanes, comp,
          fx: Array.isArray(d.get("fx")) ? (d.get("fx") as FxSlot[]) : [],
        };
      });
  }
  masterId(): string | null { return (this.meta.get("masterId") as string) ?? null; }
  master(): { volumeDb: number } {
    const id = this.masterId();
    const node = id ? this.tree.getNodeByID(id as `${number}@${number}`) : undefined;
    return { volumeDb: (node?.data.get("volumeDb") as number) ?? 0 };
  }

  clip(id: string): LoroMap | undefined { return this.clipMap.get(id) as LoroMap | undefined; }
  clips(): Clip[] {
    const out: Clip[] = [];
    for (const id of this.clipMap.keys()) {
      const c = this.clip(id);
      if (!c || c.get("deleted") || c.get("kind") !== "audio") continue;
      out.push({
        id, span: c.get("span") as Span, name: (c.get("name") as string) ?? "",
        blob: (c.get("blob") as string) ?? null, ch: (c.get("ch") as number) ?? null,
        gainDb: (c.get("gainDb") as number) ?? 0, fades: (c.get("fades") as Fades) ?? null,
        ct: (c.get("ct") as number) ?? 0, lane: (c.get("lane") as string) ?? null,
      });
    }
    // CD-28: creation order, then id.
    return out.sort((a, b) => a.ct - b.ct || (a.id < b.id ? -1 : 1));
  }

  markers(): Marker[] {
    return this.markerMap.keys()
      .map((id) => ({ id, ...(this.markerMap.get(id) as { tick: number; name: string }) }))
      .filter((m) => m && typeof m.tick === "number")
      .sort((a, b) => a.tick - b.tick || (a.id < b.id ? -1 : 1));
  }
  /** Song sections between markers; the whole song when there are none. */
  sections(): Section[] {
    const ms = this.markers();
    if (!ms.length) return [{ key: "all", start: 0, end: Infinity, name: "Song" }];
    const out: Section[] = [];
    if (ms[0].tick > 0) out.push({ key: "start", start: 0, end: ms[0].tick, name: "Start" });
    ms.forEach((m, i) => out.push({ key: m.id, start: m.tick, end: ms[i + 1]?.tick ?? Infinity, name: m.name }));
    return out;
  }
  /** The lane that plays in a section: the chosen one, else the first. */
  compLane(t: Track, sectionKey: string): string | null {
    const id = t.comp[sectionKey];
    if (id && t.lanes.some((l) => l.id === id)) return id;
    return t.lanes[0]?.id ?? null;
  }
  /**
   * What a track with take lanes plays: per section, the parts of the chosen
   * lane's clips inside that section. `audition` plays one lane throughout.
   */
  compPieces(t: Track, clips: Clip[], audition: string | null = null): { clip: Clip; s: number; e: number; section: Section }[] {
    if (!t.lanes.length) return [];
    const out: { clip: Clip; s: number; e: number; section: Section }[] = [];
    for (const sec of audition ? [{ key: "audition", start: 0, end: Infinity, name: "" }] : this.sections()) {
      const lane = audition ?? this.compLane(t, sec.key);
      for (const c of clips) {
        if (c.span.t !== t.id || c.lane !== lane) continue;
        const s = Math.max(c.span.s, sec.start), e = Math.min(c.span.s + this.lengthTicks(c), sec.end);
        if (e > s) out.push({ clip: c, s, e, section: sec });
      }
    }
    return out;
  }
  lengthTicks(c: Clip): number { return this.framesToTicks(c.span.n); }
  songEndTick(): number {
    let end = 0;
    for (const c of this.clips()) end = Math.max(end, c.span.s + this.lengthTicks(c));
    return end;
  }

  // ---------- Editing ----------

  private trackNode(id: string) { return this.tree.getNodeByID(id as `${number}@${number}`); }
  private maxCt(): number {
    let m = 0;
    for (const id of this.clipMap.keys()) m = Math.max(m, (this.clip(id)?.get("ct") as number) ?? 0);
    return m;
  }
  private nextCt(): number { return Math.max(Date.now(), this.maxCt() + 1); } // CD-28

  addTrack(name: string, color?: number): string {
    const node = this.tree.createNode();
    const d = node.data;
    d.set("kind", "audio");
    d.set("name", name);
    d.set("color", color ?? this.tracks().length * 3 % 12);
    d.set("volumeDb", 0);
    d.set("pan", 0);
    d.set("mute", false);
    this.doc.commit();
    return node.id;
  }
  setTrack(id: string, fields: Partial<Pick<Track, "name" | "volumeDb" | "pan" | "mute" | "color">>) {
    const node = this.trackNode(id);
    if (!node) return;
    for (const [k, v] of Object.entries(fields)) node.data.set(k, v as never);
    this.doc.commit();
  }
  setMasterVolume(db: number) {
    const id = this.masterId();
    const node = id ? this.trackNode(id) : undefined;
    if (!node) return;
    node.data.set("volumeDb", db);
    this.doc.commit();
  }
  setFx(trackId: string, fx: FxSlot[]) {
    const node = this.trackNode(trackId);
    if (!node) return;
    node.data.set("fx", fx.map((s) => ({ ...s, state: s.state && s.state.length <= MAX_FX_STATE ? s.state : null })));
    this.doc.commit();
  }
  /** Moves a track before another one, or after the last one when `before` is null. */
  moveTrack(id: string, before: string | null) {
    const node = this.trackNode(id);
    const lastId = this.tracks().at(-1)?.id;
    const target = before ? this.trackNode(before) : lastId && lastId !== id ? this.trackNode(lastId) : undefined;
    if (!node || !target || before === id) return;
    if (before) node.moveBefore(target); else node.moveAfter(target);
    this.doc.commit();
  }
  deleteTrack(id: string) {
    const node = this.trackNode(id);
    if (!node) return;
    node.data.set("deleted", { by: this.user, at: Date.now() }); // soft (CD-24)
    this.doc.commit();
  }
  addLane(trackId: string, lane: Omit<Lane, "id" | "n">, commit = true): string {
    const node = this.trackNode(trackId);
    const id = newId();
    if (!node) return id;
    const n = Math.max(0, ...this.tracks().find((t) => t.id === trackId)!.lanes.map((l) => l.n + 1));
    node.data.set(`lane:${id}`, { ...lane, n });
    if (commit) this.doc.commit();
    return id;
  }
  chooseTake(trackId: string, sectionKey: string, laneId: string, commit = true) {
    this.trackNode(trackId)?.data.set(`comp:${sectionKey}`, laneId);
    if (commit) this.doc.commit();
  }

  addClip(c: { track: string; tick: number; blob: string | null; frames: number; name: string;
    offset?: number; lane?: string | null; ch?: number | null }, commit = true): string {
    const id = newId();
    const m = this.clipMap.setContainer(id, new LoroMap());
    m.set("kind", "audio");
    m.set("span", { t: c.track, s: Math.round(c.tick), o: c.offset ?? 0, n: c.frames } satisfies Span);
    m.set("name", c.name);
    m.set("blob", c.blob);
    if (c.ch != null) m.set("ch", c.ch);
    if (c.lane) m.set("lane", c.lane);
    m.set("gainDb", 0);
    m.set("ct", this.nextCt());
    m.set("deleted", null);
    if (commit) this.doc.commit();
    return id;
  }

  /**
   * Moves (or, with copy, duplicates) clips to new spans, and trims or splits
   * my clips underneath, as Live does (PUX-71). One commit.
   */
  placeClips(moves: { id: string; span: Span }[], copy = false): string[] {
    const placed: string[] = [];
    for (const mv of moves) {
      const src = this.clips().find((c) => c.id === mv.id);
      if (!src) continue;
      let id = mv.id;
      if (copy) {
        id = this.addClip({ track: mv.span.t, tick: mv.span.s, blob: src.blob, frames: mv.span.n, name: src.name,
          offset: mv.span.o, lane: src.lane, ch: src.ch }, false);
        const m = this.clip(id)!;
        m.set("gainDb", src.gainDb);
        if (src.fades) m.set("fades", src.fades);
      } else {
        const m = this.clip(id)!;
        m.set("span", mv.span);
        m.set("ct", this.nextCt()); // the dropped clip plays on top
      }
      placed.push(id);
    }
    for (const id of placed) this.clearUnder(id, placed);
    this.doc.commit();
    return placed;
  }

  /** Trims, splits or removes clips in the same lane under clip `id`. */
  private clearUnder(id: string, keep: string[]) {
    const all = this.clips();
    const top = all.find((c) => c.id === id);
    if (!top) return;
    const s0 = top.span.s, s1 = top.span.s + this.lengthTicks(top);
    for (const c of all) {
      if (keep.includes(c.id) || c.span.t !== top.span.t || c.lane !== top.lane) continue;
      const c0 = c.span.s, c1 = c.span.s + this.lengthTicks(c);
      if (c1 <= s0 || c0 >= s1) continue;
      const m = this.clip(c.id)!;
      if (c0 >= s0 && c1 <= s1) {
        m.set("deleted", { by: this.user, at: Date.now() });
      } else if (c0 < s0 && c1 > s1) { // the new clip lands in the middle: split
        const headFrames = this.ticksToFrames(s0 - c0);
        const tailOffset = this.ticksToFrames(s1 - c0);
        m.set("span", { ...c.span, n: headFrames });
        const tail = this.addClip({ track: c.span.t, tick: s1, blob: c.blob, frames: c.span.n - tailOffset,
          name: c.name, offset: c.span.o + tailOffset, lane: c.lane, ch: c.ch }, false);
        this.clip(tail)!.set("gainDb", c.gainDb);
      } else if (c0 < s0) { // overlaps the start: trim the end
        m.set("span", { ...c.span, n: this.ticksToFrames(s0 - c0) });
      } else { // overlaps the end: trim the start
        const cut = this.ticksToFrames(s1 - c0);
        m.set("span", { ...c.span, s: s1, o: c.span.o + cut, n: c.span.n - cut });
      }
    }
  }

  setSpan(id: string, span: Span) { this.clip(id)?.set("span", span); this.doc.commit(); }
  setClip(id: string, fields: { gainDb?: number; name?: string; fades?: Fades }) {
    const m = this.clip(id);
    if (!m) return;
    for (const [k, v] of Object.entries(fields)) m.set(k, v as never);
    this.doc.commit();
  }

  /** Cmd+E: splits the clips at `tick` (PUX-66). Returns the new right-hand clips. */
  split(ids: string[], tick: number): string[] {
    const out: string[] = [];
    for (const c of this.clips()) {
      if (!ids.includes(c.id)) continue;
      const at = Math.round(tick);
      if (at <= c.span.s || at >= c.span.s + this.lengthTicks(c)) continue;
      const head = this.ticksToFrames(at - c.span.s);
      this.clip(c.id)!.set("span", { ...c.span, n: head });
      const right = this.addClip({ track: c.span.t, tick: at, blob: c.blob, frames: c.span.n - head, name: c.name,
        offset: c.span.o + head, lane: c.lane, ch: c.ch }, false);
      this.clip(right)!.set("gainDb", c.gainDb);
      out.push(right);
    }
    if (out.length) this.doc.commit();
    return out;
  }

  /** Cmd+D: places copies right after the selection (PUX-68). */
  duplicate(ids: string[]): string[] {
    const sel = this.clips().filter((c) => ids.includes(c.id));
    if (!sel.length) return [];
    const start = Math.min(...sel.map((c) => c.span.s));
    const end = Math.max(...sel.map((c) => c.span.s + this.lengthTicks(c)));
    // Round the selection length up to whole beats so loops stay on the grid.
    const shift = Math.ceil((end - start) / PPQ - 1e-6) * PPQ;
    return this.placeClips(sel.map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + shift } })), true);
  }

  /** Cmd+V: new clips from copied ones at the given spans; clears what lies under them (PUX-71). */
  pasteClips(items: { clip: Clip; span: Span; lane: string | null }[]): string[] {
    const placed = items.map(({ clip: c, span, lane }) => {
      const id = this.addClip({ track: span.t, tick: span.s, blob: c.blob, frames: span.n, name: c.name, offset: span.o, lane, ch: c.ch }, false);
      const m = this.clip(id)!;
      m.set("gainDb", c.gainDb);
      if (c.fades) m.set("fades", c.fades);
      return id;
    });
    for (const id of placed) this.clearUnder(id, placed);
    this.doc.commit();
    return placed;
  }

  softDelete(ids: string[]) {
    for (const id of ids) this.clip(id)?.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }

  addMarker(tick: number, name: string): string {
    const id = newId();
    this.markerMap.set(id, { tick: Math.round(tick), name });
    this.doc.commit();
    return id;
  }

  setMarker(id: string, fields: { tick?: number; name?: string }) {
    const m = this.markers().find((x) => x.id === id);
    if (!m) return;
    this.markerMap.set(id, { tick: Math.round(fields.tick ?? m.tick), name: fields.name ?? m.name });
    this.doc.commit();
  }
  deleteMarker(id: string) {
    this.markerMap.delete(id);
    this.doc.commit();
  }

  /**
   * Writes an imported project: tracks (return tracks as kind "return",
   * sends as `send:<returnId>` → [db, pre], CD-9), clips, plug-in chains,
   * automation lanes, markers, and tempo and signature when given. Commits
   * in pieces below the relay's message cap; the caller makes them one undo
   * step. Returns the new track ids in `spec.tracks` order.
   */
  importProject(spec: ImportSpec): string[] {
    let pending = 0;
    const grow = (n: number) => { pending += n; if (pending > IMPORT_COMMIT_BYTES) { this.doc.commit(); pending = 0; } };
    const points = this.doc.getMap("autoPts");
    const lane = (nodeId: string, data: LoroMap, l: ImportLane) => {
      data.set(`auto:${l.target}`, { read: true, ...l.meta });
      grow(64);
      for (const [tick, value, sub] of l.points) {
        points.set(newId(), [`${nodeId}/${l.target}`, Math.max(0, Math.round(tick)), value, sub]);
        grow(48 + nodeId.length + l.target.length);
      }
    };
    if (spec.clearEmpty) {
      const used = new Set(this.clips().map((c) => c.span.t));
      for (const t of this.tracks()) if (!used.has(t.id)) this.trackNode(t.id)?.data.set("deleted", { by: this.user, at: Date.now() });
    }
    if (spec.bpm) this.meta.set("bpm", Math.min(999, Math.max(20, spec.bpm)));
    if (spec.sig) this.meta.set("sig", spec.sig);
    const ids = spec.tracks.map((t) => {
      const node = this.tree.createNode();
      const d = node.data;
      for (const [k, v] of Object.entries({ kind: t.kind, name: t.name.slice(0, 64), color: t.color, volumeDb: t.volumeDb, pan: t.pan, mute: t.mute })) d.set(k, v);
      if (t.fx.length) {
        const fx = t.fx.map((f) => ({ ...f, state: f.state && f.state.length <= MAX_FX_STATE ? f.state : null }));
        d.set("fx", fx);
        grow(fx.reduce((n, f) => n + 200 + (f.state?.length ?? 0), 0));
      }
      grow(200);
      return { id: node.id, d };
    });
    spec.tracks.forEach((t, i) => {
      const { id, d } = ids[i];
      for (const s of t.sends) if (ids[s.to]) d.set(`send:${ids[s.to].id}`, [s.db, s.pre]);
      for (const c of t.clips) {
        const cid = this.addClip({ track: id, tick: c.tick, blob: c.blob, frames: c.frames, name: c.name, offset: c.offset }, false);
        if (c.fades) this.clip(cid)!.set("fades", c.fades);
        grow(300);
      }
      for (const l of t.auto) lane(id, d, l);
    });
    const masterId = this.masterId();
    const master = masterId ? this.trackNode(masterId) : undefined;
    if (spec.master && master) {
      master.data.set("volumeDb", spec.master.volumeDb);
      for (const l of spec.master.auto) lane(master.id, master.data, l);
    }
    for (const m of spec.markers) { this.markerMap.set(newId(), { tick: Math.max(0, Math.round(m.tick)), name: m.name }); grow(80); }
    this.doc.commit();
    return ids.map((x) => x.id);
  }

  setTempo(bpm: number) {
    this.meta.set("bpm", Math.min(999, Math.max(20, bpm)));
    this.doc.commit();
  }
}
