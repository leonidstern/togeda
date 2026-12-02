// Session View (clip launcher, product-ux.md 19.1), Cmd+= from the arrangement (Pro Tools' Mix / Edit key).
// Design: https://claude.ai/artifact/XGbvbL9JeMq6gDUoKy3YJA (Leo 2026-10-27:
// square corners as in Live, Regular to Medium type, scene names in the Main
// column, a Live-style mixer under each column that folds into compact boxes
// when the mixer area is short). Tracks are columns, scenes are rows.
// Launching (step 2) is this browser's: ../launcher.ts plays it, the frame
// loop marks the play states ([data-lclip], sessionActions.showLaunches).
// Data: ../session.ts.

import { cloneElement, memo, useEffect, useRef, useState } from "react";
import { Button, Slider, SliderThumb, SliderTrack, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Push, Select } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { autoValueAt, holdsClips, MAX_RETURNS, returnLetter, sendKey, SEND_OFF_DB, type AutoTarget, type Track } from "../model";
import { LAUNCH_Q, SESSION_DRAG, type SessionClip } from "../session";
import { MIXER_MIN } from "../sessionActions";
import { dbToPos, fmtPan, posToDb } from "../values";
import { dragEnded, dragStarted } from "../drags";
import { RECORDING } from "../features";
import { ALT, isMac, keyOf } from "../keys";
import { C, inkOn, PEOPLE } from "../../palette";
import { useFaderDrag, useFaderWheel } from "./Controls";
import { useWheel } from "./wheel";
import { KnobFace } from "./Knob";
import { ScrubField } from "./ScrubField";
import { TrackIO } from "./Routing";
import { useApp, type Presence } from "./ctx";
import { BypassButton, Loudness, MonoButton } from "./MainChecks";
const MOD = isMac ? "Cmd" : "Ctrl";

const COL = 124;          // a track's column, its slots and its mixer
const MAIN = 156;         // the Main column: scene names, the Main mixer
const GAP = 3;
const ADD_RETURN = 72;     // the + Return button after the last column
const SLOT_H = 40;
const HEAD_H = 35;         // the column heads' row
const COMPACT_BELOW = 214; // mixer heights below this show the compact boxes
const ACTIVE = "var(--color-warning)";  // a playing track's number, as in Live
/** Dragging a Session clip between slots. */
const CLIP_DRAG = SESSION_DRAG.clip;

export type Col = { id: string; kind: "audio" | "return"; name: string; color: string; label: string; t: Track };

// ---------- Toolbar and info bar ----------

/** Arrangement or Session, one icon in the info bar (Leo 2026-10-28: "one click toggle icon"): horizontal
    lines for the arrangement, vertical for Session, showing the view you are in. Its id names the view a click
    goes to (#view-session in the arrangement). Cmd+= or, in the Live key set, Tab switches too. */
export function ViewSwitch() {
  const { st, act, commands } = useApp();
  const key = keyOf(commands, "view");
  const to = st.view === "session" ? "arrange" : "session";
  return (
    <Button id={`view-${to}`} data-view={st.view} aria-label={to === "session" ? "Show Session View" : "Show Arrangement View"}
      data-info={st.view === "session" ? `Session View: clips to launch and the mixer. Click (or ${key}) for the Arrangement.` : `Arrangement View: the song on a timeline. Click (or ${key}) for Session View.`}
      className="size-ctl-xs p-0 border-0 rounded-2 bg-transparent text-fg-2 inline-flex items-center justify-center hover:bg-white/6 hover:text-fg"
      onPress={() => act.setView(to)}><Icon name={st.view === "session" ? "viewSession" : "viewArrange"} /></Button>
  );
}

/**
 * While a launched clip keeps a track off the arrangement: Live's button with
 * its orange dot, over the track headers and in the Main column's head.
 */
export function BackToArrangement({ className }: { className?: string }) {
  const { session } = useApp();
  if (!session.overriding()) return null;
  return (
    <Button onPress={session.backToArrangement} data-back-to-arrangement
      className={cx("flex-none h-ctl-sm px-2 flex items-center gap-1.5 rounded-2 border-0 bg-fill-3 text-fg text-sm font-medium hover:bg-fill-4", className)}>
      <i className="size-2 rounded-full flex-none" style={{ background: ACTIVE }} aria-hidden="true" />
      <span className="lbl whitespace-nowrap">Back to Arrangement</span>
    </Button>
  );
}

/** Global launch quantise (ENG-30), in the toolbar while the Session View shows. */
export function LaunchQuantize() {
  const { st, session, canEdit } = useApp();
  if (st.view !== "session") return null;
  return <Select id="launch-q" className="flex-none" label="Launch Quantize" value={session.data.launchQ()} isDisabled={!canEdit()}
    onChange={session.setLaunchQ} options={LAUNCH_Q.map((q) => ({ id: q.v, label: q.label }))}
    prefix={<span className="lbl text-fg-2">Launch</span>} />;
}

// ---------- The view ----------

