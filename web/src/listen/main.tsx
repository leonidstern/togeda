// The listen page's entry (Leo 2026-12-01, "do recs", option 8 of the native map): a project link in a browser opens
// the listen view with its own, much smaller module graph. arrange/boot.ts loads this instead of the editor
// (arrange/main.tsx) when ./decide.ts says so, so the editor, its timeline (CanvasKit), engine client and panels
// never download here. What it shares with the editor: the project's doc and its sync (../sync/client.ts, Loro), the
// model's reads, the comments (../arrange/collab.ts) and their panel (../arrange/ui/Collab.tsx).
//
// What the editor's startup did for the listen view, and this does: open the link, open the project, mount the
// comments, play the newest mix (./player.ts), take Space and the comment keys, and remove the page's #boot loader.

import { createRoot } from "react-dom/client";
import { homeUrl, openLink, projectFromUrl, devUser as savedDevUser } from "../account";
import { Ended } from "../ui/Ended";
import { loroReady, openProject } from "../sync/client";
import { panelSignal, signal } from "../ui/store";
import { mountCollab, type Collab } from "../arrange/collab";
import { Model } from "../arrange/model";
import { MediaPipeline } from "../media";
import { isLocalProject, localSync } from "../localProjects";
import { COMMENT_NEXT, COMMENT_PREV, matches } from "../arrange/keys";
import { commentKey, localKeySet } from "../arrange/keySet";
import { registerServiceWorkerLater } from "../offline";
import { watchForUpdates } from "../update";
import { traceProject } from "../traced";
import type { Ctx, MenuEntry, MenuState } from "../arrange/ui/ctx";
import { tidy } from "../arrange/menuRules";
import { ListenApp } from "./App";
import { ListenPlayer, setListen } from "./player";

const root = document.getElementById("root")!;
const params = new URLSearchParams(location.search);
const devUser = savedDevUser();
void loroReady().catch(() => {});
const linked = await openLink();
if (linked === "gone" || linked === "error") {
  createRoot(root).render(<Ended text={linked === "gone"
    ? "This link is off, or a newer link replaced it. Ask the person who sent it for a new one."
    : "Couldn't open this link. Check your connection, then reload the page."} />);
  await new Promise(() => {}); // nothing more on this page
}
if (!projectFromUrl() && !devUser) location.replace(homeUrl());
const project = projectFromUrl() ?? "00000000-0000-4000-8000-00000000da00"; // db/seeds/dev.sql
watchForUpdates();
if (params.has("project")) { // an older /arrange?project=… link: show the short form
  const url = new URL(location.href);
  url.searchParams.delete("project");
  history.replaceState(null, "", `/p/${project}${url.search}`);
}
const relayUrl = params.get("relay") ?? (import.meta.env.VITE_RELAY_URL as string | undefined) ?? "ws://localhost:8080/v1";
const apiUrl = (import.meta.env.VITE_API_URL as string | undefined) ?? "http://localhost:8081";
const mediaUrl = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";

const sync = await openProject<{ colorIdx: number; area: string; cursor: null; sel: never[]; drag: null; play: null; slot: null }>(
  { project, relayUrl, devUser, local: localSync(project) }, { area: "arr", cursor: null, sel: [], drag: null, play: null, slot: null });
const model = new Model(sync.doc, sync.user);
// The listen view never decodes: its pipeline has no backend and only streams (./player.ts).
const pipe = new MediaPipeline({ api: apiUrl, media: mediaUrl, project, rate: 48000, auth: () => sync.auth(), localOnly: () => isLocalProject(project) });
const player = new ListenPlayer(project, pipe);
setListen(player);
void player.load();

const ui = panelSignal();
pipe.addEventListener("originals", () => ui.bump());
const toastListeners = new Set<(text: string) => void>();
const toast = (text: string) => toastListeners.forEach((f) => f(text));
let collab: Collab | null = null;
const st = { menu: null as MenuState | null, shortcuts: false, notesOver: null, tryEdit: null };
const seek = (tick: number) => player.seek(model.ticksToFrames(Math.max(0, tick)) / model.rate());
const playheadTick = () => model.framesToTicks(player.time() * model.rate());
const unavailable = (what: string) => async (): Promise<never> => { throw new Error(`${what} is in the Togeda app`); };

