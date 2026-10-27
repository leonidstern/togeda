// Builders for DAWproject test files (dawproject-test.mjs, dawproject-e2e.mjs):
// a ZIP writer, WAV files, .vstpreset and .aupreset settings.
import { deflateRawSync } from "node:zlib";

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (b) => { let c = 0xffffffff; for (const x of b) c = crcTable[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };

/** A ZIP with the given entries ({name: string|Uint8Array}); `deflate` lists names to compress. */
export function zip(files, deflate = []) {
  const enc = new TextEncoder();
  const parts = [], dir = [];
  let at = 0;
  for (const [name, data] of Object.entries(files)) {
    const raw = typeof data === "string" ? enc.encode(data) : data;
    const method = deflate.includes(name) ? 8 : 0;
    const body = method ? new Uint8Array(deflateRawSync(raw)) : raw;
    const n = enc.encode(name);
    const head = new DataView(new ArrayBuffer(30));
    head.setUint32(0, 0x04034b50, true); head.setUint16(4, 20, true); head.setUint16(6, 0x800, true); head.setUint16(8, method, true);
    head.setUint32(14, crc32(raw), true); head.setUint32(18, body.length, true); head.setUint32(22, raw.length, true); head.setUint16(26, n.length, true);
    const cd = new DataView(new ArrayBuffer(46));
    cd.setUint32(0, 0x02014b50, true); cd.setUint16(4, 20, true); cd.setUint16(6, 20, true); cd.setUint16(8, 0x800, true); cd.setUint16(10, method, true);
    cd.setUint32(16, crc32(raw), true); cd.setUint32(20, body.length, true); cd.setUint32(24, raw.length, true); cd.setUint16(28, n.length, true); cd.setUint32(42, at, true);
    parts.push(new Uint8Array(head.buffer), n, body);
    dir.push(new Uint8Array(cd.buffer), n);
    at += 30 + n.length + body.length;
  }
  const dirLen = dir.reduce((s, b) => s + b.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true); end.setUint16(8, Object.keys(files).length, true); end.setUint16(10, Object.keys(files).length, true);
  end.setUint32(12, dirLen, true); end.setUint32(16, at, true);
  return new Blob([...parts, ...dir, new Uint8Array(end.buffer)]);
}

/** A 16-bit stereo WAV; `sample(t)` gives the value (-1..1) at t seconds, silence by default. */
export function wav(seconds = 0.1, rate = 44100, sample = () => 0) {
  const n = Math.round(seconds * rate), b = new DataView(new ArrayBuffer(44 + n * 4));
  const s = (o, t) => [...t].forEach((c, i) => b.setUint8(o + i, c.charCodeAt(0)));
  s(0, "RIFF"); b.setUint32(4, 36 + n * 4, true); s(8, "WAVEfmt "); b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 2, true);
  b.setUint32(24, rate, true); b.setUint32(28, rate * 4, true); b.setUint16(32, 4, true); b.setUint16(34, 16, true); s(36, "data"); b.setUint32(40, n * 4, true);
  for (let i = 0; i < n; i++) {
    const v = Math.max(-32768, Math.min(32767, Math.round(sample(i / rate) * 32767)));
    b.setInt16(44 + i * 4, v, true);
    b.setInt16(46 + i * 4, v, true);
  }
  return new Uint8Array(b.buffer);
}

/** A .vstpreset with Comp and Cont chunks. */
export function vstpreset(uid, comp, cont) {
  const total = 48 + comp.length + cont.length + 8 + 40;
  const b = new Uint8Array(total), v = new DataView(b.buffer);
  b.set(new TextEncoder().encode("VST3"), 0); v.setInt32(4, 1, true); b.set(new TextEncoder().encode(uid), 8);
  const list = 48 + comp.length + cont.length;
  v.setBigInt64(40, BigInt(list), true);
  b.set(comp, 48); b.set(cont, 48 + comp.length);
  b.set(new TextEncoder().encode("List"), list); v.setInt32(list + 4, 2, true);
  b.set(new TextEncoder().encode("Comp"), list + 8); v.setBigInt64(list + 12, 48n, true); v.setBigInt64(list + 20, BigInt(comp.length), true);
  b.set(new TextEncoder().encode("Cont"), list + 28); v.setBigInt64(list + 32, BigInt(48 + comp.length), true); v.setBigInt64(list + 40, BigInt(cont.length), true);
  return b;
}

export const aupreset = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>data</key><data>AAAA</data>
  <key>manufacturer</key><integer>1634758764</integer>
  <key>name</key><string>Untitled</string>
  <key>subtype</key><integer>1684368505</integer>
  <key>type</key><integer>1635083896</integer>
  <key>version</key><integer>0</integer>
</dict></plist>`;

