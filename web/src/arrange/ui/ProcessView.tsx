// Clip FX (Leo 2026-10-28, as Pro Tools' AudioSuite and Studio One's
// Event FX, its words): one small column in the Clip View, design
// https://claude.ai/artifact/KaTHNXzckn1y5i8qrRo5Hc. Pick a plug-in, set it in
// its Plug-in Window, Preview loops the clip through it (or the time
// selection inside it), then Render renders
// it onto the clip (../process.ts). The Version menu picks the version, and
// edits or deletes one. A render keeps going when the clip is deselected;
// its bar and Cancel are here.
//
// Preview as Pro Tools' AudioSuite Preview (Leo 2026-10-31, picks 1-4 and a
// line on the clip): it never moves the playhead (it stops the song only if
// it plays), Play, Space and Stop end it, turning it off always stops it,
// and a yellow line moves over the part of the clip it plays (main.tsx
// draws clipPreviewAt()).

import { useEffect, useRef, useState } from "react";
import { Button, Dialog, DialogTrigger, Menu, MenuItem, MenuTrigger, Popover, Separator } from "react-aria-components";
import { Icon } from "../../ui/Icon";
import { cx, MenuCheck, pushClass, menuItem, menuPop, popPanel, Push, segItemSm, segOn } from "../../ui/kit";
import type { BridgeClient } from "../bridge/client";
import { keyLabel } from "../keys";
import { RATE } from "../media";
import type { Clip } from "../model";
import {
  changeStep, HANDLE, playVersion, previewInput, previewRender, processClips, removeLater, removeStep, sharing, stepSettings,
  type ProcDeps, type ProcPlugin, type ProcSettings,
} from "../process";
import { PluginPicker } from "./TrackView";
import { useApp, type Ctx } from "./ctx";
import { BRIDGE } from "../bridge/name";

// One render at a time, for the whole page: it outlives the tab.
let job: { clips: string[]; label: string; done: number; abort: AbortController } | null = null;

function deps(app: Ctx, signal?: AbortSignal, progress?: (d: number) => void): ProcDeps {
  return { model: app.model, media: app.media, bridge: app.bridge, project: app.projectId(), undo: app.undo, signal, progress };
}

/** Runs a render with its bar; false if it failed or was cancelled (the reason is toasted). */
async function run(app: Ctx, clips: Clip[], label: string, f: (d: ProcDeps) => Promise<void>): Promise<boolean> {
  if (job) { app.toast(`Wait for ${job.label.toLowerCase()} to finish, or cancel it.`); return false; }
  const abort = new AbortController();
  job = { clips: clips.map((c) => c.id), label, done: 0, abort };
  app.ui.bump();
  try {
    await f(deps(app, abort.signal, (d) => {
      if (job && Math.floor(d * 100) !== Math.floor(job.done * 100)) { job.done = d; app.ui.bump(); }
    }));
    return true;
  } catch (e) {
    app.toast(abort.signal.aborted ? `${label} canceled. Nothing changed.` : `${label} didn't finish: ${(e as Error).message}`);
    return false;
  } finally {
    job = null;
    app.ui.bump();
  }
}

/** The process plug-in's settings now, from Togeda Bridge. */
async function settingsOf(bridge: BridgeClient, inst: string, plugin: ProcPlugin): Promise<ProcSettings> {
  const s = await bridge.processState(inst);
  return { plugin, state: s.data || null, params: Object.fromEntries(s.params.filter((p) => p.id).map((p) => [p.id, p.v])) };
}

// Preview: the clip through the plug-in, looping, heard only here.
let out: AudioContext | null = null;
let playing: { src: AudioBufferSourceNode; start: number; len: number } | null = null;
function loop(chs: Float32Array[]) {
  out ??= new AudioContext({ sampleRate: RATE });
  void out.resume();
  // the new render picks up where the old one was in the loop
  const at = playing ? (out.currentTime - playing.start) % playing.len : 0;
  stopLoop();
  if (!chs[0]?.length) return;
  const buf = out.createBuffer(chs.length, chs[0].length, RATE);
  chs.forEach((ch, i) => buf.getChannelData(i).set(ch));
  const src = out.createBufferSource();
  src.buffer = buf;
  src.loop = true;
  src.connect(out.destination);
  src.start(0, Math.min(at, buf.duration));
  playing = { src, start: out.currentTime - Math.min(at, buf.duration), len: buf.duration };
}
/** The clip being previewed: its start (ticks) and the part playing (frames from the clip's start). */
let previewPart: { clip: string; s: number; o: number; n: number } | null = null;
/** Turns the open column's Preview off; set while one is on. */
let endPreview: (() => void) | null = null;

