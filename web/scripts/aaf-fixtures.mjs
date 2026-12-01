// Builds small AAF files for aaf-test.mjs the way Premiere Pro and Media
// Composer write them (compound file, AAF objects): a top-level sequence with
// a timecode track and audio tracks of filler, transitions, gain operations,
// channel combiners and muted clips (selectors), master clips, and file
// source mobs whose WAV audio is embedded as essence data.

// ---------- Compound file (MS-CFB v3, 512-byte sectors) ----------

const END = 0xfffffffe, FREE = 0xffffffff, FATSECT = 0xfffffffd, NONE = 0xffffffff;

export function auidBytes(s) {
  const h = s.replace(/-/g, "");
  const b = Uint8Array.from(h.match(/../g), (x) => parseInt(x, 16));
  return Uint8Array.from([b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], ...b.subarray(8)]);
}
const utf16z = (s) => { const b = new Uint8Array(s.length * 2 + 2); for (let i = 0; i < s.length; i++) { b[i * 2] = s.charCodeAt(i) & 255; b[i * 2 + 1] = s.charCodeAt(i) >> 8; } return b; };

/** entry: { name, type: 1|2|5, clsid?: string, children?: entry[], data?: Uint8Array } */
function cfb(root) {
  const list = [];
  const visit = (e) => { e.id = list.length; list.push(e); for (const c of e.children ?? []) visit(c); };
  visit(root);
  const cmp = (a, b) => a.name.length - b.name.length || (a.name.toUpperCase() < b.name.toUpperCase() ? -1 : a.name.toUpperCase() > b.name.toUpperCase() ? 1 : 0);
  for (const e of list) e.left = e.right = e.child = NONE;
  for (const e of list) {
    const kids = [...(e.children ?? [])].sort(cmp);
    const tree = (lo, hi) => { if (lo > hi) return NONE; const m = (lo + hi) >> 1; kids[m].left = tree(lo, m - 1); kids[m].right = tree(m + 1, hi); return kids[m].id; };
    if (kids.length) e.child = tree(0, kids.length - 1);
  }
  // Small streams go in the mini stream, the rest in sectors of their own.
  const mini = [], miniFat = [], big = [];
  for (const e of list) if (e.type === 2) {
    const n = e.data.length;
    if (n < 4096) {
      if (!n) { e.start = END; continue; }
      e.start = mini.reduce((s, b) => s + b.length, 0) / 64;
      const k = Math.ceil(n / 64), pad = new Uint8Array(k * 64); pad.set(e.data);
      mini.push(pad);
      for (let i = 0; i < k; i++) miniFat.push(i === k - 1 ? END : e.start + i + 1);
    } else big.push(e);
  }
  const miniData = concat(mini);
  const sectors = []; // Uint8Array(512) each
  const fat = [];
  const put = (data) => {
    const first = sectors.length, k = Math.max(1, Math.ceil(data.length / 512));
    for (let i = 0; i < k; i++) { const s = new Uint8Array(512); s.set(data.subarray(i * 512, (i + 1) * 512)); sectors.push(s); fat.push(i === k - 1 ? END : first + i + 1); }
    return first;
  };
  for (const e of big) e.start = put(e.data);
  root.start = miniData.length ? put(miniData) : END; root.size = miniData.length;
  const mfBytes = new Uint8Array(miniFat.length * 4); new DataView(mfBytes.buffer).setUint32;
  miniFat.forEach((v, i) => new DataView(mfBytes.buffer).setUint32(i * 4, v, true));
  const miniFatStart = miniFat.length ? put(mfBytes) : END;
  const dir = new Uint8Array(Math.ceil(list.length / 4) * 4 * 128), dv = new DataView(dir.buffer);
  list.forEach((e, i) => {
    const o = i * 128, nm = utf16z(e.name);
    dir.set(nm, o); dv.setUint16(o + 64, nm.length, true); dir[o + 66] = e.type; dir[o + 67] = 1;
    dv.setUint32(o + 68, e.left, true); dv.setUint32(o + 72, e.right, true); dv.setUint32(o + 76, e.child, true);
    if (e.clsid) dir.set(auidBytes(e.clsid), o + 80);
    dv.setUint32(o + 116, e.type === 1 ? 0 : (e.start ?? END), true);
    dv.setUint32(o + 120, e.type === 2 ? e.data.length : e.type === 5 ? root.size : 0, true);
  });
  for (let i = list.length; i < dir.length / 128; i++) { const o = i * 128; dv.setUint32(o + 68, NONE, true); dv.setUint32(o + 72, NONE, true); dv.setUint32(o + 76, NONE, true); }
  const dirStart = put(dir);
  // The FAT covers itself.
  let fatCount = 1;
  while (Math.ceil((sectors.length + fatCount) / 128) > fatCount) fatCount++;
  if (fatCount > 109) throw new Error("fixture too big for the header's DIFAT");
  const fatStart = sectors.length;
  for (let i = 0; i < fatCount; i++) fat.push(FATSECT);
  const fatBytes = new Uint8Array(fatCount * 512).fill(255), fv = new DataView(fatBytes.buffer);
  fat.forEach((v, i) => fv.setUint32(i * 4, v, true));
  for (let i = 0; i < fatCount; i++) sectors.push(fatBytes.subarray(i * 512, (i + 1) * 512));
  const head = new Uint8Array(512), hv = new DataView(head.buffer);
  head.set([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
  hv.setUint16(0x18, 0x3e, true); hv.setUint16(0x1a, 3, true); hv.setUint16(0x1c, 0xfffe, true);
  hv.setUint16(0x1e, 9, true); hv.setUint16(0x20, 6, true);
  hv.setUint32(0x2c, fatCount, true); hv.setUint32(0x30, dirStart, true); hv.setUint32(0x38, 4096, true);
  hv.setUint32(0x3c, miniFatStart, true); hv.setUint32(0x40, miniFat.length ? Math.ceil(mfBytes.length / 512) : 0, true);
  hv.setUint32(0x44, END, true); hv.setUint32(0x48, 0, true);
  for (let i = 0; i < 109; i++) hv.setUint32(0x4c + i * 4, i < fatCount ? fatStart + i : FREE, true);
  return concat([head, ...sectors]);
}

function concat(parts) {
  const out = new Uint8Array(parts.reduce((s, b) => s + b.length, 0));
  let o = 0;
  for (const b of parts) { out.set(b, o); o += b.length; }
  return out;
}

// ---------- AAF objects ----------

const C = {
  Header: "0d010101-0101-2f00-060e-2b3402060101", ContentStorage: "0d010101-0101-1800-060e-2b3402060101",
  Identification: "0d010101-0101-3000-060e-2b3402060101", MetaDictionary: "0d010101-0225-0000-060e-2b3402060101",
  CompositionMob: "0d010101-0101-3500-060e-2b3402060101", MasterMob: "0d010101-0101-3600-060e-2b3402060101",
  SourceMob: "0d010101-0101-3700-060e-2b3402060101", TimelineMobSlot: "0d010101-0101-3b00-060e-2b3402060101",
  EventMobSlot: "0d010101-0101-3900-060e-2b3402060101", CommentMarker: "0d010101-0101-0800-060e-2b3402060101",
  Sequence: "0d010101-0101-0f00-060e-2b3402060101", SourceClip: "0d010101-0101-1100-060e-2b3402060101",
  Filler: "0d010101-0101-0900-060e-2b3402060101", Transition: "0d010101-0101-1700-060e-2b3402060101",
  OperationGroup: "0d010101-0101-0a00-060e-2b3402060101", Selector: "0d010101-0101-0e00-060e-2b3402060101",
  Timecode: "0d010101-0101-1400-060e-2b3402060101", ConstantValue: "0d010101-0101-3d00-060e-2b3402060101",
  VaryingValue: "0d010101-0101-3e00-060e-2b3402060101", ControlPoint: "0d010101-0101-1900-060e-2b3402060101",
  WAVEDescriptor: "0d010101-0101-2c00-060e-2b3402060101", PCMDescriptor: "0d010101-0101-4800-060e-2b3402060101",
  EssenceData: "0d010101-0101-2300-060e-2b3402060101", NetworkLocator: "0d010101-0101-3200-060e-2b3402060101",
};
const SOUND = "01030202-0200-0000-060e-2b3404010101", TIMECODE = "01030201-0100-0000-060e-2b3404010101";
const DESCRIPTIVE = "01030201-1000-0000-060e-2b3404010101";
const GAIN = "9d2ea894-0968-11d3-8a38-0050040ef7d2", COMBINER = "6b46dd7a-132d-4856-ab21-8b751d8462ec";
const DISSOLVE = "0c3bea41-fc05-11d2-8a29-0050040ef7d2";
const AMPLITUDE = "e4962321-2267-11d3-8a4c-0050040ef7d2", LEVEL = "e4962320-2267-11d3-8a4c-0050040ef7d2";
const LINEAR = "5b6c85a4-0ede-11d3-80a9-006008143e6f", POWER = "c09153f7-bd18-4e5a-ad09-cbdd654fa001";
const TOP_LEVEL = "0d010102-0101-0700-060e-2b3404010101";
const T_RATIONAL = "03010100-0000-0000-060e-2b3401040101";

const i64 = (n) => { const b = new Uint8Array(8); new DataView(b.buffer).setBigInt64(0, BigInt(Math.round(n)), true); return b; };
const u32 = (n) => { const b = new Uint8Array(4); new DataView(b.buffer).setUint32(0, n, true); return b; };
const u16 = (n) => { const b = new Uint8Array(2); new DataView(b.buffer).setUint16(0, n, true); return b; };
const rational = (n, d) => { const b = new Uint8Array(8), v = new DataView(b.buffer); v.setInt32(0, n, true); v.setInt32(4, d, true); return b; };
const indirectRational = (x) => concat([Uint8Array.of(0x4c), auidBytes(T_RATIONAL), rational(Math.round(x * 1e8), 1e8)]);
const weak = (key) => concat([u16(0), u16(0), Uint8Array.of(key.length), key]);
let mobN = 0;
export function mobId() {
  const b = new Uint8Array(32);
  b.set([0x06, 0x0a, 0x2b, 0x34, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x0f, 0x00, 0x13, 0x00, 0x00, 0x00]);
  new DataView(b.buffer).setUint32(16, ++mobN, true);
  return b;
}

/** An object: { cls, props: [[pid, kind, value, extra?]] }; kinds: data, strong, vector, set (extra: [keyPid, key(obj)]), weak, stream. */
const obj = (cls, props) => ({ cls, props });
function storage(o, name) {
  const children = [], entries = [], datas = [];
  for (const [pid, kind, value, extra] of o.props) {
    const pname = `p-${pid.toString(16)}`;
    if (kind === "data") { entries.push([pid, 0x82, value]); continue; }
    if (kind === "weak") { entries.push([pid, 0x02, weak(value)]); continue; }
    if (kind === "strong") { entries.push([pid, 0x22, utf16z(pname)]); children.push(storage(value, pname)); continue; }
    if (kind === "stream") { entries.push([pid, 0x42, concat([Uint8Array.of(0x55), utf16z(pname)])]); children.push({ name: pname, type: 2, data: value }); continue; }
    if (kind === "vector" || kind === "set") {
      entries.push([pid, kind === "vector" ? 0x32 : 0x3a, utf16z(pname)]);
      value.forEach((c, i) => children.push(storage(c, `${pname}{${i.toString(16)}}`)));
      const head = [u32(value.length), u32(value.length), u32(FREE)];
      if (kind === "vector") children.push({ name: `${pname} index`, type: 2, data: concat([...head, ...value.map((_, i) => u32(i))]) });
      else {
        const [keyPid, keyOf] = extra, keys = value.map(keyOf);
        children.push({ name: `${pname} index`, type: 2, data: concat([...head, u16(keyPid), Uint8Array.of(keys[0]?.length ?? 32), ...value.flatMap((_, i) => [u32(i), u32(1), keys[i]])]) });
      }
    }
  }
  const props = concat([Uint8Array.of(0x4c, 0x20), u16(entries.length), ...entries.map(([pid, f, d]) => concat([u16(pid), u16(f), u16(d.length)])), ...entries.map(([, , d]) => d)]);
  datas.push(props);
  return { name, type: name === "Root Entry" ? 5 : 1, clsid: o.cls, children: [{ name: "properties", type: 2, data: props }, ...children] };
}

// ---------- WAV ----------

/** A WAV file of `frames` frames: channel c is a sine at `hz[c]`, or a counter when hz is 0 (each sample its frame number). */
export function wav({ rate = 48000, channels = 1, bits = 16, frames, hz = [440] }) {
  const size = bits / 8, data = new Uint8Array(frames * channels * size), v = new DataView(data.buffer);
  for (let f = 0; f < frames; f++) for (let c = 0; c < channels; c++) {
    const x = hz[c] ? Math.round(Math.sin((2 * Math.PI * hz[c] * f) / rate) * 0.5 * 32767) : f % 32768;
    const o = (f * channels + c) * size;
    if (bits === 16) v.setInt16(o, x, true); else { const y = x * 256; data[o] = y & 255; data[o + 1] = (y >> 8) & 255; data[o + 2] = (y >> 16) & 255; }
  }
  const h = new Uint8Array(44), hv = new DataView(h.buffer);
  h.set([82, 73, 70, 70]); hv.setUint32(4, 36 + data.length, true); h.set([87, 65, 86, 69, 102, 109, 116, 32], 8);
  hv.setUint32(16, 16, true); hv.setUint16(20, 1, true); hv.setUint16(22, channels, true); hv.setUint32(24, rate, true);
  hv.setUint32(28, rate * channels * size, true); hv.setUint16(32, channels * size, true); hv.setUint16(34, bits, true);
  h.set([100, 97, 116, 97], 36); hv.setUint32(40, data.length, true);
  return concat([h, data]);
}

// ---------- A sequence ----------

/**
 * spec: { app, name, rate: [n, d] (sequence edit rate), tc: { start, fps, drop }, sources: { [id]: { name, wav, rate?, raw?, url? (linked by this URL: no embedded audio) } },
 *   tracks: [{ name, items: [{ filler: len } | { transition: len, cut, lin } |
 *     { clip: id | [idL, idR], start, len, gainDb?, gainPts?: [[t, db]], mute? }] }],
 *   trackGainDb?: number per track (index), markers: [{ pos, text }] }
 * Lengths and starts are in sequence edit units.
 */
export function buildAaf(spec) {
  const [rn, rd] = spec.rate;
  const sources = new Map(), mobs = [], essence = [];
  for (const [id, s] of Object.entries(spec.sources)) {
    const srate = s.rate ?? 48000, fileId = mobId(), masterId = mobId();
    const pcm = s.wav.subarray(44), channels = new DataView(s.wav.buffer, s.wav.byteOffset).getUint16(22, true);
    const frames = pcm.length / channels / (new DataView(s.wav.buffer, s.wav.byteOffset).getUint16(34, true) / 8);
    const desc = s.raw
      ? obj(C.PCMDescriptor, [[0x3001, "data", rational(srate, 1)], [0x3002, "data", i64(frames)], [0x3d03, "data", rational(srate, 1)],
          [0x3d07, "data", u32(channels)], [0x3d01, "data", u32(new DataView(s.wav.buffer, s.wav.byteOffset).getUint16(34, true))]])
      : obj(C.WAVEDescriptor, [[0x3001, "data", rational(srate, 1)], [0x3002, "data", i64(frames)], [0x3801, "data", s.wav.subarray(0, 44)],
        ...(s.url ? [[0x2f01, "vector", [obj(C.NetworkLocator, [[0x4001, "data", utf16z(s.url)]])]]] : [])]); // url: linked, not embedded
    mobs.push(obj(C.SourceMob, [[0x4401, "data", fileId], [0x4402, "data", utf16z("")], [0x4701, "strong", desc],
      [0x4403, "vector", [obj(C.TimelineMobSlot, [[0x4801, "data", u32(1)], [0x4b01, "data", rational(srate, 1)],
        [0x4803, "strong", obj(C.SourceClip, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(frames)], [0x1201, "data", i64(0)],
          [0x1101, "data", new Uint8Array(32)], [0x1102, "data", u32(0)]])]])]]]));
    if (!s.url) essence.push(obj(C.EssenceData, [[0x2701, "data", fileId], [0x2702, "stream", s.raw ? pcm : s.wav]]));
    mobs.push(obj(C.MasterMob, [[0x4401, "data", masterId], [0x4402, "data", utf16z(s.name)],
      [0x4403, "vector", [obj(C.TimelineMobSlot, [[0x4801, "data", u32(1)], [0x4b01, "data", rational(srate, 1)],
        [0x4803, "strong", obj(C.Sequence, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(frames)], [0x1001, "vector", [
          obj(C.SourceClip, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(frames)], [0x1201, "data", i64(0)], [0x1101, "data", fileId], [0x1102, "data", u32(1)]])]]])]])]]]));
    sources.set(id, { masterId, frames });
  }
  const sourceClip = (id, start, len) => obj(C.SourceClip, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(len)],
    [0x1201, "data", i64(start)], [0x1101, "data", sources.get(id).masterId], [0x1102, "data", u32(1)]]);
  const gainOp = (input, len, gainDb, pts) => obj(C.OperationGroup, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(len)],
    [0x0b01, "weak", auidBytes(GAIN)], [0x0b02, "vector", [input]],
    [0x0b03, "vector", [pts
      ? obj(C.VaryingValue, [[0x4c01, "data", auidBytes(AMPLITUDE)], [0x4e01, "weak", auidBytes(LINEAR)],
          [0x4e02, "vector", pts.map(([t, d]) => obj(C.ControlPoint, [[0x1a03, "data", rational(Math.round(t * 1000), 1000)], [0x1a02, "data", indirectRational(10 ** (d / 20))]]))]])
      : obj(C.ConstantValue, [[0x4c01, "data", auidBytes(AMPLITUDE)], [0x4d01, "data", indirectRational(10 ** ((gainDb ?? 0) / 20))]])]]]);
  const slots = [obj(C.TimelineMobSlot, [[0x4801, "data", u32(1)], [0x4802, "data", utf16z("TC1")], [0x4b01, "data", rational(rn, rd)],
    [0x4803, "strong", obj(C.Timecode, [[0x0201, "weak", auidBytes(TIMECODE)], [0x0202, "data", i64(1e6)], [0x1501, "data", i64(spec.tc.start)],
      [0x1502, "data", u16(spec.tc.fps)], [0x1503, "data", Uint8Array.of(spec.tc.drop ? 1 : 0)]])]])];
  spec.tracks.forEach((t, ti) => {
    const comps = [];
    let total = 0;
    for (const it of t.items) {
      if ("filler" in it) { comps.push(obj(C.Filler, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(it.filler)]])); total += it.filler; continue; }
      if ("transition" in it) {
        comps.push(obj(C.Transition, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(it.transition)], [0x1802, "data", i64(it.cut ?? 0)],
          [0x1801, "strong", obj(C.OperationGroup, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(it.transition)], [0x0b01, "weak", auidBytes(DISSOLVE)],
            [0x0b03, "vector", [obj(C.VaryingValue, [[0x4c01, "data", auidBytes(LEVEL)], [0x4e01, "weak", auidBytes(it.lin ? LINEAR : POWER)],
              [0x4e02, "vector", [0, 1].map((x) => obj(C.ControlPoint, [[0x1a03, "data", rational(x, 1)], [0x1a02, "data", indirectRational(x)]]))]])]]])]]));
        total -= it.transition;
        continue;
      }
      let seg = Array.isArray(it.clip)
        ? obj(C.OperationGroup, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(it.len)], [0x0b01, "weak", auidBytes(COMBINER)],
            [0x0b02, "vector", it.clip.map((id) => sourceClip(id, it.start, it.len))]])
        : sourceClip(it.clip, it.start, it.len);
      seg = gainOp(seg, it.len, it.gainDb, it.gainPts);
      if (it.mute) seg = obj(C.Selector, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(it.len)],
        [0x0f01, "strong", obj(C.Filler, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(it.len)]])], [0x0f02, "vector", [seg]]]);
      comps.push(seg);
      total += it.len;
    }
    let body = obj(C.Sequence, [[0x0201, "weak", auidBytes(SOUND)], [0x0202, "data", i64(total)], [0x1001, "vector", comps]]);
    if (spec.trackGainDb?.[ti]) body = gainOp(body, total, spec.trackGainDb[ti]);
    slots.push(obj(C.TimelineMobSlot, [[0x4801, "data", u32(ti + 2)], [0x4802, "data", utf16z(t.name)], [0x4804, "data", u32(ti + 1)],
      [0x4b01, "data", rational(rn, rd)], [0x4803, "strong", body]]));
  });
  if (spec.markers?.length) slots.push(obj(C.EventMobSlot, [[0x4801, "data", u32(1000)], [0x4901, "data", rational(rn, rd)],
    [0x4803, "strong", obj(C.Sequence, [[0x0201, "weak", auidBytes(DESCRIPTIVE)], [0x0202, "data", i64(0)], [0x1001, "vector",
      spec.markers.map((m) => obj(C.CommentMarker, [[0x0201, "weak", auidBytes(DESCRIPTIVE)], [0x0601, "data", i64(m.pos)], [0x0602, "data", utf16z(m.text)]]))]])]]));
  mobs.push(obj(C.CompositionMob, [[0x4401, "data", mobId()], [0x4402, "data", utf16z(spec.name)], [0x4408, "data", auidBytes(TOP_LEVEL)], [0x4403, "vector", slots]]));
  const header = obj(C.Header, [
    [0x3b06, "vector", [obj(C.Identification, [[0x3c01, "data", utf16z(spec.app[0])], [0x3c02, "data", utf16z(spec.app[1])]])]],
    [0x3b03, "strong", obj(C.ContentStorage, [[0x1901, "set", mobs, [0x4401, (m) => m.props.find((p) => p[0] === 0x4401)[2]]],
      [0x1902, "set", essence, [0x2701, (m) => m.props.find((p) => p[0] === 0x2701)[2]]]])],
  ]);
  const root = storage(obj("b3b398a5-1c90-11d4-8053-080036210804", [[0x0001, "strong", obj(C.MetaDictionary, [])], [0x0002, "strong", header]]), "Root Entry");
  return cfb(root);
}
