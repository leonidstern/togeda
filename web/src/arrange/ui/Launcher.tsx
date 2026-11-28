// The clip launcher beside the timeline (Leo 2026-11-28, as in Bitwig and
// Logic's Live Loops): the Session View's scenes as columns between the track
// headers and the lanes, one cell per track row. Launching a cell or a scene
// plays it on those tracks over the arrangement (../launcher.ts), whose clips
// grey out until Back to Arrangement (over the headers). Dragging a cell or a
// scene's head onto the timeline puts its clips there (session.ts
// toArrangement). Agents post variant scenes; you audition them here and keep
// one. Rows come from the canvas scene like the headers; the frame loop
// scrolls #launcher-rows with #header-rows. Shown while the project has
// scenes, unless hidden (View › Hide Clip Launcher, per person).

import { memo } from "react";
import { Button } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx } from "../../ui/kit";
import { holdsClips } from "../model";
import { SESSION_DRAG, type SessionClip } from "../session";
import { sessionDrag } from "../drags";
import { REVIEW } from "../../review/data";
import { inkOn } from "../../palette";
import { useApp } from "./ctx";
import type { LocalState } from "./ctx";
import { ClipRename, NotesPicture, SceneRename, Wave, type WaveData } from "./Session";

/** A scene's column. */
export const CELL = 84;
/** At most this many columns show; more scroll sideways. */
const MAX_SHOWN = 4;

/** Shown in the arrangement: the person's choice, else while there are scenes. */
export const launcherShown = (st: Pick<LocalState, "launcher" | "view">, scenes: number) =>
  !REVIEW && st.view !== "session" && (st.launcher ?? scenes > 0);
/** Its width in the arrangement (0 hidden), so the overview row lines up with the timeline. */
export const launcherWidth = (st: Pick<LocalState, "launcher" | "view">, scenes: number) =>
  launcherShown(st, scenes) ? Math.min(Math.max(scenes, 1), MAX_SHOWN) * CELL + 1 : 0;

