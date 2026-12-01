// Export dialog (PUX-150; File > Export, Cmd+Shift+E). Rendering, packing
// and the file names are in ../export.ts. Design B of the Export review
// (Leo 2026-10-28): settings on the left, the files you'll get on the right,
// square corners, our own controls only. Video (step 4 of the video design):
// For the Editor, the picture copied from the linked original with the mix
// in it (../movwrite.ts); To Share, a smaller .mp4 made here (../mp4share.ts);
// both checked against a loudness target.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "react-aria-components";
import { Checkbox, cx, fieldClass, Push, segItem, segOn, Sheet } from "../../ui/kit";
import { aafSequence } from "../aaf/sequence";
import { writeAaf } from "../aaf/write";
import { writeDawproject } from "../dawproject/write";
import { fxState, loadFxState } from "../fxstates";
import {
  download, exportFileName, fmtDb, formatBytes, frameSpan, m4aName, missingAudio, outName, pack, packFiles, packVideo, pictureSpan, quickAudio, rangeLabel, rangeTicks, render,
  sessionInfo, shareFrames,
  stemNames, stemSkip, withPlugins, type ExportContext, type ExportOptions,
} from "../export";
import { readSource, type MovSource } from "../movwrite";
import { M4A_KBPS, m4aSupported } from "../m4a";
import { packShare, probeShare, SHARE_AUDIO, shareAac, shareBitrate, shareSize } from "../mp4share";
import { framesToTc } from "../timecode";
import type { Probe } from "../video-worker";
import { fxOff, type Track } from "../model";
import { RATE } from "../media";
import { chains } from "../prints";
import { isHardware } from "./Hardware";
import { holdReload } from "../../update";
import { inWinApp } from "../../app";
import { appSaves, saveToBounced } from "../nativeExport";
import { BRIDGE, CONNECT_BRIDGE } from "../bridge/name";
import { useApp } from "./ctx";
import { gbText } from "./OriginalsBar";
import { stillQuick } from "./QuickWait";
import { appState } from "../../appState";
import { cutPlan, parseCut, segments as cutSegments, type CutList } from "../cutList";

/** A stretch's key (the app adds its files' sizes and times and hashes it again): FNV-1a 64, twice, as hex. */
function keyOf(s: string): string {
  const one = (seed: bigint) => {
    let h = seed;
    for (let i = 0; i < s.length; i++) { h ^= BigInt(s.charCodeAt(i)); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; }
    return h.toString(16).padStart(16, "0");
  };
  return one(0xcbf29ce484222325n) + one(0x84222325cbf29ce4n);
}

type Result = Awaited<ReturnType<typeof render>>;
type Stage = "setup" | "running" | "clipped" | "done";


const sub = "sub text-text2 text-xs leading-[1.4]";
const box = "px-2.5 py-2 rounded-2 text-sm leading-[1.4] mt-2.5";
const warn = cx("warn", box, "bg-[color-mix(in_srgb,var(--color-yellow)_14%,transparent)]");
const ok = cx("ok", box, "bg-[color-mix(in_srgb,var(--color-green)_14%,transparent)]");
const square = "rounded-2!";
const field = cx(fieldClass, "h-ctl-sm! text-sm");
const textBtn = "text-text text-xs px-1 rounded-2 hover:bg-white/6 disabled:text-text3";

// Settings remembered per project in this browser (not the range's bars, the name or the tracks).
type Saved = Pick<ExportOptions, "kind" | "mode" | "format" | "rate" | "m4a" | "plugins" | "tail" | "range" | "videoFor" | "lines" | "burnIn"> & { addMix: boolean; target?: number | null };
const savedKey = (ctx: ExportContext) => `togeda.export.${ctx.projectId ?? "local"}`;
function loadSaved(ctx: ExportContext): Partial<Saved> {
  try { return JSON.parse(appState.getItem(savedKey(ctx)) ?? "{}") as Partial<Saved>; } catch { return {}; }
}
function save(ctx: ExportContext, o: ExportOptions, addMix: boolean, target: number | null) {
  const s: Saved = { kind: o.kind, mode: o.mode, format: o.kind === "video" && o.videoFor === "share" ? (loadSaved(ctx).format ?? "int24") : o.format, rate: o.rate, m4a: o.m4a, plugins: o.plugins, tail: o.tail,
    range: o.range === "bars" ? "song" : o.range, videoFor: o.videoFor, lines: o.lines, burnIn: o.burnIn, addMix, target };
  try { appState.setItem(savedKey(ctx), JSON.stringify(s)); } catch { /* private window: not remembered */ }
}

