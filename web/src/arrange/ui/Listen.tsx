// The listen view's bar and stage (../listen.ts; Leo 2026-11-30, B2 of "browser
// will be now just for listening mostly or reviewing"): the project's name,
// Edit in Browser, Share and Open in Togeda on top; the newest mix as one big
// waveform with the comments' pins and the sections under it, and the
// transport. The comments, versions and Notes are the editor's own panel
// (./Collab.tsx SidePanel), beside it on a computer and under it on a phone.
//
// No tab row in a browser (project tabs are the app's, Leo 2026-11-30 rec 14):
// Projects at the bar's left lists yours and the ones shared with you, newest
// first, and opens one here; Open in Togeda takes it to the app, in a tab.

import { useEffect, useMemo, useState } from "react";
import { ago, api, projectUrl } from "../../account";
import { projectsReply } from "../../replies";
import { Icon } from "../../ui/Icon";
import { cx, Push, ToolToggle } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { Scrub, type ScrubPin } from "../../review/Phone";
import { LISTEN, openInEditor } from "../listen";
import { useApp, type MenuEntry } from "./ctx";
import { appLink } from "../bridge/name";

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;


/** Edit in Browser: the full editor, for this project from now on in this browser (Listen in its toolbar comes back). */
function editInBrowser(project: string) {
  openInEditor(project, true);
  location.reload();
}

/** Projects: yours and the ones shared with you, newest edit first, each opening in this listen view. */
async function projectsMenu(here: string): Promise<MenuEntry[]> {
  const get = (f: string) => api(`/v1/projects?filter=${f}`, { schema: projectsReply }).then((r) => r.projects, () => []);
  const [mine, shared] = await Promise.all([get("mine"), get("shared")]);
  const row = (p: (typeof mine)[number]): MenuEntry => ({
    id: `listen-project-${p.id}`, label: p.name || "Untitled", checked: p.id === here, hint: ago(p.editedAt),
    run: () => { if (p.id !== here) location.assign(projectUrl(p.id)); },
  });
  const newest = <T extends { editedAt: number }>(l: T[]) => [...l].sort((a, b) => b.editedAt - a.editedAt);
  const items: MenuEntry[] = [
    ...(mine.length ? [{ id: "listen-mine", label: "My Projects", header: true, run: () => {} } as MenuEntry, ...newest(mine).map(row)] : []),
    ...(shared.length ? [{ id: "listen-shared", label: "Shared with Me", header: true, run: () => {} } as MenuEntry, ...newest(shared).map(row)] : []),
  ];
  return items.length ? items : [{ id: "listen-none", label: "Sign in to see your projects", disabled: true, run: () => {} }];
}

export function ListenBar() {
  const { ui, collab, projectName, projectId: project, act } = useApp();
  useSignal(ui);
  const c = collab();
  return (
    <header id="toolbar" className="listen h-toolbar flex-none flex items-center gap-2 px-3 bg-panel border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <Push id="listen-projects" data-info="Projects: yours and the ones shared with you, to listen to here"
        onPress={(e) => { const r = (e.target as HTMLElement).getBoundingClientRect(); void projectsMenu(project()).then((items) => act.openMenu(r.left, r.bottom + 2, items)); }}>Projects</Push>
      <span id="project-name" className="font-medium line-clamp-2 [overflow-wrap:anywhere] min-w-0">{projectName()}</span>
      {/* The editor's transport writes these each frame (main.tsx): kept, out of sight. */}
      <span id="position" hidden /><span id="play" hidden />
      <span className="flex-1" />
      {/* The panel's ✕ closes it; these bring it back (Chat, Pins and Notes; Versions). */}
      {c && <ToolToggle id="comments-toggle" isSelected={c.panel === "comments"} onChange={() => c.togglePanel("comments")}>Comments</ToolToggle>}
      {c && <ToolToggle id="history-toggle" className="max-[699px]:hidden" isSelected={c.panel === "history"} onChange={() => c.togglePanel("history")}>Versions</ToolToggle>}
      <Push id="edit-in-browser" className="max-[699px]:hidden" data-info="Edit in Browser: the full editor in this browser, for this project from now on. Plug-ins play only in the Togeda app."
        onPress={() => editInBrowser(project())}>Edit in Browser</Push>
      {c && !c.preview && <Push id="share" className="max-[699px]:hidden" onPress={() => c.openShare()}>Share</Push>}
      <a id="open-in-togeda" href={appLink(project())} data-info="Open in Togeda: this project in the Togeda app, where you make music with your plug-ins"
        className="h-ctl px-3 rounded-2 bg-accent text-white inline-flex items-center whitespace-nowrap no-underline hover:brightness-110">Open in Togeda</a>
    </header>
  );
}

/** Under 700 px wide: the stage over the comments, a shorter waveform. */
function usePhone(): boolean {
  const [q] = useState(() => matchMedia("(max-width: 699px)"));
  const [on, setOn] = useState(q.matches);
  useEffect(() => {
    const f = () => setOn(q.matches);
    q.addEventListener("change", f);
    return () => q.removeEventListener("change", f);
  }, [q]);
  return on;
}

