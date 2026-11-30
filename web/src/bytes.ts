// Bytes as text: base64 for the api's JSON, Bridge messages and song files, hex for hashes. One copy for the page,
// its workers and the headless CLI (no imports, so any of them can take it).

/** Bytes as base64, 32 KB at a time: String.fromCharCode takes only so many arguments. */
export function toBase64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

/** Base64 to bytes (atob's: whitespace skipped, anything else not base64 throws). */
export function fromBase64(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** Bytes as lower-case hex, two digits each ("0a1f…"): SHA-256 digests, version vectors, AUIDs. */
export function hex(b: ArrayBuffer | ArrayLike<number>): string {
  // An ArrayBuffer by its shape, not instanceof: a digest from another realm (a worker, Node's webcrypto) is one too.
  const bytes = "byteLength" in b && !ArrayBuffer.isView(b) ? new Uint8Array(b as ArrayBuffer) : b as ArrayLike<number>;
  return Array.from(bytes, (x) => x.toString(16).padStart(2, "0")).join("");
}