export function SessionView() {
  const app = useApp();
  useSignal(app.ui);
  const { st, model, session, trackColor } = app;
  const scroller = useRef<HTMLDivElement>(null);
  const [boxH, setBoxH] = useState(0);
  // Only the columns and scenes near the view are in the page, a screen past each edge (panels-bench: 1,300
  // slots and 100 strips took 1.4 s to open and re-rendered on every edit); the rest are spacers.
  const [win, setWin] = useState({ x: 0, y: 0, w: 1600, h: 1000 });
  const focusCol = useRef<string | null>(null);
  const on = st.view === "session";
  useEffect(() => {
    const el = scroller.current;
    if (!on || !el) return;
    const look = () => {
      const q = (v: number) => Math.floor(v / WIN_STEP) * WIN_STEP;
      const next = { x: q(el.scrollLeft), y: q(el.scrollTop), w: el.clientWidth, h: el.clientHeight };
      setWin((w) => w.x === next.x && w.y === next.y && w.w === next.w && w.h === next.h ? w : next);
    };
    const ro = new ResizeObserver(() => { setBoxH(el.clientHeight); look(); });
    ro.observe(el);
    el.addEventListener("scroll", look, { passive: true });
    look();
    return () => { ro.disconnect(); el.removeEventListener("scroll", look); };
  }, [on]);
  // Once opened it stays in the page, hidden, so Tab doesn't build 500 slots again (test rerun P1);
  // hidden, it keeps what it drew instead of following every change.
  const shown = useRef<React.ReactElement<{ hidden?: boolean }> | null>(null);
  // Built once, hidden, while the page is idle and nothing plays, so even the first Tab only shows it
  // (panels-bench: 340 ms for the first open on an M5 Max at 100 tracks, 26 ms for the next ones).
  const [early, setEarly] = useState(false);
  useEffect(() => {
    if (on || early || shown.current) return;
    let timer = 0, idle = 0;
    const go = () => {
      if (app.playing() || document.hidden) { timer = window.setTimeout(go, 2000); return; }
      if ("requestIdleCallback" in window) idle = requestIdleCallback(() => setEarly(true), { timeout: 2000 });
      else setEarly(true);
    };
    timer = window.setTimeout(go, 2500);
    return () => { clearTimeout(timer); if (idle) cancelIdleCallback(idle); };
  }, [on, early]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!on && (shown.current || !early)) return shown.current && cloneElement(shown.current, { hidden: true });
  const returns = model.returns();
  const cols: Col[] = [
    ...model.tracks().map((t, i) => ({ id: t.id, kind: "audio" as const, name: t.name, color: trackColor(t), label: String(i + 1), t }))
      .filter((c) => !app.inClosedGroup(c.t)),
    ...returns.map((r, i) => ({ id: r.id, kind: "return" as const, name: `${returnLetter(i)} ${r.name}`, color: trackColor(r), label: returnLetter(i), t: r })),
  ];
  const scenes = session.data.scenes();
  const addReturn = returns.length < MAX_RETURNS;
  const width = cols.length * (COL + GAP) + (addReturn ? ADD_RETURN + GAP : 0) + MAIN + 16;
  // The columns kept: near the view (half a screen past each edge), the focused slot's, and one holding the keyboard's focus.
  const colOn = cols.map((c, i) => {
    const x = 8 + i * (COL + 4);
    return (x + COL >= win.x - win.w / 2 && x <= win.x + 1.5 * win.w + WIN_STEP) || c.id === st.slot?.track || c.id === focusCol.current;
  });
  const sceneOn = scenes.map((sc, i) => {
    const y = HEAD_H + i * (SLOT_H + 4);
    return (y + SLOT_H >= win.y - win.h / 2 && y <= win.y + 1.5 * win.h + WIN_STEP) || sc.id === st.slot?.scene || st.sessionRename === `scene:${sc.id}`;
  });
  const each = (f: (c: Col) => React.ReactNode) => kept(cols, colOn, (n) => n * COL + (n - 1) * 4, (c) => f(c), "w");
  // On a short window the mixer gives way, so two rows of slots always show (test rerun U4).
  const mixerH = boxH ? Math.max(MIXER_MIN, Math.min(st.sessionMixerH, boxH - HEAD_H - 2 * (SLOT_H + 3) - 5 - 29)) : st.sessionMixerH;
  shown.current = (
    <section id="session" aria-label="Session View" className="flex-1 min-w-0 flex flex-col bg-page">
      {/* One scroll box for both directions: the column heads stick to its top, the mixer to its
          bottom and the Main column to its right edge, so they stay in view however wide the set is.
          Its scroll padding is what they cover, so a slot scrolled into view (the arrows) comes out clear of them. */}
      <div ref={scroller} className="flex-1 min-h-0 overflow-auto"
        onFocus={(e) => { const el = (e.target as HTMLElement).closest<HTMLElement>("[data-strip], [data-col], [data-slot]");
          focusCol.current = el?.dataset.strip ?? el?.dataset.col ?? el?.dataset.slot?.split("/")[0] ?? null; }}
        onBlur={(e) => { if (!scroller.current?.contains(e.relatedTarget as Node | null)) focusCol.current = null; }}
        style={{ scrollPaddingTop: HEAD_H, scrollPaddingBottom: (scenes.length ? 29 : 0) + 5 + mixerH, scrollPaddingRight: MAIN + 11 }}>
        <div className="min-h-full min-w-full flex flex-col" style={{ width }}>
          <Row className="sticky top-0 z-20 bg-page pt-1.5 pb-0.5">
            {each((c) => <ColumnHead key={c.id} c={c} selected={app.selectedTracks().includes(c.id)} />)}
            {addReturn && <Button data-act="add-return" isDisabled={!app.canEdit()} onPress={app.act.addReturn} aria-label="New return track"
              className="h-[26px] flex-none rounded-1 border-0 bg-transparent text-fg-2 text-sm px-2 shadow-[inset_0_0_0_1px_var(--color-fill-2)] hover:bg-white/6 disabled:opacity-40"
              style={{ width: ADD_RETURN }}><span className="lbl">+ Return</span></Button>}
            <MainCell className="h-[26px] bg-fill-2 flex items-center gap-2 pl-2.5 text-sm font-medium"
              onContextMenu={(ev) => { ev.preventDefault(); session.sceneMenu(null, ev.clientX, ev.clientY); }}>
              {session.overriding() ? <BackToArrangement className="flex-1 min-w-0" /> : "Main"}
            </MainCell>
          </Row>
          <div id="session-grid" role="grid" aria-label="Clip slots" className="flex-1 flex flex-col gap-1"
            onPointerLeave={() => session.hover(null)}>
            {kept(scenes, sceneOn, (n) => n * SLOT_H + (n - 1) * 4, (sc) => {
              const i = scenes.indexOf(sc);
              return (
                <Row key={sc.id} role="row">
                  {each((c) => <Slot key={c.id} c={c} scene={sc.id} />)}
                  <SceneCell id={sc.id} name={sc.name || String(i + 1)} named={!!sc.name} />
                </Row>
              );
            }, "h")}
            <Row role="row">
              {each((c) => <Slot key={c.id} c={c} scene={null} />)}
              <MainCell className="flex">
                <Button id="add-scene" isDisabled={!app.canEdit()} onPress={() => session.addScene()}
                  className="flex-1 h-[40px] flex items-center rounded-1 border-0 bg-transparent text-fg-2 text-left px-2.5 shadow-[inset_0_0_0_1px_var(--color-fill-2)] hover:bg-white/6 disabled:opacity-40">
                  <span className="lbl">Add Scene</span>
                </Button>
              </MainCell>
            </Row>
            {!scenes.length && <EmptyHint />}
            {/* Empty slots fill the rest down to the mixer, so a track is one column from its name to its fader (Live). */}
            {scenes.length > 0 && (
              <Row className="flex-1 min-h-0">
                {each((c) => <FillCell key={c.id} c={c} />)}
                <MainCell><span /></MainCell>
              </Row>
            )}
          </div>
          <div className="sticky bottom-0 z-20 flex-none bg-page">
            {/* The Stop buttons sit on the mixer, as in Live. */}
            {scenes.length > 0 && (
              <Row className="pt-0.5">
                {each((c) => c.kind === "audio" ? <StopButton key={c.id} id={c.id} name={c.name} /> : <div key={c.id} className="flex-none bg-page" style={{ width: COL }} />)}
                <MainCell className="flex">
                  <Button id="stop-all-clips" data-midi="stopall" onPress={session.stopAll}
                    className="flex-1 h-[26px] rounded-1 border-0 bg-fill-2 text-fg text-sm text-left px-2.5 flex items-center gap-2 hover:bg-fill-4">
                    <i className="size-2 rounded-1 bg-fg-2 flex-none" aria-hidden="true" /><span className="lbl">Stop All Clips</span>
                  </Button>
                </MainCell>
              </Row>
            )}
            <MixerGrip />
            <Row className="pb-2 pt-0.5" style={{ height: mixerH }}>
              {each((c) => <Strip key={c.id} c={c} compact={mixerH < COMPACT_BELOW} sig={stripSig(app, c)} />)}
              <MainCell className="flex"><Strip c={null} compact={mixerH < COMPACT_BELOW} sig={stripSig(app, null)} /></MainCell>
            </Row>
          </div>
        </div>
      </div>
    </section>
  );
  return on ? shown.current : cloneElement(shown.current, { hidden: true });
}

const WIN_STEP = 256; // the view's scroll, rounded down: the kept columns and scenes change every 256 px

/**
 * The items `on` keeps, each made by `f`, and one spacer of `size(n)` px in
 * place of each run of n items left out, so the grid keeps its size.
 */
function kept<T>(items: readonly T[], on: readonly boolean[], size: (n: number) => number, f: (x: T) => React.ReactNode, dir: "w" | "h"): React.ReactNode[] {
  const out: React.ReactNode[] = [];
  for (let i = 0; i < items.length;) {
    if (on[i]) { out.push(f(items[i])); i++; continue; }
    let j = i;
    while (j < items.length && !on[j]) j++;
    const px = size(j - i);
    out.push(<div key={`gap:${i}`} aria-hidden="true" className="flex-none" style={dir === "w" ? { width: px } : { height: px }} />);
    i = j;
  }
  return out;
}

