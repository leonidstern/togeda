// Reads an editor's AAF (Premiere Pro, Media Composer, Resolve, Pro Tools)
// into a plan the import writes (./apply.ts): the top-level sequence's audio
// tracks, each clip at its time from the start of the sequence with the
// audio it plays (followed through master clips to the file), its gain, gain
// keyframes, fades and crossfades; the sequence's start timecode; markers;
// and the audio files, embedded in the AAF or linked by path.

import { AafFile, type AafObject, indirectNumber, P } from "./objects";

const SOUND = new Set(["01030202-0200-0000-060e-2b3404010101", "78e1ebe1-6cef-11d2-807d-006008143e6f"]);
const TIMECODE = new Set(["01030201-0100-0000-060e-2b3404010101", "7f275e81-77e5-11d2-807f-006008143e6f"]);
const OP_GAIN = new Set(["9d2ea894-0968-11d3-8a38-0050040ef7d2", "9d2ea895-0968-11d3-8a38-0050040ef7d2"]);
const OP_PAN = "9d2ea893-0968-11d3-8a38-0050040ef7d2";
const OP_CHANNELS = "6b46dd7a-132d-4856-ab21-8b751d8462ec"; // AudioChannelCombiner
const PARAM_AMPLITUDE = "e4962321-2267-11d3-8a4c-0050040ef7d2";
const INTERP_LINEAR = "5b6c85a4-0ede-11d3-80a9-006008143e6f";
const TOP_LEVEL = "0d010102-0101-0700-060e-2b3404010101";
const SUB_CLIP = new Set(["0d010102-0101-0500-060e-2b3404010101", "0d010102-0101-0600-060e-2b3404010101", "0d010102-0101-0800-060e-2b3404010101"]);

/** One audio file the AAF plays: inside it (`blob`) or linked by `url`. */
export type AafSource = {
  key: string; name: string; blob: Blob | null; url: string | null;
  channels: number; rate: number; bits: number;
};
/** Where a clip's audio comes from: a file, its channel (0 is the first; null all of them), and the second in it the clip starts at. */
export type AafPart = { source: string; ch: number | null; offset: number };
export type AafClip = {
  name: string;
  /** Seconds from the sequence's start. */
  start: number; length: number;
  /** One part per channel (a stereo clip from two mono files has two). */
  parts: AafPart[];
  gainDb: number;
  /** Gain keyframes: [fraction of the clip 0..1, dB on top of gainDb]. */
  gain: [number, number][];
  fadeIn: number; fadeOut: number; fadeInLin: boolean; fadeOutLin: boolean;
  /** A crossfade with the clip before: it starts this many seconds before this clip's start (its fade-in runs on after). */
  xf: number | null;
  /** Muted in the editor (Media Composer's clip mute): it comes in muted. */
  mute: boolean;
};
export type AafTrack = { name: string; clips: AafClip[]; volumeDb: number };
export type AafPlan = {
  app: string; name: string;
  /** The timecode at the sequence's start, as frames at `fps`; null when the file has none. */
  tc: number | null; fps: number; df: boolean;
  tracks: AafTrack[];
  sources: Map<string, AafSource>;
  markers: { sec: number; name: string }[];
  changed: string[]; skipped: string[];
};

type Ctx = { gainDb: number; gain: [number, number][]; name: string | null; mute: boolean };
type Rate = [number, number];
const secs = (units: number, r: Rate) => (r[0] ? (units * r[1]) / r[0] : 0);
/** A gain line's points cut to the window lo..hi (the same units as the points): points outside go, the value at a cut edge stays as a point there. */
export function cropGain(pts: [number, number][], lo: number, hi: number): [number, number][] {
  if (!pts.length) return [];
  const sorted = [...pts].sort((a, b) => a[0] - b[0]);
  const valueAt = (x: number): number => {
    if (x <= sorted[0][0]) return sorted[0][1];
    for (let i = 1; i < sorted.length; i++) {
      const [x1, v1] = sorted[i], [x0, v0] = sorted[i - 1];
      if (x <= x1) return x1 === x0 ? v1 : v0 + ((v1 - v0) * (x - x0)) / (x1 - x0);
    }
    return sorted[sorted.length - 1][1];
  };
  const inside = sorted.filter(([x]) => x >= lo && x <= hi);
  const out: [number, number][] = [];
  if (sorted[0][0] < lo && !(inside.length && inside[0][0] === lo)) out.push([lo, valueAt(lo)]);
  out.push(...inside);
  if (sorted[sorted.length - 1][0] > hi && !(inside.length && inside[inside.length - 1][0] === hi)) out.push([hi, valueAt(hi)]);
  return out;
}
/** Gain keyframes (fractions of a clip `oldLen` long) for the part of it from `from` to `to` seconds: fractions of that part, boundary values kept. */
function rebaseGain(gain: [number, number][], from: number, to: number, oldLen: number): [number, number][] {
  const len = to - from;
  if (!gain.length || len <= 0 || oldLen <= 0) return [];
  return cropGain(gain.map(([f, d]) => [f * oldLen, d] as [number, number]), from, to).map(([t, d]) => [(t - from) / len, d] as [number, number]);
}
const db = (amp: number) => (amp > 0 ? 20 * Math.log10(amp) : -144);

