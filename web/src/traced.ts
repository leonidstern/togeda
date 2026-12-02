// Togeda's own feedback trace (web/src/trace/, issue #218): one for the page,
// with the browser's details and the build. The api calls (account.ts), the
// sheets (ui/kit.tsx) and the listen view (listen/main.tsx) tell it what
// happens. (Send Feedback was the web editor's; the Togeda app has its own.)

import { PROTOCOL } from "./protocol";
import { browserEnv, layoutLines, SessionStore, watchEffects, watchErrors, watchKeys, watchLayout, watchPopups, watchPresses, watchSlow } from "./trace/browser";
import { drawLines, watchCanvas2D, watchTiming } from "./trace/senses";
import { createTrace } from "./trace/trace";

export { pathTemplate } from "./apiPath";

const BUILD = typeof document !== "undefined" ? document.querySelector<HTMLMetaElement>('meta[name="togeda-build"]')?.content ?? "dev" : "dev";


export const trace = createTrace(() => ({ ...browserEnv(), protocol: PROTOCOL, page: location.pathname.split("/")[1] || "home" }), BUILD);

if (typeof window !== "undefined") {
  watchErrors(trace);
  watchSlow(trace);
  watchTiming(trace);
  watchCanvas2D(3000);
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
/** The session store of the project open now, if any. */
export const sessionStore = () => store;