/** A row of columns; the Main column keeps to the right edge (Live). */
function Row({ children, className, style, role }: { children: React.ReactNode; className?: string; style?: React.CSSProperties; role?: string }) {
  const kids = Array.isArray(children) ? children : [children];
  const main = kids[kids.length - 1];
  return (
    <div role={role} className={cx("flex gap-1 pl-2", className)} style={style}>
      {kids.slice(0, -1)}
      <span className="flex-1" />
      {main}
    </div>
  );
}
function MainCell({ children, className, onContextMenu }: { children: React.ReactNode; className?: string; onContextMenu?: (ev: React.MouseEvent) => void }) {
  return (
    <div className={cx("sticky right-0 z-10 flex-none pl-0.5 -ml-0.5 pr-2 bg-page", className)} style={{ width: MAIN + 11 }} onContextMenu={onContextMenu}>
      {children}
    </div>
  );
}

// The heads, stop buttons and strips redraw only when what they show changes, not on every
// launch or selection (test rerun P1: 33 strips with their Out pop-ups were most of a launch).
const sameCol = (a: Col | null, b: Col | null) => a === b || (!!a && !!b && a.t === b.t && a.name === b.name && a.color === b.color && a.label === b.label);
const ColumnHead = memo(function ColumnHead({ c, selected }: { c: Col; selected: boolean }) {
  const { act } = useApp();
  return (
    <Button data-col={c.id} aria-label={`${c.name}: select track`}
      className={cx("relative h-[26px] flex-none rounded-1 border-0 text-left pl-2.5 pr-1.5 text-sm font-medium text-fg overflow-hidden whitespace-nowrap",
        selected ? "bg-fill-2" : "bg-fill-2")}
      style={{ width: COL }}
      onPress={(e) => act.selectTrack(c.id, e.metaKey || e.ctrlKey ? "toggle" : e.shiftKey ? "extend" : undefined)}
      onContextMenu={(ev) => { ev.preventDefault(); act.trackMenu(c.id, ev.clientX, ev.clientY); }}>
      <span className="absolute left-0 inset-y-0 w-[3px]" style={{ background: c.color }} />
      <span className="lbl">{c.name}</span>
    </Button>
  );
}, (a, b) => a.selected === b.selected && sameCol(a.c, b.c));

function EmptyHint() {
  const { session, canEdit } = useApp();
  return (
    <div className="px-2 pt-4 flex flex-col items-start gap-2.5 text-fg-2 max-w-[560px]">
      <p className="m-0">No scenes yet. Drop audio from the Browser onto a slot, or make scenes from the project's sections.</p>
      <Push id="scenes-from-sections" isDisabled={!canEdit()} onPress={session.fromSections}>Make Scenes from Sections</Push>
    </div>
  );
}

// ---------- Slots ----------

/** The person (not me) whose pointer or selection is on a slot. */
function whoIsOn(others: [string, Presence][], track: string, scene: string, clip: string | undefined): { name: string; color: string } | null {
  for (const [, p] of others) {
    if (p.area !== "session") continue;
    const on = (p.slot && p.slot[0] === track && p.slot[1] === scene) || (clip && p.sel?.includes(clip));
    if (on) return { name: p.user, color: PEOPLE[p.colorIdx % PEOPLE.length] };
  }
  return null;
}

/**
 * A slot. What it shows is worked out here and handed to SlotCell as plain
 * values, so a set of 500 slots only redraws the ones that changed when the
 * app re-renders (a launch, a pointer moving; test rerun P1).
 */
function Slot({ c, scene }: { c: Col; scene: string | null }) {
  const { st, session, canEdit, others, media } = useApp();
  // A group sums its tracks and holds no clips of its own, like a return. A MIDI track's slots hold MIDI clips.
  if (!holdsClips(c.t)) return <div className="flex-none bg-page" style={{ width: COL, height: SLOT_H }} aria-hidden="true" />;
  const clip = scene ? session.data.at(c.id, scene) : undefined;
  const who = scene ? whoIsOn(others(), c.id, scene, clip?.id) : null;
  const players = clip ? others().filter(([, p]) => p.launch?.[c.id] === clip.id).map(([, p]) => `${p.user}\t${PEOPLE[p.colorIdx % PEOPLE.length]}`).join("\n") : "";
  return <SlotCell track={c.id} name={c.name} color={c.color} scene={scene} clip={clip}
    focused={!!scene && st.slot?.track === c.id && st.slot.scene === scene} selected={!!clip && st.sessionSel.includes(clip.id)}
    who={who ? `${who.name}\t${who.color}` : ""} players={players} editable={canEdit()}
    renaming={!!clip && st.sessionRename === `clip:${clip.id}`} wave={clip?.blob ? media.wave(clip.blob) : undefined} />;
}

type SlotProps = {
  track: string; name: string; color: string; scene: string | null; clip: SessionClip | undefined;
  focused: boolean; selected: boolean; who: string; players: string; editable: boolean; renaming: boolean; wave: WaveData | undefined;
};
const SlotCell = memo(function SlotCell(props: SlotProps) {
  const { track, name, color, scene, clip, focused, selected, editable, renaming, wave } = props;
  const { st, session, act } = useApp();
  const [over, setOver] = useState(false);
  const pair = (x: string) => { const [n, col] = x.split("\t"); return { name: n, color: col }; };
  const who = props.who ? pair(props.who) : null;
  const players = props.players ? props.players.split("\n").map(pair) : [];
  const c = { id: track, name, color };
  const canEdit = () => editable;
  const accepts = (dt: DataTransfer) => canEdit() && (dt.types.includes(CLIP_DRAG) || dt.types.includes("Files") || dt.types.some((t) => t.startsWith("application/x-daw")));
  return (
    <div role="gridcell" data-slot={`${c.id}/${scene ?? "new"}`} data-midi={scene ? `clip:${c.id}:${scene}` : undefined} aria-selected={selected || focused} data-lclip={clip?.id} data-ltrack={clip ? c.id : undefined}
      aria-label={clip ? `${clip.name}, ${c.name}` : `Empty slot, ${c.name}`}
      className={cx("group/slot relative flex-none rounded-2 overflow-hidden select-none", clip ? "lclip hover:brightness-110" : "bg-page shadow-[inset_0_0_0_1px_var(--color-fill-2)] hover:bg-fill-2/60")}
      style={{ width: COL, height: SLOT_H, ...(clip ? { background: `color-mix(in srgb, ${c.color} 85%, var(--color-page))` } : {}),
        // A drop shows as every drop mark does: 1 px of the app's blue (Leo 2026-10-28).
        ...(over ? { outline: "1px solid var(--color-accent)", outlineOffset: -1 } : selected || focused ? { outline: "1.5px solid var(--color-accent)", outlineOffset: -1.5 } : who ? { outline: `1.5px solid ${who.color}`, outlineOffset: -1.5 } : {}) }}
      onPointerDown={(ev) => {
        if (ev.button !== 0) return;
        const add = ev.shiftKey || ev.metaKey || ev.ctrlKey;
        const slot = scene ? { track: c.id, scene } : null;
        if (!clip) { session.select([], slot); return; }
        session.select(add ? (selected ? st.sessionSel.filter((x) => x !== clip.id) : [...st.sessionSel, clip.id]) : selected ? st.sessionSel : [clip.id], slot);
      }}
      // A click on a clip shows its Clip View, even with the Detail View hidden (Leo 2026-10-28); on the
      // click, not the press, so starting a drag doesn't open the panel and move the slots under it.
      onClick={(ev) => { if (clip && !(ev.shiftKey || ev.metaKey || ev.ctrlKey) && st.detailHidden) act.setDetail("clip"); }}
      onPointerEnter={() => scene && session.hover([c.id, scene])}
      onContextMenu={(ev) => { ev.preventDefault(); if (scene) session.slotMenu(c.id, scene, ev.clientX, ev.clientY); }}
      draggable={!!clip && canEdit()}
      onDragStart={(ev) => { if (!clip) return; ev.dataTransfer.setData(CLIP_DRAG, clip.id); ev.dataTransfer.effectAllowed = "copyMove"; }}
      onDragOver={(ev) => { if (!accepts(ev.dataTransfer)) return; ev.preventDefault(); ev.dataTransfer.dropEffect = ev.altKey ? "copy" : ev.dataTransfer.types.includes(CLIP_DRAG) ? "move" : "copy"; setOver(true); }}
      onDragLeave={() => setOver(false)}
      onDrop={(ev) => {
        setOver(false);
        if (!accepts(ev.dataTransfer)) return;
        ev.preventDefault();
        const moving = ev.dataTransfer.getData(CLIP_DRAG);
        if (moving) session.place(moving, c.id, scene, ev.altKey);
        else session.drop(ev.dataTransfer, c.id, scene);
      }}>
      {clip ? <ClipFace clip={clip} color={c.color} track={c.id} scene={scene!} renaming={renaming} wave={wave} />
        : scene && <Button aria-label={`Stop ${c.name}`} onPress={() => session.stopTrack(c.id)}
          className="absolute inset-0 m-auto size-5 grid place-items-center border-0 rounded-1 bg-transparent hover:bg-white/6">
          <i className="size-2 rounded-1 bg-fill-2" aria-hidden="true" />
        </Button>}
      {clip && <i data-progress className="absolute left-0 right-0 bottom-0 h-[2px] bg-[linear-gradient(to_right,#fff_var(--p,0%),transparent_var(--p,0%))] pointer-events-none" aria-hidden="true" />}
      {(who || players.length > 0) && (
        <span className="absolute left-1 right-1 bottom-1 z-[1] flex flex-wrap justify-end gap-0.5 pointer-events-none">
          {players.map((p) => <span key={p.name} className="pl-0.5 pr-1 rounded-1 text-micro font-medium leading-[14px] text-page inline-flex items-center" style={{ background: p.color }}><Icon name="playSm" style={{ width: 12, height: 14 }} />{p.name}</span>)}
          {who && !players.some((p) => p.name === who.name) && <span className="px-1.5 rounded-1 text-micro font-medium leading-[14px] text-page" style={{ background: who.color }}>{who.name}</span>}
        </span>
      )}
    </div>
  );
});

