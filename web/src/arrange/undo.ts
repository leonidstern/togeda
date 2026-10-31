// Undo and Redo (Cmd+Z, Cmd+Shift+Z) for the song: the one place that says
// what a step is. Loro's UndoManager (made in sync/client.ts) records this
// browser's own commits; this adds, for everything that writes the song:
//
// - step(name, fn): fn's writes as one step with a name ("Move Clip"), which
//   Undo says and the History list will show. Steps nest; the outermost
//   names it. fn must not await: an await inside a step lets other edits
//   join it (do the waiting first, then write in one step).
// - begin() and hold(): a gesture that spans events (a knob drag, a run of
//   moves in a plug-in's window) as one step. Any other step, and Undo,
//   closes an open gesture first.
// - quiet(origin, fn): writes Undo skips (MIDI mappings, what the app finds
//   on its own). Pending writes are saved first, so they stay undoable.
// - undo() and redo(): never put back a value a collaborator changed since
//   the step (CD-40, Figma's rule: you only ever undo your own change).
//   Loro undoes only this browser's ops, but a step's inverse writes the old
//   value over theirs; those values are written back, out of the history.
//   When no collaborator has written to what the step wrote, that check is
//   skipped (a song played alone pays nothing for it).
// - The selection comes back with each step (as in Ardour): Undo returns the
//   selection from when the step began, Redo the one from when it was undone.
// - steps(), to() and toward(): the Undo History list (the History panel's
//   Undo tab); main.tsx runs a long jump a few steps per frame.

import { isContainer, LoroMap, type LoroDoc, type LoroEventBatch, type UndoManager, type Value } from "loro-crdt/web";

/** Commit origins Undo skips (prefixes). */
export const QUIET = {
  /** MIDI mappings (midi/control.ts): this person's controller setup, not the song. */
  midiMap: "midi-map",
  /** What the app finds or fixes on its own (the picture's cuts), and values Undo keeps for collaborators. */
  found: "found",
  /** Typing in the Notes tab: the text field has its own undo, and Cmd+Z there shouldn't step the song. */
  notes: "notes",
} as const;

export const MAX_STEPS = 200;

/** What one step changed, so Undo can name it and spare collaborators' newer values. */
type Meta = {
  name: string | null;
  /** When the step was made (Date.now()). */
  at: number;
  /** The doc's root containers it wrote (structure, clips, autoPts, …). */
  roots: Set<string>;
  /** Container id → key → the value this step (or its last undo or redo) left there, as JSON ("" when removed). */
  wrote: Map<string, Map<string, string>>;
  /** Keys a collaborator changed since: Undo and Redo leave them as they are. */
  kept: Set<string>;
  /** The count of imports when `wrote` was last right: a later import touching one of its containers means a check. */
  seen: number;
  /** The selection when the step began, and when it was last undone (what Redo gives back). */
  selBefore: unknown;
  selAfter: unknown;
};

/** What an undo or a redo did. */
export type Done = {
  name: string | null;
  /** Root containers it changed, for a message when the step has no name. */
  roots: string[];
  /** Values a collaborator changed since that were left as they are. */
  kept: number;
  /** Who made them, when known. */
  by: string[];
  /** The selection to show now (the caller's own shape), or null to leave it. */
  sel: unknown;
};

/** One row of the Undo History list. */
export type Step = { id: number; name: string; at: number };

/** Words for the parts of the song a step wrote, by root container (structure, clips, …). */
export function partsOf(roots: Iterable<string>): string[] {
  const words: Record<string, string> = { autoPts: "automation", autoWr: "automation", scenes: "Session View", sceneData: "Session View",
    meta: "project settings", structure: "tracks", clips: "clips", markers: "sections", tempo: "tempo", sigs: "time signatures",
    files: "Project Audio", folders: "Project Audio", mixGroups: "mix groups" };
  return [...new Set([...roots].map((r) => (r.startsWith("dt:") ? "time" : words[r] ?? "")).filter(Boolean))];
}

