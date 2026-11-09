// Song files opened from the Finder in the Togeda window (Leo 2026-11-08,
// item 4 "open a song from its folder"; "let dawproject be extra on import
// only"): Togeda Bridge offers them (bridge Bridge::offerFile: double-click,
// Open With, File > Open…, the Dock icon) and the page opens them:
//
// - A .togeda (./songFile.ts) of a song this computer has, or one you can
//   open online, opens that song and offers to bring in the edits the file
//   has that the song doesn't (./songMerge.ts).
// - Any other .togeda (copied from another Mac, from a backup) becomes a new
//   song on this computer with its whole history, its comments and its
//   plug-in settings (../localProjects.ts: online only when shared; the
//   settings go to the server with it through the outbox, as ./fxstates.ts
//   does), and the sounds in Audio Files beside it.
// - A .dawproject becomes a new song on this computer through the
//   DAWproject importer.
//
// A new song is made first and opened; what goes into it waits in ../kept.ts
// under `open:<id>` and runs once the song is open (runPendingOpen).

import { LoroDoc } from "loro-crdt/web";
import { api } from "../account";
import { getKept, putKept } from "../kept";
import { storeFxState } from "./fxstates";
import { addLocalProject, isLocalProject } from "../localProjects";
import type { BridgeClient } from "./bridge/client";
import { readSongFile, type SongParts } from "./songFile";

/**
 * `import`: a DAWproject through the importer; `togeda`: the song is in
 * place, its sounds and plug-in settings follow; `merge`: a song this
 * computer has, the file's edits offered once it's open.
 */
type Pending = { token: string; kind: "togeda" | "import" | "merge"; name: string; audio: string[]; plugins?: string[] };

/** A .togeda as Bridge offered it, for bringing its edits in (./songMerge.ts). */
export type Offer = { token: string; name: string; audio: string[] };

/** A .togeda as a separate new song on this computer, with its history, comments and sounds. */
export async function openAsNewSong(song: SongParts, f: Offer, go: (id: string) => void): Promise<void> {
  const p = addLocalProject(song.name ?? f.name);
  await seed(`daw-${p.id}`, song.song);
  if (song.comments) await seed(`daw-${p.id}-comments`, song.comments);
  await putKept(`open:${p.id}`, { token: f.token, kind: "togeda", name: f.name, audio: f.audio, plugins: [...song.plugins.keys()] } satisfies Pending);
  go(p.id);
}

/** This computer has the song's doc (the window opened it before). */
async function haveHere(id: string): Promise<boolean> {
  if (isLocalProject(id)) return true;
  try {
    return (await indexedDB.databases()).some((d) => d.name === `daw-${id}`);
  } catch { return false; }
}

/** Puts a doc's history into this computer's storage for a new song (what sync/client.ts opens: `daw-<id>`, `daw-<id>-comments`). */
export async function seed(store: string, snapshot: Uint8Array): Promise<void> {
  const doc = new LoroDoc();
  doc.import(snapshot);
  // Its authors' edits go up when it's shared, as other tabs' unsent edits do; none is taken over as this tab's own.
  const authors = [...doc.oplogVersion().toJSON().keys()].map(String);
  const db = await new Promise<IDBDatabase>((ok, err) => {
    const r = indexedDB.open(store, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  const tx = db.transaction("kv", "readwrite");
  const kv = tx.objectStore("kv");
  kv.put(doc.export({ mode: "snapshot" }), "snap");
  kv.put(authors, "peers");
  kv.put(authors, "retired");
  kv.put(authors, "adopted"); // someone else's: never claimed as this person's comments (claimComments.ts)
  await new Promise<void>((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); });
  db.close();
}

/**
 * Opens what Togeda Bridge offers. `go` opens a song in this page; `say`
 * tells the person (a toast).
 */
export async function takeOpens(bridge: BridgeClient, current: string, go: (id: string) => void, say: (text: string) => void,
  merge: (song: SongParts, f: Offer) => Promise<unknown>): Promise<void> {
  const files = await bridge.opens().catch(() => []);
  for (const f of files) {
    try {
      if (f.kind === "dawproject") {
        const p = addLocalProject(f.name);
        await putKept(`open:${p.id}`, { token: f.token, kind: "import", name: f.name, audio: [] } satisfies Pending);
        go(p.id);
        continue;
      }
      const song = await readSongFile(await bridge.openRead(f.token));
      // Its plug-in settings on this computer whichever song it opens (./fxstates.ts reads them from here first).
      for (const [hash, b64] of song.plugins) await putKept(`fx:${hash}`, b64);
      const id = f.project || song.project;
      const offer: Offer = { token: f.token, name: f.name, audio: f.audio.map((a) => a.name) };
      // A song this computer has, or one you can open online: that song, and the file's new edits offered.
      const known = !!id && ((await haveHere(id)) || (navigator.onLine && (await api(`/v1/projects/${id}`).then(() => true, () => false))));
      if (id && known) {
        if (id === current) { await merge(song, offer); continue; }
        await putKept(`open:${id}`, { ...offer, kind: "merge" } satisfies Pending);
        go(id);
        continue;
      }
      // From another computer: a new song here with its history, comments and sounds.
      await openAsNewSong(song, offer, go);
    } catch (e) {
      say(`Couldn't open “${f.name}”: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
}

/**
 * What waits for the song just opened: a DAWproject's tracks, or a copied
 * song's sounds from its Audio Files. Runs once.
 */
export async function runPendingOpen(project: string, bridge: BridgeClient, steps: {
  importProject: (file: File) => Promise<void>;
  importAudio: (file: File) => Promise<unknown>;
  merge: (song: SongParts, f: Offer) => Promise<unknown>;
  say: (text: string) => void;
}): Promise<void> {
  const p = await getKept<Pending>(`open:${project}`);
  if (!p) return;
  await putKept(`open:${project}`, null);
  try {
    if (p.kind === "merge") {
      await steps.merge(await readSongFile(await bridge.openRead(p.token)), { token: p.token, name: p.name, audio: p.audio });
      return;
    }
    if (p.kind === "import") {
      await steps.importProject(new File([await bridge.openRead(p.token) as BlobPart], `${p.name}.dawproject`));
      return;
    }
    // Its plug-in settings belong to this song now: kept here, and up to the server when it's shared.
    for (const hash of p.plugins ?? []) {
      const b64 = await getKept<string>(`fx:${hash}`);
      if (b64) await storeFxState(project, b64).catch(() => {});
    }
    let n = 0;
    for (const name of p.audio) {
      try {
        await steps.importAudio(new File([await bridge.openRead(p.token, name) as BlobPart], name));
        n++;
      } catch { /* one unreadable file: the rest still come */ }
    }
    steps.say(`Opened “${p.name}” as a project on this computer${n ? ` with ${n} sound${n === 1 ? "" : "s"} from its folder` : ""}. Share puts it online.`);
  } catch (e) {
    steps.say(`Couldn't finish opening “${p.name}”: ${e instanceof Error ? e.message : String(e)}`);
  }
}