function ClipFace({ clip, color, track, scene, renaming, wave }: { clip: SessionClip; color: string; track: string; scene: string; renaming: boolean; wave: WaveData | undefined }) {
  const { session } = useApp();
  return (
    <>
      <div className="h-4 flex items-center gap-1 pr-1.5 text-xs font-medium whitespace-nowrap overflow-hidden" style={{ background: color, color: inkOn(color) }}
        onDoubleClick={() => session.startRename(`clip:${clip.id}`)}>
        {/* The launch button: green while it plays, blinking until it starts (Live). */}
        <Button aria-label={`Launch ${clip.name}`} onPress={() => session.launch(track, scene)}
          className="h-4 w-[18px] flex-none grid place-items-center border-0 bg-transparent p-0 text-current hover:bg-black/20
            group-data-[state=playing]/slot:text-level group-data-[state=stopping]/slot:text-level group-data-[state=pending]/slot:text-level
            group-data-[state=pending]/slot:animate-[rec-blink_0.5s_steps(2)_infinite] group-data-[state=stopping]/slot:animate-[rec-blink_0.5s_steps(2)_infinite]
            motion-reduce:!animate-none">
          <svg viewBox="0 0 8 8" className="size-2 drop-shadow-[0_0_1px_rgba(0,0,0,0.6)]" aria-hidden="true"><path d="M1 0.5v7l6-3.5z" fill="currentColor" /></svg>
        </Button>
        {renaming ? <ClipRename clip={clip} /> : <span>{clip.name}</span>}
      </div>
      {clip.notes ? <NotesPicture clip={clip} color={color} w={COL - 8} h={SLOT_H - 22} /> : <Wave clip={clip} color={color} wave={wave} />}
    </>
  );
}
export function ClipRename({ clip }: { clip: SessionClip }) {
  const { session } = useApp();
  const [v, setV] = useState(clip.name);
  const done = useRef(false);
  const finish = (save: boolean) => { if (!done.current) { done.current = true; session.endRename(save ? v.trim() : null); } };
  return (
    <input aria-label="Clip name" autoFocus value={v} maxLength={64} className="flex-1 min-w-0 h-[14px] bg-page text-fg text-xs px-1 border-0 outline-none rounded-1"
      onFocus={(e) => e.target.select()} onChange={(e) => setV(e.target.value)} onBlur={() => finish(true)}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") finish(true); else if (e.key === "Escape") finish(false); }} />
  );
}

/** The clip's audio, drawn from the waveform peaks (Media.wave). */
export type WaveData = { peaks: ArrayLike<number>; perPeak: number };
export function Wave({ clip, color, wave, w = COL - 8, h = SLOT_H - 22 }: { clip: SessionClip; color: string; wave: WaveData | undefined; w?: number; h?: number }) {
  // A dark wave on the clip color, light on the darkest colors, as in the arrangement (look D).
  const url = wave && h > 2 ? waveImage(wave, clip, inkOn(color) === C.white ? C.white : C.ink, w, h) : "";
  return <div className="mx-1 mt-0.5 bg-no-repeat bg-[length:100%_100%]" style={{ width: w, height: h, backgroundImage: url ? `url(${url})` : undefined }} aria-hidden="true" />;
}

/** A MIDI clip's notes over its loop, as small bars (lowest to highest note fills the height). */
export function NotesPicture({ clip, color, w, h, className = "mx-1 mt-0.5" }: { clip: SessionClip; color: string; w: number; h: number; className?: string }) {
  const { model } = useApp();
  const notes = clip.notes ?? [], o = clip.o / model.midiFramesPerTick(), L = Math.max(1, clip.len);
  const ns = notes.filter((n) => n.t >= o && n.t < o + L && !n.off);
  const lo = Math.min(...ns.map((n) => n.p), 127), hi = Math.max(...ns.map((n) => n.p), 0), span = Math.max(1, hi - lo + 1);
  const rh = Math.max(1, Math.min(3, h / span));
  const ink = inkOn(color) === C.white ? C.white : C.ink;
  return (
    <svg className={className} width={w} height={h} viewBox={`0 0 ${w} ${h}`} aria-hidden="true" data-notes={ns.length}>
      {ns.slice(0, 600).map((n) => <rect key={n.id} x={((n.t - o) / L) * w} width={Math.max(1, (Math.min(n.d, o + L - n.t) / L) * w - 0.5)}
        y={h - ((n.p - lo + 1) / span) * (h - rh) - rh} height={rh} fill={ink} opacity={0.85} />)}
    </svg>
  );
}

