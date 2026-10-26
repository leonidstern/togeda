// Export (product-ux.md section 12, engine-media.md section 17, as revised by
// the mix engineer review in specs/review-mix-engineer-export.md):
// "Stems for mixing" is one ZIP of 24-bit (or 32-bit float) WAV stems, all
// from bar 1 and the same length, mono kept mono, plus "00 Reference Mix.wav"
// and "Session info.txt". "Mix for mastering" is one WAV. No limiter, no
// normalising, no dither. The engine renders and encodes (engine/src/export.cpp);
// this file names, packs and downloads the files and runs the dialog.

import { dbToGain, type Engine } from "./engine";
import { RATE, type Media } from "./media";
import { PPQ, type Model, type Track } from "./model";

export type ExportKind = "stems" | "mix";
export type StemMode = "mixing" | "heard";
export type Format = "int24" | "float32";

export type ExportOptions = {
  kind: ExportKind;
  mode: StemMode;
  format: Format;
  tracks: string[];               // stems to include, by track id
  notes: string;
  gainDb: Map<string, number>;    // per file key ("mix" or track id): turn-down after a clip warning
};

export type ExportContext = {
  model: Model; media: Media; engine: Engine; user: string; project: string;
  version?: { name: string; at: number } | null;
  comments?: { tick: number; author: string; text: string }[];
};

export type Rendered = {
  key: string; name: string; channels: number; frames: number;
  peakDb: number; overs: number; gainDb: number; data: Blob; crc: number;
};
export type Loudness = { lufs: number; truePeak: number; lra: number; samplePeak: number };
export type Missing = { track: string; clip: string; bar: number };

const CHUNK = 1 << 16; // frames per render call

// ---------- Names (review items 11 and 12) ----------