/** Where the Clip FX preview plays now, for the timeline's yellow line; null when none plays. */
export function clipPreviewAt(): { clip: string; s: number; o: number; n: number; at: number } | null {
  if (!playing || !previewPart || !out) return null;
  const t = Math.max(0, out.currentTime - (out.outputLatency || 0) - playing.start);
  const at = Math.min(previewPart.n, (t % playing.len) * RATE);
  return { ...previewPart, at: previewPart.o + at };
}

/** The transport takes over (Play, Space, Stop, as in Pro Tools): a preview ends. True when one was on. */
export function stopClipPreview(): boolean {
  if (!endPreview) return false;
  endPreview();
  return true;
}

/** The part of the clip to preview: a time selection inside it on its track, else the whole clip (frames from its start). */
function partOf(app: Ctx, c: Clip): { o: number; n: number } {
  const r = app.st.range;
  if (r && r.tracks.includes(c.span.t)) {
    const f0 = app.model.ticksToFrames(c.span.s);
    const a = Math.max(0, app.model.ticksToFrames(r.s) - f0), b = Math.min(c.span.n, app.model.ticksToFrames(r.e) - f0);
    if (b - a >= RATE * 0.05) return { o: Math.round(a), n: Math.round(b - a) };
  }
  return { o: 0, n: c.span.n };
}

function stopLoop() {
  if (!playing) return;
  try { playing.src.stop(); } catch { /* not started */ }
  playing.src.disconnect();
  playing = null;
}

const when = (t: number) => {
  const d = new Date(t), today = new Date().toDateString() === d.toDateString();
  return today ? d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }) : d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
};
const small = cx(pushClass({ small: true }), "leading-none flex-none data-disabled:opacity-40");
const popup = cx(small.replace("flex-none", "flex-1"), "min-w-0 inline-flex items-center gap-1.5 text-left");