// Waveforms are pictures, not a canvas per slot: each canvas is a GPU layer
// of its own, and with 500 clips every frame went to layering them (test
// rerun P1). Drawn once per look on one scratch canvas, kept by key.
const waves = new Map<string, string>();
let scratch: HTMLCanvasElement | null = null;
function waveImage(wave: WaveData, clip: SessionClip, color: string, cw: number, ch: number): string {
  const dpr = devicePixelRatio || 1, w = Math.round(cw * dpr), h = Math.round(ch * dpr);
  const key = `${clip.blob}|${clip.o}|${clip.n}|${clip.gainDb}|${color}|${wave.peaks.length}|${dpr}|${w}x${h}`;
  const got = waves.get(key);
  if (got) return got;
  scratch ??= document.createElement("canvas");
  scratch.width = w; scratch.height = h;
  const g = scratch.getContext("2d");
  if (!g) return "";
  g.clearRect(0, 0, w, h);
  g.fillStyle = color;
  g.globalAlpha = 0.85;
  const per = clip.n / w, gain = Math.pow(10, clip.gainDb / 20);
  for (let x = 0; x < w; x++) {
    const f0 = clip.o + x * per;
    // Only this column's own bins, on whole pixels: sharp, as in the arrangement.
    let m = 0;
    const i0 = Math.floor(f0 / wave.perPeak), i1 = Math.max(i0 + 1, Math.ceil((f0 + per) / wave.perPeak));
    for (let i = Math.max(0, i0); i < i1 && i < wave.peaks.length; i++) if (wave.peaks[i] > m) m = wave.peaks[i];
    const a = Math.round(Math.min(1, m * gain) * h / 2);
    g.fillRect(x, Math.round(h / 2) - a, 1, Math.max(1, a * 2));
  }
  const url = scratch.toDataURL();
  if (waves.size > 2000) waves.clear();
  waves.set(key, url);
  return url;
}

function SceneCell({ id, name, named }: { id: string; name: string; named: boolean }) {
  const { st, session } = useApp();
  const focused = st.slot?.track === "main" && st.slot.scene === id;
  const renaming = st.sessionRename === `scene:${id}`;
  return (
    <MainCell className="flex">
      <div role="rowheader" data-scene={id} data-midi={`scene:${id}`} aria-selected={focused}
        className="flex-1 h-[40px] rounded-1 bg-fill-2 flex items-center gap-2 px-2.5 select-none"
        style={focused ? { outline: "1.5px solid var(--color-accent)", outlineOffset: -1.5 } : undefined}
        onPointerDown={(ev) => { if (ev.button === 0) session.select([], { track: "main", scene: id }); }}
        onPointerEnter={() => session.hover(["main", id])}
        onDoubleClick={() => session.startRename(`scene:${id}`)}
        onContextMenu={(ev) => { ev.preventDefault(); session.sceneMenu(id, ev.clientX, ev.clientY); }}>
        <Button aria-label={`Launch scene ${name}`} onPress={() => session.launchScene(id)}
          className="-ml-1.5 size-6 flex-none grid place-items-center border-0 rounded-1 bg-transparent p-0 text-fg-2 hover:bg-white/6 hover:text-fg">
          <svg viewBox="0 0 8 8" className="size-2" aria-hidden="true"><path d="M1 0.5v7l6-3.5z" fill="currentColor" /></svg>
        </Button>
        {renaming ? <SceneRename name={named ? name : ""} /> : <span className={cx("text-sm whitespace-nowrap overflow-hidden", !named && "text-fg-2")}>{name}</span>}
      </div>
    </MainCell>
  );
}
export function SceneRename({ name }: { name: string }) {
  const { session } = useApp();
  const [v, setV] = useState(name);
  const done = useRef(false);
  const finish = (save: boolean) => { if (!done.current) { done.current = true; session.endRename(save ? v.trim() : null); } };
  return (
    <input aria-label="Scene name" autoFocus value={v} maxLength={64} className="flex-1 min-w-0 h-6 bg-page text-fg text-sm px-1.5 border-0 outline-none rounded-1 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]"
      onFocus={(e) => e.target.select()} onChange={(e) => setV(e.target.value)} onBlur={() => finish(true)}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") finish(true); else if (e.key === "Escape") finish(false); }} />
  );
}

/** Under each track's slots: stops what it plays (Live's Clip Stop button), lit while it plays. */
const StopButton = memo(function StopButton({ id, name }: { id: string; name: string }) {
  const { session } = useApp();
  return (
    <Button data-lstop={id} aria-label={`Stop ${name}`} onPress={() => session.stopTrack(id)} style={{ width: COL }}
      className="lstop group/stop flex-none h-[26px] rounded-1 border-0 bg-fill-2 flex items-center justify-center gap-1.5 text-sm text-fg-2 hover:bg-fill-4 data-[state=on]:text-fg">
      <i className="size-2 rounded-1 bg-fg-2 group-data-[state=on]/stop:bg-level" aria-hidden="true" /><span className="lbl">Stop</span>
    </Button>
  );
});

/**
 * The empty slots under the last row, drawn down to the mixer (Live). Dropping there adds a scene,
 * as on the row with Add Scene. A return's column is plain: returns have no clips.
 */
const FILL_SLOTS = [ // an empty slot (lane fill, head-colored edge) every SLOT_H + GAP, without a real cell each
  `linear-gradient(to bottom, transparent ${SLOT_H}px, var(--color-page) ${SLOT_H}px) 0 0 / 100% ${SLOT_H + GAP}px repeat-y`,
  "linear-gradient(to right, var(--color-fill-2) 1px, transparent 1px calc(100% - 1px), var(--color-fill-2) calc(100% - 1px))",
  `repeating-linear-gradient(to bottom, var(--color-fill-2) 0 1px, var(--color-page) 1px ${SLOT_H - 1}px, var(--color-fill-2) ${SLOT_H - 1}px ${SLOT_H}px, var(--color-page) ${SLOT_H}px ${SLOT_H + GAP}px)`,
].join(", ");
function FillCell({ c }: { c: Col }) {
  const { session, canEdit } = useApp();
  const [over, setOver] = useState(false);
  if (!holdsClips(c.t)) return <div className="flex-none bg-page" style={{ width: COL }} aria-hidden="true" />;
  const accepts = (dt: DataTransfer) => canEdit() && (dt.types.includes(CLIP_DRAG) || dt.types.includes("Files") || dt.types.some((t) => t.startsWith("application/x-daw")));
  return (
    <div data-fill={c.id} aria-hidden="true" className="flex-none"
      style={{ width: COL, background: FILL_SLOTS,
        ...(over ? { outline: "1px solid var(--color-accent)", outlineOffset: -1 } : {}) }}
      onPointerDown={(ev) => { if (ev.button === 0) session.select([], null); }}
      onDragOver={(ev) => { if (!accepts(ev.dataTransfer)) return; ev.preventDefault(); ev.dataTransfer.dropEffect = ev.altKey || !ev.dataTransfer.types.includes(CLIP_DRAG) ? "copy" : "move"; setOver(true); }}
      onDragLeave={() => setOver(false)}
      onDrop={(ev) => {
        setOver(false);
        if (!accepts(ev.dataTransfer)) return;
        ev.preventDefault();
        const moving = ev.dataTransfer.getData(CLIP_DRAG);
        if (moving) session.place(moving, c.id, null, ev.altKey);
        else session.drop(ev.dataTransfer, c.id, null);
      }} />
  );
}

// ---------- Mixer ----------

function MixerGrip() {
  const { st, session } = useApp();
  return (
    <div role="separator" aria-orientation="horizontal" aria-label="Resize the mixer" aria-valuenow={st.sessionMixerH} tabIndex={0}
      className="h-[5px] flex-none cursor-ns-resize border-t border-edge hover:bg-white/10 outline-none"
      onPointerDown={(ev) => {
        if (ev.button !== 0) return;
        ev.preventDefault();
        const y0 = ev.clientY, h0 = st.sessionMixerH;
        const move = (e: PointerEvent) => session.setMixerHeight(h0 + (y0 - e.clientY), false);
        const up = (e: PointerEvent) => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); session.setMixerHeight(h0 + (y0 - e.clientY), true); };
        addEventListener("pointermove", move);
        addEventListener("pointerup", up);
      }}
      onDoubleClick={() => session.setMixerHeight(st.sessionMixerH < COMPACT_BELOW ? 300 : 120, true)}
      onKeyDown={(e) => {
        const d = e.key === "ArrowUp" ? 20 : e.key === "ArrowDown" ? -20 : 0;
        if (d) { e.preventDefault(); e.stopPropagation(); session.setMixerHeight(st.sessionMixerH + d, true); }
      }} />
  );
}

