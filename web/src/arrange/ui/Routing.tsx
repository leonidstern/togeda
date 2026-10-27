// Audio From and Audio To on a mixer strip (Live's I/O section): what a take
// on this track records (the microphone or another track's output) and where
// the track plays (the master, another track or a return). Routes that would
// make a loop are greyed out; a route a collaborator's edit turned into a
// loop shows in red and plays to the master.

import { Select } from "../../ui/kit";
import type { Track } from "../model";
import { useApp } from "./ctx";
import { RECORDING } from "../features";

const lbl = "text-text3 text-[9px] font-medium w-[18px] flex-none";

export function TrackIO({ t }: { t: Track }) {
  const { model, act, canEdit, rec } = useApp();
  if (t.kind !== "audio") return null;
  const routes = model.routes();
  const route = routes.get(t.id);
  const others = model.allTracks().filter((x) => x.id !== t.id);
  const from = t.input && others.some((x) => x.id === t.input) ? t.input : "";
  const warn = route?.problem === "loop"
    ? `${model.track(route.wanted)?.name ?? "That track"} would make a loop, so ${t.name} plays to the Main track.`
    : route?.problem === "missing" ? "The track it played into was deleted, so it plays to the Main track." : "";
  return (
    <div className="io w-full flex flex-col gap-[3px]" role="group" aria-label={`Input and output of ${t.name}`}>
      {RECORDING && <div className="flex items-center gap-1">
        <span className={lbl}>In</span>
        <Select small lazy className="flex-1" data-audio-from={t.id} label={`Audio From for ${t.name}`} value={from} isDisabled={!canEdit() || rec.on}
          onChange={(v) => act.audioFrom(t.id, v || null)}
          options={[{ id: "", label: "Mic" }, ...others.map((x) => ({ id: x.id, label: x.name }))]} />
      </div>}
      <div className="flex items-center gap-1" data-info={warn || undefined}>
        <span className={lbl}>Out</span>
        <Select small lazy className="flex-1" data-audio-to={t.id} label={`Audio To for ${t.name}`} value={route?.to ?? ""} isDisabled={!canEdit()}
          invalid={!!warn} onChange={(v) => act.audioTo(t.id, v || null)}
          options={[{ id: "", label: "Main" }, ...others.map((x) => ({ id: x.id, label: x.name, disabled: !model.canRoute(t.id, x.id, routes) }))]} />
      </div>
    </div>
  );
}