const clock = (sec: number) => `${Math.floor(sec / 60)}:${(sec % 60).toFixed(1).padStart(4, "0")}`;
const mb = (bytes: number) => bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`;
const list = (names: string[]) => names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
/** A save into Bounced Files the person canceled (deliver, deliverOne): nothing more to show. */
const CANCELED = Symbol("canceled");
/** Loudness targets for a video's mix (integrated LUFS), or Off. */
const TARGETS: [number, string, string][] = [[-24, "−24", "ATSC A/85 (US broadcast)"], [-23, "−23", "EBU R128 (European broadcast)"],
  [-16, "−16", "Apple Music and podcasts"], [-14, "−14", "YouTube and streaming"]];
const lu = (v: number) => `${Math.abs(v).toFixed(1)} dB`;
/** "−24 LUFS target for ATSC A/85 (US broadcast)" */
const goal = (t: [number, string, string]) => `${String(t[0]).replace("-", "−")} LUFS target for ${t[2]}`;

export function ExportDialog({ ctx, onClose }: { ctx: ExportContext; onClose: () => void }) {
  const { model, media } = ctx;
  const { act } = useApp();
  const [originals, setOriginals] = useState(() => media.originalsHeld());
  // Quick-copy marker pick 3 (Leo 2026-11-10): files still quick copies; Export When Ready waits for their originals.
  const [quick, setQuick] = useState(() => quickAudio(model, media));
  const [waiting, setWaiting] = useState<ExportOptions | null>(null);
  useEffect(() => media.watch(() => {
    const now = quickAudio(model, media);
    setQuick((q) => (q.join() === now.join() ? q : now));
    setOriginals(media.originalsHeld());
  }), [media, model]);
  const [tracks] = useState(() => model.allTracks());
  const [names] = useState(() => stemNames(tracks));
  // The app picks each stem's channels; the estimate is stereo.
  const [{ channels, songFrames }] = useState(() => ({
    channels: new Map(tracks.map((t) => [t.id, 2])),
    songFrames: model.ticksToFrames(model.songEndTick()),
  }));
  const bridgeOn = ctx.bridge?.state === "ready";
  const [opts, setOpts] = useState<ExportOptions>(() => {
    const s = loadSaved(ctx);
    const range = s.range === "loop" && ctx.loop ? "loop" : s.range === "selection" && ctx.selection ? "selection" : "song";
    const map = model.tempoMap();
    const songBars = Math.max(1, Math.ceil(map.barAt(model.songEndTick()) - 1e-9));
    return {
      kind: s.kind === "video" && !ctx.picture ? "mix" : s.kind ?? "stems", mode: s.mode ?? "mixing", format: s.format ?? "int24", range,
      rate: s.rate === 44100 ? 44100 : 48000, m4a: !!s.m4a,
      plugins: bridgeOn && s.plugins !== "off" ? "printed" : "off", tail: s.tail ?? "silent",
      bars: ctx.loop ?? [0, map.tickOfBar(songBars)], name: "",
      tracks: tracks.filter((t) => !t.mute).map((t) => t.id), notes: "", gainDb: new Map(),
      videoFor: s.videoFor === "share" ? "share" : "editor", lines: s.lines === 720 ? 720 : 1080, burnIn: s.burnIn !== false,
    };
  });
  const [addMix, setAddMix] = useState(() => !!loadSaved(ctx).addMix);
  const [target, setTarget] = useState<number | null>(() => loadSaved(ctx).target ?? null);
  // Video: the linked original's header, read once (null while reading).
  const [src, setSrc] = useState<MovSource | null>(null);
  useEffect(() => {
    const f = ctx.picture?.file;
    if (!f) return;
    let live = true;
    void readSource(f).then((r) => { if (live) setSrc(r); });
    return () => { live = false; };
  }, [ctx.picture?.file]);
  // To Share: the file it reads (original or shared copy), probed once; and whether this browser makes AAC.
  const [shareSrc, setShareSrc] = useState<Probe | null | undefined>(undefined); // undefined: still reading
  useEffect(() => {
    const f = ctx.picture?.shareFile;
    if (!f) return;
    let live = true;
    void probeShare(f).then((r) => { if (live) setShareSrc(r); });
    return () => { live = false; };
  }, [ctx.picture?.shareFile]);
  const [aacOk, setAacOk] = useState<boolean | null>(null);
  // In the Togeda window To Share is made by the app (../nativeExport.ts) when the original is in the project
  // folder's Picture: Apple's decoders and encoders then, whatever this page can do itself.
  const [appPic, setAppPic] = useState(false);
  const bridgeReady = ctx.bridge?.state === "ready" && ctx.bridge.can.has("exportVideo");
  useEffect(() => {
    const p = ctx.picture;
    if (!p || p.shareFrom !== "original" || !p.shareFile || !ctx.projectId || !bridgeReady) { setAppPic(false); return; }
    let live = true;
    void ctx.bridge!.songPicture(ctx.projectId, p.name).then((f) => { if (live) setAppPic(!!f && f.size === p.shareFile!.size); });
    return () => { live = false; };
  }, [ctx.picture?.name, ctx.picture?.shareFile, ctx.projectId, bridgeReady]);
  useEffect(() => { let live = true; void shareAac().then((v) => { if (live) setAacOk(v || !!(window as unknown as { __shareOpus?: boolean }).__shareOpus); }); return () => { live = false; }; }, []);
  const [added, setAdded] = useState<"no" | "adding" | "yes">("no");
  const [missing, setMissing] = useState(() => missingAudio(model, media));
  const [m4aOk, setM4aOk] = useState<boolean | null>(null); // null: still asking the browser
  const [stage, setStage] = useState<Stage>("setup");
  const [detail, setDetail] = useState<ReactNode>(null);
  const [progress, setProgress] = useState(0);
  const result = useRef<Result | null>(null);
  // The mix to add to Project Audio: its data, or (made in the app) a token to read it from Bounced Files.
  const saved = useRef<{ name: string; mix: Blob | null; token?: string } | null>(null);
  // The files stay while this window is open: "Add Mix to Project Audio"
  // reads the mix from them (test 2026-10-28: removed after a minute, the add
  // failed). Closing it lets them go, once the download has had time.
  const abort = useRef<AbortController | null>(null);

  // Reload (the update bar) asks first while this renders.
  useEffect(() => stage === "running" ? holdReload("An export") : undefined, [stage]);
  const rate = opts.rate ?? RATE;
  useEffect(() => { let live = true; void m4aSupported(rate).then((v) => { if (live) setM4aOk(v); }); return () => { live = false; }; }, [rate]);

  const stems = opts.kind === "stems";
  const project = opts.kind === "project";
  const aaf = opts.kind === "aaf";
  const asFile = project || aaf; // one file of the arrangement, nothing rendered
  const video = opts.kind === "video";
  const toShare = video && opts.videoFor === "share";
  const picture = ctx.picture;
  // A cut list as the picture (agent video pick 1): only the Togeda app on a Mac draws it, and only To Share.
  const cutList: CutList | null = (() => { const r = picture?.cut ? parseCut(picture.cut) : null; return r && "list" in r ? r.list : null; })();
  const cutApp = !!cutList && ctx.bridge?.state === "ready" && ctx.bridge.can.has("exportCut") && !!ctx.projectId;
  const range = asFile || video ? null : rangeTicks(ctx, opts);
  const fx = withPlugins(model); // printed through Togeda Bridge, or left out
  // Outboard gear (Hardware Insert and Instrument) only plays in real time.
  const gearTracks = chains(model).filter((t) => t.fx.some((x) => isHardware(x.plugin) && !fxOff(t, x))).map((t) => t.name);
  const gear = gearTracks.length ? gearTracks.join(", ") : "";
  const printing = opts.plugins === "printed" && fx.length > 0;
  // The app takes To Share only without gear to print (../nativeExport.ts inAppExport); else the page makes it.
  const appShare = (cutList ? cutApp : appPic) && !(printing && gear);
  const aac = appShare || aacOk;
  const busy = stage !== "setup";
  const set = (patch: Partial<ExportOptions>) => { setOpts((o) => ({ ...o, ...patch, gainDb: new Map() })); setStage("setup"); setDetail(null); };

  // ---------- What you get ----------
  const picDur = (picture?.shareFrom === "original" ? src?.dur : null) || picture?.dur || 0;
  // A cut list goes out whole: its stretches are kept by their place in the whole list.
  const shareRange = !toShare ? null : cutList ? (picDur > 0 ? { first: 0, count: Math.round(picDur * (picture?.r.fps ?? 25)) } : null)
    : shareFrames(ctx, { range: opts.range, bars: opts.bars }, picDur);
  const span = !video || !picture ? null : toShare ? (shareRange ? frameSpan(picture, shareRange.first, shareRange.count) : [0, 0] as [number, number])
    : pictureSpan(picture, src?.dur || picture.dur);
  const shareDims = cutList ? { w: cutList.w, h: cutList.h } : shareSrc ? shareSize(shareSrc, opts.lines ?? 1080) : null;
  const shareRate = cutList ? 0 : shareDims ? shareBitrate(shareDims.w, shareDims.h, { size: picture?.shareFile?.size ?? 0, ...shareSrc! }) : 0;
  const frames = span ? span[1] - span[0] : range ? model.ticksToFrames(range[1]) - model.ticksToFrames(range[0]) : songFrames;
  const seconds = frames / RATE;
  const bytes = formatBytes(opts.format) * (rate / RATE); // per engine frame
  const on = (t: Track) => opts.tracks.includes(t.id) && !stemSkip(model, t, opts.mode);
  const stemCh = (t: Track) => opts.mode === "heard" || (printing && t.fx.some((s) => !fxOff(t, s))) ? 2 : channels.get(t.id) ?? 2;
  const picked = stems ? tracks.filter(on) : [];
  const fileCount = stems ? picked.length + 1 : 1;
  const totalBytes = asFile ? 0 : toShare ? ((shareRate + SHARE_AUDIO) / 8) * seconds
    : frames * bytes * (2 + picked.reduce((n, t) => n + stemCh(t), 0)) + (video ? picture?.file?.size ?? 0 : 0);
  // For the Editor needs the original: it copies the picture as it is. To Share decodes the original or the shared copy.
  const shareTc = (f: number) => picture ? framesToTc(picture.tcFrames + f, picture.r) : "";
  const noVideo = !video ? null : cutList
    ? !cutApp ? "A cut list is drawn and exported by the Togeda app on a Mac: open the project there."
      : !toShare ? "For the Editor copies a video file as it is, and a cut list has none: use To Share."
      : printing && gear ? `Outboard gear (${gear}) prints in real time, so this mix can't go into the cut list's video.`
      : !shareRange ? "The cut list is empty." : null
    : toShare
    ? !picture?.shareFile ? `Link your video first. To Share is made from ${picture?.name ?? "the picture"} or its shared copy, on this computer.`
      : aac === false ? "This browser can't make AAC, so To Share isn't here. Chrome, Edge and Safari can; For the Editor works in every browser."
      : shareSrc === null ? `Can't read ${picture.shareFrom === "copy" ? "the shared copy" : picture.name}.`
      : shareSrc && !shareSrc.decodable && !appShare ? `This browser can't decode ${picture.name}'s picture (${src?.codec ?? shareSrc.codec.split(".")[0]}), so it can't make To Share from it. For the Editor copies it as it is.`
      : !shareRange ? `The ${opts.range === "loop" ? "loop" : "selection"} is outside the picture, which runs ${picture.tc} to ${picture.endTc}.`
      : null
    : !picture?.file
    ? `Link your original video first. For the Editor copies the picture as it is, so it needs ${picture?.name ?? "the file"}${picture?.instead === "nothing" ? "" : `; ${picture!.instead} isn't enough`}.`
    : src?.problem ?? null;
  const plugLine = (t: Track | undefined): string => {
    if (!t) return "";
    const live = t.fx.filter((s) => !fxOff(t, s)).map((s) => s.name), off = t.fx.filter((s) => fxOff(t, s)).map((s) => s.name);
    if (!live.length) return off.length ? `${list(off)} ${off.length > 1 ? "are" : "is"} off` : "No plug-ins";
    return (printing ? list(live) : `Left out: ${list(live)}`) + (off.length ? ` (${list(off)} off)` : "");
  };
  const main = model.masterTrack() ?? undefined;
  const mainLine = main && main.fx.some((s) => !fxOff(main, s)) ? `Main: ${plugLine(main)}` : "Main: no plug-ins";
  const autoName = exportFileName(ctx, opts);

  // ---------- Export ----------
  const addToProject = async (name: string, blob: Blob | null, token?: string) => {
    if (!ctx.addToProject) return;
    setAdded("adding");
    try {
      const data = blob ?? new Blob([await ctx.bridge!.openRead(token!) as BlobPart]);
      await ctx.addToProject(new File([data], name, { type: "audio/wav" }));
      setAdded("yes");
    } catch { setAdded("no"); }
  };

  // After a video: its loudness against the target, with a turn-down when it's louder.
  const videoDone = (o: ExportOptions, r: Result, name: string, size: number, token?: string) => {
    const l = r.loudness, t = TARGETS.find(([v]) => v === target);
    const over = t ? Math.round((l.lufs - t[0]) * 10) / 10 : 0;
    setDetail(<div className={over > 0 ? warn : ok} data-in-app={token ? "" : undefined}>
      {token ? <div className="flex flex-wrap items-center gap-2">
        <b className="flex-1 min-w-0">Saved {name} in Bounced Files</b>
        <Push small className={square} data-act="reveal" onPress={() => ctx.bridge?.send({ t: "exportReveal", token })}>
          {inWinApp ? "Show in File Explorer" : "Show in Finder"}</Push>
      </div> : <b>Saved {name}</b>}
      <div className="grid grid-cols-[auto_1fr] gap-x-3 mt-1 tabular-nums">
        <span className="text-text2">Integrated</span><span>{fmtDb(l.lufs, "LUFS")}</span>
        <span className="text-text2">True peak</span><span>{fmtDb(l.truePeak, "dBTP")}</span>
        <span className="text-text2">Loudness range</span><span>{l.lra.toFixed(1)} LU</span>
        <span className="text-text2">Length</span><span>{clock(r.frames / r.rate)}, {mb(size)}</span>
      </div>
      {t && <p data-loudness className="m-0 mt-1.5 text-sm">{over > 0 ? `${lu(over)} louder than the ${goal(t)}.`
        : over < 0 ? `${lu(over)} quieter than the ${goal(t)}. Togeda doesn't turn it up or limit it.`
        : `On the ${goal(t)}.`}</p>}
      {t && over > 0 && <Push small className={cx(square, "mt-1.5")} data-act="target" onPress={() => void go({ ...o, gainDb: new Map([["mix", Math.round(((o.gainDb.get("mix") ?? 0) - over) * 10) / 10]]) })}>
        Turn Down {lu(over)} and Export Again</Push>}
    </div>);
    setStage("done");
  };

  const BURN_SIZE = { small: 0, medium: 1, large: 2 } as const;

  // In the Togeda window what the page makes goes straight into Bounced Files (rec 5), else it downloads (`fallback`).
  // Saving is part of the export: Cancel stops it, leaves nothing behind and downloads nothing (CANCELED).
  const saving = async <T,>(save: (signal: AbortSignal) => Promise<T>): Promise<T | null | typeof CANCELED> => {
    const ctl = abort.current = new AbortController();
    try { return await save(ctl.signal); }
    catch { if (!ctl.signal.aborted) return null; } // the app couldn't: a download instead
    finally { if (abort.current === ctl) abort.current = null; }
    setStage("setup");
    setDetail(<div className={warn}>Export canceled.</div>);
    return CANCELED;
  };
  // Resolves with the line that says where it went.
  const deliver = async (files: { name: string; data: Blob }[], folder: string | null, name: string, fallback: () => void): Promise<ReactNode | typeof CANCELED> => {
    const bridge = ctx.bridge;
    if (appSaves(bridge)) {
      const r = await saving((signal) => saveToBounced(bridge, files, folder ?? undefined, signal));
      if (r === CANCELED) return r;
      if (r) {
        const token = r.saved[0]?.token;
        return <div className="flex flex-wrap items-center gap-2" data-saved="">
          <b className="flex-1 min-w-0">Saved {r.folder ?? r.saved[0]?.name ?? name} in Bounced Files</b>
          {token && <Push small className={square} data-act="reveal" onPress={() => ctx.bridge?.send({ t: "exportReveal", token, folder: !!r.folder })}>
            {inWinApp ? "Show in File Explorer" : "Show in Finder"}</Push>}
        </div>;
      }
    }
    fallback();
    return <div><b>Saved {name}</b></div>;
  };
  /** One file: its name in Bounced Files and its token, or null when it downloaded. */
  const deliverOne = async (name: string, blob: Blob): Promise<{ name: string; token: string } | null | typeof CANCELED> => {
    const bridge = ctx.bridge;
    if (appSaves(bridge)) {
      const r = await saving((signal) => saveToBounced(bridge, [{ name, data: blob }], undefined, signal));
      if (r === CANCELED) return r;
      if (r?.saved[0]) return r.saved[0];
    }
    download(name, blob);
    return null;
  };

  // Made in the app (../nativeExport.ts): the files are already in the project's Bounced Files; stems get their
  // Session info.txt beside them, and Show in Finder points at them.
  const finishInApp = (o: ExportOptions, r: Result, miss: typeof missing) => {
    const app = r.inApp!, mix = r.files.find((f) => f.key === "mix");
    const shown = app.folder ?? mix?.name ?? "";
    const first = r.files[0]?.token;
    if (o.kind === "stems" && app.folder && ctx.projectId)
      void ctx.bridge?.exportNote(ctx.projectId, app.folder, "Session info.txt", sessionInfo(ctx, o, r.files, r.loudness, r.frames, miss, r.tail, r.rate)).catch(() => {});
    saved.current = mix?.token ? { name: mix.name, mix: null, token: mix.token } : null;
    setAdded("no");
    if (addMix && mix?.token) void addToProject(mix.name, null, mix.token);
    const l = r.loudness;
    setDetail(<div className={ok} data-in-app>
      <div className="flex flex-wrap items-center gap-2">
        <b className="flex-1 min-w-0">Saved {shown} in Bounced Files</b>
        {first && <Push small className={square} data-act="reveal" onPress={() => ctx.bridge?.send({ t: "exportReveal", token: first, folder: !!app.folder })}>
          {inWinApp ? "Show in File Explorer" : "Show in Finder"}</Push>}
      </div>
      <div className="grid grid-cols-[auto_1fr] gap-x-3 mt-1 tabular-nums">
        <span className="text-text2">Integrated</span><span>{fmtDb(l.lufs, "LUFS")}</span>
        <span className="text-text2">True peak</span><span>{fmtDb(l.truePeak, "dBTP")}</span>
        <span className="text-text2">Loudness range</span><span>{l.lra.toFixed(1)} LU</span>
        <span className="text-text2">Length</span><span>{clock(r.frames / r.rate)}{r.tail ? `, with a ${(r.tail / RATE).toFixed(1)} s tail` : ""}</span>
      </div>
      {app.m4aError && <p className="m-0 mt-1.5 text-xs">The M4A copy wasn't made: {app.m4aError}.</p>}
      {o.kind === "mix" && l.truePeak > -1 && <p className="m-0 mt-1.5 text-text2 text-xs">True peak is above −1 dBTP. That is fine if the mastering engineer expects it; peaks around −6 to −3 dBFS leave them room.</p>}
    </div>);
    setStage("done");
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name: shown, inApp: app, loudness: l, tail: r.tail, rate: r.rate,
      m4a: app.m4a ? { name: app.m4a.name, size: app.m4a.size } : null,
      files: r.files.map((f) => ({ name: f.name, channels: f.channels, frames: f.frames, peakDb: f.peakDb, overs: f.overs, gainDb: f.gainDb, size: f.size, token: f.token })) };
  };

  const finish = (o: ExportOptions, r: Result, miss: typeof missing) => {
    const made = r.inApp?.video;
    if (made) { // To Share made in the app, in Bounced Files
        saved.current = null;
      videoDone(o, r, made.name, made.size, made.token);
      (window as unknown as { __lastExport?: unknown }).__lastExport = { name: made.name, size: made.size, loudness: r.loudness, rate: r.rate, inApp: r.inApp, files: [] };
      return;
    }
    if (o.kind === "video" && o.videoFor === "share") {
      const ctl = abort.current = new AbortController();
      void packShare(ctx, o, r, shareSrc!, shareRange!, (d) => setProgress(0.15 + d * 0.85), ctl.signal).then(async (out) => {
        abort.current = null;
        const put = await deliverOne(out.name, out.blob);
        if (put === CANCELED) return;
        saved.current = null;
        videoDone(o, r, put?.name ?? out.name, out.blob.size, put?.token);
        (window as unknown as { __lastExport?: unknown }).__lastExport = { name: out.name, size: out.blob.size, loudness: r.loudness, rate: r.rate, blob: out.blob,
          files: r.files.map((f) => ({ name: f.name, channels: f.channels, frames: f.frames, peakDb: f.peakDb, overs: f.overs, gainDb: f.gainDb })) };
      }, (e: unknown) => {
        abort.current = null;
        setStage("setup");
        const why = e instanceof Error ? e.message : String(e);
        setDetail(<div className={warn}>{why === "cancelled" ? "Export canceled." : `Couldn't make the video: ${why}.`}</div>);
      });
      return;
    }
    if (o.kind === "video") {
      void packVideo(ctx, o, r, src!).then(async (out) => {
        const put = await deliverOne(out.name, out.blob);
        if (put === CANCELED) return;
        saved.current = null;
        videoDone(o, r, put?.name ?? out.name, out.blob.size, put?.token);
        (window as unknown as { __lastExport?: unknown }).__lastExport = { name: out.name, size: out.blob.size, loudness: r.loudness, rate: r.rate, blob: out.blob,
          files: r.files.map((f) => ({ name: f.name, channels: f.channels, frames: f.frames, peakDb: f.peakDb, overs: f.overs, gainDb: f.gainDb })) };
      }, (e: unknown) => { setStage("setup"); setDetail(<div className={warn}>Couldn't write the movie: {e instanceof Error ? e.message : String(e)}.</div>); });
      return;
    }
    if (r.inApp) { finishInApp(o, r, miss); return; }
    const out = pack(ctx, o, r, miss);
    const each = packFiles(ctx, o, r, miss);
    void deliver(each.files, each.folder, out.name, () => {
      download(out.name, out.blob);
      if (o.kind === "mix" && r.m4a) download(m4aName(ctx, o), r.m4a.data);
    }).then((head) => { if (head !== CANCELED) finishPage(o, r, out, head); });
  };
  const finishPage = (o: ExportOptions, r: Result, out: { name: string; blob: Blob }, head: ReactNode) => {
    const l = r.loudness;
    const mix = r.files.find((f) => f.key === "mix")?.data ?? null;
    const mixName = exportFileName(ctx, { ...o, kind: "mix" });
    saved.current = { name: mixName, mix };
    setAdded("no");
    if (addMix && mix) void addToProject(mixName, mix);
    setDetail(<div className={ok}>
      {head}
      <div className="grid grid-cols-[auto_1fr] gap-x-3 mt-1 tabular-nums">
        <span className="text-text2">Integrated</span><span>{fmtDb(l.lufs, "LUFS")}</span>
        <span className="text-text2">True peak</span><span>{fmtDb(l.truePeak, "dBTP")}</span>
        <span className="text-text2">Loudness range</span><span>{l.lra.toFixed(1)} LU</span>
        <span className="text-text2">Length</span><span>{clock(r.frames / r.rate)}{r.tail ? `, with a ${(r.tail / RATE).toFixed(1)} s tail` : ""}</span>
      </div>
      {o.kind === "mix" && l.truePeak > -1 && <p className="m-0 mt-1.5 text-text2 text-xs">True peak is above −1 dBTP. That is fine if the mastering engineer expects it; peaks around −6 to −3 dBFS leave them room.</p>}
    </div>);
    setStage("done");
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name: out.name, size: out.blob.size, loudness: l, tail: r.tail, rate: r.rate,
      m4a: r.m4a ? { name: m4aName(ctx, o), size: r.m4a.data.size, type: r.m4a.data.type } : null,
      files: r.files.map((f) => ({ name: f.name, channels: f.channels, frames: f.frames, peakDb: f.peakDb, overs: f.overs, gainDb: f.gainDb })) };
  };

  // A .dawproject: the arrangement, audio files and plug-in settings, nothing rendered.
  const goProject = async (o: ExportOptions) => {
    setMissing(missingAudio(model, media));
    // Plug-in settings stored by hash come from the bucket first.
    const hashes = model.fxTracks().flatMap((t) => t.fx).map((s) => s.stateHash).filter((h): h is string => !!h);
    if (ctx.projectId) await Promise.all(hashes.map((h) => loadFxState(ctx.projectId!, h)));
    // Long files play from disk: read them in while the project is written.
    const done = await media.inMemory(model.clips().flatMap((c) => c.blob ? [c.blob] : []));
    let r: ReturnType<typeof writeDawproject>;
    try {
      r = writeDawproject(model, { title: ctx.project, format: o.format === "float32" ? "float32" : "int24", audioName: (h) => media.name(h), fxState,
        audio: (h) => { const a = media.get(h); return a?.channels ? { channels: a.channels, frames: a.frames } : undefined; } });
    } finally { done(); }
    const name = outName(ctx, o);
    setStage("running"); // while it saves: Export can't start another, Cancel stops this one
    const head = await deliver([{ name, data: r.blob }], null, name, () => download(name, r.blob));
    if (head === CANCELED) return;
    saved.current = null;
    setDetail(<div className={ok}>{head}{r.files} audio file{r.files === 1 ? "" : "s"}{r.lanes ? `, ${r.lanes} automation lane${r.lanes === 1 ? "" : "s"}` : ""}.
      {r.report.length > 0 && <ul className="mt-1 mb-0 pl-[18px] list-disc">{r.report.map((l) => <li key={l}>{l}</li>)}</ul>}</div>);
    setStage("done");
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name, size: r.blob.size, report: r.report, files: r.files, plugins: r.plugins, lanes: r.lanes };
  };

  // An .aaf for Pro Tools and video editors: the clips as they sit, the audio inside (./aaf/).
  const goAaf = async (o: ExportOptions) => {
    setMissing(missingAudio(model, media));
    setStage("running");
    setDetail(null);
    setProgress(0.2);
    await new Promise((r) => setTimeout(r, 30)); // the bar shows before the work
    const pic = ctx.picture ? { rate: ctx.picture.r, tc: ctx.picture.tcFrames, at: ctx.picture.at, offset: 0 } : null;
    let blob: Blob, seq: ReturnType<typeof aafSequence>;
    const done = await media.inMemory(model.clips().flatMap((c) => c.blob ? [c.blob] : []));
    try {
      seq = aafSequence(model, media, { warps: ctx.engine.warps, picture: pic, title: ctx.project });
      blob = writeAaf(seq.out);
    } catch (e) {
      done();
      setStage("setup");
      setDetail(<div className={warn}>Couldn't write the AAF: {e instanceof Error ? e.message : String(e)}.</div>);
      return;
    }
    done();
    const name = outName(ctx, o);
    const head = await deliver([{ name, data: blob }], null, name, () => download(name, blob));
    if (head === CANCELED) return;
    saved.current = null;
    const clips = seq.out.tracks.reduce((n, t) => n + t.clips.length, 0);
    const notes = [...seq.report, ...(seq.missing.length ? [`Left out, still loading: ${list(seq.missing.slice(0, 4))}${seq.missing.length > 4 ? ` and ${seq.missing.length - 4} more` : ""}.`] : []),
      ...(blob.size > 2e9 ? ["It's over 2 GB, which some apps can't open. Export a shorter part of the project or fewer tracks if it won't open."] : [])];
    setDetail(<div className={ok}>{head}{seq.out.tracks.length} track{seq.out.tracks.length === 1 ? "" : "s"}, {clips} clip{clips === 1 ? "" : "s"}, {mb(blob.size)}{pic ? `, starting at ${framesToTc(seq.out.tc.start, pic.rate)}` : ""}.
      {notes.length > 0 && <ul className="mt-1 mb-0 pl-[18px] list-disc">{notes.map((l) => <li key={l}>{l}</li>)}</ul>}</div>);
    setStage("done");
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name, size: blob.size, blob, report: notes, tracks: seq.out.tracks.length, clips, missing: seq.missing };
  };

  // Export When Ready: the export starts once no file it plays is a quick copy.
  useEffect(() => {
    if (waiting && !quick.length) { const o = waiting; setWaiting(null); void go(o); }
  }, [waiting, quick]); // eslint-disable-line react-hooks/exhaustive-deps
  const whenReady = (o: ExportOptions) => {
    if (originals) { act.downloadOriginals(); setOriginals(null); }
    setWaiting(o);
  };

  // `oneOff` changes this run only, not what the dialog shows or remembers: the clip
  // warning's 32-bit Float stuck to later exports (scenario run 2026-10-28).
  const go = async (shown: ExportOptions, oneOff?: Partial<ExportOptions>) => {
    let o = shown;
    // A video ends with the picture: no tail, 48 kHz, 24 or 16-bit (To Share: float for the AAC), no M4A.
    if (o.kind === "video") o = { ...o, span: span!, tail: "none", m4a: false, rate: RATE,
      format: o.videoFor === "share" ? "float32" : o.format === "int16" ? "int16" : "int24" };
    save(ctx, o, addMix, target);
    if (o.kind === "project") { await goProject(o); return; }
    const shownOpts = o;
    if (oneOff) o = { ...o, ...oneOff };
    if (o.kind === "aaf") { await goAaf(o); return; }
    // the Notes tab (Leo 2026-10-29) replaces the window's own notes box; Session info.txt names quick copies printed
    o = { ...o, notes: model.notes(), quick: quickAudio(model, media).map((h) => media.name(h) ?? h.slice(0, 8)) };
    const miss = missingAudio(model, media);
    setMissing(miss);
    setOpts(shownOpts);
    setStage("running");
    setDetail(null);
    setProgress(0);
    const ctl = abort.current = new AbortController();
    let r: Result;
    try {
      // To Share made in the Togeda app (../nativeExport.ts), when the original is the project folder's Picture.
      if (toShare && appShare && cutList && picture && shareRange && shareDims && ctx.projectId && ctx.bridge) {
        // The app finds each file in the project's Picture by its name, and keeps every stretch it drew by its key.
        o = { ...o, appVideo: { cut: { plan: cutPlan(cutList, (n) => n), segments: cutSegments(cutList, {}, keyOf).map(({ from, to, key }) => ({ from, to, key })) },
          picture: "", name: outName(ctx, o).replace(/\.mp4$/i, ".mov"), ...shareRange, fps: picture.r.fps, ...shareDims, bitrate: 0, tc: null } };
      } else if (toShare && appShare && picture && shareSrc && shareRange && shareDims && ctx.projectId && ctx.bridge) {
        const pic = await ctx.bridge.songPicture(ctx.projectId, picture.name);
        if (ctl.signal.aborted) throw new Error("cancelled");
        if (pic && pic.size === picture.shareFile?.size)
          o = { ...o, appVideo: { picture: pic.token, name: outName(ctx, o), ...shareRange, fps: picture.r.fps, ...shareDims, bitrate: shareRate,
            tc: o.burnIn === false ? null : { start: picture.tcFrames + shareRange.first, df: picture.r.df, top: picture.burn.top, size: BURN_SIZE[picture.burn.size] } } };
      }
      const part = o.kind === "video" && o.videoFor === "share" && !o.appVideo ? 0.15 : 1; // To Share: the picture is most of the work
      r = await render(ctx, o, (d) => setProgress(d * part), ctl.signal);
    } catch (e) {
      setStage("setup");
      setDetail(<div className={warn}>{(e as Error).message === "cancelled" ? "Export canceled." : (e as Error).message}</div>);
      return;
    } finally { abort.current = null; }
    result.current = r;
    const clipped = o.format !== "float32" ? r.files.filter((f) => f.overs > 0) : [];
    if (!clipped.length) { finish(o, r, miss); return; }
    setStage("clipped");
    setDetail(<div className={warn}><b>{clipped.length} file{clipped.length > 1 ? "s" : ""} would clip in {o.format === "int16" ? 16 : 24}-bit</b>
      <ul className="my-1 pl-[18px] list-disc">{clipped.map((f) => <li key={f.key}>{f.name} peaks at {fmtDb(f.peakDb, "dBFS")} ({f.overs.toLocaleString()} samples over)</li>)}</ul>
      32-bit Float keeps the overs. Turn Down lowers only these files and says so in Session info.txt.</div>);
  };

  // Made in the app, a clip warning's files are already in Bounced Files: they go unless Export Clipped keeps them.
  const dropClipped = () => {
    const r = result.current;
    if (stage !== "clipped" || !r?.inApp) return;
    const tokens = [...r.files.map((f) => f.token), r.inApp.m4a?.token].filter((t): t is string => !!t); // the mix's M4A goes with it
    if (tokens.length) ctx.bridge?.send({ t: "exportDiscard", tokens });
    result.current = null;
  };
  const dropRef = useRef(dropClipped);
  dropRef.current = dropClipped;
  useEffect(() => () => dropRef.current(), []);
  const close = () => { if (abort.current) abort.current.abort(); else { dropClipped(); onClose(); } };

  // Our own segmented control, square (Leo 2026-10-27: Live-like corners).
  const seg = (group: "kind" | "mode" | "format" | "rate" | "range" | "plugins" | "tail", items: [string, string, boolean?][], value: string | undefined, off = false) =>
    segOf(group, items, value, (v) => set({ [group]: group === "rate" ? Number(v) : v } as Partial<ExportOptions>), off);
  const segOf = (group: string, items: [string, string, boolean?][], value: string | undefined, pick: (v: string) => void, off = false) => (
    <div role="group" data-group={group} className={cx("flex gap-0.5 p-0.5 rounded-2 bg-seg min-w-0", items.length > 4 ? "flex-nowrap" : "flex-wrap")}>
      {items.map(([v, label, dis]) => (
        <Button key={v} data-v={v} aria-pressed={v === value} isDisabled={busy || off || dis} onPress={() => pick(v)}
          className={cx("lbl flex-1", segItem, items.length > 4 ? "!px-1.5" : "px-2", v === value && segOn)}>{label}</Button>
      ))}
    </div>
  );
  const map = model.tempoMap();
  const barField = (which: 0 | 1) => {
    const b = opts.bars ?? [0, map.tickOfBar(1)];
    const shown = which === 0 ? Math.round(map.barAt(b[0])) + 1 : Math.round(map.barAt(b[1]));
    return (
      <input key={`${which}-${shown}`} data-bar={which ? "end" : "start"} aria-label={which ? "Last bar" : "First bar"} inputMode="numeric" disabled={busy}
        defaultValue={shown} className={cx(field, "w-14 tabular-nums")}
        onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
        onBlur={(e) => {
          const n = Math.round(Number(e.target.value));
          if (!Number.isFinite(n) || n < 1) { e.target.value = String(shown); return; }
          const s = which === 0 ? map.tickOfBar(n - 1) : b[0], end = which === 1 ? map.tickOfBar(n) : b[1];
          set({ range: "bars", bars: [Math.min(s, map.tickOfBar(Math.round(map.barAt(end)) - 1)), Math.max(end, map.tickOfBar(Math.round(map.barAt(s)) + 1))] });
        }} />
    );
  };
  const rangeText = (): string => {
    if (opts.range === "bars") return `${clock(seconds)}`;
    const why = opts.range === "loop" ? "the loop" : opts.range === "selection" ? "the selection" : "from bar 1 to the end of the last clip";
    const off = [!ctx.loop && "Loop is off: set a loop to use it.", !ctx.selection && "Selection needs selected clips or a range."].filter(Boolean).join(" ");
    return `${range ? rangeLabel(model, range) : `Bars 1–${Math.max(1, Math.ceil(songFrames ? map.barAt(model.framesToTicks(songFrames)) - 1e-9 : 1))}`}, ${clock(seconds)}: ${why}.${off ? ` ${off}` : ""}`;
  };

  const label = "text-text2 text-sm text-right";
  const subRow = cx(sub, "col-start-2 -mt-0.5 mb-1");
  const fileRow = (key: string, name: string, meta: string, line?: string, check?: ReactNode) => (
    <div key={key} className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-2 px-2 py-1 border-t border-side first:border-t-0">
      {check ?? <span className="text-sm whitespace-nowrap overflow-hidden">{name}</span>}
      <span className="text-text3 text-xs whitespace-nowrap text-right">{meta}</span>
      {line && <span className="col-span-2 text-text3 text-xs pl-[22px]">{line}</span>}
    </div>
  );

  const left = (
    <div className="grid grid-cols-[58px_minmax(0,1fr)] items-center gap-x-2.5 gap-y-1.5 content-start">
      <span className={label}>Export</span>{seg("kind", [["stems", "Stems"], ["mix", "Mix"], ...(picture ? [["video", "Video"] as [string, string]] : []), ["project", "DAWproject"], ["aaf", "AAF"]], opts.kind)}
      <span className={subRow}>{stems ? "One ZIP: a WAV per track, all the same length, plus the reference mix and Session info.txt."
        : video ? "The picture with the Main mix as its sound. The video's own sound is left out."
        : project ? "One .dawproject file for Bitwig Studio, Cubase, Studio One and others: tracks, clips with their audio, sends, plug-ins with their settings, automation and sections."
        : aaf ? `One .aaf file for Pro Tools, Media Composer, Premiere Pro and Resolve: each track's clips with their audio inside, clip gain, fades and crossfades, volume and pan, and markers${picture ? `, starting at the picture's timecode` : ""}. Tracks go dry: plug-ins and sends stay here.`
        : `One stereo WAV. No limiter, no normalizing${opts.format === "int16" ? "; 16-bit is dithered" : ", no dither"}.`}</span>
      {video && picture && <>
        <span className={label}>For</span>{segOf("for", [["editor", "For the Editor"], ["share", "To Share", aac === false]], opts.videoFor ?? "editor",
          (v) => set({ videoFor: v as "editor" | "share" }))}
        <span className={subRow}>{toShare ? "A smaller .mp4 that plays anywhere, for a director or client. Made on this computer."
          : "A .mov the editor drops into the timeline: your picture copied frame for frame, not re-encoded, with the mix as PCM."}
          {aac === false ? " This browser can't make AAC, so it offers For the Editor only." : ""}</span>
        {toShare && <>
          <span className={label}>Picture</span>{segOf("lines", [["1080", "1080p", !!shareSrc && shareSrc.h <= 720], ["720", "720p"]],
            shareSrc && shareSrc.h <= 720 ? "720" : String(opts.lines ?? 1080), (v) => set({ lines: Number(v) as 1080 | 720 }))}
          <span className={subRow}>{shareDims ? `H.264 at ${shareDims.w}×${shareDims.h}${shareDims.h < (opts.lines ?? 1080) ? ", the picture's own size" : ""}, ${Math.round(shareRate / 1e5) / 10} Mbps.` : "H.264."}
            {picture.shareFrom === "copy" ? " Made from the shared 720p copy, the picture linked here." : " Made from your original."}</span>
        </>}
        <span className={label}>Range</span>{toShare
          ? seg("range", [["song", "Whole Picture"], ["loop", "Loop", !ctx.loop], ["selection", "Selection", !ctx.selection]], opts.range === "loop" || opts.range === "selection" ? opts.range : "song")
          : segOf("range", [["picture", "Whole Picture"]], "picture", () => {})}
        <span className={subRow}>{toShare
          ? shareRange ? `${shareTc(shareRange.first)} to ${shareTc(shareRange.first + shareRange.count)} (${clock(seconds)})${opts.range === "loop" ? ": the loop" : opts.range === "selection" ? ": the selection" : ""}, whole frames of the picture.` : "Nothing of the picture is in it."
          : `${picture.tc} to ${picture.endTc} (${clock(seconds)}), from the picture's first frame, where it starts in the project. A copied picture can only be cut on a keyframe, so the editor's file is always the whole picture.`}</span>
      </>}
      {!asFile && !video && <>
        <span className={label}>Range</span>{seg("range", [["song", "Whole Project"], ["loop", "Loop", !ctx.loop], ["selection", "Selection", !ctx.selection], ["bars", "Bars"]], opts.range)}
        {opts.range === "bars"
          ? <div className="col-start-2 flex items-center gap-1.5 text-sm text-text2 mb-1">Bars {barField(0)} to {barField(1)} <span className="tabular-nums">{rangeText()}</span></div>
          : <span className={subRow}>{rangeText()}</span>}
      </>}
      {!asFile && !video && fx.length > 0 && <>
        <span className={label}>Tail</span>{seg("tail", [["none", "None"], ["2s", "2 s"], ["silent", "Until Silent"]], opts.tail, !printing)}
        <span className={subRow}>{!printing ? "Only printed plug-ins ring on, so with Left Out every file stops at the end."
          : opts.tail === "silent" ? "Reverb and delay ring out after the end until they fall silent, up to 10 s. Every file gets the same tail."
          : opts.tail === "2s" ? "Two seconds after the end in every file." : "Every file stops at the end; reverb and delay are cut off."}</span>
      </>}
      {stems && <>
        <span className={label}>Stems</span>{seg("mode", [["mixing", "For Mixing"], ["heard", "As Heard"]], opts.mode)}
        <span className={subRow}>{opts.mode === "mixing" ? "Pre-fader and pre-pan at unity gain, for the engineer. Mono tracks stay mono." : "Post-fader and post-pan, always stereo: the stems add up to the mix."}</span>
      </>}
      {!asFile && fx.length > 0 && <>
        <span className={label}>Plug-ins</span>{seg("plugins", [["printed", "Printed", !bridgeOn], ["off", "Left Out"]], opts.plugins)}
        <span className={subRow}>{opts.plugins === "printed"
          ? `Through ${BRIDGE} first, as fast as the plug-ins go${gear ? `; ${gear} through your outboard gear in real time, so the export takes as long as the project plays` : ""}.${stems ? ` Each stem has its own track's plug-ins${fx.includes("Main") ? "; only the reference mix has Main's" : ""}.` : ""}`
          : `Every file is dry, as if the plug-ins were off.${bridgeOn ? "" : ` ${CONNECT_BRIDGE} to print them.`}`}</span>
      </>}
      <span className={label}>{toShare ? "Sound" : "Format"}</span>{aaf
        ? segOf("format", [["int24", "24-bit WAV"]], "int24", () => {})
        : project
        ? seg("format", [["int24", "24-bit WAV"], ["float32", "32-bit Float WAV"]], opts.format === "float32" ? "float32" : "int24")
        : toShare ? segOf("sound", [["aac", `AAC ${SHARE_AUDIO / 1000} kbps`]], "aac", () => {})
        : video ? seg("format", [["int24", "24-bit"], ["int16", "16-bit"]], opts.format === "int16" ? "int16" : "int24")
        : seg("format", [["int24", "24-bit"], ["int16", "16-bit"], ["float32", "32-bit Float"]], opts.format)}
      <span className={subRow}>{aaf ? `${RATE / 1000} kHz, the project rate, a mono file per channel inside the .aaf, as Pro Tools keeps them. Warped clips go as they play here.`
        : project ? `${RATE / 1000} kHz, the project rate. For the audio files in the project.`
        : toShare ? `The Main mix, stereo, ${RATE / 1000} kHz.`
        : video ? `Stereo PCM at ${RATE / 1000} kHz, the rate for video${opts.format === "int16" ? ", with triangular dither" : ", no dither"}.`
        : opts.format === "int16" ? "WAV files with triangular dither, for CD and players that need 16-bit."
        : opts.format === "int24" ? "WAV files, no dither: for mixing and mastering." : "WAV files that keep anything above 0 dB."}</span>
      {video && <>
        <span className={label}>Loudness</span>{segOf("target", [["off", "Off"], ...TARGETS.map(([v, l]) => [String(v), l] as [string, string])],
          target === null ? "off" : String(target), (v) => { setTarget(v === "off" ? null : Number(v)); setStage("setup"); setDetail(null); })}
        <span className={subRow}>{target === null ? "No target; the loudness is shown after the export. Targets in LUFS: −24 ATSC A/85 (US broadcast), −23 EBU R128 (European broadcast), −16 Apple, −14 YouTube and streaming."
          : `Measured on the export and compared with the ${goal(TARGETS.find(([v]) => v === target)!)}. Togeda never pushes it up or limits it; if it's louder, you can turn it down and export again.`}</span>
      </>}
      {toShare && <>
        <span className={label}>Timecode</span>
        <Checkbox className="text-sm min-w-0" data-act="burn-in" isSelected={opts.burnIn !== false} isDisabled={busy} onChange={(burnIn) => set({ burnIn })}>Burn in timecode</Checkbox>
        <span className={subRow}>{opts.burnIn !== false ? `White on a dark box at the ${picture?.burn.top ? "top" : "bottom"} of every frame (${picture?.burn.size ?? "medium"}, as your timecode overlay), so reviewers can name the exact frame.` : "A clean picture, nothing drawn on it."}</span>
      </>}
      {!asFile && !video && <>
        <span className={label}>Rate</span>{seg("rate", [["48000", "48 kHz"], ["44100", "44.1 kHz"]], String(rate))}
        <span className={subRow}>{rate === RATE ? "The project rate, no resampling." : "Resampled from 48 kHz, flat to 20 kHz. For CD and music services that ask for 44.1 kHz."}</span>
        <span className={label}>Copy</span>
        <Checkbox className="text-sm min-w-0" data-act="m4a" isSelected={!!opts.m4a && !!m4aOk} isDisabled={busy || !m4aOk}
          onChange={(m4a) => set({ m4a })}>M4A of the mix (AAC {M4A_KBPS} kbps)</Checkbox>
        <span className={subRow}>{m4aOk === false ? "This browser can't make AAC files, so there's no M4A copy here. Safari 26 or later, and Chrome and Edge on Mac and Windows, can."
          : stems ? "A small file for listening on a phone, in the ZIP as 00 Reference Mix.m4a." : "A small file for listening on a phone, saved next to the WAV."}</span>
      </>}
    </div>
  );

  const selectable = tracks.filter((t) => !stemSkip(model, t, opts.mode));
  const right = (
    <div className="flex flex-col gap-1.5 min-w-0">
      <label className="flex flex-col gap-1 text-text2 text-sm">File name
        <input id="export-name" disabled={busy} value={opts.name ?? ""} placeholder={autoName} spellCheck={false}
          onChange={(e) => { const name = e.target.value; setOpts((o) => ({ ...o, name })); }}
          className={cx(field, "w-full placeholder:text-text3")} />
      </label>
      <div className="files rounded-2 bg-lane flex flex-col min-h-0">
        {stems && <div className="flex justify-between items-center gap-2 px-2 h-6 text-xs text-text2 border-b border-black">
          <span>{picked.length} of {selectable.length} tracks</span>
          <span className="flex gap-1">
            <Button data-act="all" className={textBtn} isDisabled={busy} onPress={() => set({ tracks: selectable.map((t) => t.id) })}>All</Button>
            <Button data-act="none" className={textBtn} isDisabled={busy} onPress={() => set({ tracks: [] })}>None</Button>
            <Button data-act="selected" className={textBtn} isDisabled={busy || !ctx.selectedTracks?.length}
              onPress={() => set({ tracks: selectable.filter((t) => ctx.selectedTracks!.includes(t.id)).map((t) => t.id) })}>Selected Tracks</Button>
          </span>
        </div>}
        <div className="tracks max-h-[268px] overflow-auto">
          {toShare && picture ? <div data-video-file className="grid grid-cols-[64px_minmax(0,1fr)] gap-x-2 gap-y-1 px-2 py-1.5 text-sm">
            <span className="text-text2">Picture</span>
            <span>H.264 · {shareDims ? `${shareDims.w}×${shareDims.h}` : "reading…"} · {picture.rate}{shareRate ? ` · ${Math.round(shareRate / 1e5) / 10} Mbps` : ""}</span>
            <span className="text-text2">Sound</span><span>Main · stereo · AAC {SHARE_AUDIO / 1000} kbps</span>
            <span className="text-text2">Timecode</span>
            <span>{opts.burnIn !== false && shareRange
              ? <span data-burn-in className="inline-block bg-black/80 text-white px-1.5 font-mono tabular-nums">{shareTc(shareRange.first)}</span>
              : <span className="tabular-nums">{shareRange ? `${shareTc(shareRange.first)}, not drawn on the picture` : "–"}</span>}</span>
            <span className="text-text2">Length</span><span className="tabular-nums">{clock(seconds)}{shareRate ? ` · about ${mb(totalBytes)}` : ""}</span>
          </div>
          : video && picture ? <div data-video-file className="grid grid-cols-[64px_minmax(0,1fr)] gap-x-2 gap-y-1 px-2 py-1.5 text-sm">
            <span className="text-text2">Picture</span>
            <span>{picture.name} · {src && !src.problem ? `${src.codec} · ` : ""}{picture.size} · {picture.rate}, copied as is</span>
            <span className="text-text2">Sound</span><span>Main · stereo · {RATE / 1000} kHz {opts.format === "int16" ? 16 : 24}-bit PCM</span>
            <span className="text-text2">Timecode</span><span className="tabular-nums">{picture.tc}</span>
            <span className="text-text2">Length</span><span className="tabular-nums">{clock(seconds)}{picture.file ? ` · about ${mb(totalBytes)}` : ""}</span>
          </div>
          : project ? fileRow("project", outName(ctx, opts), "DAWproject", "Every track, clip, send, plug-in setting and automation lane")
          : aaf ? fileRow("aaf", outName(ctx, opts), "AAF", `Every track's clips and audio, fades, clip gain, volume and pan${picture ? `, from ${picture.tc}` : ""}`)
            : !stems ? fileRow("mix", outName(ctx, opts), "Stereo", printing ? `Every track's plug-ins; ${mainLine}` : "Plug-ins left out")
            : <>
              {fileRow("mix", "00 Reference Mix.wav", "Stereo", printing ? mainLine : undefined)}
              {tracks.map((t) => {
                const skip = stemSkip(model, t, opts.mode);
                const sel = !skip && opts.tracks.includes(t.id);
                const meta = skip ? `No stem: ${skip}` : [t.kind === "return" && "Return", t.mute && "Muted", sel || !t.mute ? (stemCh(t) === 1 ? "Mono" : "Stereo") : ""].filter(Boolean).join(" · ");
                return fileRow(t.id, names.get(t.id)!, meta, !skip && fx.length ? plugLine(t) : undefined,
                  <Checkbox className={cx("text-sm min-w-0", !sel && "text-text3")} data-track={t.id} isSelected={sel} isDisabled={busy || !!skip}
                    onChange={(v) => set({ tracks: tracks.filter((x) => (x.id === t.id ? v : opts.tracks.includes(x.id))).map((x) => x.id) })}>
                    <span className="n whitespace-nowrap overflow-hidden">{names.get(t.id)}</span>
                  </Checkbox>);
              })}
            </>}
        </div>
      </div>
      {stems && <p id="export-notes" className="m-0 text-xs text-text2">
        {model.notes().trim() ? "Session info.txt includes the project's Notes (the Notes tab in Comments)." : "Notes for the engineer go in the Notes tab in Comments; Session info.txt includes them."}</p>}
    </div>
  );

  const canAdd = !!ctx.addToProject;
  const cantGo = stage === "running" || (stems && !picked.length) || (video && (!!noVideo || (toShare ? !shareSrc || aac === null : !src)));
  const summary = asFile ? "" : toShare ? (shareRate && shareRange ? `1 file, ${clock(seconds)}, about ${mb(totalBytes)}` : "")
    : video ? (picture?.file ? `1 file, ${clock(seconds)}, about ${mb(totalBytes)}` : "")
    : `${fileCount} file${fileCount === 1 ? "" : "s"}, ${clock(seconds)} each${printing && opts.tail !== "none" ? " plus the tail" : ""}, about ${mb(totalBytes)}`;

  return (
    <Sheet isOpen onOpenChange={(open) => { if (!open) { abort.current?.abort(); onClose(); } }} id="export-dialog" label="Export" dismissable={false}
      className={cx("w-[780px] max-w-[calc(100vw-32px)] px-4 pt-3.5 pb-3.5", square)}>
      <h2 className="m-0 mb-2.5 text-title font-medium">Export</h2>
      <div className="grid grid-cols-1 min-[820px]:grid-cols-2 gap-3.5">{left}{right}</div>
      {missing.length > 0 && (
        <div className={warn}><b>Waiting for audio ({missing.length} clip{missing.length > 1 ? "s" : ""})</b>
          <ul className="my-1 pl-[18px] list-disc">
            {missing.slice(0, 6).map((g, i) => <li key={i}>{g.clip} on {g.track}, bar {g.bar}</li>)}
            {missing.length > 6 && <li>and {missing.length - 6} more</li>}
          </ul>
          {asFile ? `They're left out of the ${aaf ? ".aaf" : ".dawproject"} file.` : "They export as silence and are listed in Session info.txt."}</div>
      )}
      {noVideo && <div data-no-video className={warn}>{noVideo}</div>}
      {quick.length > 0 && stage === "setup" && (
        <div data-quick-copies data-originals-held={originals ? "" : undefined} className={cx(warn, "flex flex-wrap items-center gap-2")}>
          <span className="flex-1 min-w-0">
            {waiting ? `Waiting for the originals: ${quick.length === 1 ? "1 file" : `${quick.length} files`} to go. The export starts when they're here.`
              : `${stillQuick(quick.length)} (smaller, a little lower quality). Export When Ready waits for the originals${originals ? `, and downloads them (${gbText(originals.bytes)})` : ""}, then exports.`}
          </span>
          <Push small className={square} data-act="go-quick" isDisabled={cantGo} onPress={() => { setWaiting(null); void go(opts); }}>Export with Quick Copies</Push>
        </div>
      )}
      {detail}
      <div className="foot flex flex-wrap items-center justify-end gap-2 mt-3">
        {stage === "running" ? <>
          <div id="export-progress" role="progressbar" aria-label="Export progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress * 100)}
            className="flex-1 h-1 rounded-1 bg-seg overflow-hidden"><div className="h-full bg-accent" style={{ width: `${progress * 100}%` }} /></div>
          <span className="text-text2 text-xs tabular-nums w-9 text-right">{Math.round(progress * 100)}%</span>
        </> : stage === "done" ? <span className="flex-1 text-sm text-text2">
            {(saved.current?.mix || saved.current?.token) && canAdd && (added === "yes" ? "Added the mix to Project Audio."
              : added === "adding" ? "Adding the mix to Project Audio…"
              : <Push small className={square} data-act="add-mix" onPress={() => void addToProject(saved.current!.name, saved.current!.mix, saved.current!.token)}>Add Mix to Project Audio</Push>)}
          </span>
          : <>
            {!asFile && !video && <Checkbox className="text-sm mr-auto" data-act="add-mix-check" isSelected={addMix && canAdd} isDisabled={busy || !canAdd} onChange={setAddMix}>
              {canAdd ? "Add the mix to Project Audio" : "Only editors can add the mix to Project Audio"}</Checkbox>}
            <span className="text-text2 text-xs tabular-nums">{summary}</span>
          </>}
        {stage === "clipped" ? <>
          <Push className={square} data-act="save" onPress={() => finish(opts, result.current!, missing)}>Export Clipped</Push>
          <Push className={square} data-act="down" onPress={() => {
            const gainDb = new Map(opts.gainDb);
            for (const f of result.current!.files) if (f.overs > 0) gainDb.set(f.key, (f.gainDb - Math.ceil((f.peakDb + 0.1) * 10) / 10));
            dropClipped();
            void go({ ...opts, gainDb });
          }}>Turn Down and Export</Push>
          {!video && <Push primary className={square} data-act="float" onPress={() => { dropClipped(); void go(opts, { format: "float32" }); }}>Export as 32-bit Float</Push>}
        </> : stage === "done" ? <Push primary className={square} data-act="close" onPress={close}>Done</Push>
          : <>
            <Push className={square} data-act="close" onPress={close}>Cancel</Push>
            <Push primary className={square} data-act="go" isDisabled={cantGo || !!waiting} onPress={() => quick.length ? whenReady(opts) : void go(opts)}>
              {quick.length ? (waiting ? "Waiting for Originals…" : "Export When Ready")
                : missing.length ? "Export Without Them" : asFile ? "Export" : video ? "Export Video" : `Export ${fileCount} File${fileCount === 1 ? "" : "s"}`}</Push>
          </>}
      </div>
    </Sheet>
  );
}