/** The Clip View's Clip FX column for one clip in the arrangement. */
export function ProcessColumn({ c }: { c: Clip }) {
  const app = useApp();
  const { st, model, bridge, canEdit, toast, act, sync } = app;
  const edit = canEdit();
  const ready = bridge.state === "ready";
  const share = sharing(model, c);
  const pv = c.pv;
  const [pick, setPick] = useState<ProcPlugin | null>(null);
  const [changing, setChanging] = useState<number | null>(null); // the step Change renders again
  const [inst, setInst] = useState<string | null>(null);
  const [all, setAll] = useState(true);
  const [picking, setPicking] = useState(false);
  const [previewing, setPreviewing] = useState(false);

  // Alt+R / "Render with Plug-in…" opens the plug-in picker here.
  useEffect(() => {
    if (!st.process) return;
    st.process = false;
    if (!ready) toast(`Clip FX runs in ${BRIDGE}. Connect to it in Track View.`);
    else if (edit && changing === null) setPicking(true);
  }, [st.process]); // eslint-disable-line react-hooks/exhaustive-deps

  // The picked plug-in, loaded in Bridge (not playing), with a step's saved settings for Change.
  const changeStep_ = changing !== null ? pv?.steps[changing - 1] : undefined;
  useEffect(() => {
    if (!pick || !ready) return;
    let id: string | null = null, gone = false;
    void (async () => {
      const saved = changeStep_ ? await stepSettings(app.projectId(), changeStep_).catch(() => null) : null;
      if (gone) return;
      id = bridge.openProcess(pick.id, saved?.state ?? null, saved?.params ?? {}, `${pick.name} (Process ${c.name})`);
      setInst(id);
    })();
    return () => { gone = true; if (id) bridge.closeProcess(id); setInst(null); };
  }, [pick?.id, changing, ready]); // eslint-disable-line react-hooks/exhaustive-deps

  const status = inst ? bridge.chains.get(inst)?.slots[0] : undefined;
  const ok = status?.status === "ok";
  const part = partOf(app, c), partKey = `${c.span.s}:${part.o}:${part.n}`;
  const previewingNow = useRef(previewing);
  previewingNow.current = previewing;

  // Preview: renders the clip through the plug-in and loops it; again a moment after its settings change.
  const busy = useRef<{ running: boolean; again: boolean }>({ running: false, again: false });
  useEffect(() => {
    if (!previewing || !inst || !ok || !pick) return;
    const timer = setTimeout(async () => {
      const b = busy.current;
      if (b.running) { b.again = true; return; }
      b.running = true;
      try {
        do {
          b.again = false;
          const d = deps(app);
          const s = await settingsOf(bridge, inst, pick);
          const p = partOf(app, c), max = 30 * RATE;
          const sound = await previewRender(d, await previewInput(d, c, changing, max, p), s);
          // Turned off (or the transport took over) while it rendered: it stays off.
          if (busy.current === b && previewingNow.current) {
            previewPart = { clip: c.id, s: c.span.s, o: p.o, n: Math.min(p.n, max) };
            loop(sound);
            act.invalidate(); // the timeline draws the preview's line from now on
          }
        } while (b.again);
      } catch (e) {
        toast(`Preview stopped: ${(e as Error).message}`);
        setPreviewing(false);
      } finally { b.running = false; }
    }, 350);
    return () => clearTimeout(timer);
  }, [previewing, inst, ok, bridge.processRev, partKey]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!previewing) { stopLoop(); previewPart = null; act.invalidate(); return; }
    const end = () => { stopLoop(); previewPart = null; setPreviewing(false); };
    endPreview = end;
    return () => { if (endPreview === end) endPreview = null; };
  }, [previewing]);
  useEffect(() => () => { stopLoop(); previewPart = null; busy.current = { running: false, again: false }; }, []);

  const choose = (p: ProcPlugin | null, k: number | null = null) => { setPreviewing(false); setChanging(k); setPick(p); };
  const mine = job && job.clips.includes(c.id) ? job : null;
  const canRun = edit && ready && ok && !job;

  const processNow = async () => {
    if (!inst || !pick) return;
    setPreviewing(false);
    const clips = all ? share : [c];
    const label = `Rendering ${c.name} with ${pick.name}`;
    if (await run(app, clips, label, async (d) => processClips(d, clips, await settingsOf(bridge, inst, pick), sync.user))) {
      toast(`Rendered ${clips.length === 1 ? c.name : `${clips.length} clips`} with ${pick.name}. ${keyLabel("Mod+Z")} undoes it; the original is kept.`);
    }
  };
  const changeNow = async () => {
    if (!inst || !pick || changing === null) return;
    setPreviewing(false);
    const k = changing;
    if (await run(app, share, `Rendering version ${k} again`, async (d) => changeStep(d, share, k, await settingsOf(bridge, inst, pick), sync.user))) {
      toast(`Version ${k} rendered again with its new settings${pv && pv.steps.length > k ? ", and the versions after it" : ""}.`);
      choose(null);
    }
  };
  const removeNow = async (k: number) => {
    if (await run(app, share, `Deleting version ${k}`, (d) => removeStep(d, share, k, sync.user))) toast(`Deleted version ${k} of ${c.name}.`);
  };
  const playNow = (on: number) => {
    try { playVersion(deps(app), share, on); } catch (e) { toast((e as Error).message); }
  };
  const change = (k: number) => {
    const s = pv!.steps[k - 1];
    if (!ready) { toast(`Edit Settings runs the plug-in in ${BRIDGE}. Connect to it in Track View.`); return; }
    if (!bridge.plugins.some((p) => p.id === s.p.id)) { toast(`${s.p.name} isn't among the plug-ins ${BRIDGE} lists, so this version can't be edited here.`); return; }
    choose(s.p, k);
  };

  const later = pv && pv.on < pv.steps.length ? pv.steps.length - pv.on : 0;
  const playing = pv && pv.on > 0 ? pv.steps[pv.on - 1] : null;
  const vName = playing ? `${pv!.on} ${playing.p.name}` : "Original";
  const noMenu = !edit || !!job || changing !== null;
  // One line says what's going on, the most important first (UX review 2026-10-28).
  const after = changing !== null && pv ? pv.steps.length - changing : 0;
  const [note, tone] = status?.status === "failed" ? [`Didn't load: ${status.error ?? ""}`, "text-red"]
    : status?.status === "stopped" ? [`Stopped working: ${status.error ?? ""}`, "text-red"]
    : pick && !ok && ready ? ["Loading the plug-in…", ""]
    : mine ? ["", ""]
    : changing !== null ? [`Renders ${changing} again${after ? `, and the ${after === 1 ? "version" : `${after} versions`} after it` : ""}.`, ""]
    : later && pick ? [`Render drops ${later === 1 ? `version ${pv!.steps.length}` : `versions ${pv!.on + 1}–${pv!.steps.length}`} · ${keyLabel("Mod+Z")} undoes`, "text-orange"]
    : previewing ? [`Preview on ${vName} · only you hear it`, ""]
    : !ready ? [`Connect ${BRIDGE} in Track View.`, ""]
    : !pick ? ["Pick a plug-in to render onto this clip.", ""]
    : ["", ""];

  return (
    <div id="process" className="w-[264px] px-2.5 py-2.5 flex flex-col gap-1.5 overflow-y-auto">
      <span className="flex items-center gap-1.5 font-medium">
        {changing !== null ? "Edit Settings" : "Clip FX"}
        {!ready && <span className="text-text2 font-normal">· needs {BRIDGE}</span>}
      </span>
      {/* What plays: Preview hears it and Render stacks on it. */}
      <span className="flex items-center gap-1.5">
        <span className="text-text2 w-[52px] flex-none">Version</span>
        <MenuTrigger>
          <Button id="proc-versions" aria-label="Version" isDisabled={!edit || !!mine || changing !== null}
            className={cx(popup, changing !== null && "shadow-[inset_0_0_0_1px_var(--color-accent)] !opacity-100")}>
            <span className="flex-1 whitespace-nowrap overflow-x-clip">{vName}</span>
            <Icon name="updown" className="flex-none text-text2" />
          </Button>
          <Popover placement="bottom start" offset={4} className={menuPop}>
            <Menu data-proc-versions="" className="outline-none" aria-label="Versions"
              disabledKeys={noMenu ? ["change", "remove", "later"] : later ? [] : ["later"]}
              onAction={(k) => {
                const key = String(k);
                if (!pv) return;
                if (key.startsWith("v")) { const n = Number(key.slice(1)); if (n !== pv.on) playNow(n); }
                if (key === "change" && pv.on > 0) change(pv.on);
                if (key === "remove" && pv.on > 0) void removeNow(pv.on);
                if (key === "later") void removeLater(deps(app), share);
              }}>
              <MenuItem id="v0" data-proc-version="0" textValue="Original" className={menuItem}>
                <MenuCheck on={!pv || pv.on === 0} />
                <span className="flex-1 whitespace-nowrap">Original</span>
              </MenuItem>
              {pv?.steps.map((s, i) => (
                <MenuItem key={`v${i + 1}`} id={`v${i + 1}`} data-proc-version={String(i + 1)} textValue={s.p.name} className={menuItem}>
                  <MenuCheck on={pv.on === i + 1} />
                  <span className="flex-1 whitespace-nowrap">{i + 1} {s.p.name}</span>
                  <span className="text-xs opacity-70 ml-4 whitespace-nowrap">{s.by}, {when(s.t)}</span>
                </MenuItem>
              ))}
              {pv && pv.on > 0 && <>
                <Separator className="h-px bg-white/10 my-1.5 mx-2" />
                <MenuItem id="change" data-proc-change={String(pv.on)} className={menuItem}><MenuCheck />Edit Settings…</MenuItem>
                <MenuItem id="remove" data-proc-remove={String(pv.on)} className={menuItem}><MenuCheck />Delete</MenuItem>
              </>}
              {later > 0 && <MenuItem id="later" className={menuItem}><MenuCheck />Delete Unused</MenuItem>}
            </Menu>
          </Popover>
        </MenuTrigger>
      </span>
      <span className="h-px bg-seg flex-none my-0.5" />
      {/* A new render: the plug-in, its window and Preview, then Render. */}
      <DialogTrigger isOpen={picking} onOpenChange={(o) => {
        if (o && !ready) { toast(`Clip FX runs in ${BRIDGE}. Connect to it in Track View.`); return; }
        setPicking(o);
      }}>
        <Button id="proc-pick" aria-label="Clip FX plug-in" isDisabled={!edit || !ready || changing !== null || !!mine} className={cx(popup, "flex-none w-full")}>
          <span className={cx("flex-1 whitespace-nowrap overflow-x-clip", !pick && "text-text2")}>{pick?.name ?? "Choose Plug-in"}</span>
          <Icon name="updown" className="flex-none text-text2" />
        </Button>
        <Popover placement="bottom start" offset={4} containerPadding={8}
          className={cx("w-[260px] h-[280px]", popPanel)}>
          <Dialog aria-label="Clip FX plug-in" className="h-full outline-none p-2 flex flex-col">
            <PluginPicker label="Search plug-ins" onClose={() => setPicking(false)} onPick={(p) => {
              choose({ id: p.id, name: p.name, vendor: p.vendor, format: p.format }); setPicking(false);
            }} />
          </Dialog>
        </Popover>
      </DialogTrigger>
      <span className="flex items-center gap-1.5">
        <Button id="proc-window" isDisabled={!ok || !!mine} onPress={() => inst && bridge.openEditor(inst, "p")} className={small}>Plug-in Window</Button>
        {/* Lit while on, as Warp; its label stays, so nothing moves. */}
        <Button id="proc-preview" aria-pressed={previewing} isDisabled={!ok || !!mine} onPress={() => { if (!previewing) act.stopForPreview(); setPreviewing(!previewing); }}
          className={cx(small, previewing && "!bg-yellow !text-ink")}>Preview</Button>
        <span className="flex-1" />
        <span className="text-text2 text-xs whitespace-nowrap">Handles {HANDLE / RATE} s</span>
      </span>
      {mine ? (
        <span data-proc-progress className="flex items-center gap-1.5">
          <span className="relative flex-1 h-ctl-sm bg-seg rounded-2 overflow-hidden">
            <span className="absolute inset-y-0 left-0 bg-accent" style={{ width: `${mine.done * 100}%` }} />
            <span className="absolute inset-0 flex items-center px-2 text-sm whitespace-nowrap">Rendering {Math.round(mine.done * 100)}%</span>
          </span>
          <Push small id="proc-cancel" onPress={() => mine.abort.abort()}>Cancel</Push>
        </span>
      ) : (
        <span className="flex items-center gap-1.5">
          {changing !== null ? <>
            <Push small primary key="change" id="proc-change" isDisabled={!canRun} className={cx(!canRun && "!bg-ctl !text-text")} onPress={() => void changeNow()}>Render</Push>
            <Push small id="proc-change-cancel" onPress={() => choose(null)}>Cancel</Push>
          </> : <>
            <Push small primary key="run" id="proc-run" isDisabled={!canRun} className={cx(!canRun && "!bg-ctl !text-text")} onPress={() => void processNow()}>Render</Push>
            <span className="flex-1" />
            {share.length > 1 && (
              <span role="radiogroup" aria-label="Which clips" className="flex gap-0.5 p-0.5 bg-seg rounded-2">
                {([[true, `All ${share.length} Copies`], [false, "This Clip"]] as const).map(([v, text]) => (
                  <button key={text} type="button" role="radio" aria-checked={all === v} {...{ [v ? "data-proc-all" : "data-proc-one"]: "" }} disabled={!edit}
                    onClick={() => setAll(v)} className={cx(segItemSm, all === v && segOn)}>{text}</button>
                ))}
              </span>
            )}
          </>}
        </span>
      )}
      <span data-proc-note className={cx("min-h-4 text-xs leading-4 text-text2", tone)}>{note}</span>
    </div>
  );
}
