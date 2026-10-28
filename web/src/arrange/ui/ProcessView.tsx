// Process (Detail View's third tab, Leo 2026-10-28, as Pro Tools' AudioSuite):
// a plug-in set up on a card of its own, Preview looping the clip through it,
// then Process renders it onto the clip (../process.ts). The Versions list
// beside it plays any step, changes one or removes it. A render keeps going
// when the tab closes; its bar and Cancel are here.

import { useEffect, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { cx, fieldClass, Push, Radio, RadioGroup } from "../../ui/kit";
import type { BridgeClient, Param } from "../bridge/client";
import { keyLabel } from "../keys";
import { RATE } from "../media";
import type { Clip } from "../model";
import {
  changeStep, HANDLE, playVersion, previewInput, previewRender, processClips, removeLater, removeStep, sharing, stepSettings,
  type ProcDeps, type ProcPlugin, type ProcSettings,
} from "../process";
import { FxPicture } from "./FxPicture";
import { Knob } from "./Knob";
import { kindOf, picture, shortName } from "./pluginPicture";
import { useApp, type Ctx } from "./ctx";

// One render at a time, for the whole page: it outlives the tab.
let job: { clips: string[]; label: string; done: number; abort: AbortController } | null = null;
const asked = new Set<string>(); // process plug-ins whose parameters were asked for

function deps(app: Ctx, signal?: AbortSignal, progress?: (d: number) => void): ProcDeps {
  return { model: app.model, media: app.media, bridge: app.bridge, project: app.projectId(), undo: app.sync.undo, signal, progress };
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
    app.toast(abort.signal.aborted ? `${label} cancelled. Nothing changed.` : `${label} didn't finish: ${(e as Error).message}`);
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
function stopLoop() {
  if (!playing) return;
  try { playing.src.stop(); } catch { /* not started */ }
  playing.src.disconnect();
  playing = null;
}

const when = (t: number) => {
  const d = new Date(t), today = new Date().toDateString() === d.toDateString();
  return today ? `today ${d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}` : d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
};
const col = "flex flex-col gap-1.5 min-h-0";
const head = "text-[11px] text-text2 flex-none";
const small = "h-[20px] px-2 text-[11px] leading-none whitespace-nowrap flex-none bg-ctl text-text rounded-[2px] outline-none data-hovered:bg-sel data-disabled:opacity-40 data-focus-visible:outline-2 data-focus-visible:outline-accent";

export function ProcessView({ c }: { c: Clip }) {
  const app = useApp();
  const { model, media, bridge, canEdit, toast, act, sync } = app;
  const edit = canEdit();
  const ready = bridge.state === "ready";
  const share = sharing(model, c);
  const pv = c.pv;
  const [pick, setPick] = useState<ProcPlugin | null>(null);
  const [changing, setChanging] = useState<number | null>(null); // the step Change renders again
  const [inst, setInst] = useState<string | null>(null);
  const [all, setAll] = useState(true);
  const [q, setQ] = useState("");
  const [band, setBand] = useState<number | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const [turned, setTurned] = useState(0); // the card's own knob turns (Bridge doesn't echo those as changes)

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
    return () => { gone = true; if (id) { bridge.closeProcess(id); asked.delete(`${id}|p`); } setInst(null); };
  }, [pick?.id, changing, ready]); // eslint-disable-line react-hooks/exhaustive-deps

  const status = inst ? bridge.chains.get(inst)?.slots[0] : undefined;
  const ok = status?.status === "ok";
  const pk = `${inst}|p`;
  if (inst && ok && !bridge.params.has(pk) && !asked.has(pk)) { asked.add(pk); bridge.requestParams(inst, "p"); }
  const params: Param[] | undefined = inst ? bridge.params.get(pk) : undefined;
  const info = pick && bridge.plugins.find((p) => p.id === pick.id);
  const pic = params?.length && pick ? picture(kindOf(info?.tags ?? "", pick.name), params, pick.name) : null;
  const sel = pic?.kind === "eq" && pic.bands.length ? Math.min(band ?? 0, pic.bands.length - 1) : -1;
  const knobs = !params ? [] : !pic || (pic.kind === "eq" && sel < 0) ? params.slice(0, pic ? 4 : 8)
    : pic.kind === "eq" ? [...pic.bands[sel].knobs, ...(pic.out ? [pic.out] : [])].slice(0, 4) : pic.knobs.slice(0, 4);

  // Preview: renders the clip through the plug-in and loops it; again a moment after the settings change.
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
          const sound = await previewRender(d, await previewInput(d, c, changing), s);
          if (busy.current === b) loop(sound);
        } while (b.again);
      } catch (e) {
        toast(`Preview stopped: ${(e as Error).message}`);
        setPreviewing(false);
      } finally { b.running = false; }
    }, 350);
    return () => clearTimeout(timer);
  }, [previewing, inst, ok, bridge.processRev, turned]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (!previewing) stopLoop(); }, [previewing]);
  useEffect(() => () => { stopLoop(); busy.current = { running: false, again: false }; }, []);

  const choose = (p: ProcPlugin | null, k: number | null = null) => { setPreviewing(false); setBand(null); setChanging(k); setPick(p); };
  const mine = job && job.clips.includes(c.id) ? job : null;
  const canRun = edit && ready && ok && !job;

  const processNow = async () => {
    if (!inst || !pick) return;
    setPreviewing(false);
    const clips = all ? share : [c];
    const label = `Processing ${c.name} with ${pick.name}`;
    if (await run(app, clips, label, async (d) => processClips(d, clips, await settingsOf(bridge, inst, pick), sync.user))) {
      toast(`Processed ${clips.length === 1 ? c.name : `${clips.length} clips`} with ${pick.name}. ${keyLabel("Mod+Z")} undoes it; the original is kept.`);
    }
  };
  const changeNow = async () => {
    if (!inst || !pick || changing === null) return;
    setPreviewing(false);
    const k = changing;
    if (await run(app, share, `Rendering step ${k} again`, async (d) => changeStep(d, share, k, await settingsOf(bridge, inst, pick), sync.user))) {
      toast(`Step ${k} rendered again with its new settings${pv && pv.steps.length > k ? ", and the steps after it" : ""}.`);
      choose(null);
    }
  };
  const removeNow = async (k: number) => {
    if (await run(app, share, `Removing step ${k}`, (d) => removeStep(d, share, k, sync.user))) toast(`Removed step ${k} from ${c.name}.`);
  };
  const playNow = (on: number) => {
    try { playVersion(deps(app), share, on); } catch (e) { toast((e as Error).message); }
  };
  const change = (k: number) => {
    const s = pv!.steps[k - 1];
    if (!bridge.plugins.some((p) => p.id === s.p.id)) { toast(`${s.p.name} isn't in your Togeda Bridge, so this step can't be changed here.`); return; }
    choose(s.p, k);
  };

  const list = bridge.plugins.filter((p) => !q.trim() || `${p.name} ${p.vendor} ${p.category}`.toLowerCase().includes(q.trim().toLowerCase())).slice(0, 60);
  const later = pv && pv.on < pv.steps.length ? pv.steps.length - pv.on : 0;
  const mb = pv ? pv.steps.reduce((sum, s) => sum + s.n * (media.get(s.b)?.channels.length ?? (pv.ch != null ? 1 : 2)) * 4, 0) / 1e6 : 0;

  return (
    <div id="process" className="flex-1 min-h-0 flex gap-3 px-3 py-2 text-[12px] overflow-x-auto">
      {/* The plug-ins in Togeda Bridge. */}
      <div className={cx(col, "w-[190px] flex-none")}>
        <span className={head}>Plug-in</span>
        {ready ? <>
          <input id="proc-search" placeholder="Search plug-ins" aria-label="Search plug-ins to process with" value={q} disabled={changing !== null}
            className={cx(fieldClass, "h-6 text-[12px] flex-none")} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter" && list[0]) choose(list[0]);
            }} />
          <div className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-px" role="listbox" aria-label="Plug-ins to process with">
            {list.length ? list.map((p) => (
              <button key={p.id} type="button" role="option" aria-selected={pick?.id === p.id} data-proc-plugin={p.id} disabled={changing !== null} onClick={() => choose(p)}
                className={cx("text-left border-0 px-1.5 py-[3px] flex flex-col text-[12px] disabled:opacity-40",
                  pick?.id === p.id ? "bg-accent text-white" : "bg-transparent hover:bg-white/8")}>
                {p.name}<small className="text-[10px] opacity-70">{p.vendor} · {p.format}</small>
              </button>
            )) : <p className="m-0 text-[11px] text-text3 px-1.5">{bridge.plugins.length ? "Nothing matches." : "No plug-ins listed."}</p>}
          </div>
        </> : <p className="m-0 text-text2 leading-[1.4]">Process runs the plug-in in Togeda Bridge. Connect it at the top right; the Versions list works without it.</p>}
      </div>

      {/* Its card: picture, knobs, its own window. */}
      <div data-proc-card={pick?.id ?? ""} className="w-[248px] flex-none bg-head flex flex-col min-h-0">
        {pick ? <>
          <div className="h-5 flex-none flex items-center gap-1.5 px-1.5 bg-seg">
            <i className={cx("block size-2.5 flex-none bg-accent", !ok && "opacity-50")} />
            <span className="text-[11px] font-medium truncate flex-1 min-w-0">{pick.name}</span>
            {changing !== null && <span className="text-[10px] leading-[14px] px-1 border border-sel text-text2 flex-none">Step {changing}</span>}
          </div>
          <div className="flex-1 min-h-0 overflow-y-auto p-1.5">
            {pic && <FxPicture pic={pic} sel={sel} onBand={setBand} />}
            {knobs.length ? (
              <div className={cx("grid grid-cols-4 gap-x-1 gap-y-1.5 justify-items-center", pic && "mt-1")}>
                {knobs.map((p) => <Knob key={p.id || p.i} name={p.name} label={pic ? shortName(p.name) : undefined} value={p.v} steps={p.steps} def={p.def}
                  disabled={!edit || !inst} text={`${p.text}${p.unit && !p.text.includes(p.unit) ? ` ${p.unit}` : ""}`}
                  onChange={(v) => { if (inst) bridge.setParam(inst, "p", p.i, v); }} onEnd={() => setTurned((n) => n + 1)} />)}
              </div>
            ) : <p className="m-0 text-[11px] text-text3 leading-[1.4]">
              {status?.status === "failed" ? `Didn't load: ${status.error ?? ""}` : !ok ? "Loading the plug-in…" : params ? "No parameters here. Set it in the Plug-in Window." : "Loading parameters…"}</p>}
          </div>
          <div className="h-[22px] flex-none flex items-center gap-1 px-1.5 border-t border-line">
            <Button data-proc-edit isDisabled={!ok} onPress={() => inst && bridge.openEditor(inst, "p")} className={small}>Plug-in Window</Button>
            <span className="flex-1" />
            {params && <span className="text-[11px] text-text3">{params.length} param{params.length === 1 ? "" : "s"}</span>}
          </div>
        </> : <p className="m-auto px-4 text-center text-text3 leading-[1.4]">Pick a plug-in to set it up here. Preview plays the clip through it.</p>}
      </div>

      {/* What gets processed, and the buttons. */}
      <div className={cx(col, "w-[250px] flex-none")}>
        <span className={head}>{changing !== null ? `Change step ${changing}` : "Process"}</span>
        <span className="text-text2 leading-[1.4]">Includes {HANDLE / RATE} s before and after the clip, so you can still trim and fade it.</span>
        {changing === null && share.length > 1 && (
          <RadioGroup aria-label="Which clips" value={all ? "all" : "one"} onChange={(v) => setAll(v === "all")} isDisabled={!edit} className="flex flex-col gap-1">
            <Radio value="all" data-proc-all="" className="flex items-center gap-1.5">All {share.length} clips that play this audio</Radio>
            <Radio value="one" data-proc-one="" className="flex items-center gap-1.5">Only this clip</Radio>
          </RadioGroup>
        )}
        {changing !== null
          ? <span className="text-text2 leading-[1.4]">Renders step {changing} with these settings{pv && pv.steps.length > changing ? `, then steps ${changing + 1} to ${pv.steps.length} again with their own` : ""}.</span>
          : later > 0 && <span className="text-[#ffb340] leading-[1.4]">Processing now drops {later === 1 ? `step ${pv!.steps.length}, which isn't` : `steps ${pv!.on + 1} to ${pv!.steps.length}, which aren't`} playing. {keyLabel("Mod+Z")} brings {later === 1 ? "it" : "them"} back.</span>}
        <span className="flex-1" />
        {mine && (
          <div data-proc-progress className="flex flex-col gap-1">
            <span className="text-text2">{mine.label}… {Math.round(mine.done * 100)}%</span>
            <span className="h-1 bg-ctl flex-none"><span className="block h-full bg-accent" style={{ width: `${mine.done * 100}%` }} /></span>
          </div>
        )}
        <div className="flex gap-1.5 justify-end flex-wrap">
          {mine ? <Push small id="proc-cancel" onPress={() => mine.abort.abort()}>Cancel</Push> : <>
            {changing !== null && <Push small id="proc-change-cancel" onPress={() => choose(null)}>Cancel Change</Push>}
            <Push small id="proc-preview" aria-pressed={previewing} isDisabled={!ok} onPress={() => { if (!previewing) act.stop(); setPreviewing(!previewing); }}
              className={cx(previewing && "!bg-yellow !text-ink")}>{previewing ? "Stop Preview" : "Preview"}</Push>
            {changing !== null
              ? <Push small primary key="change" id="proc-change" isDisabled={!canRun} onPress={() => void changeNow()}>Render Step {changing} Again</Push>
              : <Push small primary key="run" id="proc-run" isDisabled={!canRun} onPress={() => void processNow()}>Process</Push>}
          </>}
        </div>
      </div>

      {/* Versions: the original and each step, which one plays. */}
      <div data-proc-versions className={cx(col, "flex-1 min-w-[300px]")}>
        <span className={head}>Versions{share.length > 1 ? ` · shared by ${share.length} clips` : ""}</span>
        {!pv ? <p className="m-0 text-text3 leading-[1.4]">Not processed yet. Each Process adds a step here, and the original is always kept.</p> : <>
          <div className="flex-1 min-h-0 overflow-y-auto flex flex-col border-y border-line">
            <Version n={0} name="Original" sub={media.name(pv.ob) ?? "The audio as it came in"} on={pv.on === 0}>
              {pv.on !== 0 && <Button data-proc-play={0} isDisabled={!edit} onPress={() => playNow(0)} className={small}>Play This</Button>}
            </Version>
            {pv.steps.map((s, i) => (
              <Version key={s.b + i} n={i + 1} name={s.p.name} sub={`${s.by}, ${when(s.t)}`} on={pv.on === i + 1}>
                {pv.on !== i + 1 && <Button data-proc-play={i + 1} isDisabled={!edit} onPress={() => playNow(i + 1)} className={small}>Play This</Button>}
                <Button data-proc-change={i + 1} isDisabled={!edit || !ready || !!job || changing !== null} onPress={() => change(i + 1)} className={small}>Change…</Button>
                <Button data-proc-remove={i + 1} isDisabled={!edit || !!job || changing !== null} onPress={() => void removeNow(i + 1)} className={small}>Remove</Button>
              </Version>
            ))}
          </div>
          <div className="flex-none flex items-center gap-2">
            <span className="text-[11px] text-text3 flex-1">{pv.steps.length} step{pv.steps.length === 1 ? "" : "s"} of audio, about {mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB in the project</span>
            {later > 0 && <Button id="proc-drop-later" isDisabled={!edit || !!job} onPress={() => removeLater(deps(app), share)} className={small}>Remove Steps Not Playing</Button>}
          </div>
        </>}
      </div>
    </div>
  );
}

function Version({ n, name, sub, on, children }: { n: number; name: string; sub: string; on: boolean; children?: React.ReactNode }) {
  return (
    <div data-proc-version={n} aria-current={on || undefined} className={cx("flex items-center gap-2 px-2 py-1 border-b border-line last:border-b-0", on && "bg-accent/16")}>
      <span className={cx("w-4 flex-none text-center", on ? "text-accent" : "text-text3")}>{on ? "✓" : n || "○"}</span>
      <span className="flex-1 min-w-0 flex flex-col">
        <span>{name}{on && <span className="text-accent"> · playing</span>}</span>
        <span className="text-[11px] text-text3">{sub}</span>
      </span>
      {children}
    </div>
  );
}
