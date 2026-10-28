// Writes a sequence as an AAF file for Pro Tools, Media Composer, Premiere
// Pro and Resolve, with its audio embedded. The layout follows what those
// apps write themselves:
//   - a top-level CompositionMob: a timecode track at the picture's rate, one
//     audio track per track at the sample rate (sample accurate, as Resolve
//     writes them), and the markers as an event track (as Media Composer);
//   - on each audio track a Sequence of Fillers and clips; a clip is a
//     SourceClip into a master clip, several channels joined by an
//     AudioChannelCombiner (as Pro Tools and Premiere write stereo), its
//     gain (and gain line) a MonoAudioGain, a muted clip a Selector that
//     selects silence (as Media Composer);
//   - fades and crossfades as Transitions with a MonoAudioDissolve;
//   - track volume and pan (and their automation) as operations around the
//     track's Sequence;
//   - each source a MasterMob with a slot per channel, each channel a file
//     SourceMob over a mono 24-bit WAV kept in the file (EssenceData), as
//     Pro Tools keeps one file per channel.
// Positions and lengths are in samples from the sequence's start.

import { AafWriter, obj, type Indirect, type WObj } from "./objectsWrite";

export type AafOutSource = {
  key: string; name: string; frames: number;
  /** One mono WAV per channel (the whole file, header included). */
  channels: (Blob | Uint8Array)[];
};
export type AafOutClip = {
  name: string;
  start: number; length: number;
  /** The audio each channel plays: a source, its channel and the sample in it at `start`. */
  parts: { source: string; ch: number; offset: number }[];
  gainDb: number;
  /** A gain line: [sample from the clip's start, dB on top of gainDb], in order. */
  gain: [number, number][];
  fadeIn: number; fadeOut: number; fadeInLin: boolean; fadeOutLin: boolean;
  /**
   * A crossfade with the clip that ends at this one's start: it runs from `xf`
   * samples before the start (audio of this clip before `offset`) to `fadeIn`
   * after it (the clip before plays on to there). Null: a plain fade-in.
   */
  xf: number | null;
  xfLin?: boolean;
  mute: boolean;
};
export type AafOutTrack = {
  name: string; volumeDb: number; pan: number; clips: AafOutClip[];
  /** Volume automation: [sample, dB], in order; -60 and below is off. */
  volume?: [number, number][];
  /** Pan automation: [sample, -1..1], in order. */
  panAuto?: [number, number][];
};
export type AafOut = {
  name: string; rate: number;
  /** The timecode at the sequence's start, in frames at `fps`. */
  tc: { start: number; fps: number; df: boolean };
  tracks: AafOutTrack[];
  sources: AafOutSource[];
  markers: { at: number; name: string }[];
  app?: { company: string; product: string; version: string };
  /** For tests: fixed ids and time. */
  random?: () => number;
  now?: Date;
};

// Definitions (AAF's own AUIDs).
const SOUND = "01030202-0200-0000-060e-2b3404010101";
const TIMECODE = "01030201-0100-0000-060e-2b3404010101";
const DESCRIPTIVE = "01030201-1000-0000-060e-2b3404010101";
const CONTAINER_AAF = "4313b571-d8ba-11d2-809b-006008143e6f";
const CODEC_WAVE = "820f09b1-eb9b-11d2-809f-006008143e6f";
const CLASS_WAVE_DESCRIPTOR = "0d010101-0101-2c00-060e-2b3402060101";
const OP_GAIN = "9d2ea894-0968-11d3-8a38-0050040ef7d2";
const OP_PAN = "9d2ea893-0968-11d3-8a38-0050040ef7d2";
const OP_DISSOLVE = "0c3bea41-fc05-11d2-8a29-0050040ef7d2";
const OP_COMBINER = "6b46dd7a-132d-4856-ab21-8b751d8462ec";
const PARAM_LEVEL = "e4962320-2267-11d3-8a4c-0050040ef7d2";
const PARAM_AMPLITUDE = "e4962321-2267-11d3-8a4c-0050040ef7d2";
const PARAM_PAN = "e4962322-2267-11d3-8a4c-0050040ef7d2";
const INTERP_LINEAR = "5b6c85a4-0ede-11d3-80a9-006008143e6f";
const INTERP_LOG = "15829ec3-1f24-458a-960d-c65bb23c2aa1";
const TYPE_RATIONAL = "03010100-0000-0000-060e-2b3401040101";
const USAGE_TOP_LEVEL = "0d010102-0101-0700-060e-2b3404010101";
const EDIT_PROTOCOL = "0d011201-0100-0000-060e-2b3404010105";
const PRODUCT_ID = "6f2c7a3e-5d1b-4c8e-9a40-0b7e1d2f9c51"; // Togeda's, made up once