/** What a column's mixer shows: a track, a return, or Main (c null). */
/**
 * What a strip shows from the local state (live drags, solo, arm) and the doc's tracks (its sends,
 * Out list and groups read other tracks; track objects stay the same when only others change), so
 * it redraws when that changes.
 */
function stripSig(app: ReturnType<typeof useApp>, c: Col | null): string {
  const { st, model, canEdit, rec } = app;
  const id = c?.id ?? "master";
  const sends = c ? model.returns().map((r) => st.liveVol.get(sendKey(id, r.id)) ?? "").join(",") : "";
  return `${model.trackStamp()}|${st.liveVol.get(id) ?? ""}|${st.livePan.get(id) ?? ""}|${st.solo.has(id)}|${st.armed === id}|${canEdit()}|${rec.on}|${sends}|${c ? "" : `${model.master().volumeDb}|${st.mono}|${st.bypass}`}`;
}
const Strip = memo(function Strip({ c, compact }: { c: Col | null; compact: boolean; sig: string }) {
  return compact ? <CompactStrip c={c} /> : <LiveStrip c={c} />;
}, (a, b) => a.compact === b.compact && a.sig === b.sig && sameCol(a.c, b.c));
function useStrip(c: Col | null) {
  const { st, model } = useApp();
  const id = c?.id ?? "master";
  const db = st.liveVol.get(id) ?? (c ? c.t.volumeDb : model.master().volumeDb);
  const pan = c && !c.t.vca ? st.livePan.get(id) ?? c.t.pan : null; // a VCA is a fader only
  return { id, db, pan, name: c?.name ?? "Main" };
}

const fmtVol = (db: number) => (db <= -60 ? "−∞" : `${db > 0 ? "+" : db < 0 ? "−" : ""}${Math.abs(db).toFixed(1)}`);
const parseVol = (s: string) => {
  const t = s.trim().replace("−", "-").replace(/db$/i, "");
  if (/^-?inf|∞/i.test(t)) return -60;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
};
const parsePan = (s: string) => {
  const t = s.trim().toUpperCase();
  if (t === "C" || t === "0") return 0;
  const m = /^(\d+)\s*([LR])$|^([LR])\s*(\d+)$/.exec(t);
  if (!m) return null;
  const n = Number(m[1] ?? m[4]) / 50, side = m[2] ?? m[3];
  return Math.max(-1, Math.min(1, side === "L" ? -n : n));
};

/** The track number (or letter): lit while the track plays, dark when muted; it switches mute. */
// The compact controls below are shared with the arrangement's track headers (Headers.tsx, Leo 2026-10-27: "match").
// Option-click on mute or solo sets every track the same way (Pro Tools, Leo 2026-10-29).
let altPress = false, cmdPress = false;
export function Activator({ c, className }: { c: Col; className?: string }) {
  const { act, canEdit } = useApp();
  const on = !c.t.mute;
  return (
    <ToggleButton data-activator={c.id} data-mute={c.id} data-midi={`mute:${c.id}`} isSelected={on} isDisabled={!canEdit()} aria-label={`${c.name} on`}
      onPressStart={(e) => { altPress = e.altKey; }} onChange={() => act.mute(c.id, altPress)}
      data-info={`${on ? `${c.name} is on (track ${c.label}). Click to turn it off.` : `${c.name} is off (muted). Click to turn it on.`} ${ALT}-click: every track.`}
      className={cx("h-ctl-sm rounded-1 border-0 text-sm font-medium tabular-nums disabled:opacity-60", className)}
      style={on ? { background: ACTIVE, color: "var(--color-page)" } : { background: "var(--color-fill-2)", color: "var(--color-fg-3)" }}>
      <span className="lbl">{c.label}</span>
    </ToggleButton>
  );
}
export function SoloButton({ c, className }: { c: Col; className?: string }) {
  const { st, act } = useApp();
  return (
    <ToggleButton data-solo={c.id} data-midi={`solo:${c.id}`} data-safe={c.t.safe ? "" : undefined} isSelected={st.solo.has(c.id)} aria-label={`Solo ${c.name}`}
      onPressStart={(e) => { altPress = e.altKey; cmdPress = isMac ? e.metaKey : e.ctrlKey; }}
      onChange={() => { if (cmdPress) act.soloSafe(c.id); else act.solo(c.id, altPress); }}
      data-info={`${st.solo.has(c.id) ? `${c.name} is soloed, for you only. Click to unsolo it.` : `Solo ${c.name}: only you hear it.`} ${ALT}-click: ${st.solo.has(c.id) ? "unsolo every track" : "solo every track"}. ${MOD}-click: ${c.t.safe ? "solo safe is on (other solos never mute it), turn it off" : "solo safe, so other solos never mute it"}.`}
      // Off in the button grey: bg-fill-2 is a selected header's own grey, which hid the box (Leo 2026-10-29).
      className={cx("h-ctl-sm rounded-1 border-0 bg-fill-3 text-fg text-xs font-medium data-selected:bg-accent data-selected:text-white",
        c.t.safe && "shadow-[inset_0_0_0_1px_var(--color-fg-2)] data-selected:shadow-[inset_0_0_0_1px_var(--color-fg)]", className)}>
      <span className="lbl">S</span>
    </ToggleButton>
  );
}

const box = "h-ctl-sm w-full rounded-1 border-0 bg-page text-fg text-xs text-center tabular-nums outline-none shadow-[inset_0_0_0_1px_var(--color-fill-2)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-60";

/**
 * A control whose lane plays follows it (AUT-54): the value at my playhead,
 * ten times a second, in the accent colour. Held, it shows what I hear.
 */
function useAutomated(id: string, target: AutoTarget, value: number): [number, boolean] {
  const app = useApp();
  const node = app.autoNode(id);
  const held = (target === "vol" ? app.st.liveVol : app.st.livePan).has(id);
  const lane = node && !held ? app.model.autoPlays(node, target) : undefined;
  const [, tick] = useState(0);
  useEffect(() => {
    if (!lane) return;
    const t = setInterval(() => tick((n) => n + 1), 100);
    return () => clearInterval(t);
  }, [!!lane]); // eslint-disable-line react-hooks/exhaustive-deps
  return lane ? [autoValueAt(lane.pts, target, app.playhead()), true] : [value, false];
}
const autoInfo = "Automated: it follows its lane. Holding it overrides the lane for you; set the track to Touch or Latch to record.";

