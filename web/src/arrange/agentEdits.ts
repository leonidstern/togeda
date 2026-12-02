// Agents' edits as the listen view reads them (the Chat lists them as plain messages; Revert and Keep are the Togeda
// app's now). An agent's edit (the headless `togeda` command line) is one Loro commit named "<agent>: <what>"
// ("Claude: Add Notes on Bass"); commits by one peer with one name are one edit.

import type { Model } from "./model";
import { isContainer, type Container, type ContainerID, type Diff, type LoroDoc, type OpId, type PeerID } from "loro-crdt/web";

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

// ---------- What's still open ----------

const DAY = 24 * 3600 * 1000;
let openMemo: { key: string; list: AgentEdit[] } | null = null;
/** The agents' edits of the last day, newest first (read again only when the project changed). */
export function openAgentEdits(doc: LoroDoc, project: string): AgentEdit[] {
  const key = `${project}|${JSON.stringify(doc.oplogFrontiers())}|${Math.floor(Date.now() / 60000)}`;
  // As the Comments panel lists them: an agent-made project's build as one (foldBuild).
  if (openMemo?.key !== key) openMemo = { key, list: foldBuild(doc, agentEdits(doc, Date.now() - DAY)) };
  return openMemo.list;
}