type Rational = [number, number];
const ZERO_MOB = new Uint8Array(32);
const amp = (db: number) => (db <= -60 ? 0 : Math.min(21, 10 ** (db / 20)));
/** A number as an indirect Rational (parameter values). */
function rational(v: number, den = 100_000_000): Indirect {
  const b = new Uint8Array(8), d = new DataView(b.buffer);
  d.setInt32(0, Math.round(v * den), true); d.setInt32(4, den, true);
  return { type: TYPE_RATIONAL, bytes: b };
}
/** A frame rate as AAF writes it: 30000/1001 for 29.97. */
const fpsRational = (fps: number): Rational => (Math.abs(fps - Math.round(fps)) < 1e-6 ? [Math.round(fps), 1] : [Math.round(fps * 1001), 1001]);
const timeStamp = (d: Date) => ({ date: { year: d.getUTCFullYear(), month: d.getUTCMonth() + 1, day: d.getUTCDate() },
  time: { hour: d.getUTCHours(), minute: d.getUTCMinutes(), second: d.getUTCSeconds(), fraction: 0 } });
/** An AUID string from 16 random bytes (a version 4 UUID). */
function newAuid(rnd: () => number): string {
  const b = Array.from({ length: 16 }, () => Math.floor(rnd() * 256));
  b[6] = (b[6] & 0x0f) | 0x40; b[8] = (b[8] & 0x3f) | 0x80;
  const h = b.map((x) => x.toString(16).padStart(2, "0")).join("");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}
/** A SMPTE UMID for a mob, as the AAF SDK makes them. */
function newMobId(rnd: () => number): Uint8Array {
  const id = new Uint8Array(32);
  id.set([0x06, 0x0a, 0x2b, 0x34, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x0f, 0x00, 0x13, 0x00, 0x00, 0x00]);
  for (let i = 16; i < 32; i++) id[i] = Math.floor(rnd() * 256);
  return id;
}
/** Points of a line in dB, sampled so a straight line in dB stays one in amplitude within a dB. */
function dbLine(pts: [number, number][], from: number, to: number): [number, number][] {
  const at = (f: number) => {
    if (f <= pts[0][0]) return pts[0][1];
    for (let i = 1; i < pts.length; i++) if (f < pts[i][0]) return pts[i - 1][1] + ((pts[i][1] - pts[i - 1][1]) * (f - pts[i - 1][0])) / (pts[i][0] - pts[i - 1][0]);
    return pts[pts.length - 1][1];
  };
  const keys = [from, ...pts.map((p) => p[0]).filter((f) => f > from && f < to), to];
  const out: [number, number][] = [];
  keys.forEach((f, i) => {
    out.push([f, at(f)]);
    const g = keys[i + 1];
    if (g === undefined) return;
    const steps = Math.min(16, Math.floor(Math.abs(at(g) - at(f))));
    for (let k = 1; k < steps; k++) { const x = f + ((g - f) * k) / steps; out.push([x, at(x)]); }
  });
  return out;
}