// The editor's Ctx, with only what the reused panels read here (comments, Versions, Share, the Projects menu).
const ctx = {
  ui, model, sync, st,
  layout: signal(),
  collab: () => collab,
  canEdit: () => sync.canEdit(),
  keySet: localKeySet,
  projectName: () => collab?.info?.name ?? "Project",
  projectId: () => project,
  toast,
  toasts: { listen(f: (text: string) => void) { toastListeners.add(f); return () => toastListeners.delete(f); } },
  playing: () => player.playing(),
  playhead: playheadTick,
  copy: { bringBack: () => toast("Bring Back Tracks is in the Togeda app.") },
  act: {
    openMenu: (x: number, y: number, items: MenuEntry[], keyboard?: boolean) => { st.menu = { x, y, items: tidy(items), keyboard }; ui.bump(); },
    closeMenu: () => { st.menu = null; ui.bump(); },
    setShortcuts: (on: boolean) => { st.shortcuts = on; },
    play: () => player.play(),
    locate: seek,
    setLoop: () => {},
    invalidate: () => {},
    sendReview: unavailable("Send for Review"),
    reviewCover: async () => null,
  },
} as unknown as Ctx;

collab = await mountCollab({
  project, relayUrl, sync, model, version: null, canvasEl: document.createElement("canvas"), toast, review: null,
  commentKey: () => commentKey(localKeySet()),
  media: pipe,
  pauseSong: () => {},
  changed: () => ui.bump(),
  rows: () => [],
  hit: () => null,
  // Where a comment is: the mix goes there; while it plays, only the view would move (and there is none).
  reveal: (tick, o) => { if (o?.keepPlaying && player.playing()) return; seek(tick); },
  here: () => ({ playhead: playheadTick(), range: null, clip: null, track: null }),
  // Minutes and seconds, as the mix (the editor's clock "time").
  fmtPos: (t) => { const s = model.tempoMap().frameAt(t) / model.rate(); return `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, "0")}`; },
});
collab.showChat(); // the listen view opens on the project's Chat
traceProject(project);

createRoot(root).render(<ListenApp ctx={ctx} project={project} />);
document.getElementById("boot")?.remove();
ui.bump();
registerServiceWorkerLater();

// ---------- Keys: Space plays, Go to Next / Previous Comment; nothing edits ----------

const typing = (t: HTMLElement) => t.closest("[role=dialog], [role=menu], [role=listbox], [role=slider], [role=tablist]") !== null
  || t.tagName === "INPUT" || t.tagName === "SELECT" || t.tagName === "TEXTAREA" || t.isContentEditable;
// A mouse click doesn't leave the keyboard on a button: Space and the comment keys stay with the page.
addEventListener("pointerup", (ev) => {
  if (ev.pointerType !== "mouse") return;
  setTimeout(() => {
    const a = document.activeElement as HTMLElement | null;
    if (!a || a === document.body || a.closest("[role=dialog], [role=menu], [role=listbox]")) return;
    if (a.matches("button, a, [role=button], [role=slider], [role=tab], [role=switch], input[type=range], input[type=checkbox]")) a.blur();
  });
}, { capture: true });
addEventListener("keydown", (ev) => {
  const t = ev.target as HTMLElement;
  if (typing(t)) return;
  if (ev.code === "Space") {
    ev.preventDefault();
    ev.stopPropagation();
    if (!ev.repeat) player.toggle();
  } else if (matches(ev, COMMENT_NEXT)) { ev.preventDefault(); collab?.stepThread(1); }
  else if (matches(ev, COMMENT_PREV)) { ev.preventDefault(); collab?.stepThread(-1); }
}, { capture: true });
addEventListener("keyup", (ev) => { if (ev.code === "Space" && !typing(ev.target as HTMLElement)) { ev.preventDefault(); ev.stopPropagation(); } }, { capture: true });
