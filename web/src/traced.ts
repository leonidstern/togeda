// Togeda's own feedback trace (web/src/trace/, issue #218): one for the page,
// with the browser's details and the build. The api calls (account.ts), the
// sheets (ui/kit.tsx) and the project page (arrange/main.tsx) tell it what
// happens; Send Feedback (arrange/ui/Feedback.tsx) sends a bundle of it only
// when the person presses Send.

import { PROTOCOL } from "./protocol";
import { browserEnv, layoutLines, SessionStore, watchEffects, watchErrors, watchKeys, watchLayout, watchPopups, watchPresses, watchSlow } from "./trace/browser";
import { drawLines, watchCanvas2D, watchCanvasKit, watchTiming } from "./trace/senses";
import { createTrace } from "./trace/trace";

export { pathTemplate } from "./apiPath";

const BUILD = typeof document !== "undefined" ? document.querySelector<HTMLMetaElement>('meta[name="togeda-build"]')?.content ?? "dev" : "dev";

/** What the page says keeps it busy (playing): the draw sense samples no frame then (arrange/main.tsx sets it). */
export const traceBusy: { playing?: () => boolean } = {};
const busy = () => !!traceBusy.playing?.();

export const trace = createTrace(() => ({ ...browserEnv(), protocol: PROTOCOL, page: location.pathname.split("/")[1] || "home" }), BUILD);

if (typeof window !== "undefined") {
  watchErrors(trace);
  watchSlow(trace);
  watchTiming(trace);
  watchCanvas2D(3000, busy);
  watchKeys(trace);
  watchPresses(trace);
  const screen = () => [...layoutLines(), ...drawLines()];
  watchLayout(trace, 4000, screen);
  watchEffects(trace);
  trace.layout(screen);
  if (document.body) watchPopups(trace);
  else addEventListener("DOMContentLoaded", () => watchPopups(trace), { once: true });
}

let store: SessionStore | null = null;
let unsink = () => {};
/** A project opened in this page: its events also go to this browser's session store (the last 7 days). */
export function traceProject(project: string) {
  if (store?.project === project) return;
  store?.stop();
  unsink();
  const s = (store = new SessionStore(project));
  unsink = trace.sink((e) => s.add(e));
  trace.event("open", { project });
}
/** The timeline's CanvasKit, so the trace knows what it draws (the draw sense; a frame sampled about every 3 s while idle and stopped). */
export const traceCanvasKit = (ck: unknown) => { if (typeof window !== "undefined") watchCanvasKit(ck, 3000, busy); };
/**
 * Headless runs (agents: web/scripts/agent/, the Mac app's DAW_HEADLESS):
 * the page as text for an agent that has no screen. The app sets
 * window.__togedaHeadless before the page starts; elsewhere nothing here runs.
 * The project page fills in `project` (arrange/main.tsx).
 */
export const agentHook: { project?: () => unknown; bringIn?: (song: string, sounds: { name: string; data: string }[]) => Promise<string> } = {};
if (typeof window !== "undefined" && (window as { __togedaHeadless?: unknown }).__togedaHeadless) {
  (window as unknown as { togedaAgent: unknown }).togedaAgent = {
    /** What the window shows, as the trace reads it: regions, text, controls, and what the canvases draw. */
    screen: () => [...layoutLines(), ...drawLines()].join("\n"),
    /** Where the person is (view, selection, playhead, counts), with names. */
    state: () => trace.bundle({ names: true }).state,
    /** What happened lately, as the trace's short lines. */
    events: () => trace.bundle({ names: true }).events,
    /** The open project as data: tracks, clips, plug-ins (null on other pages). */
    project: () => agentHook.project?.() ?? null,
    /** A newer copy of the open project's .togeda (base64) and new sounds for it: brought in as the window does (songMerge.ts takeOutside). */
    bringIn: (song: string, sounds: { name: string; data: string }[]) => agentHook.bringIn?.(song, sounds) ?? Promise.resolve("no project open"),
  };
}

/** The session store of the project open now, if any. */
export const sessionStore = () => store;
