// Agents' edits and Revert (Leo 2026-11-28, "smart undo": the piano roll's
// "Not there yet", stage 1). Togeda's Undo takes back only your own edits, so
// an agent's edit (the headless `togeda` command line, midiOps.ts) is one Loro
// commit named "<agent>: <what>" ("Claude: Add Notes on Bass"), and Revert
// takes back exactly that commit: every value it set goes back to what it was
// before, and what it made goes away. A value someone changed after the agent
// is kept, as Undo keeps a collaborator's newer change. The caller makes the
// revert one Undo step, so Cmd+Z brings the agent's edit back.

import type { Model } from "./model";
import { LoroCounter, LoroMap, LoroTree, isContainer, type Container, type ContainerID, type Diff, type LoroDoc, type OpId, type PeerID } from "loro-crdt/web";
import { appState } from "../appState";

/** One agent run (one command line, or one batch): every commit that carries its name. */
export type AgentEdit = {
  /** peer@counter of its first commit. */
  id: string;
  changes: { peer: PeerID; counter: number; length: number; deps: OpId[] }[];
  by: string; what: string;
  /** When, in ms (0 when the commits carry no time). */
  at: number;
  /** Its place in the history, newest highest (lamport). */
  order: number;
  /** A project the agent made: how many runs this one edit folds (foldBuild). */
  build?: number;
  /** The comment thread it was asked in (Ask Agent: the app's TOGEDA_THREAD, " (re: comment <id>)" on each commit). */
  thread?: string;
};

