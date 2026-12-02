// Bytes as text: base64 from the api's JSON and plug-in states, hex for hashes (no imports, so any page can take it).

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