/** A JSON text for any value with keys in order (Loro's key order differs between peers). */
function canon(v: unknown): string {
  if (v === undefined) return "";
  return JSON.stringify(v, (_k, x) => x && typeof x === "object" && !Array.isArray(x)
    ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, (x as Record<string, unknown>)[k]])) : x);
}

export class Undo {
  private depth = 0;
  private name: string | null = null;
  /** The step the open group writes into, once its first commit is in. */
  private openId: number | null = null;
  /** While an undo or redo runs: the step it replays. */
  private replay: number | null = null;
  private seq = 0;
  private metas = new Map<number, Meta>();
  private gesture: { key: string; name: string; timer: ReturnType<typeof setTimeout> | null } | null = null;
  /** The steps on Loro's two stacks, oldest first, for the list (Loro only shows the top one). */
  private undos: number[] = [];
  private redos: number[] = [];
  /** When this tab's history starts (the list's last row). */
  readonly since = Date.now();
  private ver = 0;
  private subs = new Set<() => void>();
  private bumping = false;
  /** The selection when the open step began. */
  private selOpen: unknown = null;
  /** Imports (collaborators' edits) so far, and the count at each container's last one. */
  private imports = 0;
  private touched = new Map<string, number>();
  /** While a quick undo or redo runs: the step whose values its own writes update. */
  private tracking: Meta | null = null;
  /** When the open step began (performance.now()), and the step count then. */
  private openAt = 0;
  private seqOpen = 0;
  /** Each outermost step as it closes: its name, the root containers it wrote (none: it changed nothing) and how long it took. The feedback trace listens. */
  onStep: ((s: { name: string | null; roots: string[]; ms: number }) => void) | null = null;

  constructor(private doc: LoroDoc, private um: UndoManager, private peerName: (peer: string) => string | null = () => null,
    private selection: () => unknown = () => null) {
    um.setMaxUndoSteps(MAX_STEPS);
    um.setMergeInterval(0); // a step is a commit or a group, never "edits close in time"
    for (const p of Object.values(QUIET)) um.addExcludeOriginPrefix(p);
    um.setOnPush((isUndo, _range, ev) => {
      if (this.replay !== null) {
        this.put(isUndo, this.replay);
        return { value: this.replay, cursors: [] };
      }
      if (this.replay === null && isUndo) this.redos = []; // a new edit drops what Redo had
      let id = this.openId;
      if (id === null) {
        id = ++this.seq;
        const sel = this.depth > 0 ? this.selOpen : this.selection();
        this.metas.set(id, { name: this.name, at: Date.now(), roots: new Set(), wrote: new Map(), kept: new Set(), seen: this.imports, selBefore: sel, selAfter: null });
        if (this.depth > 0) this.openId = id;
        this.prune();
      }
      const meta = this.metas.get(id)!;
      meta.name ??= this.name;
      if (ev) this.record(meta, ev);
      this.put(true, id);
      return { value: id, cursors: [] };
    });
    doc.subscribe((ev) => {
      if (ev.by === "local") { if (this.tracking) this.track(this.tracking, ev); return; }
      this.imports++; // an import or a checkout: someone else's values
      for (const e of ev.events) this.touched.set(e.target, this.imports);
    });
    um.setOnPop((isUndo, v) => {
      const list = isUndo ? this.undos : this.redos;
      if (list.at(-1) === v.value) list.pop();
      this.changed();
    });
  }

  // ---------- Making steps ----------

  /** fn's writes as one step called `name` (null: a step without its own name). */
  step<T>(name: string | null, fn: () => T): T {
    const g = this.gesture;
    if (g && this.depth === 1) {
      // A step of its own while a gesture is open (a render that finishes
      // mid-drag): the gesture's step ends, and a drag goes on in a new one.
      this.settle();
      try { return this.step(name, fn); } finally { if (g.timer === null) { this.open(g.name); this.gesture = g; } }
    }
    this.open(name);
    try { return fn(); } finally { this.close(); }
  }

