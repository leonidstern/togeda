// Agents' edits, with Revert (Leo 2026-11-28, "smart undo", ../agentEdits.ts):
// when an agent (the headless `togeda` command line) has changed the project,
// a bar under the toolbar names each edit and who made it. Revert takes one
// back, Revert All takes back every one listed, Keep clears the bar. A revert
// is one Undo step, so Cmd+Z brings the agent's edit back. Values someone
// changed after the agent stay, and the toast says how many.

import { useState } from "react";
import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { editPlaces, keepEdits, markReverted, openAgentEdits, revertEdit, type AgentEdit } from "../agentEdits";
import { useApp } from "./ctx";


/** "2 min ago", "just now". */
function ago(ms: number): string {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 45) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  return `${h} h ago`;
}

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

export function AgentBar() {
  const app = useApp();
  const { model, ui, canEdit, toast, projectId } = app;
  useSignal(ui);
  const project = projectId();
  const [, redraw] = useState(0);
  const [open, setOpen] = useState(false);
  const list = openAgentEdits(model.doc, project);
  if (!list.length || !canEdit()) return null;
  const keep = () => { keepEdits(project, list.map((e) => e.id)); app.act.invalidate(); redraw((n) => n + 1); };
  const revert = (l: AgentEdit[]) => {
    toast(revertAgentEdits(app, l));
    app.act.invalidate();
  };
  const who = [...new Set(list.map((e) => e.by))].join(", ");
  // Where it changed the music, as the tint on the timeline shows it: "Bass, bars 5-8".
  const placesText = (e: AgentEdit) => {
    const map = model.tempoMap();
    const ps = editPlaces(model.doc, model, e).slice(0, 3).map((x) => {
      const a = Math.round(map.barAt(x.s)) + 1, b = Math.round(map.barAt(x.e));
      return `${model.track(x.track)?.name ?? "a track"}, ${b > a ? `bars ${a}–${b}` : `bar ${a}`}`;
    });
    return ps.length ? ` · ${ps.join("; ")}` : "";
  };
  const shown = open ? list : list.slice(0, 3);
  return (
    <div id="agent-bar" role="status" className="flex-none flex flex-col gap-1 px-3 py-1.5 bg-seg border-b border-line text-sm">
      <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
        <span className="min-w-0 flex-1">{who} changed the project: {list.length === 1 ? "1 edit" : `${list.length} edits`}.</span>
        {list.length > 3 && <Push small data-agent-more onPress={() => setOpen(!open)}>{open ? "Show Fewer" : `Show All ${list.length}`}</Push>}
        {list.length > 1 && <Push small data-agent-revert-all onPress={() => revert(list)}>Revert All</Push>}
        <Push small data-agent-keep onPress={keep}>Keep</Push>
      </div>
      {shown.map((e) => (
        <div key={e.id} data-agent-edit={e.id} className="flex items-center gap-2.5 min-w-0">
          <span className="min-w-0 flex-1 text-text2"><span className="text-text">{e.by}</span> · {e.what}{placesText(e)}{e.at ? ` · ${ago(e.at)}` : ""}</span>
          <Push small data-agent-revert={e.id} onPress={() => revert([e])}>Revert</Push>
        </div>
      ))}
    </div>
  );
}
