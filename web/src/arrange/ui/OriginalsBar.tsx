// Download Originals (Leo 2026-11-09, cloud upload pick 9): in the Togeda
// window a shared project with more than 2 GB of originals not on this Mac
// yet asks before they come down. The project plays from quick copies
// meanwhile, and exports use them too (the Export window says so). Not Now
// hides the bar for this visit; the Export window still offers it.

import { useState } from "react";
import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { useApp } from "./ctx";

export const gbText = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`);

export function OriginalsBar() {
  const { media, ui, act } = useApp();
  useSignal(ui);
  const [closed, setClosed] = useState(false);
  const held = media.originalsHeld();
  if (closed || !held) return null;
  return (
    <div id="originals-bar" role="status" className="flex-none flex flex-wrap items-center gap-x-2.5 gap-y-1.5 px-3 py-1.5 bg-fill-2 border-b border-edge text-sm">
      <span className="min-w-0 flex-1">
        This project's original audio is {gbText(held.bytes)} ({held.files} file{held.files === 1 ? "" : "s"}). It plays from quick copies until you download the originals.
      </span>
      <Push small primary data-originals-download onPress={() => act.downloadOriginals()}>Download Originals</Push>
      <Push small data-originals-later onPress={() => setClosed(true)}>Not Now</Push>
    </div>
  );
}