  /**
   * A gesture that spans events, such as a knob drag: one step from now
   * until the returned end(). Inside a step it joins that step. end(false)
   * is Esc: the caller has put the values back, and the step goes too, so
   * Undo doesn't stop at a drag that changed nothing.
   */
  begin(name: string): (keep?: boolean) => void {
    if (this.depth > 0 && !this.gesture) return () => {};
    this.settle();
    this.open(name);
    const g = { key: "", name, timer: null };
    this.gesture = g;
    return (keep = true) => {
      if (this.gesture !== g) return;
      this.gesture = null;
      const id = this.openId;
      this.close();
      if (keep || id === null || this.um.topUndoValue() !== id) return;
      this.replay = id;
      try { this.um.undo(); } finally { this.replay = null; }
      this.um.clearRedo(); // a new edit had cleared it already
      this.redos = [];
      this.metas.delete(id);
      this.changed();
    };
  }

  /**
   * Writes that come in a run with no end event (moves in a plug-in's own
   * window): one step for each run under `key`, ending after `ms` without one.
   */
  hold(key: string, name: string, ms = 400) {
    if (this.gesture?.key === key && this.gesture.timer !== null) {
      clearTimeout(this.gesture.timer);
    } else {
      if (this.depth > 0 && !this.gesture) return;
      this.settle();
      this.open(name);
      this.gesture = { key, name, timer: null };
    }
    const g = this.gesture!;
    g.timer = setTimeout(() => { if (this.gesture === g) { this.gesture = null; this.close(); } }, ms);
  }

  /** Ends an open gesture now, so what comes next is a step of its own. */
  settle() {
    const g = this.gesture;
    if (!g) return;
    if (g.timer !== null) clearTimeout(g.timer);
    this.gesture = null;
    this.close();
  }

  /** Writes Undo skips. */
  quiet(origin: string, fn: () => void) {
    this.doc.commit(); // what's pending is someone's edit: it stays undoable
    try { fn(); } finally { this.doc.commit({ origin }); }
  }

  private open(name: string | null) {
    if (this.depth++ > 0) { this.name ??= name; return; }
    // Writes left pending join the step: a file listed in Project Audio as it
    // came in (main.tsx media.onAdded) belongs to the step that places it.
    this.name = name;
    this.openId = null;
    this.openAt = performance.now();
    this.seqOpen = this.seq;
    this.selOpen = this.selection();
    this.um.groupStart();
  }
  private close() {
    if (this.depth === 0 || --this.depth > 0) return;
    this.doc.commit();
    this.um.groupEnd();
    // A step with no commit of its own can still be named by one made in it.
    if (this.openId !== null) this.metas.get(this.openId)!.name ??= this.name;
    if (this.onStep) {
      // Writes still pending at the end make their step in the commit above, outside openId.
      const id = this.openId ?? (this.seq > this.seqOpen ? this.seq : null);
      const meta = id !== null ? this.metas.get(id) : undefined;
      try { this.onStep({ name: meta?.name ?? this.name, roots: meta ? [...meta.roots] : [], ms: performance.now() - this.openAt }); } catch { /* a listener mustn't break Undo */ }
    }
    this.name = null;
    this.openId = null;
  }

  // ---------- Undo and Redo ----------

  canUndo() { return this.um.canUndo(); }
  canRedo() { return this.um.canRedo(); }
  /** The name of the step Undo (or Redo) would run next, if it has one. */
  next(redo = false): string | null {
    const id = redo ? this.um.topRedoValue() : this.um.topUndoValue();
    return typeof id === "number" ? this.metas.get(id)?.name ?? null : null;
  }

  undo(): Done | null { return this.run(false); }
  redo(): Done | null { return this.run(true); }