export async function readAaf(file: Blob): Promise<AafPlan> {
  const f = await AafFile.open(file);
  const content = await f.header.ref(P.HeaderContent);
  if (!content) throw new Error("the AAF file has no content");
  const ids = await f.header.list(P.IdentificationList);
  const last = ids[ids.length - 1];
  const app = [last?.str(P.CompanyName), last?.str(P.ProductName)].filter((s, i, a) => s && a.indexOf(s) === i).join(" ") || "an editor";

  const mobs = new Map<string, AafObject>();
  for (const m of await content.list(P.Mobs)) { const id = m.mobId(P.MobID); if (id) mobs.set(id, m); }
  const essence = new Map<string, AafObject>();
  for (const e of await content.list(P.EssenceData)) { const id = e.mobId(P.EssenceMobID); if (id) essence.set(id, e); }

  const plan: AafPlan = { app, name: "", tc: null, fps: 25, df: false, tracks: [], sources: new Map(), markers: [], changed: [], skipped: [] };
  const comp = await pickSequence([...mobs.values()].filter((m) => m.is("CompositionMob")));
  if (!comp) throw new Error("the AAF file has no sequence");
  plan.name = comp.str(P.MobName) ?? "";
  const notes = new Set<string>();

  // ---------- Following a clip to its audio file ----------

  /** The component of a slot's segment playing at `sec`, and where in it. */
  async function at(seg: AafObject, sec: number, rate: Rate): Promise<{ c: AafObject; local: number } | null> {
    if (!seg.is("Sequence")) return { c: seg, local: sec };
    let pos = 0;
    for (const c of await seg.list(P.Components)) {
      const len = secs(c.i64(P.Length) ?? 0, rate);
      if (c.is("Transition")) { pos -= len; continue; }
      if (len > 0 && sec >= pos && sec < pos + len) return { c, local: sec - pos };
      pos += len;
    }
    // Just past the end (a handle): the last piece.
    const all = (await seg.list(P.Components)).filter((c) => !c.is("Transition"));
    const end = all[all.length - 1];
    return end && sec >= pos - 1e-9 ? { c: end, local: sec - (pos - secs(end.i64(P.Length) ?? 0, rate)) } : null;
  }

  /** Where a source clip's audio is: the file's source mob, the second in it, its channel, and the first named master clip met. */
  async function chase(clip: AafObject, local: number, rate: Rate, depth = 0): Promise<{ mob: AafObject; offset: number; ch: number | null; name: string | null } | null> {
    const mob = mobs.get(clip.mobId(P.SourceID) ?? "");
    if (!mob || depth > 12) return null;
    const slotId = clip.u32(P.SourceMobSlotID);
    const slot = (await mob.list(P.Slots)).find((s) => s.u32(P.SlotID) === slotId);
    if (!slot) return null;
    const r = slot.rational(P.EditRate) ?? rate;
    // StartTime counts in the edit units of the slot the clip sits on.
    const sec = secs(clip.i64(P.StartTime) ?? 0, rate) + local;
    const chIds = clip.u32s(P.ChannelIDs);
    const ch = chIds.length === 1 && chIds[0] > 0 ? chIds[0] - 1 : null;
    const name = mob.is("MasterMob") ? mob.str(P.MobName) : null;
    const desc = mob.is("SourceMob") ? await mob.ref(P.EssenceDescription) : null;
    if (desc && (desc.is("FileDescriptor") || desc.is("SoundDescriptor"))) return { mob, offset: sec, ch, name };
    const seg = await slot.ref(P.Segment);
    const hit = seg ? await at(seg, sec, r) : null;
    let c = hit?.c ?? null;
    while (c && (c.is("OperationGroup") || c.is("EssenceGroup") || c.is("Selector"))) {
      c = c.is("Selector") ? await c.ref(P.Selected) : c.is("EssenceGroup") ? (await c.list(P.Choices))[0] ?? null : (await c.list(P.InputSegments))[0] ?? null;
    }
    if (!c || !c.is("SourceClip") || !hit) return desc ? { mob, offset: sec, ch, name } : null; // end of the chain (a tape or import mob)
    const deeper = await chase(c, hit.local, r, depth + 1);
    if (!deeper) return desc ? { mob, offset: sec, ch, name } : null;
    return { ...deeper, ch: deeper.ch ?? ch, name: deeper.name ?? name };
  }

  /** The audio file a file source mob describes, added to the plan once. */
  async function source(mob: AafObject, master: string | null): Promise<AafSource | null> {
    const key = mob.mobId(P.MobID)!;
    const known = plan.sources.get(key);
    if (known) return known;
    let desc = await mob.ref(P.EssenceDescription);
    if (desc?.is("MultipleDescriptor")) desc = (await desc.list(P.FileDescriptors)).find((d) => d.is("SoundDescriptor") || d.is("WAVEDescriptor") || d.is("AIFCDescriptor")) ?? desc;
    if (!desc) return null;
    const rate = desc.rational(P.AudioSamplingRate) ?? desc.rational(P.SampleRate);
    let channels = desc.u32(P.Channels) ?? 1, bits = desc.u32(P.QuantizationBits) ?? 16, hz = rate && rate[1] ? rate[0] / rate[1] : 48000;
    const summary = desc.props.get(P.WaveSummary);
    if (summary) { const w = waveFormat(summary); if (w) ({ channels, rate: hz, bits } = w); }
    const data = essence.get(key);
    const stream = data?.stream(P.EssenceStream);
    let blob: Blob | null = null;
    if (stream && stream.size > 0) {
      const raw = await f.cfb.blob(stream);
      const head = new Uint8Array(await raw.slice(0, 12).arrayBuffer());
      const tag = String.fromCharCode(...head.subarray(0, 4)), kind = String.fromCharCode(...head.subarray(8, 12));
      if ((tag === "RIFF" || tag === "RF64") && kind === "WAVE") blob = raw;
      else if (tag === "FORM" && (kind === "AIFF" || kind === "AIFC")) blob = raw;
      else if (desc.is("AIFCDescriptor")) blob = null; // raw AIFC samples without a header: not seen in practice
      else blob = new Blob([wavHeader(raw.size, channels, hz, bits), raw]); // bare PCM
    }
    const locs = await desc.list(P.Locator);
    const url = locs.map((l) => l.str(P.URLString)).find((u): u is string => !!u) ?? null;
    const s: AafSource = { key, name: mob.str(P.MobName) || master || fileName(url) || "audio", blob, url, channels, rate: hz, bits };
    plan.sources.set(key, s);
    return s;
  }

  // ---------- Clips on the sequence ----------

  /** The parts and gain of a segment on a track (a source clip, maybe under gain or channel operations). */
  async function resolve(seg: AafObject, rate: Rate, len: number, ctx: Ctx): Promise<{ parts: AafPart[]; ctx: Ctx; at?: number; length?: number } | null> {
    if (seg.is("SourceClip")) {
      const hit = await chase(seg, 0, rate);
      if (!hit) return null;
      const s = await source(hit.mob, hit.name);
      if (!s) return null;
      return { parts: [{ source: s.key, ch: hit.ch, offset: hit.offset }], ctx: { ...ctx, name: ctx.name ?? hit.name } };
    }
    if (seg.is("Selector")) {
      // A muted clip: the editor selects silence, the clip is kept beside it.
      const s = await seg.ref(P.Selected);
      if (s && !s.is("Filler")) return resolve(s, rate, len, ctx);
      const alt = (await seg.list(P.Alternates)).find((a) => !a.is("Filler"));
      return alt ? resolve(alt, rate, len, { ...ctx, mute: true }) : null;
    }
    if (seg.is("EssenceGroup")) { const s = (await seg.list(P.Choices))[0]; return s ? resolve(s, rate, len, ctx) : null; }
    if (seg.is("Sequence")) {
      // One clip with filler around it: the clip keeps its place and length inside the segment.
      const all = await seg.list(P.Components), inner = all.filter((c) => !c.is("Filler"));
      if (inner.length !== 1) return null;
      let from = 0;
      for (const c of all) { if (c === inner[0]) break; from += secs(c.i64(P.Length) ?? 0, rate); }
      const own = secs(inner[0].i64(P.Length) ?? 0, rate), childLen = own > 0 ? own : len - from;
      const r = await resolve(inner[0], rate, childLen, ctx);
      if (!r) return null;
      const shifted = from > 0 || childLen < len - 1e-9;
      if (!shifted) return r;
      // Gain lines made outside this segment were fractions of all of it.
      const outer = r.ctx.gain.slice(0, ctx.gain.length), mine = r.ctx.gain.slice(ctx.gain.length);
      const gain = [...rebaseGain(outer, from, from + childLen, len), ...mine];
      return { ...r, ctx: { ...r.ctx, gain }, at: from + (r.at ?? 0), length: r.length ?? childLen };
    }
    if (seg.is("OperationGroup")) {
      const op = seg.auid(P.Operation) ?? "", inputs = await seg.list(P.InputSegments);
      if (op === OP_CHANNELS) {
        const parts: AafPart[] = [];
        let c = ctx;
        for (const input of inputs) {
          const r = await resolve(input, rate, len, c);
          if (r) { parts.push(...r.parts); c = r.ctx; }
        }
        return parts.length ? { parts, ctx: c } : null;
      }
      const next = { ...ctx, gain: [...ctx.gain] };
      if (OP_GAIN.has(op)) {
        for (const p of await seg.list(P.Parameters)) {
          if (p.auid(P.ParameterDefinition) !== PARAM_AMPLITUDE) continue;
          if (p.is("ConstantValue")) { const v = indirectNumber(p.indirect(P.ConstantValue)); if (v !== null) next.gainDb += db(v); }
          else if (p.is("VaryingValue")) {
            for (const pt of await p.list(P.PointList)) {
              const t = pt.rational(P.PointTime), v = indirectNumber(pt.indirect(P.PointValue));
              if (t && t[1] && v !== null) next.gain.push([t[0] / t[1], db(v)]);
            }
            // Premiere writes a plain clip level as two equal keyframes.
            const pts = next.gain.slice(ctx.gain.length);
            if (pts.length && pts.every((x) => Math.abs(x[1] - pts[0][1]) < 1e-6)) { next.gainDb += pts[0][1]; next.gain.length = ctx.gain.length; }
            else if (p.auid(P.Interpolation) && p.auid(P.Interpolation) !== INTERP_LINEAR) notes.add("Clip gain keyframes are joined by straight lines here, as Togeda draws them.");
          }
        }
      } else if (op === OP_PAN) notes.add("Clip pan isn't carried: Togeda pans tracks, not clips.");
      else if (op) notes.add("Audio effects on clips aren't carried; the clips play without them.");
      return inputs[0] ? resolve(inputs[0], rate, len, next) : null;
    }
    return null;
  }

  // ---------- The sequence's slots ----------

  const slots = await comp.list(P.Slots);
  let trackNo = 0;
  for (const slot of slots) {
    const rate = slot.rational(P.EditRate) ?? slot.rational(P.EventEditRate);
    const seg = await slot.ref(P.Segment);
    if (!rate || !rate[0] || !seg) continue;
    const kind = await dataKind(seg);
    if (TIMECODE.has(kind) && seg.is("Timecode") && plan.tc === null) {
      const fps = seg.u16(P.TimecodeFPS) ?? 25, drop = seg.bool(P.TimecodeDrop) ?? false;
      plan.tc = seg.i64(P.TimecodeStart) ?? 0;
      plan.fps = Math.abs(rate[0] / rate[1] - fps) < 0.1 ? rate[0] / rate[1] : fps * (drop || fps % 1 ? 1000 / 1001 : 1);
      plan.df = drop;
      continue;
    }
    if (slot.is("EventMobSlot") || (seg.is("Sequence") && kind && !SOUND.has(kind) && !TIMECODE.has(kind))) {
      const er = rate;
      for (const ev of seg.is("Sequence") ? await seg.list(P.Components) : [seg]) {
        if (!ev.is("Event")) continue;
        plan.markers.push({ sec: secs(ev.i64(P.EventPosition) ?? 0, er), name: ev.str(P.EventComment) ?? "" });
      }
      continue;
    }
    if (!SOUND.has(kind)) continue;
    trackNo++;
    const name = slot.str(P.SlotName)?.trim() || `A${slot.u32(P.PhysicalTrackNumber) ?? trackNo}`;
    // Track-level gain: an operation wrapping the whole sequence.
    let body: AafObject | null = seg, volumeDb = 0;
    while (body && body.is("OperationGroup")) {
      const op = body.auid(P.Operation) ?? "";
      if (op === OP_CHANNELS) break; // a combiner of the slot's channels: resolve keeps every input
      if (OP_GAIN.has(op)) {
        for (const p of await body.list(P.Parameters)) {
          if (p.auid(P.ParameterDefinition) !== PARAM_AMPLITUDE) continue;
          if (p.is("ConstantValue")) { const v = indirectNumber(p.indirect(P.ConstantValue)); if (v !== null) volumeDb += db(v); }
          else {
            // Keeps its first level: the line's value at the sequence's start.
            let first: [number, number] | null = null;
            for (const pt of p.is("VaryingValue") ? await p.list(P.PointList) : []) {
              const t = pt.rational(P.PointTime), v = indirectNumber(pt.indirect(P.PointValue));
              if (t && t[1] && v !== null && (!first || t[0] / t[1] < first[0])) first = [t[0] / t[1], v];
            }
            if (first) volumeDb += db(first[1]);
            notes.add("Track volume automation isn't carried yet; each track keeps its first level.");
          }
        }
      } else if (op === OP_PAN) notes.add("Track pan isn't carried yet.");
      body = (await body.list(P.InputSegments))[0] ?? null;
    }
    if (!body) continue;
    const comps = body.is("Sequence") ? await body.list(P.Components) : [body];
    type Item = { kind: "clip"; clip: AafClip } | { kind: "gap" } | { kind: "fade"; at: number; len: number; cut: number; lin: boolean };
    const items: Item[] = [];
    let pos = 0;
    for (const c of comps) {
      const len = secs(c.i64(P.Length) ?? 0, rate);
      if (c.is("Transition")) {
        pos -= len;
        const op = await c.ref(P.TransitionOperation);
        let lin = false;
        for (const p of op ? await op.list(P.Parameters) : []) if (p.is("VaryingValue")) lin = p.auid(P.Interpolation) === INTERP_LINEAR;
        items.push({ kind: "fade", at: pos, len, cut: secs(c.i64(P.CutPoint) ?? 0, rate), lin });
        continue;
      }
      if (c.is("Filler") || len <= 0) { items.push({ kind: "gap" }); pos += len; continue; }
      const r = await resolve(c, rate, len, { gainDb: 0, gain: [], name: null, mute: false });
      if (r) {
        const fi = c.is("SourceClip") ? secs(c.i64(P.FadeInLength) ?? 0, rate) : 0;
        const fo = c.is("SourceClip") ? secs(c.i64(P.FadeOutLength) ?? 0, rate) : 0;
        items.push({ kind: "clip", clip: {
          name: r.ctx.name ?? plan.sources.get(r.parts[0].source)?.name ?? "Clip", start: pos + (r.at ?? 0), length: r.length ?? len, parts: r.parts,
          gainDb: r.ctx.gainDb, gain: r.ctx.gain, fadeIn: fi, fadeOut: fo, fadeInLin: c.u8(P.FadeInType) === 1, fadeOutLin: c.u8(P.FadeOutType) === 1, xf: null, mute: r.ctx.mute,
        } });
      } else {
        items.push({ kind: "gap" });
        if (c.is("SourceClip") || c.is("OperationGroup")) plan.skipped.push(`A clip on ${name} at ${clock(pos)} plays audio the file doesn't describe, so it was left out.`);
      }
      pos += len;
    }
    // Transitions: a fade where a clip meets a gap, a crossfade where two clips meet.
    items.forEach((it, i) => {
      if (it.kind !== "fade") return;
      const a = items[i - 1], b = items[i + 1];
      const ca = a?.kind === "clip" ? a.clip : null, cb = b?.kind === "clip" ? b.clip : null;
      if (ca && cb) {
        // The cut is at the transition's cut point: the clip before stops there
        // (its audio after is the handle the crossfade plays), the one after starts there.
        const cut = Math.min(Math.max(0, it.cut), it.len), edit = it.at + cut;
        const oldA = ca.length, oldB = cb.length, shift = edit - cb.start;
        ca.length = Math.max(0, edit - ca.start);
        ca.gain = rebaseGain(ca.gain, 0, ca.length, oldA);
        cb.parts = cb.parts.map((p) => ({ ...p, offset: p.offset + shift }));
        cb.length -= shift;
        cb.gain = rebaseGain(cb.gain, shift, oldB, oldB); // keyframes stay at their own times in the audio
        cb.start = edit;
        cb.xf = cut;
        cb.fadeIn = it.len - cut;
        cb.fadeInLin = it.lin;
        ca.fadeOut = 0;
      } else if (cb) { cb.fadeIn = it.len; cb.fadeInLin = it.lin; }
      else if (ca) { ca.fadeOut = it.len; ca.fadeOutLin = it.lin; }
    });
    plan.tracks.push({ name, volumeDb, clips: items.flatMap((it) => (it.kind === "clip" && it.clip.length > 0 ? [it.clip] : [])) });
  }
  plan.changed.push(...notes);
  return plan;
}