/** "<agent>: <what>" (the togeda command line names every commit so). Togeda's own commits ("restore …") have no colon. */
const NAMED = /^([\w .'-]{1,40}): (.+)$/s;
/** The thread an asked agent's commits answer (rec 4 of the comment menu page), at the end of the name. */
const RE = /\s\(re: comment ([\w-]{1,64})\)$/;
/** "<what>" and the thread it answers, from a commit's name after the agent's. */
export function threadOf(what: string): { what: string; thread?: string } {
  const r = RE.exec(what);
  return r ? { what: what.slice(0, r.index), thread: r[1] } : { what };
}

/**
 * The agents' edits in the project, newest first (not this browser's own):
 * the commits of one run carry one name ("Claude: notes Beat #a1 --add …"),
 * so commits by one peer with one name are one edit. `since` (ms) leaves out
 * older ones that carry a time.
 */
export function agentEdits(doc: LoroDoc, since = 0): AgentEdit[] {
  const runs = new Map<string, AgentEdit>();
  const me = doc.peerIdStr;
  for (const [peer, changes] of doc.getAllChanges()) {
    if (peer === me) continue;
    for (const c of changes) {
      const m = c.message ? NAMED.exec(c.message) : null;
      if (!m || (c.timestamp && c.timestamp * 1000 < since)) continue;
      const key = `${peer}|${c.message}`;
      let run = runs.get(key);
      if (!run) {
        const w = threadOf(m[2]);
        runs.set(key, run = { id: `${peer}@${c.counter}`, changes: [], by: m[1], what: readable(w.what), at: c.timestamp * 1000, order: c.lamport, ...(w.thread ? { thread: w.thread } : {}) });
      }
      run.changes.push({ peer: c.peer, counter: c.counter, length: c.length, deps: c.deps });
      run.at = Math.max(run.at, c.timestamp * 1000);
      run.order = Math.max(run.order, c.lamport);
    }
  }
  return [...runs.values()].sort((a, b) => b.order - a.order);
}

/**
 * A project an agent made (`togeda new`: meta `madeBy`) is one edit until a person edits it (Leo 2026-11-28, "not
 * useful info on new tracks"): its runs (arrange, the tracks, their plug-ins, patches, mixes) fold into "made
 * <project>", whose Revert takes the whole build back. Runs after a person's first edit stay one card each.
 */
export function foldBuild(doc: LoroDoc, list: AgentEdit[]): AgentEdit[] {
  const by = doc.getMap("meta").get("madeBy");
  if (typeof by !== "string" || list.length < 2) return list;
  // A person's edit: any commit without an agent's name (this window's own too) after the agents' first run (the
  // project's own start, before it, made by `togeda new`).
  const all = [...doc.getAllChanges().values()].flat(), named = (c: { message?: string }) => !!c.message && NAMED.test(c.message);
  const start = Math.min(...all.filter(named).map((c) => c.lamport));
  const person = Math.min(...all.filter((c) => !named(c) && c.lamport > start).map((c) => c.lamport));
  const build = list.filter((e) => e.order < person);
  if (build.length < 2) return list;
  const first = build.reduce((a, b) => (a.order <= b.order ? a : b));
  const name = doc.getMap("meta").get("name");
  // Its id names its newest run too: one more run is a new thread (a Keep of the build before it doesn't hide it).
  const last = build.reduce((a, b) => (a.order >= b.order ? a : b));
  const made: AgentEdit = { id: `${first.id}..${last.id}`, changes: build.flatMap((e) => e.changes), by, what: `made ${typeof name === "string" && name ? name : "this project"}`,
    at: Math.max(...build.map((e) => e.at)), order: Math.max(...build.map((e) => e.order)), build: build.length };
  return [made, ...list.filter((e) => !build.includes(e))].sort((a, b) => b.order - a.order);
}

/** A command line as a person reads it: notes given as JSON become "3 notes". */
export function readable(what: string): string {
  return what.replace(/'?\[\s*\{[^]*?\}\s*\]'?/g, (j) => { const n = (j.match(/"pitch"/g) ?? []).length; return n ? `${n} note${n === 1 ? "" : "s"}` : "…"; })
    .replace(/\s--(agent|by)\s+\S+/g, "").replace(/\s+/g, " ").trim();
}

const same = (a: unknown, b: unknown) => {
  if (isContainer(a) || isContainer(b)) return isContainer(a) && isContainer(b) && (a as Container).id === (b as Container).id;
  return JSON.stringify(a) === JSON.stringify(b);
};
const plain = (v: unknown) => (isContainer(v) ? undefined : v);

/**
 * Takes an agent's commit back in `doc` (no commit: the caller's undo.step
 * commits). `put` counts values put back and things removed, `kept` values
 * someone changed since (left as they are).
 */
export function revertEdit(doc: LoroDoc, e: AgentEdit): { put: number; kept: number } {
  let put = 0, kept = 0;
  // Newest commit first, each against the project as it was just before it.
  for (const c of [...e.changes].sort((a, b) => b.counter - a.counter)) {
    const r = revertChange(doc, c);
    put += r.put; kept += r.kept;
  }
  return { put, kept };
}

function revertChange(doc: LoroDoc, e: AgentEdit["changes"][number]): { put: number; kept: number } {
  const to: OpId[] = [{ peer: e.peer, counter: e.counter + e.length - 1 }];
  const diffs = doc.diff(e.deps, to, false) as [ContainerID, Diff][];
  const before = doc.forkAt(e.deps);
  let put = 0, kept = 0;
  // Values first, then the tracks it made (a track's own settings go with it).
  diffs.sort((a, b) => (a[1].type === "tree" ? 1 : 0) - (b[1].type === "tree" ? 1 : 0));
  for (const [cid, d] of diffs) {
    const now = doc.getContainerById(cid);
    if (!now || (now as { isDeleted?: () => boolean }).isDeleted?.()) continue;
    if (d.type === "map" && now instanceof LoroMap) {
      const old = before.getContainerById(cid) as LoroMap | undefined;
      for (const [k, v] of Object.entries(d.updated)) {
        if (!same(now.get(k), v)) { kept++; continue; }
        const was = old?.get(k);
        if (was === undefined) { now.delete(k); put++; }
        else if (!isContainer(was)) { now.set(k, plain(was) as never); put++; }
        else kept++; // a whole part replaced (no Togeda edit does this)
      }
    } else if (d.type === "tree" && now instanceof LoroTree) {
      for (const it of d.diff) {
        if (it.action === "create") {
          if (now.has(it.target) && !now.isNodeDeleted(it.target)) { now.delete(it.target); put++; }
        } else if (it.action === "move") {
          const node = now.getNodeByID(it.target);
          if (node && node.parent()?.id === it.parent) { now.move(it.target, it.oldParent, it.oldIndex); put++; } else kept++;
        } else kept++; // a deleted track or group: Trash and versions bring those back
      }
    } else if (d.type === "counter" && now instanceof LoroCounter) {
      now.decrement(d.increment);
      put++;
    } else kept++;
  }
  before.free?.();
  return { put, kept };
}

/**
 * Where an agent's edit changed the music: per track, the bars (timeline
 * ticks, whole bars) of the notes it wrote or took out, or of each clip it
 * made, moved or changed otherwise. Kept per edit id (its diff is fixed).
 */
const placesMemo = new Map<string, { track: string; s: number; e: number }[]>();
/** `whole`: a track's own settings changed (fader, plug-ins), so the place is all its clips: Listen plays it, no pin goes there. */
export type EditPlace = { track: string; s: number; e: number; whole?: boolean };
export function editPlaces(doc: LoroDoc, model: Model, e: AgentEdit): EditPlace[] {
  const got = placesMemo.get(e.id);
  if (got) return got;
  const byCid = new Map<string, string>();
  for (const id of model.clipMap.keys()) { const m = model.clipMap.get(id); if (isContainer(m)) byCid.set((m as Container).id, id); }
  const out: EditPlace[] = [];
  const whole = (id: string) => { const c = model.clipById(id); if (c) out.push({ track: c.span.t, s: c.span.s, e: model.clipEnd(c) }); };
  const tracksDone = new Set<string>();
  const trackWhole = (node: string) => {
    const id = model.node(node)?.data.get("id"), t = typeof id === "string" ? id : node;
    if (tracksDone.has(t) || !model.track(t)) return; // Main and returns play everything: no bars of their own
    tracksDone.add(t);
    const cs = model.clips().filter((c) => c.span.t === t && !c.lane);
    if (cs.length) out.push({ track: t, s: Math.min(...cs.map((c) => c.span.s)), e: Math.max(...cs.map((c) => model.clipEnd(c))), whole: true });
  };
  for (const ch of e.changes) {
    const to: OpId[] = [{ peer: ch.peer, counter: ch.counter + ch.length - 1 }];
    for (const [cid, d] of doc.diff(ch.deps, to, false) as [ContainerID, Diff][]) {
      if (d.type !== "map") continue;
      if (cid === model.clipMap.id) { for (const k of Object.keys(d.updated)) whole(k); continue; }
      const clipId = byCid.get(cid);
      const c = clipId ? model.clipById(clipId) : undefined;
      if (!c) {
        // A track's own settings (fader, pan, mute, plug-ins and their settings: Leo 2026-11-30, "not sure if before
        // after works" on a fader edit): the bars its clips play in, so Listen and the card's place have something.
        const path = doc.getPathToContainer(cid);
        if (path?.[0] === "structure" && typeof path[1] === "string") trackWhole(path[1]);
        continue;
      }
      for (const [k, v] of Object.entries(d.updated)) {
        if (k.startsWith("n:") && Array.isArray(v) && c.notes) {
          const [, t, len] = v as number[];
          out.push({ track: c.span.t, s: model.midiTickOnTimeline(c, t), e: model.midiTickOnTimeline(c, t + len) });
        } else whole(c.id);
      }
    }
  }
  // Whole bars, joined where they touch on a track.
  const map = model.tempoMap(), bars: EditPlace[] = out.map((x) => ({ track: x.track, s: map.tickOfBar(Math.floor(map.barAt(x.s) + 1e-9)), e: map.tickOfBar(Math.ceil(map.barAt(x.e) - 1e-9)), ...(x.whole ? { whole: true } : {}) }))
    .filter((x) => x.e > x.s).sort((a, b) => (a.track < b.track ? -1 : a.track > b.track ? 1 : a.s - b.s));
  const joined: EditPlace[] = [];
  for (const x of bars) {
    const last = joined.at(-1);
    if (last && last.track === x.track && x.s <= last.e) { last.e = Math.max(last.e, x.e); if (!x.whole) delete last.whole; } else joined.push({ ...x });
  }
  placesMemo.set(e.id, joined);
  return joined;
}

/** Tracks and plug-ins an edit added ("<track>|<slot key>"), from its commits. */
const addsMemo = new Map<string, { tracks: string[]; slots: string[] }>();
export function editAdds(doc: LoroDoc, model: Model, e: AgentEdit): { tracks: string[]; slots: string[] } {
  const got = addsMemo.get(e.id);
  if (got) return got;
  const tracks = new Set<string>(), slots = new Set<string>();
  const trackOf = (node: string) => { const id = model.node(node)?.data.get("id"); return typeof id === "string" ? id : node; };
  for (const ch of e.changes) {
    const to: OpId[] = [{ peer: ch.peer, counter: ch.counter + ch.length - 1 }];
    for (const [cid, d] of doc.diff(ch.deps, to, false) as [ContainerID, Diff][]) {
      if (d.type === "tree") { for (const x of d.diff) if (x.action === "create") tracks.add(trackOf(x.target)); continue; }
      if (d.type !== "map") continue;
      const path = doc.getPathToContainer(cid);
      // A plug-in is a map at the track node's "fx:<key>" (Model.fxNode); a new one comes as a container there.
      if (path?.length !== 2 || path[0] !== "structure" || typeof path[1] !== "string") continue;
      for (const [k, v] of Object.entries(d.updated)) if (k.startsWith("fx:") && isContainer(v)) slots.add(`${trackOf(path[1])}|${k.slice(3)}`);
    }
  }
  const out = { tracks: [...tracks], slots: [...slots].filter((x) => !tracks.has(x.split("|")[0])) };
  addsMemo.set(e.id, out);
  return out;
}

// ---------- What's still open: not kept, not reverted ----------

const DAY = 24 * 3600 * 1000;
/** Edits reverted on this page (the bar's Revert, Edit › Revert Last Agent Edit). */
const reverted = new Set<string>();
export function markReverted(ids: string[]) { for (const id of ids) reverted.add(id); stamp++; }
/** Changes whenever an edit is kept or reverted here (the Comments panel reads its threads again). */
let stamp = 0;
export const agentStamp = () => stamp;
/**
 * Keep, Revert and Keep Take, kept in the project (Leo 2026-11-28, taste ear 5): `togeda taste learn` measures
 * each one (the edit's bars before and after, or the kept take against the others) and learns what the person
 * keeps. A list in the song (`agentDecisions`), so a revert's record goes with its Undo step.
 */
export type AgentDecision = { kind: "keep" | "revert" | "take"; edit?: string; by: string; what: string; at: number; before?: OpId[]; comment?: string; reply?: string; kept?: string };
export function noteDecision(doc: LoroDoc, d: AgentDecision) { doc.getList("agentDecisions").push(d); }
export function decisionsOf(doc: LoroDoc): AgentDecision[] { return doc.getList("agentDecisions").toJSON() as AgentDecision[]; }
const keptKey = (project: string) => `togeda.agentKept.${project}`;
const kept = new Map<string, string[]>();
/** Edits kept with Keep (by id), this browser's own memory. */
export function keptOf(project: string): string[] {
  let k = kept.get(project);
  if (!k) { try { k = JSON.parse(appState.getItem(keptKey(project)) ?? "[]") as string[]; } catch { k = []; } kept.set(project, k); }
  return k;
}
export function keepEdits(project: string, ids: string[]) {
  const next = [...keptOf(project), ...ids].slice(-500);
  kept.set(project, next);
  stamp++;
  try { appState.setItem(keptKey(project), JSON.stringify(next)); } catch { /* private window */ }
}
let openMemo: { key: string; list: AgentEdit[] } | null = null;
/** The agents' edits of the last day that nobody has kept or reverted here, newest first (read again only when something changed). */
export function openAgentEdits(doc: LoroDoc, project: string): AgentEdit[] {
  const k = keptOf(project);
  const key = `${project}|${JSON.stringify(doc.oplogFrontiers())}|${Math.floor(Date.now() / 60000)}|${k.length}|${reverted.size}`;
  // As the Comments panel lists them: an agent-made project's build as one (foldBuild). The command line's
  // decisions (taste decide) still see each run.
  if (openMemo?.key !== key) openMemo = { key, list: foldBuild(doc, agentEdits(doc, Date.now() - DAY)).filter((e) => !reverted.has(e.id) && !k.includes(e.id)) };
  return openMemo.list;
}