  private run(redo: boolean): Done | null {
    this.settle();
    if (this.depth > 0) return null; // never in the middle of a step
    if (!(redo ? this.um.canRedo() : this.um.canUndo())) return null;
    // Pending writes (a file listed while an import still decodes) would
    // otherwise become the step this undoes; they stay, out of the history.
    this.doc.commit({ origin: `${QUIET.found}:pending` });
    const top = redo ? this.um.topRedoValue() : this.um.topUndoValue();
    const id = typeof top === "number" ? top : null;
    const meta = id !== null ? this.metas.get(id) : undefined;
    if (meta && !redo) meta.selAfter = this.selection();
    // Nobody else wrote there since: the values are this step's own, so no
    // check; the run's own writes say what it left.
    const quick = !!meta && !meta.kept.size && ![...meta.wrote.keys()].some((cid) => (this.touched.get(cid) ?? 0) > meta.seen);
    const before = meta && !quick ? this.read(meta) : null;
    this.replay = id ?? -1; // -1: a step from before this Undo (a list row named "Edit")
    if (quick) this.tracking = meta!;
    try {
      if (redo) this.um.redo(); else this.um.undo();
      this.doc.commit();
    } finally { this.replay = null; this.tracking = null; }
    const by = new Set<string>();
    let kept = 0;
    if (meta && before) {
      kept = this.spare(meta, before, by);
      // What this run left is what the next one checks against.
      const after = this.read(meta);
      for (const [cid, keys] of after) for (const [k, v] of keys) meta.wrote.get(cid)?.set(k, v.text);
    }
    if (meta) meta.seen = this.imports;
    this.sync();
    return { name: meta?.name ?? null, roots: meta ? [...meta.roots] : [], kept, by: [...by], sel: meta ? (redo ? meta.selAfter : meta.selBefore) : null };
  }

  // ---------- The Undo History list ----------

  /** For React (ui/store.ts's Signal): bumped when the list changes. */
  subscribe = (f: () => void) => { this.subs.add(f); return () => { this.subs.delete(f); }; };
  get = () => this.ver;

  /** The list: steps Undo can take back (oldest first), and steps Redo can put back (next first). */
  steps(): { undo: Step[]; redo: Step[] } {
    const row = (id: number): Step => {
      const m = this.metas.get(id);
      const parts = m ? partsOf(m.roots) : [];
      const name = m?.name ?? (parts.length ? `Change ${parts[0].replace(/\b\w/g, (x) => x.toUpperCase())}` : "Edit");
      return { id, name, at: m?.at ?? this.since };
    };
    return { undo: this.undos.map(row), redo: [...this.redos].reverse().map(row) };
  }

  /**
   * Goes back to just after step `id` (one on either list), or to the start
   * of this tab's history with null, by undoing or redoing step by step.
   * Returns what each run did, in order.
   */
  to(id: number | null): Done[] {
    const done: Done[] = [];
    for (let n = 0; n < 2 * MAX_STEPS + 10; n++) {
      const d = this.toward(id);
      if (!d) break;
      done.push(d);
    }
    return done;
  }

  /** One step of to(id): null once there (or when the step is gone from both lists). */
  toward(id: number | null): Done | null {
    if (id === null || this.undos.includes(id)) return (id !== null && this.undos.at(-1) === id) || !this.um.canUndo() ? null : this.undo();
    return this.redos.includes(id) ? this.redo() : null;
  }

  /** How many steps to(id) takes. */
  distance(id: number | null): number {
    if (id === null) return this.undos.length;
    const i = this.undos.indexOf(id);
    if (i >= 0) return this.undos.length - 1 - i;
    const j = this.redos.indexOf(id);
    return j >= 0 ? this.redos.length - j : 0;
  }

  /** A step joins its stack once, however many commits it took. */
  private put(isUndo: boolean, id: number) {
    const list = isUndo ? this.undos : this.redos;
    if (list.at(-1) !== id) list.push(id);
    if (list.length > MAX_STEPS) list.shift(); // Loro drops the oldest too
    this.changed();
  }
  /**
   * Lines the list up with Loro after an undo or a redo: a step a remote edit
   * split in two (a knob drag while someone else edits) is still on the stack.
   */
  private sync() {
    for (const [list, top, can] of [[this.undos, this.um.topUndoValue(), this.um.canUndo()], [this.redos, this.um.topRedoValue(), this.um.canRedo()]] as const) {
      if (!can) { list.length = 0; continue; }
      if (typeof top !== "number" || list.at(-1) === top) continue;
      const i = list.lastIndexOf(top);
      if (i >= 0) list.length = i + 1; else list.push(top);
    }
    this.changed();
  }
  private changed() {
    if (this.bumping) return;
    this.bumping = true;
    queueMicrotask(() => { this.bumping = false; this.ver++; this.subs.forEach((f) => f()); });
  }