/** The sequence to import: the top-level one with the most audio, else the one nothing else uses. */
async function pickSequence(comps: AafObject[]): Promise<AafObject | null> {
  const top = comps.filter((c) => c.auid(P.UsageCode) === TOP_LEVEL);
  const pool = top.length ? top : comps.filter((c) => !SUB_CLIP.has(c.auid(P.UsageCode) ?? ""));
  let best: AafObject | null = null, bestN = -1;
  for (const c of pool.length ? pool : comps) {
    let n = 0;
    for (const s of await c.list(P.Slots)) { const seg = await s.ref(P.Segment); if (seg && SOUND.has(await dataKind(seg))) n++; }
    if (n > bestN) { best = c; bestN = n; }
  }
  return best;
}

/** A segment's data kind (its DataDefinition AUID), looking inside nested scopes. */
async function dataKind(seg: AafObject): Promise<string> {
  const k = seg.auid(P.DataDefinition);
  if (k) return k;
  if (seg.is("NestedScope")) { const s = (await seg.list(P.NestedSlots)).pop(); return s ? dataKind(s) : ""; }
  return "";
}

/** Channels, rate and bits from a WAVE descriptor's summary (the file's RIFF header). */
function waveFormat(b: Uint8Array): { channels: number; rate: number; bits: number } | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  for (let o = 12; o + 8 <= b.length; ) {
    const id = String.fromCharCode(...b.subarray(o, o + 4)), size = v.getUint32(o + 4, true);
    if (id === "fmt " && o + 24 <= b.length) return { channels: v.getUint16(o + 10, true), rate: v.getUint32(o + 12, true), bits: v.getUint16(o + 22, true) };
    o += 8 + size + (size & 1);
  }
  return null;
}

/** A WAV header for `bytes` of little-endian PCM. */
export function wavHeader(bytes: number, channels: number, rate: number, bits: number): Uint8Array {
  const h = new Uint8Array(44), v = new DataView(h.buffer), block = channels * Math.ceil(bits / 8);
  h.set([82, 73, 70, 70], 0); v.setUint32(4, Math.min(0xffffffff, 36 + bytes), true); h.set([87, 65, 86, 69, 102, 109, 116, 32], 8);
  v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, channels, true); v.setUint32(24, rate, true);
  v.setUint32(28, rate * block, true); v.setUint16(32, block, true); v.setUint16(34, bits, true);
  h.set([100, 97, 116, 97], 36); v.setUint32(40, Math.min(0xffffffff, bytes), true);
  return h;
}

function fileName(url: string | null): string | null {
  if (!url) return null;
  const last = url.split(/[\\/]/).pop() ?? "";
  try { return decodeURIComponent(last) || null; } catch { return last || null; }
}

function clock(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  return `${Math.floor(s / 3600)}:${String(Math.floor((s / 60) % 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

