// The .togeda file in a song's folder (Togeda for Mac; ./songFolder.ts writes
// it, ./openFile.ts opens it). One file with everything of the song but its
// audio (which is in Audio Files beside it), so a copy on another Mac or a
// Time Machine restore opens complete. A ZIP (the writer DAWproject exports
// use, ./zipwrite.ts; stored, not compressed):
//
//   togeda.json        {"format": 1, "project": "<id>", "name": "Night Drive", "at": <ms>}
//   song.loro          the song with its whole history (Loro snapshot)
//   comments.loro      the comments with their history (voice notes are audio
//                      the server keeps: only their references are here)
//   plugins/<sha256>   each plug-in setting the song uses, by its hash
//                      (./fxstates.ts), exactly as the project keeps it
//   versions.json      its named and auto versions, a project on this computer's
//                      (./localVersions.ts; Leo 2026-11-30, rec 2): marks in
//                      song.loro's history
//
// The first .togeda files (2026-11-08, before this) are a bare song
// snapshot: they still open, without comments or plug-in settings.
// (DAWproject is for importing only: Leo 2026-11-08, "let dawproject be
// extra on import only".)

import { Zip } from "./dawproject/zip";
import { fromBase64 } from "./dawproject/write";
import { crc32, zip } from "./zipwrite";
import { cleanVersions, type LocalVersion } from "./localVersions";

const FORMAT = 1;
const HASH = /^[0-9a-f]{64}$/;

export type SongParts = {
  project: string | null;
  name: string | null;
  song: Uint8Array;
  comments: Uint8Array | null;
  /** Plug-in settings (base64) by SHA-256. */
  plugins: Map<string, string>;
  /** Its versions (deleted marks too); none in files from before 2026-11-30. */
  versions?: LocalVersion[];
};

function toBase64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export function songFileBlob(f: { project: string; name: string; song: Uint8Array; comments: Uint8Array | null; plugins: Map<string, string>; versions?: LocalVersion[] }): Blob {
  const entry = (name: string, bytes: Uint8Array) => ({ name, data: new Blob([bytes as BlobPart]), crc: crc32(bytes) });
  const info = new TextEncoder().encode(JSON.stringify({ format: FORMAT, project: f.project, name: f.name, at: Date.now() }));
  const entries = [entry("togeda.json", info), entry("song.loro", f.song)];
  if (f.comments) entries.push(entry("comments.loro", f.comments));
  for (const [hash, b64] of f.plugins) if (HASH.test(hash)) entries.push(entry(`plugins/${hash}`, fromBase64(b64)));
  if (f.versions?.length) entries.push(entry("versions.json", new TextEncoder().encode(JSON.stringify({ versions: f.versions }))));
  return zip(entries);
}

const isZip = (b: Uint8Array) => b.length > 4 && b[0] === 0x50 && b[1] === 0x4b && b[2] === 3 && b[3] === 4;

/** The parts of a .togeda: the ZIP above, or a first-version bare song snapshot. */
export async function readSongFile(bytes: Uint8Array): Promise<SongParts> {
  if (!isZip(bytes)) return { project: null, name: null, song: bytes, comments: null, plugins: new Map() };
  const z = await Zip.open(new Blob([bytes as BlobPart]));
  const get = async (name: string) => {
    const e = z.find(name);
    return e ? new Uint8Array(await (await z.read(e)).arrayBuffer()) : null;
  };
  let info: { format?: unknown; project?: unknown; name?: unknown } = {};
  const head = await get("togeda.json");
  try {
    const parsed: unknown = head ? JSON.parse(new TextDecoder().decode(head)) : null;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) info = parsed as typeof info; // null, a number or a list is no index
  } catch { /* a bad index: the song still opens */ }
  if (typeof info.format === "number" && info.format > FORMAT) throw new Error("This project was saved by a newer Togeda. Update Togeda, then open it again.");
  const song = await get("song.loro");
  if (!song) throw new Error("This .togeda has no project in it.");
  const plugins = new Map<string, string>();
  for (const name of z.entries.keys()) {
    const hash = name.startsWith("plugins/") ? name.slice(8) : "";
    if (!HASH.test(hash)) continue;
    const b = await get(name);
    if (b) plugins.set(hash, toBase64(b));
  }
  return {
    project: typeof info.project === "string" && /^[0-9a-f-]{36}$/i.test(info.project) ? info.project.toLowerCase() : null,
    name: typeof info.name === "string" ? info.name.slice(0, 200) : null,
    song,
    comments: await get("comments.loro"),
    plugins,
    versions: await (async () => {
      const b = await get("versions.json");
      try { return b ? cleanVersions((JSON.parse(new TextDecoder().decode(b)) as { versions?: unknown })?.versions) : []; } catch { return []; }
    })(),
  };
}