  /**
   * Writes back each value a collaborator changed after this step (or after
   * its last undo or redo), out of the history. Returns how many.
   */
  private spare(meta: Meta, before: Map<string, Map<string, { text: string; v: unknown; editor: string | undefined }>>, by: Set<string>): number {
    const me = this.doc.peerIdStr;
    let n = 0;
    for (const [cid, keys] of before) {
      const m = this.map(cid);
      if (!m) continue;
      for (const [k, b] of keys) {
        const id = `${cid}\n${k}`;
        if (!meta.kept.has(id) && b.text === meta.wrote.get(cid)?.get(k)) continue;
        meta.kept.add(id);
        if (canon(m.get(k)) === b.text) continue;
        try {
          if (b.v === undefined) m.delete(k); else m.set(k, b.v as Value);
        } catch { continue; } // a container undo removed: nothing to keep it in
        n++;
        const who = b.editor && b.editor !== me ? this.peerName(b.editor) : null;
        if (who) by.add(who);
      }
    }
    if (n) this.doc.commit({ origin: `${QUIET.found}:kept` });
    return n;
  }

  // ---------- Bookkeeping ----------

  /** A quick run's own writes: what it left in the keys the step wrote. */
  private track(meta: Meta, ev: LoroEventBatch) {
    for (const e of ev.events) {
      const keys = e.diff.type === "map" ? meta.wrote.get(e.target) : undefined;
      if (!keys || e.diff.type !== "map") continue;
      for (const [k, v] of Object.entries(e.diff.updated)) if (keys.has(k) && !isContainer(v)) keys.set(k, canon(v));
    }
  }

  private record(meta: Meta, ev: LoroEventBatch) {
    for (const e of ev.events) {
      const root = e.path[0];
      if (typeof root === "string") meta.roots.add(root);
      if (e.diff.type !== "map") continue;
      let keys = meta.wrote.get(e.target);
      if (!keys) meta.wrote.set(e.target, keys = new Map());
      for (const [k, v] of Object.entries(e.diff.updated)) {
        if (isContainer(v)) continue; // a whole new map or list: Undo removes it, there is no older value to spare
        keys.set(k, canon(v));
      }
    }
  }
  private map(cid: string): LoroMap | null {
    try {
      const c = this.doc.getContainerById(cid as never);
      return c instanceof LoroMap && !c.isDeleted() ? c : null;
    } catch { return null; }
  }
  private read(meta: Meta) {
    const out = new Map<string, Map<string, { text: string; v: unknown; editor: string | undefined }>>();
    for (const [cid, keys] of meta.wrote) {
      const m = this.map(cid);
      if (!m) continue;
      const got = new Map<string, { text: string; v: unknown; editor: string | undefined }>();
      for (const k of keys.keys()) {
        const v = m.get(k);
        if (isContainer(v)) continue;
        got.set(k, { text: canon(v), v, editor: m.getLastEditor(k) });
      }
      out.set(cid, got);
    }
    return out;
  }
  /** Steps that fell off the history (MAX_STEPS) or were dropped by a new edit after undos. */
  private prune() {
    if (this.metas.size <= 2 * MAX_STEPS + 50) return;
    const live = new Set<number>();
    const ids = [...this.metas.keys()];
    // The newest ones cover both stacks.
    for (const id of ids.slice(-2 * MAX_STEPS - 10)) live.add(id);
    for (const id of [...this.undos, ...this.redos]) live.add(id);
    for (const id of ids) if (!live.has(id)) this.metas.delete(id);
  }
}
