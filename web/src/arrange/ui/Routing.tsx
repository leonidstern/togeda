// Audio From and Audio To on a mixer strip (Live's I/O section): what a take
// on this track records (the microphone or another track's output) and where
// the track plays (the master, another track or a return). Routes that would
// make a loop are greyed out; a route a collaborator's edit turned into a
// loop shows in red and plays to the master.

import { cx } from "../../ui/kit";
import type { Track } from "../model";
import { useApp } from "./ctx";
import { RECORDING } from "../features";

const sel = "w-full min-w-0 h-[18px] border-0 rounded-[4px] px-1 bg-ctl text-text text-[10px] disabled:opacity-40";
const lbl = "text-text3 text-[9px] font-semibold w-[18px] flex-none";

export function TrackIO({ t }: { t: Track }) {
  const { model, act, canEdit, rec } = useApp();
  if (t.kind !== "audio") return null;
  const routes = model.routes();
  const route = routes.get(t.id);
  const others = model.allTracks().filter((x) => x.id !== t.id);
  const from = t.input && others.some((x) => x.id === t.input) ? t.input : "";
  const warn = route?.problem === "loop"
    ? `${model.track(route.wanted)?.name ?? "That track"} would make a loop, so ${t.name} plays to the Master.`
    : route?.problem === "missing" ? "The track it played into was deleted, so it plays to the Master." : "";
  return (
    <div className="io w-full flex flex-col gap-[3px]" role="group" aria-label={`Input and output of ${t.name}`}>
      {RECORDING && <label className="flex items-center gap-1">
        <span className={lbl}>In</span>
        <select data-audio-from={t.id} aria-label={`Audio From for ${t.name}`} value={from} disabled={!canEdit() || rec.on}
          className={sel} onChange={(e) => act.audioFrom(t.id, e.target.value || null)}>
          <option value="">Mic</option>
          {others.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
        </select>
      </label>}
      <label className="flex items-center gap-1" data-info={warn || undefined}>
        <span className={lbl}>Out</span>
        <select data-audio-to={t.id} aria-label={`Audio To for ${t.name}`} value={route?.to ?? ""} disabled={!canEdit()}
          className={cx(sel, warn && "text-red shadow-[inset_0_0_0_1px_var(--color-red)]")}
          onChange={(e) => act.audioTo(t.id, e.target.value || null)}>
          <option value="">Master</option>
          {others.map((x) => <option key={x.id} value={x.id} disabled={!model.canRoute(t.id, x.id, routes)}>{x.name}</option>)}
        </select>
      </label>
    </div>
  );
}