export function writeAaf(seq: AafOut): Blob {
  const rnd = seq.random ?? Math.random, now = timeStamp(seq.now ?? new Date());
  const rate: Rational = [seq.rate, 1];
  const fps = fpsRational(seq.tc.fps);

  // ---------- Sources: a master clip per source, a file per channel ----------
  const mobs: WObj[] = [], essence: WObj[] = [];
  const masterOf = new Map<string, Uint8Array>();
  for (const s of seq.sources) {
    const n = s.channels.length;
    const suffix = (i: number) => (n === 1 ? "" : n === 2 ? (i ? ".R" : ".L") : `.A${i + 1}`);
    const files = s.channels.map((wav, i) => {
      const id = newMobId(rnd);
      const head = wav instanceof Blob ? null : wav.subarray(0, 44);
      mobs.push(obj("SourceMob", {
        MobID: id, Name: `${s.name}${suffix(i)}`, LastModified: now, CreationTime: now,
        Slots: [obj("TimelineMobSlot", { SlotID: 1, PhysicalTrackNumber: 1, EditRate: rate, Origin: 0n,
          Segment: obj("SourceClip", { DataDefinition: SOUND, Length: BigInt(s.frames), StartTime: 0n, SourceID: ZERO_MOB, SourceMobSlotID: 0 }) })],
        EssenceDescription: obj("WAVEDescriptor", { SampleRate: rate, Length: BigInt(s.frames), ContainerFormat: CONTAINER_AAF, CodecDefinition: CODEC_WAVE,
          Summary: head ?? wavSummary(s.frames, seq.rate) }),
      }));
      essence.push(obj("EssenceData", { MobID: id, Data: wav }));
      return id;
    });
    const master = newMobId(rnd);
    masterOf.set(s.key, master);
    mobs.push(obj("MasterMob", {
      MobID: master, Name: s.name, LastModified: now, CreationTime: now,
      Slots: files.map((f, i) => obj("TimelineMobSlot", { SlotID: i + 1, PhysicalTrackNumber: i + 1, EditRate: rate, Origin: 0n, SlotName: s.name,
        Segment: obj("SourceClip", { DataDefinition: SOUND, Length: BigInt(s.frames), StartTime: 0n, SourceID: f, SourceMobSlotID: 1 }) })),
    }));
  }

  // ---------- The sequence ----------
  const len = (n: number) => BigInt(Math.max(0, Math.round(n)));
  const filler = (n: number) => obj("Filler", { DataDefinition: SOUND, Length: len(n) });
  const transition = (n: number, cut: number, lin: boolean) => obj("Transition", {
    DataDefinition: SOUND, Length: len(n), CutPoint: len(cut),
    OperationGroup: obj("OperationGroup", { DataDefinition: SOUND, Length: len(n), Operation: OP_DISSOLVE, Parameters: [
      obj("VaryingValue", { Definition: PARAM_LEVEL, Interpolation: lin ? INTERP_LINEAR : INTERP_LOG, PointList: [
        obj("ControlPoint", { Time: [0, 1], Value: rational(0) }), obj("ControlPoint", { Time: [1, 1], Value: rational(1) })] })] }),
  });
  /** A gain or pan operation over `input`: constant, or points [sample in it, value] as a varying value. */
  const op = (operation: string, param: string, n: number, input: WObj, value: number | [number, number][]) => obj("OperationGroup", {
    DataDefinition: SOUND, Length: len(n), Operation: operation, InputSegments: [input],
    Parameters: [typeof value === "number" ? obj("ConstantValue", { Definition: param, Value: rational(value) })
      : obj("VaryingValue", { Definition: param, Interpolation: INTERP_LINEAR, PointList: value.map(([f, v]) =>
        obj("ControlPoint", { Time: [Math.round((Math.max(0, Math.min(n, f)) / Math.max(1, n)) * 1e9), 1e9], Value: rational(v) })) })],
  });

  const tracks = seq.tracks.map((t) => ({ ...t, clips: [...t.clips].sort((a, b) => a.start - b.start) }));
  let seqLen = 0;
  for (const t of tracks) for (const c of t.clips) seqLen = Math.max(seqLen, c.start + c.length + c.fadeOut);

  const slots: WObj[] = [];
  const tcLen = len((seqLen / seq.rate) * (fps[0] / fps[1]) + 1);
  slots.push(obj("TimelineMobSlot", { SlotID: 1, SlotName: "TC1", PhysicalTrackNumber: 1, EditRate: fps, Origin: 0n,
    Segment: obj("Timecode", { DataDefinition: TIMECODE, Length: tcLen, Start: BigInt(seq.tc.start), FPS: Math.round(seq.tc.fps), Drop: seq.tc.df }) }));

  tracks.forEach((t, ti) => {
    const cs = t.clips;
    // Each clip's extent on the track: back over its crossfade's start, on to the end of the next one's.
    type X = { s: number; e: number; fi: number; fo: number; xin: { pre: number; post: number; lin: boolean } | null };
    const xs: X[] = cs.map((c) => ({ s: c.start, e: c.start + c.length, fi: c.fadeIn, fo: c.fadeOut, xin: null }));
    for (let i = 0; i < cs.length; i++) {
      // Clips don't overlap: the earlier one stops where the next starts.
      if (i && xs[i - 1].e > cs[i].start) xs[i - 1].e = cs[i].start;
    }
    for (let i = 1; i < cs.length; i++) {
      const c = cs[i], a = xs[i - 1], x = xs[i];
      if (c.xf === null || Math.abs(a.e - c.start) > 1) continue;
      const pre = Math.max(0, Math.min(c.xf, a.e - a.s - a.fi)), post = Math.max(0, Math.min(c.fadeIn, x.e - x.s - x.fo));
      if (pre + post <= 0) continue;
      x.xin = { pre, post, lin: !!c.xfLin };
      x.s -= pre; x.fi = 0;
      a.e += post; a.fo = 0;
    }
    // Fades fit in their clip.
    for (const x of xs) {
      const room = x.e - x.s - (x.xin ? x.xin.pre + x.xin.post : 0);
      if (x.fi + x.fo > room) { const k = Math.max(0, room) / (x.fi + x.fo); x.fi = Math.floor(x.fi * k); x.fo = Math.floor(x.fo * k); }
    }

    const comps: WObj[] = [];
    let pos = 0;
    cs.forEach((c, i) => {
      const x = xs[i], n = x.e - x.s;
      if (n <= 0) return;
      if (x.xin) {
        comps.push(transition(x.xin.pre + x.xin.post, x.xin.pre, x.xin.lin));
        pos -= x.xin.pre + x.xin.post;
      } else {
        // The gap, with the fade-out before it and the fade-in after it overlapping it.
        const gap = x.s + x.fi - pos;
        if (gap > 0) comps.push(filler(gap));
        if (x.fi) comps.push(transition(x.fi, 0, c.fadeInLin));
        pos = x.s;
      }
      comps.push(clipSegment(c, x.s, n));
      pos += n;
      if (x.fo) { comps.push(transition(x.fo, x.fo, c.fadeOutLin)); pos -= x.fo; }
    });
    if (seqLen > pos) comps.push(filler(seqLen - pos));
    let seg: WObj = obj("Sequence", { DataDefinition: SOUND, Length: len(seqLen), Components: comps });
    if (t.volume?.length) seg = op(OP_GAIN, PARAM_AMPLITUDE, seqLen, seg, t.volume.map(([f, db]) => [f, amp(db)]));
    else if (t.volumeDb) seg = op(OP_GAIN, PARAM_AMPLITUDE, seqLen, seg, amp(t.volumeDb));
    if (t.panAuto?.length) seg = op(OP_PAN, PARAM_PAN, seqLen, seg, t.panAuto.map(([f, p]) => [f, (p + 1) / 2]));
    else if (t.pan) seg = op(OP_PAN, PARAM_PAN, seqLen, seg, (t.pan + 1) / 2);
    slots.push(obj("TimelineMobSlot", { SlotID: ti + 2, SlotName: t.name, PhysicalTrackNumber: ti + 1, EditRate: rate, Origin: 0n, Segment: seg }));
  });

  /** A clip as it sits on its track from `s` for `n` samples (its crossfade's audio before its start included). */
  function clipSegment(c: AafOutClip, s: number, n: number): WObj {
    const back = c.start - s;
    const clips = c.parts.map((p) => obj("SourceClip", { DataDefinition: SOUND, Length: len(n), StartTime: len(p.offset - back),
      SourceID: masterOf.get(p.source)!, SourceMobSlotID: p.ch + 1 }));
    let seg = clips.length === 1 ? clips[0] : obj("OperationGroup", { DataDefinition: SOUND, Length: len(n), Operation: OP_COMBINER, InputSegments: clips });
    if (c.gain.length) seg = op(OP_GAIN, PARAM_AMPLITUDE, n, seg, dbLine(c.gain.map(([f, d]) => [f + back, d + c.gainDb]), 0, n).map(([f, d]) => [f, amp(d)]));
    else if (c.gainDb) seg = op(OP_GAIN, PARAM_AMPLITUDE, n, seg, amp(c.gainDb));
    if (c.mute) seg = obj("Selector", { DataDefinition: SOUND, Length: len(n), Selected: filler(n), Alternates: [seg] });
    return seg;
  }

  if (seq.markers.length) {
    const perSec = fps[0] / fps[1];
    slots.push(obj("EventMobSlot", { SlotID: 1000, SlotName: "Markers", EditRate: fps,
      Segment: obj("Sequence", { DataDefinition: DESCRIPTIVE, Components: [...seq.markers].sort((a, b) => a.at - b.at).map((m) =>
        obj("DescriptiveMarker", { DataDefinition: DESCRIPTIVE, Position: len((m.at / seq.rate) * perSec), Comment: m.name || "Marker" })) }) }));
  }

  mobs.push(obj("CompositionMob", { MobID: newMobId(rnd), Name: seq.name, LastModified: now, CreationTime: now, UsageCode: USAGE_TOP_LEVEL, Slots: slots }));

  // ---------- The definitions the file refers to ----------
  const def = (cls: string, id: string, name: string, more: Record<string, unknown> = {}) => obj(cls, { Identification: id, Name: name, Description: "", ...more });
  const dictionary = obj("Dictionary", {
    DataDefinitions: [def("DataDefinition", SOUND, "DataDef_Sound"), def("DataDefinition", TIMECODE, "DataDef_Timecode"),
      def("DataDefinition", DESCRIPTIVE, "DataDef_DescriptiveMetadata")],
    ContainerDefinitions: [def("ContainerDefinition", CONTAINER_AAF, "ContainerDef_AAF")],
    CodecDefinitions: [def("CodecDefinition", CODEC_WAVE, "WAVE Codec", { FileDescriptorClass: CLASS_WAVE_DESCRIPTOR, DataDefinitions: [SOUND] })],
    ParameterDefinitions: [def("ParameterDefinition", PARAM_LEVEL, "Level", { Type: TYPE_RATIONAL }),
      def("ParameterDefinition", PARAM_AMPLITUDE, "Amplitude multiplier", { Type: TYPE_RATIONAL }),
      def("ParameterDefinition", PARAM_PAN, "Pan value", { Type: TYPE_RATIONAL })],
    OperationDefinitions: [
      def("OperationDefinition", OP_GAIN, "Mono Audio Gain", { DataDefinition: SOUND, IsTimeWarp: false, NumberInputs: 1, Bypass: 0, ParametersDefined: [PARAM_AMPLITUDE] }),
      def("OperationDefinition", OP_PAN, "Mono Audio Pan", { DataDefinition: SOUND, IsTimeWarp: false, NumberInputs: 1, Bypass: 0, ParametersDefined: [PARAM_PAN] }),
      def("OperationDefinition", OP_DISSOLVE, "Mono Audio Dissolve", { DataDefinition: SOUND, IsTimeWarp: false, NumberInputs: 2, Bypass: 0, ParametersDefined: [PARAM_LEVEL] }),
      def("OperationDefinition", OP_COMBINER, "Audio Channel Combiner", { DataDefinition: SOUND, IsTimeWarp: false, NumberInputs: -1, Bypass: 0 })],
    InterpolationDefinitions: [def("InterpolationDefinition", INTERP_LINEAR, "LinearInterp"), def("InterpolationDefinition", INTERP_LOG, "LogInterp")],
  });

  const app = seq.app ?? { company: "Togeda", product: "Togeda", version: "1.0" };
  const [major = 1, minor = 0, tertiary = 0] = app.version.split(".").map((x) => Number(x) || 0);
  const header = obj("Header", {
    ByteOrder: 0x4949, LastModified: now, Version: { major: 1, minor: 1 }, ObjectModelVersion: 1, OperationalPattern: EDIT_PROTOCOL,
    IdentificationList: [obj("Identification", { CompanyName: app.company, ProductName: app.product, ProductVersionString: app.version,
      ProductVersion: { major, minor, tertiary, patchLevel: 0, type: "VersionReleased" }, ProductID: PRODUCT_ID, Date: now, Platform: "Web", GenerationAUID: newAuid(rnd) })],
    Dictionary: dictionary,
    Content: obj("ContentStorage", { Mobs: mobs, EssenceData: essence }),
  });
  return new AafWriter().file(header);
}

/** The 44-byte header of a mono 24-bit WAV of `frames` samples (a WAVE descriptor's summary). */
function wavSummary(frames: number, rate: number): Uint8Array {
  const h = new Uint8Array(44), v = new DataView(h.buffer), bytes = frames * 3;
  h.set([82, 73, 70, 70], 0); v.setUint32(4, Math.min(0xffffffff, 36 + bytes), true); h.set([87, 65, 86, 69, 102, 109, 116, 32], 8);
  v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true); v.setUint32(24, rate, true);
  v.setUint32(28, rate * 3, true); v.setUint16(32, 3, true); v.setUint16(34, 24, true);
  h.set([100, 97, 116, 97], 36); v.setUint32(40, Math.min(0xffffffff, bytes), true);
  return h;
}
