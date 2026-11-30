// Revert for agents' edits (Leo 2026-11-28, "smart undo", ../agentEdits.ts).
// The edits show as threads in the Comments panel (ui/Collab.tsx, since
// "agent edits in Comments"), with Revert and Keep; Edit › Revert Last Agent
// Edit too. A revert is one Undo step, so Cmd+Z brings the agent's edit back.
// Values someone changed after the agent stay, and the toast says how many.

import { editPlaces, markReverted, noteDecision, revertEdit, type AgentEdit } from "../agentEdits";
import { sayEdit } from "../agentSay";
import { Model, type Note } from "../model";
import { useApp } from "./ctx";



/** Takes these agent edits back, newest first, as one Undo step; returns what to say. */
export function revertAgentEdits(app: ReturnType<typeof useApp>, list: AgentEdit[]): string {
  const { model, undo } = app;
  let put = 0, kept = 0;
  const said = list.length === 1 ? sayEdit(list[0].what, model).say : "";
  const name = list.length === 1 ? `Revert ${list[0].by}: ${said}` : `Revert ${list.length} Agent Edits`;
  undo.step(name, () => {
    for (const e of list) { const r = revertEdit(model.doc, e); put += r.put; kept += r.kept; }
    for (const e of list) noteDecision(model.doc, { kind: "revert", edit: e.id, by: e.by, what: e.what, at: Date.now() });
    model.doc.commit();
  });
  markReverted(list.map((e) => e.id));
  const what = list.length === 1 ? `${list[0].by}: ${said}` : `${list.length} agent edits`;
  return put === 0 && kept > 0 ? `Nothing to revert in ${what}: everything it changed was changed again since.`
    : `Reverted ${what}.${kept ? ` Kept ${kept} newer change${kept === 1 ? "" : "s"}.` : ""} Cmd+Z brings it back.`;
}

/**
 * The project as it is now without an agent's edit (Leo 2026-11-28, live agent edits 3): take A of Before / After,
 * what the engine plays while Before is on. A copy: the edit is reverted there, never in the project.
 */
export function withoutEdit(model: Model, e: AgentEdit | AgentEdit[]): Model {
  const fork = model.doc.fork();
  // Several runs of one ask (a chat entry's Before): newest first, as Revert All takes them back.
  for (const x of [e].flat().sort((a, b) => b.order - a.order)) revertEdit(fork, x);
  fork.commit();
  return new Model(fork as never, "before");
}

/**
 * What an agent's edit changed, as it was before it (Before / After on its thread, Leo 2026-11-28 "can hear
 * loops on changes?"): the notes of every MIDI clip on the tracks it touched, read from the project as it was
 * just before its first commit. A clip it made plays nothing. Kept per edit.
 */
const beforeMemo = new Map<string, Map<string, Note[]>>();
export function notesBefore(model: Model, e: AgentEdit): Map<string, Note[]> {
  const got = beforeMemo.get(e.id);
  if (got) return got;
  const first = [...e.changes].sort((a, b) => a.counter - b.counter)[0];
  const fork = model.doc.forkAt(first.deps);
  const then = new Model(fork as never, "before");
  const tracks = new Set(editPlaces(model.doc, model, e).map((x) => x.track));
  const out = new Map<string, Note[]>();
  for (const c of model.clips()) if (c.notes && tracks.has(c.span.t)) out.set(c.id, then.clipById(c.id)?.notes ?? []);
  beforeMemo.set(e.id, out);
  return out;
}

/** The same for several runs: each clip's notes from before the first run that touched it. */
export function notesBeforeAll(model: Model, list: AgentEdit[]): Map<string, Note[]> {
  const out = new Map<string, Note[]>();
  for (const e of [...list].sort((a, b) => a.order - b.order)) for (const [k, v] of notesBefore(model, e)) if (!out.has(k)) out.set(k, v);
  return out;
}