export function safeName(s: string, fallback = "Track"): string {
  const out = s.replace(/[\\/:*?"<>|\u0000-\u001f\u007f]/g, "_").replace(/\s+/g, " ").trim()
    .replace(/[. ]+$/, "").slice(0, 60).trim();
  return out || fallback;
}

/** "NN Track Name.wav" for every track in session order; duplicates get " 2", " 3". */
export function stemNames(tracks: Track[]): Map<string, string> {
  const width = Math.max(2, String(tracks.length).length);
  const seen = new Map<string, number>();
  const out = new Map<string, string>();
  tracks.forEach((t, i) => {
    let base = safeName(t.name);
    const n = (seen.get(base.toLowerCase()) ?? 0) + 1;
    seen.set(base.toLowerCase(), n);
    if (n > 1) base = `${base} ${n}`;
    out.set(t.id, `${String(i + 1).padStart(width, "0")} ${base}.wav`);
  });
  return out;
}

const bpmTag = (bpm: number) => `${Number(bpm.toFixed(2))}bpm`;
const formatTag = (f: Format) => `${RATE % 1000 ? (RATE / 1000).toFixed(1) : RATE / 1000}k${f === "int24" ? "24" : "32f"}`;

export function exportFileName(ctx: ExportContext, kind: ExportKind, format: Format): string {
  const parts = [safeName(ctx.project, "Project")];
  if (ctx.version) parts.push(safeName(ctx.version.name, "Version"));
  if (kind === "stems") return [...parts, bpmTag(ctx.model.bpm()), formatTag(format), "stems"].join(" - ") + ".zip";
  return [...parts, "mix"].join(" - ") + ".wav";
}

// ---------- Missing audio (PUX-154) ----------

export function missingAudio(model: Model, media: Media): Missing[] {
  const tracks = model.tracks();
  const clips = model.clips();
  const names = new Map(tracks.map((t) => [t.id, t.name]));
  const out: Missing[] = [];
  const add = (c: (typeof clips)[number], tick: number) => {
    if (c.blob && !media.get(c.blob) && names.has(c.span.t))
      out.push({ track: names.get(c.span.t)!, clip: c.name || "Clip", bar: Math.floor(tick / model.ticksPerBar()) + 1 });
  };
  for (const c of clips) if (!c.lane) add(c, c.span.s);
  for (const t of tracks) for (const p of model.compPieces(t, clips)) add(p.clip, p.s);
  return out;
}

// ---------- Render ----------

const db = (lin: number) => (lin > 0 ? 20 * Math.log10(lin) : -Infinity);

/** Renders every file of an export. Throws "cancelled" when the signal aborts. */
export async function render(ctx: ExportContext, opts: ExportOptions,
  progress: (done: number) => void, signal: AbortSignal): Promise<{ files: Rendered[]; loudness: Loudness; frames: number }> {
  const m = ctx.engine.prepareExport(ctx.model, ctx.media);
  if (!m) throw new Error("The audio engine has not loaded.");
  const frames = m._daw_export_length();
  if (frames <= 0) throw new Error("There is no audio to export.");
  if (frames > 0xffffffff / 8) throw new Error("The song is too long for one WAV file.");

  const tracks = ctx.model.tracks();
  const names = stemNames(tracks);
  const master = dbToGain(ctx.model.master().volumeDb);
  const passes: { key: string; name: string; track: number; channels: number; measure: boolean }[] = [
    { key: "mix", name: opts.kind === "stems" ? "00 Reference Mix.wav" : exportFileName(ctx, "mix", opts.format), track: -1, channels: 2, measure: true },
  ];
  if (opts.kind === "stems") {
    for (const t of tracks) {
      if (!opts.tracks.includes(t.id)) continue;
      const i = ctx.engine.trackIndexOf(t.id)!;
      passes.push({ key: t.id, name: names.get(t.id)!, track: i,
        channels: opts.mode === "heard" ? 2 : m._daw_export_channels(i), measure: false });
    }
  }

  const fmt = opts.format === "float32" ? 1 : 0;
  const bytes = fmt ? 4 : 3;
  const out = m._malloc(CHUNK * 2 * 4);
  const hdr = m._malloc(64);
  const lou = m._malloc(32);
  const files: Rendered[] = [];
  let lastYield = performance.now();
  let loudness: Loudness = { lufs: -Infinity, truePeak: -Infinity, lra: 0, samplePeak: -Infinity };
  try {
    for (const [n, p] of passes.entries()) {
      const gainDb = opts.gainDb.get(p.key) ?? 0;
      const ch = m._daw_export_begin(p.track, opts.mode === "heard" ? 1 : 0, master, p.channels, p.measure ? 1 : 0, RATE);
      const hlen = m._daw_wav_header(ch, RATE, fmt, frames, hdr);
      const parts: BlobPart[] = [m.HEAPU8.slice(hdr, hdr + hlen)];
      let crc = crc32(parts[0] as Uint8Array);
      let done = 0;
      for (;;) {
        const got = m._daw_export_render(CHUNK, fmt, dbToGain(gainDb), out);
        if (!got) break;
        const chunk = m.HEAPU8.slice(out, out + got * ch * bytes); // read after the call: memory may have grown
        crc = crc32(chunk, crc);
        parts.push(chunk);
        done += got;
        // Hand the main thread back every ~80 ms so the page stays responsive.
        if (performance.now() - lastYield > 80) {
          progress((n + done / frames) / passes.length);
          await new Promise((r) => setTimeout(r, 0));
          lastYield = performance.now();
          if (signal.aborted) throw new Error("cancelled");
        }
      }
      if ((frames * ch * bytes) % 2) { const pad = new Uint8Array(1); crc = crc32(pad, crc); parts.push(pad); }
      if (p.measure) {
        m._daw_export_loudness(lou);
        const v = m.HEAPF64.subarray(lou >> 3, (lou >> 3) + 4);
        loudness = { lufs: v[0], truePeak: v[1], lra: v[2], samplePeak: v[3] };
      }
      files.push({ key: p.key, name: p.name, channels: ch, frames, peakDb: db(m._daw_export_peak()),
        overs: m._daw_export_overs(), gainDb, data: new Blob(parts, { type: "audio/wav" }), crc });
    }
  } finally {
    m._daw_export_end();
    m._free(out); m._free(hdr); m._free(lou);
  }
  return { files, loudness, frames };
}

// ---------- Session info.txt (review item 13) ----------

const fmtDb = (v: number, unit: string) => (Number.isFinite(v) ? `${v > 0 ? "+" : ""}${v.toFixed(1)} ${unit}` : `-inf ${unit}`);
function clock(seconds: number): string {
  const m = Math.floor(seconds / 60);
  return `${m}:${(seconds - m * 60).toFixed(3).padStart(6, "0")}`;
}
const fmtPan = (p: number) => (Math.abs(p) < 0.005 ? "C" : `${p < 0 ? "L" : "R"}${Math.round(Math.abs(p) * 100)}`);
const stamp = (ms: number) => new Date(ms).toISOString().replace("T", " ").slice(0, 16) + " UTC";

export function sessionInfo(ctx: ExportContext, opts: ExportOptions, files: Rendered[], loudness: Loudness,
  frames: number, missing: Missing[]): string {
  const { model } = ctx;
  const tracks = model.tracks();
  const names = stemNames(tracks);
  const byKey = new Map(files.map((f) => [f.key, f]));
  const tickTime = (t: number) => (t / PPQ) * (60 / model.bpm());
  const [num, den] = model.sig();
  const key = (model.meta.get("key") as string | undefined) || "not set";
  const L: string[] = [];
  const h = (title: string) => L.push("", title, "-".repeat(title.length));
  const row = (k: string, v: string) => L.push(`${(k + ":").padEnd(14)}${v}`);

  L.push("Session info", "============");
  row("Project", ctx.project);
  row("Version", ctx.version ? `${ctx.version.name} (${stamp(ctx.version.at)})` : "current state (not a saved version)");
  row("Exported", `${stamp(Date.now())} by ${ctx.user}`);
  if (opts.notes.trim()) { h("Notes for the engineer"); L.push(...opts.notes.trim().split(/\r?\n/)); }

  h("Format");
  row("Tempo", `${Number(model.bpm().toFixed(2))} BPM, ${num}/${den}`);
  row("Key", key);
  row("Sample rate", `${RATE / 1000} kHz` + (model.rate() !== RATE ? ` (project rate ${model.rate() / 1000} kHz; sources were played at ${RATE / 1000} kHz)` : ", project rate, no resampling"));
  row("Bit depth", opts.format === "int24" ? "24-bit integer WAV, no dither" : "32-bit float WAV");
  row("Processing", "none: no limiter, no normalising, no master effects");
  row("Stem mode", opts.mode === "mixing" ? "For mixing (pre-fader, pre-pan, unity gain)" : "As heard (post-fader, post-pan, master fader, stereo)");
  row("Pan law", "balance: 0 dB at centre, the far side fades out (applies to as-heard stems and the mix)");
  row("Start", "bar 1 (0:00.000) for every file");
  row("Length", `${clock(frames / RATE)} (${frames} samples) for every file`);

  h("Reference mix (00 Reference Mix.wav)");
  L.push("Shared mute is respected, everyone's solo is ignored.");
  row("Integrated", fmtDb(loudness.lufs, "LUFS"));
  row("True peak", fmtDb(loudness.truePeak, "dBTP"));
  row("Range (LRA)", `${loudness.lra.toFixed(1)} LU`);
  row("Sample peak", fmtDb(loudness.samplePeak, "dBFS"));

  h("Tracks");
  const width = Math.max(4, ...tracks.map((t) => names.get(t.id)!.length));
  L.push(`${"File".padEnd(width)}  ${"Ch".padEnd(6)}  ${"Fader".padStart(9)}  ${"Pan".padEnd(4)}  ${"Status".padEnd(9)}  Peak`);
  for (const t of tracks) {
    const f = byKey.get(t.id);
    const status = [t.mute ? "muted" : "", f ? "" : "left out"].filter(Boolean).join(", ") || "-";
    const ch = f ? (f.channels === 1 ? "mono" : "stereo") : "-";
    L.push(`${(f ? f.name : names.get(t.id)!).padEnd(width)}  ${ch.padEnd(6)}  ${fmtDb(t.volumeDb, "dB").padStart(9)}  ${fmtPan(t.pan).padEnd(4)}  ${status.padEnd(9)}  ${f ? fmtDb(f.peakDb, "dBFS") : "-"}`);
  }
  L.push(`Master fader: ${fmtDb(model.master().volumeDb, "dB")}` + (opts.mode === "mixing" ? " (in the reference mix only)" : ""));

  h("Markers");
  const ms = model.markers();
  if (!ms.length) L.push("None.");
  for (const mk of ms) L.push(`Bar ${String(Math.floor(mk.tick / model.ticksPerBar()) + 1).padEnd(5)} ${clock(tickTime(mk.tick))}  ${mk.name}`);

  h("Open comments");
  const cs = ctx.comments ?? [];
  if (!cs.length) L.push("None.");
  for (const c of cs) L.push(`Bar ${String(Math.floor(c.tick / model.ticksPerBar()) + 1).padEnd(5)} ${clock(tickTime(c.tick))}  ${c.author}: ${c.text.replace(/\s+/g, " ")}`);

  h("Warnings");
  const warn: string[] = [];
  for (const f of files) {
    if (f.gainDb) warn.push(`${f.name}: turned down ${Math.abs(f.gainDb).toFixed(1)} dB at export to avoid clipping.`);
    if (f.overs && opts.format === "int24") warn.push(`${f.name}: CLIPPED, ${f.overs} samples at full scale (peak ${fmtDb(f.peakDb, "dBFS")} before clipping).`);
    else if (f.overs) warn.push(`${f.name}: ${f.overs} samples above 0 dBFS, kept in the float file.`);
  }
  for (const g of missing) warn.push(`Missing audio, exported as silence: "${g.clip}" on ${g.track} at bar ${g.bar}.`);
  L.push(...(warn.length ? warn : ["None."]));
  return L.join("\r\n") + "\r\n";
}

// ---------- ZIP (stored, no compression; ENG-125) ----------

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
export function crc32(b: Uint8Array, prev = 0): number {
  let c = ~prev >>> 0;
  for (let i = 0; i < b.length; i++) c = CRC_TABLE[(c ^ b[i]) & 0xff] ^ (c >>> 8);
  return ~c >>> 0;
}

export function zip(entries: { name: string; data: Blob; crc: number }[], now = new Date()): Blob {
  const enc = new TextEncoder();
  const time = (now.getHours() << 11) | (now.getMinutes() << 5) | (now.getSeconds() >> 1);
  const date = ((now.getFullYear() - 1980) << 9) | ((now.getMonth() + 1) << 5) | now.getDate();
  const parts: BlobPart[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const e of entries) {
    const name = enc.encode(e.name);
    const size = e.data.size;
    if (offset + size > 0xfffffffe) throw new Error("The export is larger than 4 GB, which needs ZIP64 (not built yet).");
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, 20, true);
    local.setUint16(6, 0x0800, true); // UTF-8 names
    local.setUint16(8, 0, true);      // stored
    local.setUint16(10, time, true);
    local.setUint16(12, date, true);
    local.setUint32(14, e.crc, true);
    local.setUint32(18, size, true);
    local.setUint32(22, size, true);
    local.setUint16(26, name.length, true);
    parts.push(local.buffer, name, e.data);
    const c = new DataView(new ArrayBuffer(46 + name.length));
    c.setUint32(0, 0x02014b50, true);
    c.setUint16(4, 20, true);
    c.setUint16(6, 20, true);
    c.setUint16(8, 0x0800, true);
    c.setUint16(12, time, true);
    c.setUint16(14, date, true);
    c.setUint32(16, e.crc, true);
    c.setUint32(20, size, true);
    c.setUint32(24, size, true);
    c.setUint16(28, name.length, true);
    c.setUint32(42, offset, true);
    new Uint8Array(c.buffer).set(name, 46);
    central.push(new Uint8Array(c.buffer));
    offset += 30 + name.length + size;
  }
  const cdSize = central.reduce((s, c) => s + c.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, entries.length, true);
  end.setUint16(10, entries.length, true);
  end.setUint32(12, cdSize, true);
  end.setUint32(16, offset, true);
  return new Blob([...parts, ...central, end.buffer], { type: "application/zip" });
}

export function pack(ctx: ExportContext, opts: ExportOptions, r: { files: Rendered[]; loudness: Loudness; frames: number },
  missing: Missing[]): { name: string; blob: Blob } {
  if (opts.kind === "mix") return { name: exportFileName(ctx, "mix", opts.format), blob: r.files[0].data };
  const info = new TextEncoder().encode(sessionInfo(ctx, opts, r.files, r.loudness, r.frames, missing));
  const entries = [...r.files.map((f) => ({ name: f.name, data: f.data, crc: f.crc })),
    { name: "Session info.txt", data: new Blob([info]), crc: crc32(info) }];
  return { name: exportFileName(ctx, "stems", opts.format), blob: zip(entries) };
}

function download(name: string, blob: Blob) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}