export function Launcher() {
  const app = useApp();
  useSignal(app.ui);
  useSignal(app.layout);
  const { st, session } = app;
  const scenes = session.data.scenes();
  if (!launcherShown(st, scenes.length)) return null;
  const rows = app.rows();
  const last = rows.at(-1);
  const inner = Math.max(1, scenes.length) * CELL;
  return (
    <div id="launcher" aria-label="Clip launcher" className="flex-none flex flex-col border-r border-line bg-lane"
      style={{ width: launcherWidth(st, scenes.length) }}>
      <div className="flex-1 min-h-0 overflow-x-auto overflow-y-hidden [scrollbar-width:thin]">
        <div className="h-full flex flex-col" style={{ width: inner }}>
          <div id="launcher-heads" className="h-ruler flex-none flex bg-panel border-b border-line">
            {scenes.map((sc, i) => <SceneHead key={sc.id} id={sc.id} name={sc.name || String(i + 1)} named={!!sc.name} />)}
            {!scenes.length && <span className="px-2 py-1.5 text-xs text-text2">No scenes yet. Make them in Session View or from Sections.</span>}
          </div>
          <div id="launcher-viewport" className="flex-1 overflow-hidden relative">
            <div id="launcher-rows" role="grid" aria-label="Scenes on the tracks" className="absolute inset-x-0 top-0"
              style={{ height: last ? last.y + last.h : 0, transform: `translateY(${-st.scrollY}px)` }}>
              {rows.map((r) => {
                // Main's row follows it to the bottom of the view over the tracks (Headers.tsx): an empty band here too.
                if (r.kind === "master" && !r.over) return <div key={r.key} className="absolute inset-x-0 bg-side border-b border-line"
                  style={{ top: r.y, height: r.h, transform: "translateY(var(--pin, 0px))", zIndex: 1, boxShadow: "0 -1px 0 var(--pin-line, transparent)" }} />;
                const t = r.kind === "track" ? app.model.track(r.trackId) : undefined;
                if (!t || r.over) return null;
                return (
                  <div key={r.key} role="row" className="absolute inset-x-0 flex border-b border-line" style={{ top: r.y, height: r.h }}>
                    {holdsClips(t) && scenes.map((sc) => <Cell key={sc.id} track={t.id} scene={sc.id} h={r.h} />)}
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

/** Over the overview: the launcher's width, so the overview sits over the timeline only. */
export function LauncherSpacer() {
  const app = useApp();
  useSignal(app.ui);
  const w = launcherWidth(app.st, app.session.data.scenes().length);
  return w ? <div className="flex-none bg-panel border-r border-line" style={{ width: w }} /> : null;
}

function SceneHead({ id, name, named }: { id: string; name: string; named: boolean }) {
  const { st, session, canEdit } = useApp();
  const renaming = st.sessionRename === `scene:${id}`;
  const focused = st.slot?.track === "main" && st.slot.scene === id;
  return (
    <div data-launch-scene={id} role="columnheader" aria-label={`Scene ${name}`}
      className={cx("relative flex-none flex flex-col gap-0.5 px-1 pt-1 pb-1 border-r border-line select-none", focused ? "bg-seg" : "")}
      style={{ width: CELL }}
      data-info={`Scene ${name}: ▶ plays it on its tracks over the arrangement. Drag it onto the timeline to put its clips there.`}
      draggable={canEdit()}
      onDragStart={(ev) => { ev.dataTransfer.setData(SESSION_DRAG.scene, id); ev.dataTransfer.effectAllowed = "copy"; sessionDrag.scene = id; }}
      onDragEnd={() => { sessionDrag.scene = null; }}
      onPointerDown={(ev) => { if (ev.button === 0) session.select([], { track: "main", scene: id }); }}
      onDoubleClick={() => session.startRename(`scene:${id}`)}
      onContextMenu={(ev) => { ev.preventDefault(); session.sceneMenu(id, ev.clientX, ev.clientY); }}>
      <Button aria-label={`Launch scene ${name}`} onPress={() => session.launchScene(id)} data-launch-scene-play={id}
        className="h-[18px] w-full flex-none flex items-center gap-1 border-0 rounded-1 bg-ctl p-0 pl-1 text-text text-xs hover:bg-sel">
        <svg viewBox="0 0 8 8" className="size-2 flex-none" aria-hidden="true"><path d="M1 0.5v7l6-3.5z" fill="currentColor" /></svg>
        <span className="lbl">Launch</span>
      </Button>
      {renaming ? <SceneRename name={named ? name : ""} />
        : <span className={cx("text-xs leading-[13px] max-h-[26px] overflow-hidden [overflow-wrap:anywhere]", !named && "text-text2")}>{name}</span>}
    </div>
  );
}

function Cell({ track, scene, h }: { track: string; scene: string; h: number }) {
  const { st, session, model, trackColor, media, canEdit } = useApp();
  const clip = session.data.at(track, scene);
  const t = model.track(track)!;
  return <CellFace track={track} scene={scene} h={h} clip={clip} color={trackColor(t)} name={t.name}
    selected={!!clip && st.sessionSel.includes(clip.id)} focused={st.slot?.track === track && st.slot.scene === scene}
    renaming={!!clip && st.sessionRename === `clip:${clip.id}`} wave={clip?.blob ? media.wave(clip.blob) : undefined} editable={canEdit()} />;
}

type CellProps = { track: string; scene: string; h: number; clip: SessionClip | undefined; color: string; name: string;
  selected: boolean; focused: boolean; renaming: boolean; wave: WaveData | undefined; editable: boolean };
const CellFace = memo(function CellFace({ track, scene, h, clip, color, name, selected, focused, renaming, wave, editable }: CellProps) {
  const { session, act, st } = useApp();
  const accepts = (dt: DataTransfer) => editable && dt.types.includes(SESSION_DRAG.clip);
  const body = Math.max(0, h - 24);
  return (
    <div role="gridcell" data-launch-cell={`${track}/${scene}`} data-lclip={clip?.id} data-ltrack={clip ? track : undefined}
      aria-label={clip ? `${clip.name}, ${name}` : `Empty, ${name}`} aria-selected={selected || focused}
      className={cx("group/slot relative flex-none m-[2px] rounded-2 overflow-hidden select-none", clip ? "lclip hover:brightness-110" : "shadow-[inset_0_0_0_1px_var(--color-panel)] hover:bg-panel/60")}
      style={{ width: CELL - 4, height: h - 5, ...(clip ? { background: `color-mix(in srgb, ${color} 85%, var(--color-lane))` } : {}),
        ...(selected || focused ? { outline: "1.5px solid var(--color-accent)", outlineOffset: -1.5 } : {}) }}
      data-info={clip ? `${clip.name}: ▶ plays it over the arrangement on ${name}. Drag it onto the timeline to put it there.` : `Empty: ▪ stops ${name}'s launched clip`}
      onPointerDown={(ev) => {
        if (ev.button !== 0) return;
        st.selection = []; // the Clip View shows the Session clip (Bottom.tsx)
        session.select(clip ? [clip.id] : [], { track, scene });
      }}
      onClick={() => { if (clip && st.detailHidden) act.setDetail("clip"); }}
      onDoubleClick={() => { if (clip) session.launch(track, scene); }}
      onContextMenu={(ev) => { ev.preventDefault(); session.slotMenu(track, scene, ev.clientX, ev.clientY); }}
      draggable={!!clip && editable}
      onDragStart={(ev) => { if (!clip) return; ev.dataTransfer.setData(SESSION_DRAG.clip, clip.id); ev.dataTransfer.effectAllowed = "copyMove"; sessionDrag.clip = clip.id; }}
      onDragEnd={() => { sessionDrag.clip = null; }}
      onDragOver={(ev) => { if (!accepts(ev.dataTransfer)) return; ev.preventDefault(); ev.dataTransfer.dropEffect = ev.altKey ? "copy" : "move"; }}
      onDrop={(ev) => {
        if (!accepts(ev.dataTransfer)) return;
        ev.preventDefault();
        session.place(ev.dataTransfer.getData(SESSION_DRAG.clip), track, scene, ev.altKey);
      }}>
      {clip ? (
        <>
          <div className="h-4 flex items-center gap-0.5 pr-1 text-xs font-medium whitespace-nowrap overflow-hidden" style={{ background: color, color: inkOn(color) }}>
            <Button aria-label={`Launch ${clip.name}`} onPress={() => session.launch(track, scene)}
              className="h-4 w-4 flex-none grid place-items-center border-0 bg-transparent p-0 text-current hover:bg-black/20
                group-data-[state=playing]/slot:text-green group-data-[state=stopping]/slot:text-green group-data-[state=pending]/slot:text-green
                group-data-[state=pending]/slot:animate-[rec-blink_0.5s_steps(2)_infinite] group-data-[state=stopping]/slot:animate-[rec-blink_0.5s_steps(2)_infinite]
                motion-reduce:!animate-none">
              <svg viewBox="0 0 8 8" className="size-2 drop-shadow-[0_0_1px_rgba(0,0,0,0.6)]" aria-hidden="true"><path d="M1 0.5v7l6-3.5z" fill="currentColor" /></svg>
            </Button>
            {renaming ? <ClipRename clip={clip} /> : <span className="overflow-hidden">{clip.name}</span>}
          </div>
          {body > 4 && (clip.notes ? <NotesPicture clip={clip} color={color} w={CELL - 12} h={body} /> : <Wave clip={clip} color={color} wave={wave} w={CELL - 12} h={body} />)}
          <i data-progress className="absolute left-0 right-0 bottom-0 h-[2px] bg-[linear-gradient(to_right,#fff_var(--p,0%),transparent_var(--p,0%))] pointer-events-none" aria-hidden="true" />
        </>
      ) : (
        <Button aria-label={`Stop ${name}`} onPress={() => session.stopTrack(track)}
          className="absolute inset-0 m-auto size-5 grid place-items-center border-0 rounded-1 bg-transparent hover:bg-white/6">
          <i className="size-2 rounded-1 bg-seg" aria-hidden="true" />
        </Button>
      )}
    </div>
  );
});
