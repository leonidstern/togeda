// Broadcast WAV time stamps (EBU Tech 3285 `bext`): read on import, so a
// file lands where it was recorded (ENG-55, PUX-80) and Spot to Original
// Time Stamp can put it back there; written into every WAV Togeda makes
// (mix and stems, Commit, Render with Plug-in, Save to Computer), so Pro
// Tools' Spot to Original Time Stamp puts them on the right timecode.

/** Samples since midnight as seconds, from a WAV's bext chunk, or null. Reads only the chunk headers, fmt and bext. */
export async function stampFromFile(f: Blob): Promise<number | null> {
  const read = async (at: number, n: number) => new DataView(await f.slice(at, at + n).arrayBuffer());
  const tag = (v: DataView, at: number) => String.fromCharCode(v.getUint8(at), v.getUint8(at + 1), v.getUint8(at + 2), v.getUint8(at + 3));
  try {
    const head = await read(0, 12);
    if (head.byteLength < 12 || !["RIFF", "RF64"].includes(tag(head, 0)) || tag(head, 8) !== "WAVE") return null;
    let rate = 0, ref = -1;
    for (let at = 12, n = 0; at + 8 <= f.size && n < 64 && (!rate || ref < 0); n++) {
      const h = await read(at, 8);
      if (h.byteLength < 8) break;
      const id = tag(h, 0), size = h.getUint32(4, true);
      if (id === "fmt " && size >= 16) rate = (await read(at + 8, 16)).getUint32(4, true);
      else if (id === "bext" && size >= 346) {
        const b = await read(at + 8 + 338, 8);
        ref = b.getUint32(0, true) + b.getUint32(4, true) * 2 ** 32;
      } else if (id === "data" && size === 0xffffffff) break; // RF64 data of unknown size: nothing readable after it
      at += 8 + size + (size & 1);
    }
    return rate > 0 && ref >= 0 ? ref / rate : null;
  } catch { /* unreadable: no stamp from it */ }
  return null;
}

export type Stamp = {
  /** Seconds since midnight at the file's first sample. */
  at: number;
  rate: number;
  description: string;
  /** Channels and bits for the coding history line. */
  channels: number;
  bits: number;
  float?: boolean;
  now?: Date;
};

/** A bext chunk (version 1, with its 8-byte header), even-sized. */
export function bextChunk(s: Stamp): Uint8Array {
  const history = `A=${s.float ? "PCM_FLOAT" : "PCM"},F=${s.rate},W=${s.bits},M=${s.channels === 1 ? "mono" : s.channels === 2 ? "stereo" : "multi"},T=Togeda\r\n`;
  const size = 602 + history.length + (history.length % 2);
  const out = new Uint8Array(8 + size);
  const v = new DataView(out.buffer);
  const ascii = (at: number, text: string, max: number) => {
    const b = new TextEncoder().encode(text);
    // Cut at a whole character, so a name in another script doesn't end on half a letter.
    let n = Math.min(b.length, max);
    while (n > 0 && n < b.length && (b[n] & 0xc0) === 0x80) n--;
    out.set(b.subarray(0, n), at);
  };
  const d = s.now ?? new Date(), p = (x: number) => String(x).padStart(2, "0");
  ascii(0, "bext", 4); v.setUint32(4, size, true);
  ascii(8, s.description, 256);
  ascii(8 + 256, "Togeda", 32);
  ascii(8 + 288, "", 32); // OriginatorReference
  ascii(8 + 320, `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`, 10);
  ascii(8 + 330, `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`, 8);
  const ref = Math.max(0, Math.round(s.at * s.rate));
  v.setUint32(8 + 338, ref % 2 ** 32, true);
  v.setUint32(8 + 342, Math.floor(ref / 2 ** 32), true);
  v.setUint16(8 + 346, 1, true); // version 1: UMID (zero) and no loudness fields
  ascii(8 + 602, history, history.length);
  return out;
}

/** A WAV header (RIFF … data) with `chunk` put in before the data chunk, and the RIFF size grown to match. */
export function withChunk(header: Uint8Array, chunk: Uint8Array): Uint8Array {
  const v = new DataView(header.buffer, header.byteOffset, header.byteLength);
  const tag = (at: number) => String.fromCharCode(header[at], header[at + 1], header[at + 2], header[at + 3]);
  let at = 12;
  while (at + 8 <= header.length && tag(at) !== "data") at += 8 + v.getUint32(at + 4, true) + (v.getUint32(at + 4, true) & 1);
  if (at + 8 > header.length || tag(0) !== "RIFF") return header;
  const out = new Uint8Array(header.length + chunk.length);
  out.set(header.subarray(0, at), 0);
  out.set(chunk, at);
  out.set(header.subarray(at), at + chunk.length);
  const o = new DataView(out.buffer);
  o.setUint32(4, o.getUint32(4, true) + chunk.length, true);
  return out;
}
