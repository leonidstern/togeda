// New things stay quiet while an agent builds them (Leo 2026-11-30, "when adding new mute it maybe until done", "do
// recs" 1 and 2): a track an agent's edit added plays muted, and a plug-in it added to a track that was there plays
// bypassed, for this person only, until the agent is done. Done is the end of its Ask Agent run for edits asked in
// a thread, else 10 s without a new run of its (songMerge.ts agentBusy). Nothing is written to the project: the
// engine and the plug-in host hear it so, as Before/After works (engine.ts LocalPlayState `held`, bridge `held`).

import { agentAsked, agentWorking } from "./agentAsk";
import { editAdds, openAgentEdits } from "./agentEdits";
import type { Model } from "./model";
import { agentBusy } from "./songMerge";

export type Held = {
  /** Tracks muted for now, with the agent that's still at them. */
  tracks: Map<string, string>;
  /** Plug-ins bypassed for now ("<track>|<slot key>"), with the agent. */
  slots: Map<string, string>;
  /** What changes when the set changes (to redraw and resync only then). */
  key: string;
};
export const NOTHING_HELD: Held = { tracks: new Map(), slots: new Map(), key: "" };

/** A run's commit time and the page's arrival time differ by the folder read: an edit this much older still counts. */
const SLACK_MS = 30_000;

export function heldByAgents(model: Model, project: string, now = Date.now()): Held {
  const tracks = new Map<string, string>(), slots = new Map<string, string>();
  for (const e of openAgentEdits(model.doc, project)) {
    if (e.build) continue; // a project an agent made: the whole thing is new, and muting it all helps nobody
    // Asked from this window (Ask Agent): until its run ends. Else (a terminal's agent): while its runs keep coming.
    const askedHere = !!e.thread && (agentWorking(e.thread) || agentAsked(e.thread));
    const since = askedHere ? (agentWorking(e.thread!) ? 0 : null) : agentBusy(e.by, now);
    if (since === null || (e.at && e.at < since - SLACK_MS)) continue;
    const adds = editAdds(model.doc, model, e);
    for (const t of adds.tracks) if (model.track(t)) tracks.set(t, e.by);
    for (const s of adds.slots) {
      const [t, k] = s.split("|");
      if (model.track(t)?.fx.some((f) => f.key === k) || model.masterTrack()?.id === t) slots.set(s, e.by);
    }
  }
  if (!tracks.size && !slots.size) return NOTHING_HELD;
  return { tracks, slots, key: `${[...tracks.keys()].sort().join()}/${[...slots.keys()].sort().join()}` };
}
