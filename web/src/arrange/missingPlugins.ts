// The song's plug-ins this computer's Togeda Bridge doesn't have (Pro Tools'
// Opening a Session with Missing Plugins, Leo 2026-10-29). Per person: what is
// missing depends on your own computer, and nothing goes into the song. A slot
// is missing when its plug-in isn't in Bridge's scan list, as Bridge decides
// (native/services/Bridge.cpp); while Bridge still scans the answer is unknown.
// A format hidden in Settings › Plug-ins only shortens the picker: its plug-ins
// are still installed and play, so they never count as missing.

import type { BridgeClient } from "./bridge/client";
import type { Model } from "./model";

export type MissingPlugin = { name: string; tracks: { id: string; name: string }[]; by: string[] };

/** null while it can't be known: Bridge not running or still reading its plug-ins. */
export function missingPlugins(model: Model, bridge: BridgeClient): MissingPlugin[] | null {
  if (bridge.state !== "ready" || bridge.scanning) return null;
  const out = new Map<string, MissingPlugin>();
  const main = model.masterTrack();
  const tracks = [...model.allTracks().map((t) => ({ id: t.id, t })), ...(main ? [{ id: "master", t: { ...main, name: "Main" } }] : [])];
  for (const { id, t } of tracks) {
    if (t.off) continue; // an inactive track loads nothing
    for (const s of t.fx) {
      if (bridge.installed(s.plugin)) continue;
      const m = out.get(s.plugin) ?? { name: s.name, tracks: [], by: [] };
      if (!m.tracks.some((x) => x.id === id)) m.tracks.push({ id, name: t.name });
      if (s.by && !m.by.includes(s.by)) m.by.push(s.by);
      out.set(s.plugin, m);
    }
  }
  return [...out.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** "Pro-Q 4 on Vocals and Bass" */
export function missingWhere(m: MissingPlugin): string {
  const names = m.tracks.map((t) => t.name);
  return `${m.name} on ${names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}` : names[0]}`;
}

/** How many plug-ins the song uses (for the line when Bridge isn't running). */
export function songPluginCount(model: Model): number {
  const main = model.masterTrack();
  return [...model.allTracks(), ...(main ? [main] : [])].filter((t) => !t.off).reduce((n, t) => n + t.fx.length, 0);
}
