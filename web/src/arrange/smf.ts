// Standard MIDI Files, read and written (Leo 2026-11-28, pick 52: ".mid in
// and out", so agents and other tools can hand Togeda parts and take them
// back). Togeda's own code from the published SMF 1.0 layout: format 0 and 1,
// note on/off (a note on at velocity 0 ends a note), tempo and time
// signature, track names; everything else is skipped. Times are in beats
// (quarter notes) so the caller places them on its own timeline.

export type SmfNote = { p: number; t: number; d: number; v: number; ch: number };
export type SmfTrack = { name: string; notes: SmfNote[] };
export type Smf = { tracks: SmfTrack[]; bpm: number | null; sig: [number, number] | null };

/** Reads a .mid; throws when it isn't one. */
export function readSmf(bytes: Uint8Array): Smf {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (o: number) => String.fromCharCode(bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]);
  if (bytes.length < 14 || tag(0) !== "MThd") throw new Error("not a MIDI file (no MThd)");
  const division = v.getUint16(12);
  if (division & 0x8000) throw new Error("this MIDI file counts SMPTE time, not beats: not supported");
  const per = division || 480;
  let at = 8 + v.getUint32(4);
  let bpm: number | null = null, sig: [number, number] | null = null;
  const tracks: SmfTrack[] = [];
  while (at + 8 <= bytes.length) {
    const id = tag(at), len = v.getUint32(at + 4);
    const start = at + 8, end = Math.min(bytes.length, start + len);
    at = start + len;
    if (id !== "MTrk") continue;
    let o = start, tick = 0, status = 0, name = "";
    const open = new Map<number, { t: number; v: number }[]>(); // ch*128+p → starts
    const notes: SmfNote[] = [];
    const vlq = () => { let n = 0, b = 0; do { b = bytes[o++]; n = (n << 7) | (b & 0x7f); } while (b & 0x80 && o < end); return n; };
    const off = (ch: number, p: number) => {
      const q = open.get(ch * 128 + p);
      const s = q?.shift();
      if (s) notes.push({ p, t: s.t / per, d: Math.max(1, tick - s.t) / per, v: s.v, ch });
    };
    while (o < end) {
      tick += vlq();
      let b = bytes[o];
      if (b & 0x80) { status = b; o++; } else if (!status) break; // running status
      b = status;
      const type = b & 0xf0, ch = b & 0x0f;
      if (b === 0xff) {
        const meta = bytes[o++], n = vlq(), data = bytes.subarray(o, o + n);
        o += n;
        if (meta === 0x03 && !name) name = new TextDecoder().decode(data).replace(/\0/g, "").trim();
        if (meta === 0x51 && n === 3 && bpm === null) bpm = Math.round((60_000_000 / ((data[0] << 16) | (data[1] << 8) | data[2])) * 100) / 100;
        if (meta === 0x58 && n >= 2 && sig === null) sig = [data[0], 2 ** data[1]];
        if (meta === 0x2f) break;
        status = 0;
      } else if (b === 0xf0 || b === 0xf7) { o += vlq(); status = 0; }
      else if (type === 0x90) { const p = bytes[o++], vel = bytes[o++]; if (vel === 0) off(ch, p); else { const k = ch * 128 + p; (open.get(k) ?? open.set(k, []).get(k)!).push({ t: tick, v: vel }); } }
      else if (type === 0x80) { const p = bytes[o++]; o++; off(ch, p); }
      else if (type === 0xc0 || type === 0xd0) o += 1;
      else o += 2; // a0, b0, e0: two data bytes
    }
    // Notes never turned off end where the track does.
    for (const [k, q] of open) for (const s of q) notes.push({ p: k % 128, t: s.t / per, d: Math.max(1, tick - s.t) / per, v: s.v, ch: Math.floor(k / 128) });
    if (notes.length || name) tracks.push({ name, notes: notes.sort((x, y) => x.t - y.t || x.p - y.p) });
  }
  return { tracks: tracks.filter((t) => t.notes.length), bpm, sig };
}

/** Writes a format 1 .mid at 960 ticks a beat: a tempo track, then one track per part (beats from 0). */
export function writeSmf(parts: SmfTrack[], bpm: number, sig: [number, number]): Uint8Array {
  const PER = 960, out: number[] = [];
  const u32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
  const vlq = (n: number) => { const b = [n & 0x7f]; while ((n >>= 7) > 0) b.unshift((n & 0x7f) | 0x80); return b; };
  const chunk = (events: number[]) => [..."MTrk"].map((c) => c.charCodeAt(0)).concat(u32(events.length), events);
  const head = [..."MThd"].map((c) => c.charCodeAt(0)).concat(u32(6), [0, 1], [(parts.length + 1) >> 8, (parts.length + 1) & 255], [PER >> 8, PER & 255]);
  const us = Math.round(60_000_000 / bpm);
  const tempo = [0, 0xff, 0x51, 3, (us >> 16) & 255, (us >> 8) & 255, us & 255, 0, 0xff, 0x58, 4, sig[0], Math.round(Math.log2(sig[1])), 24, 8, 0, 0xff, 0x2f, 0];
  out.push(...head, ...chunk(tempo));
  for (const part of parts) {
    const ev: { at: number; on: boolean; p: number; v: number; ch: number }[] = [];
    for (const n of part.notes) {
      const a = Math.max(0, Math.round(n.t * PER)), b = Math.max(a + 1, Math.round((n.t + n.d) * PER));
      ev.push({ at: a, on: true, p: n.p, v: n.v, ch: n.ch }, { at: b, on: false, p: n.p, v: 0, ch: n.ch });
    }
    ev.sort((x, y) => x.at - y.at || Number(x.on) - Number(y.on)); // offs before ons at the same tick
    const name = new TextEncoder().encode(part.name || "MIDI");
    const bytes: number[] = [0, 0xff, 0x03, ...vlq(name.length), ...name];
    let last = 0;
    for (const e of ev) {
      bytes.push(...vlq(e.at - last), (e.on ? 0x90 : 0x80) | (e.ch & 15), e.p & 127, e.on ? Math.max(1, Math.min(127, e.v)) : 64);
      last = e.at;
    }
    bytes.push(0, 0xff, 0x2f, 0);
    out.push(...chunk(bytes));
  }
  return new Uint8Array(out);
}
