// Safe mode (native engine spec, idea 8: Ardour's "Safe Mode: Disable all
// Plugins"). When Togeda Bridge closes twice in a row while loading this
// song's plug-ins, one of them likely crashes it: the song opens with its
// plug-ins off and this bar says which one was loading. Keep Off or Load
// Plug-ins; the Audio menu turns safe mode on and off later.

import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { useApp } from "./ctx";
import { BRIDGE_START } from "../bridge/name";

export function SafeBar() {
  const { bridge, model, ui } = useApp();
  useSignal(ui);
  const ask = bridge.safeAsk;
  if (!ask) return null;
  const track = ask.track ? model.track(ask.track)?.name : undefined;
  const what = ask.plugin ? `${ask.plugin}${track ? ` on ${track}` : ""}` : track ? `the plug-ins on ${track}` : null;
  return (
    <div id="safe-bar" role="status" className="flex-none flex flex-wrap items-center gap-x-2.5 gap-y-1.5 px-3 py-1.5 bg-fill-2 border-b border-edge text-sm">
      <span className="min-w-0 flex-1">
        {BRIDGE_START} closed twice while loading this song's plug-ins{what ? `, the last time at ${what}` : ""}.
        They're off for now, so the project plays without them.
      </span>
      <Push small data-safe="keep" onPress={() => bridge.keepSafe()}>Keep Off</Push>
      <Push small primary data-safe="load" onPress={() => bridge.setSafe(false)}>Load Plug-ins</Push>
    </div>
  );
}
