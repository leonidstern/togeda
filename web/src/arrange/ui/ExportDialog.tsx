// Export dialog (PUX-150; File > Export, Cmd+Shift+E). Rendering, packing
// and the file names are in ../export.ts.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "react-aria-components";
import { Checkbox, cx, Push, Seg, Sheet } from "../../ui/kit";
import { writeDawproject } from "../dawproject/write";
import { fxState, loadFxState } from "../fxstates";
import { download, exportFileName, fmtDb, missingAudio, pack, rangeLabel, rangeTicks, releaseExport, render, stemNames, stemSkip, withPlugins, type ExportContext, type ExportOptions } from "../export";
import { RATE } from "../media";
import { holdReload } from "../../update";

type Result = Awaited<ReturnType<typeof render>>;
type Stage = "setup" | "running" | "clipped" | "done";

let lastNotes = "";

const sub = "sub text-text2 text-[11px] leading-[1.4]";
const box = "px-2.5 py-2 rounded-lg text-[12px] leading-[1.4] mt-2.5";
const warn = cx("warn", box, "bg-[color-mix(in_srgb,var(--color-yellow)_14%,transparent)]");
const ok = cx("ok", box, "bg-[color-mix(in_srgb,var(--color-green)_14%,transparent)]");

export function ExportDialog({ ctx, onClose }: { ctx: ExportContext; onClose: () => void }) {
  const { model, media } = ctx;
  const [tracks] = useState(() => model.allTracks());
  const [names] = useState(() => stemNames(tracks));
  const [channels] = useState(() => {
    const eng = ctx.engine.prepareExport(model, media);
    return new Map(tracks.map((t) => {
      const i = ctx.engine.trackIndexOf(t.id);
      return [t.id, eng && i !== undefined ? eng._daw_export_channels(i) : 2];
    }));
  });
  const [opts, setOpts] = useState<ExportOptions>(() => ({
    kind: "stems", mode: "mixing", format: "int24", range: "song", plugins: ctx.bridge?.state === "ready" ? "printed" : "off",
    tracks: tracks.filter((t) => !t.mute).map((t) => t.id), notes: lastNotes, gainDb: new Map(),
  }));
  const [missing, setMissing] = useState(() => missingAudio(model, media));
  const [stage, setStage] = useState<Stage>("setup");
  const [detail, setDetail] = useState<ReactNode>(null);
  const [progress, setProgress] = useState(0);
  const result = useRef<Result | null>(null);
  const abort = useRef<AbortController | null>(null);

  // Reload (the update bar) asks first while this renders.
  useEffect(() => stage === "running" ? holdReload("An export") : undefined, [stage]);

  const stems = opts.kind === "stems";
  const range = opts.kind === "project" ? null : rangeTicks(ctx, opts.range);
  const project = opts.kind === "project";
  const fx = withPlugins(model); // printed through Togeda Bridge, or left out
  const bridgeOn = ctx.bridge?.state === "ready";
  const busy = stage !== "setup";
  const set = (patch: Partial<ExportOptions>) => { setOpts((o) => ({ ...o, ...patch, gainDb: new Map() })); setStage("setup"); setDetail(null); };

  const finish = (o: ExportOptions, r: Result, miss: typeof missing) => {
    const out = pack(ctx, o, r, miss);
    download(out.name, out.blob);
    releaseExport(out.blob.size);
    const l = r.loudness;
    const line = `${fmtDb(l.lufs, "LUFS")}, true peak ${fmtDb(l.truePeak, "dBTP")}, LRA ${l.lra.toFixed(1)} LU`;
    setDetail(<>
      <div className={ok}><b>Saved {out.name}</b><br />Mix: {line}</div>
      {o.kind === "mix" && l.truePeak > -1 && <p className={cx(sub, "mt-1.5 mb-2.5")}>True peak is above −1 dBTP. That is fine if the mastering engineer expects it; peaks around −6 to −3 dBFS leave them room.</p>}
    </>);
    setStage("done");
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name: out.name, size: out.blob.size, loudness: l,
      files: r.files.map((f) => ({ name: f.name, channels: f.channels, frames: f.frames, peakDb: f.peakDb, overs: f.overs, gainDb: f.gainDb })) };
  };

  // A .dawproject: the arrangement, audio files and plug-in settings, nothing rendered.
  const goProject = async (o: ExportOptions) => {
    setMissing(missingAudio(model, media));
    // Plug-in settings stored by hash come from the bucket first.
    const hashes = model.fxTracks().flatMap((t) => t.fx).map((s) => s.stateHash).filter((h): h is string => !!h);
    if (ctx.projectId) await Promise.all(hashes.map((h) => loadFxState(ctx.projectId!, h)));
    const r = writeDawproject(model, { title: ctx.project, format: o.format, audio: (h) => media.get(h), audioName: (h) => media.name(h),
      fxState });
    const name = exportFileName(ctx, "project", o.format);
    download(name, r.blob);
    setDetail(<div className={ok}><b>Saved {name}</b><br />{r.files} audio file{r.files === 1 ? "" : "s"}{r.lanes ? `, ${r.lanes} automation lane${r.lanes === 1 ? "" : "s"}` : ""}.
      {r.report.length > 0 && <ul className="mt-1 mb-0 pl-[18px] list-disc">{r.report.map((l) => <li key={l}>{l}</li>)}</ul>}</div>);
    setStage("done");
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name, size: r.blob.size, report: r.report, files: r.files, plugins: r.plugins, lanes: r.lanes };
  };

  const go = async (o: ExportOptions) => {
    if (o.kind === "project") { await goProject(o); return; }
    lastNotes = o.notes;
    const miss = missingAudio(model, media);
    setMissing(miss);
    setOpts(o);
    setStage("running");
    setDetail(null);
    setProgress(0);
    abort.current = new AbortController();
    let r: Result;
    try {
      r = await render(ctx, o, setProgress, abort.current.signal);
    } catch (e) {
      setStage("setup");
      setDetail(<div className={warn}>{(e as Error).message === "cancelled" ? "Export canceled." : (e as Error).message}</div>);
      return;
    } finally { abort.current = null; }
    result.current = r;
    const clipped = o.format === "int24" ? r.files.filter((f) => f.overs > 0) : [];
    if (!clipped.length) { finish(o, r, miss); return; }
    setStage("clipped");
    setDetail(<div className={warn}><b>{clipped.length} file{clipped.length > 1 ? "s" : ""} would clip in 24-bit</b>
      <ul className="my-1 pl-[18px] list-disc">{clipped.map((f) => <li key={f.key}>{f.name} peaks at {fmtDb(f.peakDb, "dBFS")} ({f.overs.toLocaleString()} samples over)</li>)}</ul>
      32-bit float keeps the overs. Turning down lowers only these files and notes it in Session info.txt.</div>);
  };

  const close = () => { if (abort.current) abort.current.abort(); else onClose(); };
  const seg = (group: "kind" | "mode" | "format" | "range" | "plugins", items: [string, string, boolean?][], value: string) => (
    <Seg role="group" data-group={group} className="wide flex">
      {items.map(([v, label, off]) => (
        <Button key={v} data-v={v} aria-pressed={v === value} isDisabled={busy || off} onPress={() => set({ [group]: v } as Partial<ExportOptions>)}
          className={cx("lbl flex-1 h-seg rounded-[5px] px-2.5 text-[12px]", v === value && "bg-sel shadow-[0_1px_1px_rgba(0,0,0,0.3)]")}>{label}</Button>
      ))}
    </Seg>
  );

  return (
    <Sheet isOpen onOpenChange={(open) => { if (!open) { abort.current?.abort(); onClose(); } }} id="export-dialog" label="Export" dismissable={false}
      className="w-[520px] px-5 pt-[18px] pb-4">
      <h2 className="m-0 mb-3 text-[15px] font-medium text-center">Export</h2>
      {seg("kind", [["stems", "Stems"], ["mix", "Mix"], ["project", "DAWproject"]], opts.kind)}
      <p className={cx(sub, "mt-1.5 mb-2.5")}>{stems
        ? `One ZIP: a WAV per track ${range ? `of ${rangeLabel(model, range)}` : "from bar 1"}, all the same length, mono tracks as mono files, plus the reference mix and Session info.txt.`
        : project ? "One .dawproject file for Bitwig Studio, Cubase, Studio One and others: tracks, clips with their audio, sends, plug-ins with their settings, automation and sections (as markers)."
        : `One stereo WAV of ${range ? rangeLabel(model, range) : "the whole song from bar 1"}. No limiter, no normalizing, no dither.`}</p>
      <div className="grid grid-cols-[64px_1fr] items-center gap-x-2.5 [&>span]:text-text2 [&>span]:text-[12px] [&>span]:text-right">
        {!project && <>
          <span>Range</span>{seg("range", [["song", "Whole Song"], ["loop", "Loop", !ctx.loop], ["selection", "Selection", !ctx.selection]], opts.range)}
          <span /><p className={cx(sub, "mt-1 mb-2.5")}>{range
            ? `${rangeLabel(model, range)}: ${opts.range === "loop" ? "the loop" : "from the first selected clip to the end of the last"}.`
            : `From bar 1 to the end of the last clip.${!ctx.loop && !ctx.selection ? " Set a loop or select clips to export just that part." : ""}`}</p>
        </>}
        {stems && <>
          <span>Stems</span>{seg("mode", [["mixing", "For Mixing"], ["heard", "As Heard"]], opts.mode)}
          <span /><p className={cx(sub, "mt-1 mb-2.5")}>{opts.mode === "mixing" ? "Pre-fader and pre-pan at unity gain, for the engineer." : "Post-fader and post-pan, always stereo: the stems add up to the mix."}</p>
        </>}
        {!project && fx.length > 0 && <>
          <span>Plug-ins</span>{seg("plugins", [["printed", "Printed", !bridgeOn], ["off", "Left Out"]], opts.plugins)}
          <span /><p className={cx(sub, "mt-1 mb-2.5")}>{opts.plugins === "printed"
            ? `${fx.slice(0, 4).join(", ")}${fx.length > 4 ? ` and ${fx.length - 4} more` : ""} run through Togeda Bridge first, as fast as the plug-ins go.${stems ? ` Each stem has its own track's plug-ins${fx.includes("Main") ? "; only the reference mix has Main's" : ""}.` : ""}`
            : `${fx.slice(0, 4).join(", ")}${fx.length > 4 ? ` and ${fx.length - 4} more` : ""} export without their plug-ins.${bridgeOn ? "" : " Connect Togeda Bridge to print them."}`}</p>
        </>}
        <span>Format</span>{seg("format", [["int24", "24-bit WAV"], ["float32", "32-bit Float WAV"]], opts.format)}
        <span /><p className={cx(sub, "mt-1 mb-2.5")}>{RATE / 1000} kHz, the project rate.{project ? " For the audio files in the project." : ""}</p>
      </div>
      {stems && <>
        <div className="tracks max-h-[190px] overflow-auto rounded-lg bg-lane py-1 mb-2.5">
          {tracks.map((t) => {
            const skip = stemSkip(model, t, opts.mode);
            return (
              <Checkbox key={t.id} className={cx("flex gap-2 h-ctl px-2.5 text-[12px]", skip && "text-text3")} data-track={t.id}
                isSelected={!skip && opts.tracks.includes(t.id)} isDisabled={busy || !!skip}
                onChange={(on) => set({ tracks: tracks.filter((x) => (x.id === t.id ? on : opts.tracks.includes(x.id))).map((x) => x.id) })}>
                <span className="n flex-1 whitespace-nowrap overflow-hidden text-ellipsis">{names.get(t.id)}</span>
                <span className="ch text-text3 text-[11px]">{skip ? `No stem: ${skip}` : channels.get(t.id) === 1 && opts.mode === "mixing" ? "Mono" : "Stereo"}{t.mute ? " · Muted" : ""}</span>
              </Checkbox>
            );
          })}
        </div>
        <label className="notes flex flex-col gap-1 text-text2 text-[11px]">Notes for the engineer
          <textarea id="export-notes" rows={3} placeholder="Written into Session info.txt" disabled={busy} value={opts.notes}
            onChange={(e) => { const notes = e.target.value; setOpts((o) => ({ ...o, notes })); }}
            className="resize-y border-0 rounded-md bg-lane text-text px-2 py-1.5 text-[12px] leading-[1.4] shadow-[inset_0_0_0_1px_var(--color-seg)] outline-none" />
        </label>
      </>}
      {missing.length > 0 && (
        <div className={warn}><b>Waiting for audio ({missing.length} clip{missing.length > 1 ? "s" : ""})</b>
          <ul className="my-1 pl-[18px] list-disc">
            {missing.slice(0, 6).map((g, i) => <li key={i}>{g.clip} on {g.track}, bar {g.bar}</li>)}
            {missing.length > 6 && <li>and {missing.length - 6} more</li>}
          </ul>
          {project ? "They're left out of the .dawproject file." : "They export as silence and are listed in Session info.txt."}</div>
      )}
      {detail}
      <div className="foot flex items-center justify-end gap-2 mt-3.5">
        {stage === "running" ? <progress id="export-progress" max={1} value={progress} className="flex-1 h-1.5 accent-accent" /> : <span className="flex-1" />}
        {stage === "clipped" ? <>
          <Push data-act="save" onPress={() => finish(opts, result.current!, missing)}>Export Clipped</Push>
          <Push data-act="down" onPress={() => {
            const gainDb = new Map(opts.gainDb);
            for (const f of result.current!.files) if (f.overs > 0) gainDb.set(f.key, (f.gainDb - Math.ceil((f.peakDb + 0.1) * 10) / 10));
            void go({ ...opts, gainDb });
          }}>Turn Down and Export</Push>
          <Push primary data-act="float" onPress={() => void go({ ...opts, format: "float32" })}>Export as 32-bit Float</Push>
        </> : stage === "done" ? <Push primary data-act="close" onPress={close}>Done</Push>
          : <>
            <Push data-act="close" onPress={close}>Cancel</Push>
            <Push primary data-act="go" isDisabled={stage === "running" || (stems && !tracks.some((t) => opts.tracks.includes(t.id) && !stemSkip(model, t, opts.mode)))} onPress={() => void go(opts)}>{missing.length ? "Export Without Them" : "Export"}</Push>
          </>}
      </div>
    </Sheet>
  );
}
