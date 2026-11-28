// Writes the project as a DAWproject file (https://github.com/bitwig/dawproject,
// MIT) for Bitwig Studio, Cubase, Studio One and the others that read it, and
// for ./read.ts. What goes in:
//   - audio tracks, return tracks (role "effect") and Main (role "master"),
//     with volume, pan, mute, colour, sends and Audio To (the channel
//     destination); a group as a Track (role "submix") with its tracks inside;
//   - what each track plays: clips, take lanes as their comp, with fades. Clip
//     gain and a picked channel are baked into the audio file, since
//     DAWproject clips have neither. A warped clip's mode goes in the audio's
//     `algorithm` (WARP_ALGORITHM);
//   - Session View: each scene with its clips in clip slots;
//   - plug-ins on tracks, returns and Main, with their settings in the
//     plug-in's own preset format (VST3 .vstpreset, AU .aupreset, CLAP
//     state), on/off, parameter names and values (on/off and stepped
//     parameters as BoolParameter and IntegerParameter);
//   - volume, pan, Main and plug-in parameter automation;
//   - tempo, time signature and markers.
// Positions are in beats (the project has one tempo), audio offsets in seconds.

import { DEFAULT_FADE_FRAMES, fxOff, gainLineDb, PPQ, SEND_OFF_DB, type FxSlot, type GainPt, type Model, type Track, type WarpMode } from "../model";
import { Session, type SessionClip } from "../session";
import { TRACK } from "../../palette";
import { dbToPos, posToDb } from "../values";
import { crc32, zip } from "../zipwrite";

export type AudioFormat = "int24" | "float32";
export type PcmSource = (hash: string) => { channels: Float32Array[]; frames: number } | undefined;
export type WriteOptions = {
  title: string;
  /** Decoded audio at the project rate, by blob hash; undefined while it's still loading. */
  audio: PcmSource;
  /** Names for audio files, by blob hash. */
  audioName?: (hash: string) => string | undefined;
  format: AudioFormat;
  app?: string;
  /** Plug-in settings (base64) by hash, for slots that keep them in the bucket (../fxstates.ts). */
  fxState?: (hash: string) => string | undefined;
};
export type WriteResult = { blob: Blob; report: string[]; files: number; plugins: number; lanes: number };

const APP = "Togeda";
/** A warp mode as the audio's `algorithm`; ./read.ts reads these back, and other DAWs' names too. */
export const WARP_ALGORITHM: Record<WarpMode, string> = { complex: "complex", repitch: "repitch", beats: "beats" };
const VOL_STEPS = 8; // extra points per volume ramp, so other DAWs follow our fader-law curve (AUT-13)

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const f = (n: number) => (Number.isFinite(n) ? String(n) : n > 0 ? "inf" : "-inf");
const attrs = (a: Record<string, string | number | boolean | undefined>) =>
  Object.entries(a).filter(([, v]) => v !== undefined).map(([k, v]) => ` ${k}="${typeof v === "number" ? f(v) : esc(String(v))}"`).join("");
const tag = (name: string, a: Record<string, string | number | boolean | undefined>, body?: string) =>
  body === undefined ? `<${name}${attrs(a)}/>` : `<${name}${attrs(a)}>${body}</${name}>`;
const gain = (db: number) => (db <= SEND_OFF_DB ? 0 : 10 ** (db / 20));
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