/** `at` keeps the ids apart: "s" in the Session mixer, "h" in the arrangement's headers. */
export function VolumeBox({ id, db, name, at = "s", className }: { id: string; db: number; name: string; at?: string; className?: string }) {
  const { act, canEdit } = useApp();
  const [v, auto] = useAutomated(id, "vol", db);
  const c = Math.max(-60, Math.min(6, v));
  // The box shows the number only; the info bar says what it is, with its unit (I4).
  const info = auto ? autoInfo : `${name} volume: ${c <= -60 ? "off (-inf dB)" : `${c.toFixed(1)} dB`}. Drag or scroll to change it, click to type, double-click or ${ALT}-click for 0 dB.`;
  return <ScrubField id={`${at}vol-${id}`} midi={`vol:${id}`} label={`Volume ${name}`} info={info} value={c} reset={0} digits={1} min={-60} max={6} step={1} fine={0.1}
    format={fmtVol} parse={parseVol} disabled={!canEdit()} className={cx(box, auto && "!text-accent", className)}
    onLive={(x) => act.volume(id, x, false)} onSet={(x) => act.volume(id, x, true)} />;
}
export function PanBox({ id, pan, name, at = "s", className }: { id: string; pan: number; name: string; at?: string; className?: string }) {
  const { act, canEdit } = useApp();
  const [v, auto] = useAutomated(id, "pan", pan);
  const info = auto ? autoInfo : `${name} pan: ${Math.abs(v) < 0.005 ? "center" : `${Math.round(Math.abs(v) * 50)} ${v < 0 ? "left" : "right"}`}. Drag or scroll to change it, click to type, double-click or ${ALT}-click to center.`;
  return <ScrubField id={`${at}pan-${id}`} midi={`pan:${id}`} label={`Pan ${name}`} info={info} value={v} reset={0} digits={2} min={-1} max={1} step={0.04} fine={0.02} perPx={0.01}
    format={fmtPan} parse={parsePan} disabled={!canEdit()} className={cx(box, auto && "!text-accent", className)}
    onLive={(x) => act.pan(id, x, false)} onSet={(x) => act.pan(id, x, true)} />;
}
function SendBox({ t, ret, letter }: { t: Track; ret: Track; letter: string }) {
  const { st, act, canEdit } = useApp();
  const db = st.liveVol.get(sendKey(t.id, ret.id)) ?? t.sends[ret.id]?.[0] ?? SEND_OFF_DB;
  return (
    <span className="relative flex">
      <span className="absolute left-1.5 top-1/2 -translate-y-1/2 text-micro text-fg-2 pointer-events-none z-[1]">{letter}</span>
      <ScrubField id={`ssend-${t.id}-${ret.id}`} midi={`send:${t.id}:${ret.id}`} label={`Send ${letter} (${ret.name}) of ${t.name}`} info={`Send ${letter} (${ret.name}) of ${t.name}: ${db <= -60 ? "off" : `${db.toFixed(1)} dB`}. Drag or scroll to change it, double-click or ${ALT}-click to turn it off.`} value={Math.max(-60, Math.min(0, db))} reset={SEND_OFF_DB} digits={1} min={-60} max={0} step={1} fine={0.1}
        format={fmtVol} parse={parseVol} disabled={!canEdit()} className={cx(box, "pl-3")} onSet={(v) => act.send(t.id, ret.id, v, true)} />
    </span>
  );
}

/**
 * The meter's two bars; the frame loop sets `--lv` on `b` ([data-meter], main.tsx). The bars keep
 * their size and only repaint, which is much cheaper with many strips than resizing (test rerun P1).
 */
export function Meter({ id, className }: { id: string; className?: string }) {
  return (
    <div className={cx("flex gap-px", className)} data-meter={id} aria-hidden="true" data-info="Level meter: how loud it plays now.">
      {[0, 1].map((i) => <i key={i} className="flex-1 bg-sunk relative overflow-hidden"><b className="absolute inset-0 bg-[linear-gradient(to_top,var(--color-level)_var(--lv,0%),transparent_var(--lv,0%))]" /></i>)}
    </div>
  );
}

function CompactStrip({ c }: { c: Col | null }) {
  const { model } = useApp();
  const { id, db, pan, name } = useStrip(c);
  const returns = model.returns();
  return (
    <div data-strip={c ? id : undefined} className={cx("h-full flex-none flex gap-1 p-1 bg-fill-2 rounded-1 overflow-hidden", c?.t.off && "opacity-40")} style={{ width: c ? COL : MAIN }}>
      <div className="flex-1 min-w-0 grid grid-cols-2 auto-rows-[22px] gap-1 content-start">
        {c ? <><Activator c={c} /><SoloButton c={c} /></> : <span className="col-span-2 h-ctl-sm flex items-center px-1 text-sm font-medium">Main</span>}
        <VolumeBox id={id} db={db} name={name} />
        {pan !== null ? <PanBox id={id} pan={pan} name={name} /> : <span />}
        {c?.kind === "audio" && !c.t.vca && <div className="col-span-2"><TrackIO t={c.t} /></div>}
        {c?.kind === "audio" && !c.t.vca && returns.map((r, i) => <SendBox key={r.id} t={c.t} ret={r} letter={returnLetter(i)} />)}
      </div>
      <Meter id={id} className="w-[7px]" />
    </div>
  );
}

// dB marks beside the fader, as in Live (no minus signs below 0).
const MARKS = [6, 0, -6, -12, -18, -24, -36, -48, -60];
const IO_H = RECORDING ? 47 : 22; // Audio From (with recording) and Audio To

function LiveStrip({ c }: { c: Col | null }) {
  const { model } = useApp();
  const { id, db, pan, name } = useStrip(c);
  const returns = model.returns();
  const sends = c?.kind === "audio" && !c.t.vca ? returns : [];
  return (
    <div data-strip={c ? id : undefined} className={cx("h-full flex-none flex flex-col gap-1.5 px-1.5 pt-1.5 pb-2 bg-fill-2 rounded-1 overflow-hidden", c?.t.off && "opacity-40")}
      style={{ width: c ? COL : MAIN }}>
      {/* Every strip keeps the I/O's and the sends' room, so the faders line up. */}
      <div className="flex-none flex items-start gap-1" style={{ height: IO_H }}>
        {c?.kind === "audio" && !c.t.vca && <TrackIO t={c.t} />}
        {!c && <><MonoButton className="flex-1" /><BypassButton className="flex-1" /></>}
      </div>
      <div className="h-[34px] flex-none flex items-start justify-center gap-1" role="group" aria-label={sends.length ? `Sends of ${name}` : undefined}>
        {sends.map((r, i) => <SendKnob key={r.id} t={c!.t} ret={r} letter={returnLetter(i)} />)}
        {!c && <Loudness stacked className="w-full" />}
      </div>
      <div className="flex-1 min-h-0 flex gap-1.5">
        <div className="w-[52px] flex-none flex flex-col items-stretch gap-1">
          <PeakBox id={id} />
          <VolumeBox id={id} db={db} name={name} />
          <span className="flex-1" />
          {pan !== null && <PanKnob id={id} pan={pan} name={name} />}
          {c ? <><Activator c={c} /><SoloButton c={c} /></> : <span className="h-ctl-sm flex items-center justify-center text-sm font-medium">Main</span>}
          {RECORDING && c?.kind === "audio" && !c.t.midi && <ArmButton c={c} />}
        </div>
        <LiveFader id={id} db={db} name={name} />
      </div>
    </div>
  );
}

function ArmButton({ c }: { c: Col }) {
  const { st, act } = useApp();
  return (
    <ToggleButton isSelected={st.armed === c.id} aria-label={`Arm ${c.name}`} onChange={() => act.arm(c.id)}
      className="h-ctl-xs rounded-1 border-0 bg-fill-2 grid place-items-center data-selected:bg-danger">
      <i className="size-2 rounded-full bg-fg" />
    </ToggleButton>
  );
}

/** The highest level since the last click on it (main.tsx fills it from the meters). */
function PeakBox({ id }: { id: string }) {
  const { session } = useApp();
  return (
    <button type="button" data-peak={id} aria-label="Peak level: click to reset" onClick={(e) => { session.resetPeak(id); e.currentTarget.textContent = "−∞"; }}
      className="lbl h-ctl-xs rounded-1 border-0 bg-page text-fg text-micro font-medium tabular-nums p-0">−∞</button>
  );
}

