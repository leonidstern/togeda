// Plug-ins this computer doesn't have, said once when the project opens
// (Pro Tools' Opening a Session with Missing Plugins, Leo 2026-10-29): which
// ones and where, and that those tracks play without them. Close hides it for
// this visit; the Audio menu keeps the list. Information only, never a gate.

import { useState } from "react";
import { Button } from "react-aria-components";
import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { isMac } from "../keys";
import { missingPlugins, missingWhere } from "../missingPlugins";
import { useApp } from "./ctx";

const HERE = isMac ? "this Mac" : "this computer";

export function MissingBar() {
  const { bridge, model, ui, act } = useApp();
  useSignal(ui);
  const [closed, setClosed] = useState(false);
  const [list, setList] = useState(false);
  const missing = missingPlugins(model, bridge);
  if (closed || !missing?.length) return null;
  const n = missing.length, onTracks = new Set(missing.flatMap((m) => m.tracks.map((t) => t.id))).size;
  const words = missing.slice(0, 3).map(missingWhere).join(", ") + (n > 3 ? `, and ${n - 3} more` : "");
  return (
    <div id="missing-bar" role="status" className="flex-none flex flex-col gap-1.5 px-3 py-1.5 bg-fill-2 border-b border-edge text-sm">
      <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
        <span className="min-w-0 flex-1">
          {n === 1 ? "1 plug-in isn't" : `${n} plug-ins aren't`} on {HERE}: {words}. {onTracks === 1 ? "That track plays" : "Those tracks play"} without {n === 1 ? "it" : "them"}.
          Install {n === 1 ? "it" : "them"}, or ask whoever added {n === 1 ? "it" : "them"} to Commit Track.
        </span>
        <Push small data-missing-list onPress={() => setList(!list)}>{list ? "Hide List" : "Show List"}</Push>
        <Push small data-missing-close onPress={() => setClosed(true)}>Close</Push>
      </div>
      {list && (
        <div className="flex flex-col -mx-1">
          {missing.flatMap((m) => m.tracks.map((t) => (
            <Button key={`${m.name}|${t.id}`} data-missing={m.name} onPress={() => { act.selectTrack(t.id); act.setDetail("track"); }}
              className="text-left px-1 py-0.5 border-0 rounded-1 bg-transparent text-fg cursor-default outline-none hover:bg-white/6 data-focus-visible:bg-white/10"
              data-info="Opens this track in Track View">
              {m.name}<span className="text-fg-2"> · {t.name}{m.by.length ? ` · added by ${m.by.join(", ")}` : ""}</span>
            </Button>
          )))}
        </div>
      )}
    </div>
  );
}