export function fromBase64(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** File names that are safe everywhere and unique within the archive. */
function namer() {
  const seen = new Set<string>();
  return (dir: string, base: string, ext: string) => {
    const clean = base.replace(/[\\/:*?"<>|\u0000-\u001f\u007f]/g, "_").replace(/\s+/g, " ").trim().slice(0, 60) || "Audio";
    let name = `${dir}/${clean}${ext}`;
    for (let n = 2; seen.has(name.toLowerCase()); n++) name = `${dir}/${clean} ${n}${ext}`;
    seen.add(name.toLowerCase());
    return name;
  };
}

// ---------- Audio files ----------

export function wavFile(channels: Float32Array[], rate: number, format: AudioFormat, scale: number | ((frame: number) => number) = 1): Uint8Array {
  const ch = channels.length, frames = channels[0]?.length ?? 0, bytes = format === "int24" ? 3 : 4;
  const size = frames * ch * bytes;
  const out = new Uint8Array(44 + size + (size % 2));
  const v = new DataView(out.buffer);
  const str = (at: number, s: string) => { for (let i = 0; i < s.length; i++) out[at + i] = s.charCodeAt(i); };
  str(0, "RIFF"); v.setUint32(4, 36 + size + (size % 2), true); str(8, "WAVE");
  str(12, "fmt "); v.setUint32(16, 16, true); v.setUint16(20, format === "int24" ? 1 : 3, true); v.setUint16(22, ch, true);
  v.setUint32(24, rate, true); v.setUint32(28, rate * ch * bytes, true); v.setUint16(32, ch * bytes, true); v.setUint16(34, bytes * 8, true);
  str(36, "data"); v.setUint32(40, size, true);
  let at = 44;
  for (let i = 0; i < frames; i++) {
    const k = typeof scale === "number" ? scale : scale(i);
    for (let c = 0; c < ch; c++) {
      const x = channels[c][i] * k;
      if (bytes === 4) { v.setFloat32(at, x, true); at += 4; continue; }
      const s = Math.max(-8388608, Math.min(8388607, Math.round(x * 8388608)));
      out[at] = s & 255; out[at + 1] = (s >> 8) & 255; out[at + 2] = (s >> 16) & 255;
      at += 3;
    }
  }
  return out;
}

// ---------- Plug-in settings ----------

/** The bridge's VST3 blob ("DBV3", u32 size + component state, u32 size + controller state) as a .vstpreset. */
export function vstPresetFile(uid: string, blob: Uint8Array): Uint8Array | null {
  if (blob.length < 12 || String.fromCharCode(...blob.subarray(0, 4)) !== "DBV3") return null;
  const v = new DataView(blob.buffer, blob.byteOffset, blob.byteLength);
  const compLen = v.getUint32(4, true);
  if (8 + compLen + 4 > blob.length) return null;
  const comp = blob.subarray(8, 8 + compLen);
  const contLen = v.getUint32(8 + compLen, true);
  if (12 + compLen + contLen > blob.length) return null;
  const cont = blob.subarray(12 + compLen, 12 + compLen + contLen);
  const chunks: [string, Uint8Array][] = [["Comp", comp], ...(cont.length ? [["Cont", cont] as [string, Uint8Array]] : [])];
  const list = 48 + comp.length + cont.length;
  const out = new Uint8Array(list + 8 + 20 * chunks.length);
  const o = new DataView(out.buffer);
  const str = (at: number, s: string) => { for (let i = 0; i < s.length; i++) out[at + i] = s.charCodeAt(i); };
  str(0, "VST3"); o.setInt32(4, 1, true); str(8, uid); o.setBigInt64(40, BigInt(list), true);
  let at = 48;
  str(list, "List"); o.setInt32(list + 4, chunks.length, true);
  chunks.forEach(([id, data], i) => {
    out.set(data, at);
    const e = list + 8 + 20 * i;
    str(e, id); o.setBigInt64(e + 4, BigInt(at), true); o.setBigInt64(e + 12, BigInt(data.length), true);
    at += data.length;
  });
  return out;
}

const fourccNum = (s: string) => ((s.charCodeAt(0) << 24) | (s.charCodeAt(1) << 16) | (s.charCodeAt(2) << 8) | s.charCodeAt(3)) >>> 0;

type Device = { tag: string; deviceID: string; ext: string; state: (b: Uint8Array) => Uint8Array | null };
/** How each format goes into DAWproject; null for formats it has no element for. */
function device(s: FxSlot): Device | null {
  const id = s.plugin.slice(s.plugin.indexOf(":") + 1);
  switch (s.format) {
    case "VST3": return /^[0-9A-F]{32}$/i.test(id) ? { tag: "Vst3Plugin", deviceID: id.toUpperCase(), ext: ".vstpreset", state: (b) => vstPresetFile(id.toUpperCase(), b) } : null;
    case "AU": {
      // "AU:type:subtype:manufacturer"; written as numbers, since codes may hold spaces.
      const codes = id.split(":");
      if (codes.length !== 3 || codes.some((c) => c.length !== 4)) return null;
      return { tag: "AuPlugin", deviceID: codes.map(fourccNum).join(":"), ext: ".aupreset", state: (b) => b };
    }
    case "CLAP": return { tag: "ClapPlugin", deviceID: id, ext: ".clap-preset", state: (b) => b };
    case "VST2": return { tag: "Vst2Plugin", deviceID: id, ext: ".fxp", state: (b) => b };
    default: return null;
  }
}

// ---------- Automation (automation.md AUT-10, AUT-11) ----------

type LanePts = [tick: number, value: number, sub: number][];
type LaneMeta = { read?: boolean; steps?: number };

function automationPoints(model: Model): Map<string, LanePts> {
  const out = new Map<string, LanePts>();
  for (const [ref, l] of model.autoLanes()) out.set(ref, l.pts.map((p) => [p.tick, p.v, p.sub]));
  return out;
}

/** The lanes of one node that play (Read, with points): target, meta and points. */
function lanesOf(model: Model, nodeId: string, all: Map<string, LanePts>): { target: string; meta: LaneMeta; pts: LanePts }[] {
  const node = model.node(nodeId);
  if (!node) return [];
  const out: { target: string; meta: LaneMeta; pts: LanePts }[] = [];
  for (const k of node.data.keys()) {
    if (!k.startsWith("auto:")) continue;
    const target = k.slice(5);
    const raw = node.data.get(k);
    const meta: LaneMeta = raw && typeof raw === "object" ? (raw as LaneMeta) : {};
    const pts = all.get(`${nodeId}/${target}`);
    if (meta.read === false || !pts?.length) continue;
    out.push({ target, meta, pts });
  }
  return out.sort((a, b) => (a.target < b.target ? -1 : 1));
}

// ---------- The project ----------

export function writeDawproject(model: Model, opts: WriteOptions): WriteResult {
  const report: string[] = [];
  const rate = model.rate();
  const beats = (tick: number) => tick / PPQ;
  let n = 0;
  const id = () => `id${n++}`;
  const name = namer();
  const files: { name: string; data: Uint8Array }[] = [];
  const tracks = model.tracks(), returns = model.returns(), clips = model.clips();
  const autoPts = automationPoints(model);
  let pluginCount = 0, laneCount = 0;

  const masterTrack = id(), masterChannel = id();
  const channelOf = new Map<string, string>(); // our track id -> DAWproject channel id
  const trackOf = new Map<string, string>();   // our track id -> DAWproject track id
  for (const t of [...tracks, ...returns]) { trackOf.set(t.id, id()); channelOf.set(t.id, id()); }

  // ----- Parameters a lane can target, per track -----
  const paramId = new Map<string, string>(); // "<trackId>/<target>" -> DAWproject parameter id
  const paramSteps = new Map<string, number>(); // DAWproject parameter id -> steps (2: on/off, more: stepped)

  // ----- Plug-ins -----
  const devicesXml = (t: Track) => {
    const out: string[] = [];
    const lanes = lanesOf(model, t.id, autoPts);
    for (const s of t.fx) {
      const d = device(s);
      if (!d) { report.push(`${t.name}: ${s.name} (${s.format}) has no DAWproject form and was left out.`); continue; }
      const ids = new Set([...(s.info ?? []).map((p) => p.id), ...Object.keys(s.params),
        ...lanes.filter((l) => l.target.startsWith(`fx:${s.key}:`)).map((l) => l.target.slice(4 + s.key.length))]);
      const params: string[] = [];
      for (const pid of ids) {
        if (!/^-?\d+$/.test(pid)) continue; // DAWproject parameter ids are integers
        const info = s.info?.find((p) => p.id === pid);
        const el = id();
        const steps = info?.steps ?? 0, v = s.params[pid];
        paramId.set(`${t.id}/fx:${s.key}:${pid}`, el);
        paramSteps.set(el, steps);
        const base = { parameterID: pid, name: info?.name || `Parameter ${pid}` };
        // Our values are 0-1; an on/off or stepped parameter goes as what it is.
        if (steps === 2) params.push(tag("BoolParameter", { ...base, value: v === undefined ? undefined : v >= 0.5, id: el }));
        else if (steps > 2) params.push(tag("IntegerParameter", { ...base, min: 0, max: steps - 1, value: v === undefined ? undefined : Math.round(v * (steps - 1)), id: el }));
        else params.push(tag("RealParameter", { ...base, unit: "normalized", min: 0, max: 1, value: v, id: el }));
      }
      let state = "";
      const saved = s.stateHash ? (opts.fxState?.(s.stateHash) ?? null) : s.state;
      if (saved) {
        const bytes = d.state(fromBase64(saved));
        if (bytes) {
          const path = name("plugins", `${s.name} ${s.key}`.slice(0, 50), d.ext);
          files.push({ name: path, data: bytes });
          state = tag("State", { path });
        } else report.push(`${t.name}: the settings of ${s.name} weren't readable; it opens with its defaults.`);
      }
      out.push(tag(d.tag, { deviceID: d.deviceID, deviceName: s.name, deviceVendor: s.vendor || undefined, deviceRole: "audioFX", loaded: true, id: id(), name: s.name },
        tag("Parameters", {}, params.join("")) + tag("Enabled", { value: !fxOff(t, s), id: id(), name: "On/Off" }) + state));
      pluginCount++;
    }
    return out.length ? tag("Devices", {}, out.join("")) : "";
  };

  // ----- Channels -----
  const volume = (db: number, ref: string) => {
    const el = id();
    paramId.set(`${ref}/vol`, el);
    return tag("Volume", { max: 2, min: 0, unit: "linear", value: gain(db), id: el, name: "Volume" });
  };
  const pan = (p: number, ref: string) => {
    const el = id();
    paramId.set(`${ref}/pan`, el);
    return tag("Pan", { max: 1, min: 0, unit: "normalized", value: (p + 1) / 2, id: el, name: "Pan" });
  };
  const color = (c: number) => TRACK[((c % 12) + 12) % 12];

  const structure: string[] = [];
  const routes = model.routes();
  // A group is a Track with its tracks nested inside it, its Channel a "submix".
  const trackXml = (t: (typeof tracks)[number]): string => {
    const out = routes.get(t.id)?.to;
    const sends = t.kind === "audio" ? returns.filter((r) => t.sends[r.id] && t.sends[r.id][0] > SEND_OFF_DB).map((r) => {
      const [db, pre] = t.sends[r.id];
      return tag("Send", { destination: channelOf.get(r.id), type: pre ? "pre" : "post", id: id() },
        tag("Enable", { value: true, id: id() }) + tag("Volume", { max: 2, min: 0, unit: "linear", value: gain(db), id: id(), name: "Send" }));
    }) : [];
    const members = t.group ? tracks.filter((k) => k.parent === t.id).map(trackXml).join("") : "";
    return tag("Track", { contentType: "audio", loaded: true, id: trackOf.get(t.id), name: t.name, color: color(t.color) },
      tag("Channel", { audioChannels: 2, destination: (out && channelOf.get(out)) || masterChannel, role: t.kind === "return" ? "effect" : t.group ? "submix" : t.vca ? "vca" : "regular", solo: false, id: channelOf.get(t.id) },
        devicesXml(t) + tag("Mute", { value: t.mute, id: id(), name: "Mute" }) + pan(t.pan, t.id)
        + (sends.length ? tag("Sends", {}, sends.join("")) : "") + volume(t.volumeDb, t.id)) + members);
  };
  for (const t of [...tracks.filter((t) => !t.parent), ...returns]) structure.push(trackXml(t));
  const masterId = model.masterId();
  const main = model.masterTrack();
  structure.push(tag("Track", { contentType: "audio", loaded: true, id: masterTrack, name: "Main" },
    tag("Channel", { audioChannels: 2, role: "master", solo: false, id: masterChannel },
      (main ? devicesXml(main) : "") + tag("Mute", { value: false, id: id(), name: "Mute" }) + volume(model.master().volumeDb, masterId ?? "master"))));

  // ----- Audio files: one per source, channel pick and clip gain -----
  const audioFiles = new Map<string, { path: string; channels: number; seconds: number } | null>();
  const missing: string[] = [];
  // A clip gain line with points is baked into the clip's file too (DAWproject has no clip gain line).
  const fileFor = (hash: string, ch: number | null, gainDb: number, clipName: string, gp: GainPt[] = []) => {
    const key = `${hash}|${ch ?? ""}|${gainDb}|${gp.length ? JSON.stringify(gp) : ""}`;
    if (audioFiles.has(key)) return audioFiles.get(key)!;
    const pcm = opts.audio(hash);
    let out: { path: string; channels: number; seconds: number } | null = null;
    if (pcm && pcm.channels.length) {
      const chans = ch !== null && ch >= 0 ? [pcm.channels[Math.min(ch, pcm.channels.length - 1)]] : pcm.channels.slice(0, 2);
      const base = opts.audioName?.(hash) || clipName || "Audio";
      const path = name("audio", gp.length ? `${base} gain line` : gainDb ? `${base} ${gainDb > 0 ? "+" : ""}${Number(gainDb.toFixed(1))}dB` : base, ".wav");
      const line = gp.length ? (f: number) => gain(gainLineDb({ gainDb, gp }, f)) : gainDb ? gain(gainDb) : 1;
      files.push({ name: path, data: wavFile(chans, rate, opts.format, line) });
      out = { path, channels: chans.length, seconds: pcm.frames / rate };
    }
    audioFiles.set(key, out);
    return out;
  };

  const audioXml = (file: { path: string; channels: number; seconds: number }, mode?: WarpMode) =>
    tag("Audio", { channels: file.channels, duration: file.seconds, sampleRate: rate, algorithm: mode && WARP_ALGORITHM[mode], id: id() }, tag("File", { path: file.path }));
  /** Warp points for a warped clip's source: its start, every marker inside and its end, in beats from the source's start. */
  const warpsXml = (map: NonNullable<ReturnType<Model["warpMap"]>>, frames: number, audio: string) => {
    const srcBeats = (f: number) => map.beat(f) - map.beat(0);
    const points = [0, ...map.markers.map((m) => m.f).filter((f) => f > 0 && f < frames), frames];
    return tag("Warps", { contentTimeUnit: "seconds", timeUnit: "beats" }, audio + points.map((f) => tag("Warp", { time: srcBeats(f), contentTime: f / rate })).join(""));
  };

  // ----- What each track plays (as engine.ts fill does) -----
  const clipXml = new Map<string, string[]>();
  // Lengths in the clip's source frames; a warped clip's audio follows its
  // warp map (Seg. BPM and warp markers), written as a Warps map in beats,
  // a point on each marker, so other DAWs keep it warped (the importer reads
  // it back).
  const play = (t: Track, c: (typeof clips)[number], s: number, e: number) => {
    const skip = model.ticksToSrc(c, s - c.span.s);
    const length = Math.min(c.span.n - skip, model.ticksToSrc(c, e - s));
    if (length <= 0 || !c.blob) return;
    const file = fileFor(c.blob, c.ch, c.gainDb, c.name, c.gp);
    if (!file) { missing.push(`${c.name || "Clip"} on ${t.name}`); return; }
    const offset = c.span.o + skip;
    const frames = Math.round(file.seconds * rate);
    const fades = c.fades ?? [offset > 0 ? DEFAULT_FADE_FRAMES : 0, offset + length < frames ? DEFAULT_FADE_FRAMES : 0, "lin", "lin"];
    const map = model.warpMap(c);
    const audio = audioXml(file, map ? c.warp?.mode : undefined);
    const srcBeats = (f: number) => (map ? map.beat(f) - map.beat(0) : 0);
    // Fades in timeline seconds (the fade out measured back from the end).
    const tm = model.tempoMap(), at0 = (from: number) => c.span.s + model.srcToTicks(c, from - c.span.o);
    const fadeSec = (frames: number, from: number) => (tm.frameAt(at0(from) + model.srcToTicks(c, Math.min(frames, length), from)) - tm.frameAt(at0(from))) / rate;
    const list = clipXml.get(t.id) ?? [];
    list.push(tag("Clip", {
      time: beats(s), duration: model.srcToTicks(c, length, offset) / PPQ,
      ...(map
        ? { contentTimeUnit: "beats", playStart: srcBeats(offset), playStop: srcBeats(offset + length) }
        : { contentTimeUnit: "seconds", playStart: offset / rate, playStop: (offset + length) / rate }),
      fadeTimeUnit: "seconds", fadeInTime: fadeSec(fades[0], offset), fadeOutTime: fadeSec(fades[1], offset + length - Math.min(fades[1], length)),
      name: c.name || undefined, ...(c.color !== undefined ? { color: color(c.color) } : {}), ...(c.mute ? { enable: false } : {}),
    }, map ? warpsXml(map, frames, audio) : audio));
    clipXml.set(t.id, list);
  };
  const ids = new Set(tracks.map((t) => t.id));
  for (const c of clips) if (!c.lane && ids.has(c.span.t)) play(tracks.find((t) => t.id === c.span.t)!, c, c.span.s, c.span.s + model.lengthTicks(c));
  for (const t of tracks) for (const p of model.compPieces(t, clips)) play(t, p.clip, p.s, p.e);

  // ----- Session View: a clip slot per filled slot, scenes in order -----
  // A slot's clip starts at 0 and lasts its loop length; a looping clip
  // loops from its start for that length, one that plays once stops at the
  // end of its audio (as launcher.ts plays them).
  const session = new Session(model, "");
  const slotClip = (t: Track, c: SessionClip) => {
    if (!c.blob) return "";
    const file = fileFor(c.blob, c.ch, c.gainDb, c.name);
    if (!file) { missing.push(`${c.name || "Clip"} on ${t.name} (Session View)`); return ""; }
    const map = model.warpMap(c);
    const lenBeats = c.len / PPQ, outBeats = model.srcToTicks(c, c.n, c.o) / PPQ;
    const beatsLong = c.loop ? lenBeats : Math.min(lenBeats, outBeats);
    // Content units: beats from the source's start when warped, else source seconds.
    const start = map ? map.beat(c.o) - map.beat(0) : c.o / rate;
    const span = map ? beatsLong : (beatsLong * 60) / model.bpm(); // Session clips play at the song's first tempo
    const audio = audioXml(file, map ? c.warp?.mode : undefined);
    return tag("Clip", {
      time: 0, duration: beatsLong, contentTimeUnit: map ? "beats" : "seconds", playStart: start,
      ...(c.loop ? { loopStart: start, loopEnd: start + span } : { playStop: start + span }),
      name: c.name || undefined,
    }, map ? warpsXml(map, Math.round(file.seconds * rate), audio) : audio);
  };
  const scenesXml: string[] = [];
  for (const sc of session.scenes()) {
    const slots: string[] = [];
    for (const t of tracks) {
      const c = session.at(t.id, sc.id);
      const clip = c ? slotClip(t, c) : "";
      if (clip) slots.push(tag("ClipSlot", { track: trackOf.get(t.id), hasStop: true, id: id() }, clip));
    }
    scenesXml.push(tag("Scene", { id: id(), name: sc.name || undefined }, tag("Lanes", { timeUnit: "beats", id: id() }, slots.join(""))));
  }

  if (missing.length) report.push(`Still loading, left out: ${missing.slice(0, 5).join(", ")}${missing.length > 5 ? ` and ${missing.length - 5} more` : ""}.`);

  // ----- Automation -----
  const pointsXml = (ref: string, l: { target: string; meta: LaneMeta; pts: LanePts }) => {
    const el = paramId.get(`${ref}/${l.target}`);
    if (!el) return "";
    let pts: { tick: number; v: number }[] = l.pts.map(([tick, v]) => ({ tick, v }));
    let unit = "normalized";
    if (l.target === "vol") {
      // Linear gain in the file; extra points keep the ramp's shape (AUT-13 interpolates in fader position).
      unit = "linear";
      const dense: { tick: number; v: number }[] = [];
      pts.forEach((p, i) => {
        dense.push({ tick: p.tick, v: gain(p.v) });
        const q = pts[i + 1];
        if (!q || q.v === p.v || q.tick === p.tick) return;
        const a = dbToPos(p.v), b = dbToPos(q.v);
        for (let k = 1; k < VOL_STEPS; k++) {
          const pos = a + ((b - a) * k) / VOL_STEPS;
          dense.push({ tick: p.tick + ((q.tick - p.tick) * k) / VOL_STEPS, v: pos <= 0.001 ? 0 : gain(posToDb(pos)) });
        }
      });
      pts = dense;
    } else if (l.target === "pan") pts = pts.map((p) => ({ tick: p.tick, v: (p.v + 1) / 2 }));
    const hold = (l.meta.steps ?? 0) > 0;
    const steps = paramSteps.get(el) ?? 0;
    laneCount++;
    // Points match their parameter's type: on/off and stepped parameters step.
    if (steps === 2) return tag("Points", { id: id() }, tag("Target", { parameter: el }) + pts.map((p) => tag("BoolPoint", { time: beats(p.tick), value: p.v >= 0.5 })).join(""));
    if (steps > 2) return tag("Points", { id: id() }, tag("Target", { parameter: el }) + pts.map((p) => tag("IntegerPoint", { time: beats(p.tick), value: Math.round(p.v * (steps - 1)) })).join(""));
    return tag("Points", { id: id(), unit }, tag("Target", { parameter: el })
      + pts.map((p) => tag("RealPoint", { time: beats(p.tick), value: p.v, interpolation: hold ? "hold" : "linear" })).join(""));
  };
  const laneXml: string[] = [];
  for (const t of [...tracks, ...returns]) {
    const auto = lanesOf(model, t.id, autoPts).map((l) => pointsXml(t.id, l)).join("");
    laneXml.push(tag("Lanes", { track: trackOf.get(t.id), id: id() }, tag("Clips", { id: id() }, (clipXml.get(t.id) ?? []).join("")) + auto));
  }
  if (masterId) {
    const auto = lanesOf(model, masterId, autoPts).filter((l) => l.target === "vol" || l.target.startsWith("fx:")).map((l) => pointsXml(masterId, l)).join("");
    if (auto) laneXml.push(tag("Lanes", { track: masterTrack, id: id() }, auto));
  }

  const [num, den] = model.sig();
  const markers = model.markers();
  // The tempo map as the Transport's automation: a point where each tempo starts, "linear" where it glides on to the next.
  const tm = model.tempoMap(), tempoId = id(), sigId = id();
  const tempoXml = tm.steady ? "" : tag("TempoAutomation", { id: id(), unit: "bpm", name: "Tempo" },
    tag("Target", { parameter: tempoId })
    + [{ tick: 0, bpm: tm.bpm0 }, ...tm.points].map((p, i, all) => tag("RealPoint", { time: p.tick / PPQ, value: p.bpm,
      interpolation: all[i + 1] && (all[i + 1] as { ramp?: boolean }).ramp ? "linear" : "hold" })).join(""));
  const sigXml = tm.oneSig ? "" : tag("TimeSignatureAutomation", { id: id() },
    tag("Target", { parameter: sigId }) + tm.sigStarts().map((x) => tag("TimeSignaturePoint", { time: x.tick / PPQ, numerator: x.n, denominator: x.d })).join(""));
  const project = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n` + tag("Project", { version: "1.0" },
    tag("Application", { name: opts.app ?? APP, version: "1.0" })
    + tag("Transport", {}, tag("Tempo", { max: 999, min: 20, unit: "bpm", value: model.bpm(), id: tempoId, name: "Tempo" })
      + tag("TimeSignature", { denominator: den, numerator: num, id: sigId }))
    + tag("Structure", {}, structure.join(""))
    + tag("Arrangement", { id: id() },
      // The schema's order: Lanes, Markers, TempoAutomation, TimeSignatureAutomation.
      tag("Lanes", { timeUnit: "beats", id: id() }, laneXml.join(""))
      + (markers.length ? tag("Markers", { id: id() }, markers.map((m) => tag("Marker", { time: beats(m.tick), name: m.name })).join("")) : "")
      + tempoXml + sigXml)
    + tag("Scenes", {}, scenesXml.join("")));
  const metadata = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n` + tag("MetaData", {}, tag("Title", {}, esc(opts.title)));

  const enc = new TextEncoder();
  const entries = [{ name: "project.xml", data: enc.encode(project) }, { name: "metadata.xml", data: enc.encode(metadata) }, ...files];
  const blob = zip(entries.map((e) => ({ name: e.name, data: new Blob([e.data as BlobPart]), crc: crc32(e.data) })));
  if (pluginCount) report.unshift(`${plural(pluginCount, "plug-in")} with ${pluginCount === 1 ? "its" : "their"} settings; the other DAW needs ${pluginCount === 1 ? "it" : "them"} installed.`);
  return { blob, report, files: files.filter((x) => x.name.startsWith("audio/")).length, plugins: pluginCount, lanes: laneCount };
}