/**
 * A Live-style fader: the triangle beside the meter is the volume, with
 * the dB marks to the right. Drags move from where it was (Shift for fine),
 * double-click or Alt-click resets to 0 dB; arrows from React Aria.
 */
function LiveFader({ id, db: held, name }: { id: string; db: number; name: string }) {
  const { act, canEdit } = useApp();
  const [db] = useAutomated(id, "vol", held);
  const drag = useFaderDrag(id, db, "y");
  const wheel = useFaderWheel(id, db);
  return (
    <div className="flex-1 min-w-0 flex gap-1.5 py-1">
      <Slider aria-label={`Volume ${name}`} orientation="vertical" className="flex h-full" minValue={0} maxValue={1} step={0.005}
        value={dbToPos(db)} isDisabled={!canEdit()}
        onChange={(p) => act.volume(id, posToDb(p), false)} onChangeEnd={(p) => act.volume(id, posToDb(p), true)}>
        <SliderTrack ref={wheel} data-midi={`vol:${id}`} className="relative h-full w-[26px] touch-none" onPointerDownCapture={drag} onDoubleClick={() => { if (canEdit()) act.volume(id, 0, true); }}>
          <Meter id={id} className="absolute right-0 inset-y-0 w-[12px] p-0.5 bg-sunk shadow-[inset_0_0_0_1px_var(--color-edge)]" />
          {/* React Aria centres the thumb on its left edge, so left-1/2 keeps it inside the track. */}
          <SliderThumb className="left-1/2 w-[24px] h-3 ">
            <svg viewBox="0 0 24 12" className="block w-[24px] h-3" aria-hidden="true"><path d="M0 0.5 L9 6 L0 11.5Z" fill="var(--color-fg)" /><path d="M9 6H24" stroke="var(--color-fg)" strokeWidth="1" /></svg>
          </SliderThumb>
        </SliderTrack>
      </Slider>
      <div className="relative flex-1 min-w-0 text-micro text-fg-2 tabular-nums" aria-hidden="true">
        {MARKS.map((m) => (
          <span key={m} className="absolute left-0 -translate-y-1/2 flex items-center gap-1 leading-none" style={{ top: `${(1 - dbToPos(m)) * 100}%` }}>
            <i className="w-1 h-px bg-fill-4" />{Math.abs(m)}
          </span>
        ))}
      </div>
    </div>
  );
}

/** An arc knob as in Live: drag up or down (Shift for fine), double-click resets, arrows step. */
function ArcKnob({ label, value, bipolar, size = 26, disabled, attrs, onChange, onReset }: {
  label: string; value: number; bipolar?: boolean; size?: number; disabled?: boolean; attrs?: Record<string, string>;
  onChange: (v: number, commit: boolean) => void; onReset: () => void;
}) {
  const wheel = useWheel<HTMLSpanElement>(value, (v, n, f) => Math.max(0, Math.min(1, v + n * (f ? 0.005 : 0.02))), onChange, disabled);
  return (
    <span ref={wheel} {...attrs} role="slider" tabIndex={0} aria-label={label} aria-valuemin={0} aria-valuemax={1} aria-valuenow={value} aria-disabled={disabled}
      className="block touch-none outline-none" style={{ width: size, height: size }}
      onPointerDown={(ev) => {
        if (disabled || ev.button !== 0) return;
        ev.preventDefault();
        if (ev.altKey) { onReset(); return; }
        const el = ev.currentTarget, y0 = ev.clientY, v0 = value;
        let v = v0;
        el.setPointerCapture(ev.pointerId);
        const move = (e: PointerEvent) => { v = Math.max(0, Math.min(1, v0 + (y0 - e.clientY) / (e.shiftKey ? 600 : 150))); onChange(v, false); };
        const end = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); el.removeEventListener("pointercancel", end); dragEnded(); };
        const up = () => { end(); if (v !== v0) onChange(v, true); };
        dragStarted(() => { end(); onChange(v0, true); });
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
        el.addEventListener("pointercancel", end);
      }}
      onDoubleClick={() => { if (!disabled) onReset(); }}
      onKeyDown={(e) => {
        const d = e.key === "ArrowUp" || e.key === "ArrowRight" ? 1 : e.key === "ArrowDown" || e.key === "ArrowLeft" ? -1 : 0;
        if (!d || disabled) return;
        e.preventDefault(); e.stopPropagation();
        onChange(Math.max(0, Math.min(1, value + d * (e.shiftKey ? 0.01 : 0.05))), true);
      }}>
      {/* The plug-in knobs' drawing (Knob.tsx, Leo 2026-10-28: "use same knobs"). */}
      <KnobFace v={value} zero={bipolar ? 0.5 : 0} size={size} disabled={disabled} />
    </span>
  );
}

function PanKnob({ id, pan, name }: { id: string; pan: number; name: string }) {
  const { act, canEdit } = useApp();
  return (
    <span className="flex flex-col items-center gap-0.5">
      <ArcKnob label={`Pan ${name}`} value={(pan + 1) / 2} bipolar disabled={!canEdit()} attrs={{ "data-midi": `pan:${id}` }}
        onChange={(v, commit) => act.pan(id, Math.round((v * 2 - 1) * 100) / 100, commit)} onReset={() => act.pan(id, 0, true)} />
      <span className="text-micro text-fg-2 tabular-nums leading-none">{fmtPan(pan)}</span>
    </span>
  );
}

// Send knob travel 0..1 is the fader law's -inf..0 dB part.
const toKnob = (db: number) => dbToPos(Math.min(0, db)) / 0.8;
const fromKnob = (v: number) => (v <= 0.001 ? SEND_OFF_DB : posToDb(Math.min(1, v) * 0.8));

function SendKnob({ t, ret, letter }: { t: Track; ret: Track; letter: string }) {
  const { st, act, canEdit } = useApp();
  const db = st.liveVol.get(sendKey(t.id, ret.id)) ?? t.sends[ret.id]?.[0] ?? SEND_OFF_DB;
  const pre = t.sends[ret.id]?.[1] ?? false, key = `${t.id}|${ret.id}`;
  return (
    <span className="flex flex-col items-center leading-none">
      <ArcKnob label={`Send ${letter} (${ret.name}) of ${t.name}`} value={toKnob(db)} size={24} disabled={!canEdit()}
        attrs={{ "data-send": key, "data-midi": `send:${t.id}:${ret.id}`, "data-info": `Send ${letter} (${ret.name}): ${db <= -60 ? "off" : `${db.toFixed(1)} dB`}. Drag or scroll, double-click or ${ALT}-click to turn it off.` }}
        onChange={(v, commit) => act.send(t.id, ret.id, fromKnob(v), commit)} onReset={() => act.send(t.id, ret.id, SEND_OFF_DB, true)} />
      {/* The letter switches the send to pre-fader (blue), as the old mixer's did. */}
      <ToggleButton data-send-pre={key} isSelected={pre} isDisabled={!canEdit()} aria-label={`Send ${letter} pre-fader`}
        data-info={`Send ${letter} is ${pre ? "pre-fader: it doesn't follow the volume" : "post-fader: it follows the volume"}. Click to switch.`}
        onChange={(on) => act.sendPre(t.id, ret.id, on)}
        className="h-3 min-w-3 px-0.5 -mt-0.5 rounded-1 border-0 p-0 bg-transparent text-micro leading-3 text-fg-2 data-selected:bg-accent data-selected:text-white disabled:opacity-60">
        {letter}
      </ToggleButton>
    </span>
  );
}
