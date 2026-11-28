// Opening a project in the Mac app waits for its plug-ins (Leo 2026-11-28: after opening the demo
// score, 11 Omnisphere and a reverb each restoring a patch and its samples, the window stuttered
// for seconds; "load plug-ins first, show a loader with progress, then the whole UI"). The loader
// (arrange.html's #boot on a page load, ui/ProjectLoader.tsx on a switch in the page) stays up and
// counts them; the arrangement shows once every plug-in has loaded or given up (failed, missing,
// too many), or after WAIT_MS, when the rest go on loading behind the arrangement as before.
// A browser tab doesn't wait: the plug-ins run in the app there, and the page never stutters for them.

import type { BridgeClient } from "./bridge/client";
import type { Model } from "./model";

export type OpenProgress = { done: number; total: number; name: string };

/** Longest the loader waits for plug-ins. A plug-in that hangs has its own timeouts; this is the last word. */
export const WAIT_MS = 60_000;
/** Longest it waits for the plug-in host to answer at all (it's part of the app: normally at once). */
export const READY_MS = 5_000;

/**
 * The plug-ins the project plays through the plug-in host and how many of them are done loading
 * (anything but "loading": ok, failed, missing…), with the name of one still loading. Null while
 * the host isn't connected.
 */
export function pluginProgress(bridge: Pick<BridgeClient, "state" | "chains" | "safe" | "noLink">, model: Pick<Model, "fxTracks">): OpenProgress | null {
  if (bridge.state !== "ready") return null;
  let done = 0, total = 0, name = "";
  if (bridge.safe) return { done, total, name }; // safe mode: no plug-ins this time
  for (const t of model.fxTracks()) {
    if (!t.fx.length || bridge.noLink(t.id)) continue; // a track past the engine's links plays dry: nothing to wait for
    const chain = bridge.chains.get(t.id);
    for (const s of t.fx) {
      total++;
      const st = chain?.slots.find((x) => x.key === s.key)?.status;
      if (st && st !== "loading") done++;
      else name ||= s.name || s.plugin;
    }
  }
  return { done, total, name };
}

/** The loader's second line. */
export const progressText = (p: OpenProgress | null) =>
  !p ? "" : p.total ? `Loading plug-ins: ${Math.min(p.done + 1, p.total)} of ${p.total}${p.name ? ` (${p.name})` : ""}` : "";

/**
 * Resolves once the project's plug-ins are done loading (pluginProgress), the host isn't there,
 * or after WAIT_MS; `show` gets each new count. `gone()` true: another project took over, stop.
 */
export function waitForPlugins(o: {
  progress: () => OpenProgress | null;
  bridgeState: () => string;
  show: (p: OpenProgress | null) => void;
  gone?: () => boolean;
  now?: () => number;
  every?: number;
}): Promise<void> {
  const now = o.now ?? (() => performance.now());
  const start = now();
  let last = "";
  return new Promise((done) => {
    const tick = () => {
      if (o.gone?.()) return done();
      const p = o.progress(), t = now() - start;
      const key = p ? `${p.done}/${p.total}/${p.name}` : "";
      if (key !== last) { last = key; o.show(p); }
      // No host yet: the page connects to it right after the engine loads, so "off" is a moment before connecting.
      if (!p && (o.bridgeState() === "unreachable" || t > READY_MS)) return done();
      // Its chains come a moment after it's ready: a project with plug-ins counts them as loading until then.
      if (p && p.done >= p.total) return done();
      if (t > WAIT_MS) return done();
      setTimeout(tick, o.every ?? 100);
    };
    tick();
  });
}
