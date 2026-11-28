// Plug-in settings in the bucket (api fxstates.rs). The project keeps only
// each slot's hash (model.ts FxSlot `sh`), so saving a plug-in's settings
// adds a few bytes to the history instead of the whole blob. The bridge still
// takes base64, so this keeps base64 by hash for the page.

import { getKept, putKept } from "../kept";
import { sendOrKeep } from "../outbox";
import { api } from "../account";

/** What the api takes: settings above this stay inline as before, if they fit. */
export const MAX_FX_STATE_BYTES = 4 << 20;

const known = new Map<string, string>();        // hash -> base64
const loading = new Map<string, Promise<string | null>>();
const stored = new Set<string>();               // "project|hash" uploaded

function toBytes(b64: string): Uint8Array {
  const bin = atob(b64), out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
function toBase64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");

/** Stores base64 settings for the project; resolves to their hash. Throws when it can't (offline, too big). */
export async function storeFxState(project: string, b64: string): Promise<string> {
  const bytes = toBytes(b64);
  if (!bytes.length || bytes.length > MAX_FX_STATE_BYTES) throw new Error("size");
  const hash = hex(await crypto.subtle.digest("SHA-256", bytes as BufferSource));
  // Kept on this computer too, so a song plays with its settings offline and
  // before it's online (../kept.ts); the server's copy goes up through the
  // outbox, which waits for the network and for Share (../outbox.ts). Once per
  // settings: an open plug-in window's settings are read every 3 s.
  if (!known.has(hash)) void putKept(`fx:${hash}`, b64);
  known.set(hash, b64);
  if (!stored.has(`${project}|${hash}`)) {
    await sendOrKeep({ kind: "fx", method: "PUT", path: `/v1/projects/${project}/fx-states/${hash}`, project, bytes, what: "Save plug-in settings" });
    stored.add(`${project}|${hash}`);
  }
  return hash;
}

/** The settings for a hash if this page has them, else undefined (see loadFxState). */
export function fxState(hash: string): string | undefined {
  return known.get(hash);
}

/** Fetches settings by hash (once); null when they can't be had. */
export function loadFxState(project: string, hash: string): Promise<string | null> {
  const have = known.get(hash);
  if (have !== undefined) return Promise.resolve(have);
  let p = loading.get(hash);
  if (!p) {
    p = getKept<string>(`fx:${hash}`)
      .then(async (kept) => kept ?? toBase64(new Uint8Array(await api(`/v1/projects/${project}/fx-states/${hash}`, { project, raw: true }))))
      .then((b64) => {
        known.set(hash, b64);
        void putKept(`fx:${hash}`, b64);
        return b64;
      })
      .catch((e) => {
        console.warn(`plug-in settings ${hash.slice(0, 8)}: ${e}`);
        return null;
      })
      .finally(() => loading.delete(hash));
    loading.set(hash, p);
  }
  return p;
}

/** A slot's settings as base64: its stored hash, else its inline blob (older projects). */
export async function slotState(project: string, s: { state: string | null; stateHash: string | null }): Promise<string | null> {
  if (s.stateHash) return (await loadFxState(project, s.stateHash)) ?? s.state;
  return s.state;
}