export function ListenStage() {
  const { ui, collab, model: m, projectName, projectId: project } = useApp();
  const p = LISTEN!;
  useSignal(ui);
  useSignal(p.changed);
  const c = collab();
  // The playhead moves on its own: a frame clock while playing.
  const [time, setTime] = useState(0);
  useEffect(() => {
    let raf = 0;
    const tick = () => { setTime(p.time()); raf = requestAnimationFrame(tick); };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [p]);
  const rate = m.rate();
  const threads = c?.threads() ?? [];
  // Comments on a place in the song (not the whole project): pins at their time, numbered in time order.
  const pins: ScrubPin[] = useMemo(() => {
    if (!c) return [];
    const at = threads.filter((t) => !t.deleted && !t.agent && t.anchor.k !== "song")
      .map((t) => ({ t, s: m.ticksToFrames(c.tickOf(t.anchor)) / rate }))
      .sort((a, b) => a.s - b.s);
    return at.map(({ t, s }, i) => ({ id: t.id, n: i + 1, at: s, done: !!t.resolved, name: c.nameOf(t.author) }));
  }, [threads, c, m, rate]);
  const mix = p.mix;
  const dur = p.duration();
  const sections = p.sections();
  const here = sections.filter((x) => x.s <= time + 0.001).at(-1)?.name ?? "";
  const open = c?.openThread ?? null;
  const phone = usePhone();

  return (
    <div id="listen" className="absolute inset-0 z-20 bg-lane overflow-auto max-[699px]:static">
      <div className="max-w-[1100px] mx-auto px-5 py-5 max-[699px]:px-3 max-[699px]:py-3 flex flex-col gap-4">
        <div className="flex flex-col gap-1 min-w-0">
          <h1 className="m-0 text-display font-medium leading-tight [overflow-wrap:anywhere] max-[699px]:hidden">{projectName()}</h1>
          {mix ? (
            <span id="listen-mix" className="text-sm text-text2">
              {mix.n !== null
                ? <><span className="text-text">v{mix.n}{mix.label ? ` · ${mix.label}` : ""}</span>{` · sent for review ${ago(mix.at * 1000)}`}</>
                : <><span className="text-text">{mix.label || "Saved version"}</span>{` · mixed in the Togeda app ${ago(mix.at * 1000)}`}</>}
              {`${mix.by ? ` by ${mix.by}` : ""} · ${clock(dur)}`}
            </span>
          ) : p.loaded && <span className="text-sm text-text2">{p.problem || "No mix yet"}</span>}
        </div>
        {mix && !p.problem ? (
          <>
            <div className="rounded-2 bg-well px-3 pb-2">
              <Scrub duration={dur} peaks={p.peaks} time={time} threads={pins} open={open} sections={sections} height={phone ? 72 : 128}
                onSeek={(s) => p.seek(s)} onPin={(x) => { if (x.at !== null) p.seek(x.at); c?.showThread(x.id); }} />
            </div>
            <div className="flex items-center gap-3 flex-wrap">
              <button id="listen-play" type="button" aria-label={p.playing() ? "Pause" : "Play"} aria-keyshortcuts="Space" onClick={() => p.toggle()}
                className="w-10 h-10 rounded-full border-0 bg-text text-lane grid place-items-center hover:brightness-110 [&_svg]:fill-lane">
                <Icon name={p.playing() ? "pause" : "play"} />
              </button>
              <span className="tabular-nums text-title">{clock(time)}</span>
              <span className="tabular-nums text-text3">/ {clock(dur)}</span>
              {here && <span className="text-text2">{here}</span>}
              <span className="flex-1" />
              {c?.canComment() && <Push id="listen-comment" onPress={() => {
                p.pause();
                c.commentOn({ k: "time", s: Math.max(0, Math.round(m.framesToTicks(time * rate))), e: null, track: null });
              }}>Comment at {clock(time)}</Push>}
            </div>
          </>
        ) : p.loaded && (
          <div id="listen-none" className="rounded-2 bg-well px-4 py-8 flex flex-col items-center gap-3 text-center">
            <span className="text-text2 max-w-[44ch]">{p.problem ? "" : "No mix yet. Save a version of the project in the Togeda app, and its mix plays here for everyone in the project."}</span>
            <div className="flex gap-2 flex-wrap justify-center">
              <Push onPress={() => editInBrowser(project())}>Edit in Browser</Push>
              <a href={appLink(project())} className={cx("h-ctl px-3 rounded-2 bg-accent text-white inline-flex items-center no-underline hover:brightness-110")}>Open in Togeda</a>
            </div>
          </div>
        )}
        <p className="m-0 text-xs text-text3 max-[699px]:hidden">Plug-ins, tracks and edits are in the Togeda app, or in the browser with Edit in Browser.</p>
      </div>
    </div>
  );
}