// ---------- Dialog (File > Export, Cmd+Shift+E) ----------

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
let dialog: HTMLDialogElement | null = null;
let lastNotes = "";

export function openExport(ctx: ExportContext) {
  if (dialog?.open) return;
  const { model, media } = ctx;
  const tracks = model.tracks();
  const names = stemNames(tracks);
  const opts: ExportOptions = {
    kind: "stems", mode: "mixing", format: "int24",
    tracks: tracks.filter((t) => !t.mute).map((t) => t.id), notes: lastNotes, gainDb: new Map(),
  };
  const eng = ctx.engine.prepareExport(model, media);
  const channels = new Map(tracks.map((t) => {
    const i = ctx.engine.trackIndexOf(t.id);
    return [t.id, eng && i !== undefined ? eng._daw_export_channels(i) : 2];
  }));
  let missing = missingAudio(model, media);
  let abort: AbortController | null = null;

  dialog?.remove();
  const d = dialog = document.createElement("dialog");
  d.id = "export-dialog";
  d.addEventListener("keydown", (e) => e.stopPropagation()); // keep Space and shortcuts in the dialog
  d.addEventListener("close", () => { abort?.abort(); d.remove(); });
  document.body.append(d);

  const draw = (state: "setup" | "running" | "clipped" | "done", detail = "") => {
    const stems = opts.kind === "stems";
    const seg = (name: string, items: [string, string][], value: string) =>
      `<div class="seg wide" role="group" data-group="${name}">${items.map(([v, label]) =>
        `<button data-v="${v}" aria-pressed="${v === value}" ${state !== "setup" ? "disabled" : ""}>${label}</button>`).join("")}</div>`;
    d.innerHTML = `<h2>Export</h2>
      ${seg("kind", [["stems", "Stems for Mixing"], ["mix", "Mix for Mastering"]], opts.kind)}
      <p class="sub">${stems
        ? "One ZIP: a WAV per track from bar 1, all the same length, mono tracks as mono files, plus the reference mix and Session info.txt."
        : "One stereo WAV of the whole song from bar 1. No limiter, no normalising, no dither."}</p>
      <div class="grid">
        ${stems ? `<span>Stems</span>${seg("mode", [["mixing", "For Mixing"], ["heard", "As Heard"]], opts.mode)}
        <span></span><p class="sub">${opts.mode === "mixing" ? "Pre-fader and pre-pan at unity gain: raw tracks for the engineer." : "Post-fader and post-pan, always stereo: the stems add up to the mix."}</p>` : ""}
        <span>Format</span>${seg("format", [["int24", "24-bit WAV"], ["float32", "32-bit Float WAV"]], opts.format)}
        <span></span><p class="sub">${RATE / 1000} kHz, the project rate.</p>
      </div>
      ${stems ? `<div class="tracks">${tracks.map((t) => `<label><input type="checkbox" data-track="${t.id}" ${opts.tracks.includes(t.id) ? "checked" : ""} ${state !== "setup" ? "disabled" : ""}>
        <span class="n">${esc(names.get(t.id)!)}</span><span class="ch">${channels.get(t.id) === 1 && opts.mode === "mixing" ? "Mono" : "Stereo"}${t.mute ? " · Muted" : ""}</span></label>`).join("")}</div>
      <label class="notes">Notes for the engineer<textarea id="export-notes" rows="3" placeholder="Written into Session info.txt" ${state !== "setup" ? "disabled" : ""}>${esc(opts.notes)}</textarea></label>` : ""}
      ${missing.length ? `<div class="warn"><b>Waiting for audio (${missing.length} clip${missing.length > 1 ? "s" : ""})</b>
        <ul>${missing.slice(0, 6).map((g) => `<li>${esc(g.clip)} on ${esc(g.track)}, bar ${g.bar}</li>`).join("")}${missing.length > 6 ? `<li>and ${missing.length - 6} more</li>` : ""}</ul>
        They export as silence and are listed in Session info.txt.</div>` : ""}
      ${detail}
      <div class="foot">
        ${state === "running" ? `<progress id="export-progress" max="1" value="0"></progress>` : `<span class="flex"></span>`}
        ${state === "clipped" ? `<button class="push" data-act="save">Save Clipped</button><button class="push" data-act="down">Turn Down and Export</button><button class="push primary" data-act="float">Export as 32-bit Float</button>`
        : state === "done" ? `<button class="push primary" data-act="close">Done</button>`
        : `<button class="push" data-act="close">Cancel</button><button class="push primary" data-act="go" ${state === "running" || (stems && !opts.tracks.length) ? "disabled" : ""}>${missing.length ? "Export Without Them" : "Export"}</button>`}
      </div>`;
  };

  let result: Awaited<ReturnType<typeof render>> | null = null;
  const finish = () => {
    const out = pack(ctx, opts, result!, missing);
    download(out.name, out.blob);
    const l = result!.loudness;
    const line = `${fmtDb(l.lufs, "LUFS")}, true peak ${fmtDb(l.truePeak, "dBTP")}, LRA ${l.lra.toFixed(1)} LU`;
    const hot = opts.kind === "mix" && l.truePeak > -1
      ? `<p class="sub">True peak is above -1 dBTP. That is fine if the mastering engineer expects it; peaks around -6 to -3 dBFS leave them room.</p>` : "";
    draw("done", `<div class="ok"><b>Saved ${esc(out.name)}</b><br>Mix: ${line}</div>${hot}`);
    (window as unknown as { __lastExport?: unknown }).__lastExport = { name: out.name, size: out.blob.size, loudness: l,
      files: result!.files.map((f) => ({ name: f.name, channels: f.channels, frames: f.frames, peakDb: f.peakDb, overs: f.overs, gainDb: f.gainDb })) };
  };
  const go = async () => {
    lastNotes = opts.notes;
    missing = missingAudio(model, media);
    draw("running");
    abort = new AbortController();
    try {
      result = await render(ctx, opts, (p) => { const el = d.querySelector<HTMLProgressElement>("#export-progress"); if (el) el.value = p; }, abort.signal);
    } catch (e) {
      if (!d.open) return;
      draw("setup", `<div class="warn">${esc((e as Error).message === "cancelled" ? "Export cancelled." : (e as Error).message)}</div>`);
      return;
    } finally { abort = null; }
    const clipped = opts.format === "int24" ? result.files.filter((f) => f.overs > 0) : [];
    if (!clipped.length) { finish(); return; }
    draw("clipped", `<div class="warn"><b>${clipped.length} file${clipped.length > 1 ? "s" : ""} would clip in 24-bit</b>
      <ul>${clipped.map((f) => `<li>${esc(f.name)} peaks at ${fmtDb(f.peakDb, "dBFS")} (${f.overs} samples over)</li>`).join("")}</ul>
      32-bit float keeps the overs. Turning down lowers only these files and notes it in Session info.txt.</div>`);
  };

  d.addEventListener("click", (ev) => {
    const b = (ev.target as HTMLElement).closest("button");
    if (!b || b.disabled) return;
    const group = b.parentElement?.dataset.group as "kind" | "mode" | "format" | undefined;
    if (group) { (opts as Record<string, unknown>)[group] = b.dataset.v; opts.gainDb.clear(); draw("setup"); return; }
    switch (b.dataset.act) {
      case "close": abort ? abort.abort() : d.close(); break;
      case "go": go(); break;
      case "save": finish(); break;
      case "float": opts.format = "float32"; go(); break;
      case "down":
        for (const f of result!.files) if (f.overs > 0) opts.gainDb.set(f.key, (f.gainDb - Math.ceil((f.peakDb + 0.1) * 10) / 10));
        go();
        break;
    }
  });
  d.addEventListener("change", (ev) => {
    const el = ev.target as HTMLInputElement;
    if (!el.dataset.track) return;
    opts.tracks = tracks.filter((t) => (t.id === el.dataset.track ? el.checked : opts.tracks.includes(t.id))).map((t) => t.id);
    draw("setup");
  });
  d.addEventListener("input", (ev) => { if ((ev.target as HTMLElement).id === "export-notes") opts.notes = (ev.target as HTMLTextAreaElement).value; });
  draw("setup");
  d.showModal();
}
