// Revert for agents' edits (Leo 2026-11-28, "smart undo", ../agentEdits.ts).
// The edits show as threads in the Comments panel (ui/Collab.tsx, since
// "agent edits in Comments"), with Revert and Keep; Edit › Revert Last Agent
// Edit too. A revert is one Undo step, so Cmd+Z brings the agent's edit back.
// Values someone changed after the agent stay, and the toast says how many.

import { markReverted, revertEdit, type AgentEdit } from "../agentEdits";
import { useApp } from "./ctx";



/** Takes these agent edits back, newest first, as one Undo step; returns what to say. */
export function revertAgentEdits(app: ReturnType<typeof useApp>, list: AgentEdit[]): string {
  const { model, undo } = app;
  let put = 0, kept = 0;
  const name = list.length === 1 ? `Revert ${list[0].by}: ${list[0].what}` : `Revert ${list.length} Agent Edits`;
  undo.step(name, () => {
    for (const e of list) { const r = revertEdit(model.doc, e); put += r.put; kept += r.kept; }
    model.doc.commit();
  });
  markReverted(list.map((e) => e.id));
  const what = list.length === 1 ? `${list[0].by}: ${list[0].what}` : `${list.length} agent edits`;
  return put === 0 && kept > 0 ? `Nothing to revert in ${what}: everything it changed was changed again since.`
    : `Reverted ${what}.${kept ? ` Kept ${kept} newer change${kept === 1 ? "" : "s"}.` : ""} Cmd+Z brings it back.`;
}
