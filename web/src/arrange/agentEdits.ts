// Agents' edits and Revert (Leo 2026-11-28, "smart undo": the piano roll's
// "Not there yet", stage 1). Togeda's Undo takes back only your own edits, so
// an agent's edit (the headless `togeda` command line, midiOps.ts) is one Loro
// commit named "<agent>: <what>" ("Claude: Add Notes on Bass"), and Revert
// takes back exactly that commit: every value it set goes back to what it was
// before, and what it made goes away. A value someone changed after the agent
// is kept, as Undo keeps a collaborator's newer change. The caller makes the
// revert one Undo step, so Cmd+Z brings the agent's edit back.

import { LoroCounter, LoroMap, LoroTree, isContainer, type Container, type ContainerID, type Diff, type LoroDoc, type OpId, type PeerID } from "loro-crdt/web";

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
};

/** "<agent>: <what>" (the togeda command line names every commit so). Togeda's own commits ("restore …") have no colon. */
const NAMED = /^([\w .'-]{1,40}): (.+)$/s;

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
      if (!run) runs.set(key, run = { id: `${peer}@${c.counter}`, changes: [], by: m[1], what: m[2], at: c.timestamp * 1000, order: c.lamport });
      run.changes.push({ peer: c.peer, counter: c.counter, length: c.length, deps: c.deps });
      run.at = Math.max(run.at, c.timestamp * 1000);
      run.order = Math.max(run.order, c.lamport);
    }
  }
  return [...runs.values()].sort((a, b) => b.order - a.order);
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
