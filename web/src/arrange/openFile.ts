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

import { refreshSongFolder } from "./songFolder";
import { LoroDoc } from "loro-crdt/web";
import { api } from "../account";
import { getKept, putKept } from "../kept";
import { keepLocalVersions } from "./localVersions";
import { storeFxState } from "./fxstates";
import { addLocalProject, isLocalProject, localProjects, trashLocalProject } from "../localProjects";
import type { BridgeClient } from "./bridge/client";
import { readSongFile, type SongParts } from "./songFile";

/**
 * `import`: a DAWproject through the importer; `togeda`: the song is in
 * place, its sounds and plug-in settings follow; `merge`: a song this
 * computer has, the file's edits offered once it's open.
 */
type Pending = { token: string; kind: "togeda" | "import" | "merge"; name: string; audio: string[]; plugins?: string[]; tries?: number };
/** How often a failed opening is picked up again when the song is opened, so a file that can never be read doesn't wait forever. */
const MAX_TRIES = 3;

/** A .togeda as Bridge offered it, for bringing its edits in (./songMerge.ts). */
export type Offer = { token: string; name: string; audio: string[] };

/** A .togeda as a separate new song on this computer, with its history, comments and sounds. */
export async function openAsNewSong(song: SongParts, f: Offer, go: (id: string) => void, same?: string): Promise<void> {
  // Its history goes in first, and only then is it a project here (Leo 2026-11-28, "do recs" 0): a project listed
  // with nothing in storage opened as a new empty one named after the file, and its folder copy then replaced the
  // file. If the history can't go in, opening fails and says why (takeOpens); nothing is listed.
  // `same`: the app keeps this folder for that project already (cleared storage, another account on this Mac), so it
  // stays that project instead of becoming "<name> 2" beside it (rec 6, Leo 2026-11-30).
  const id = same ?? crypto.randomUUID();
  await seed(`daw-${id}`, song.song);
  if (song.versions?.length) await keepLocalVersions(id, song.versions);
  if (song.comments) await seed(`daw-${id}-comments`, song.comments);
  const p = addLocalProject(song.name ?? f.name, id, { seeded: true });
  await putKept(`open:${p.id}`, { token: f.token, kind: "togeda", name: f.name, audio: f.audio, plugins: [...song.plugins.keys()] } satisfies Pending);
  go(p.id);
}

/** How long a Finder open asks the server whether it has the file's project (it had no limit: 7.5 s when the server didn't answer). */
export const SERVER_CHECK_MS = 1500;
/** The server has the project and lets you open it; no answer in SERVER_CHECK_MS counts as no (it opens as a new project here). */
const onServer = (id: string) => Promise.race([
  api(`/v1/projects/${id}`).then(() => true, () => false),
  new Promise<boolean>((r) => setTimeout(() => r(false), SERVER_CHECK_MS)),
]);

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
  try {
    const tx = db.transaction("kv", "readwrite");
    const kv = tx.objectStore("kv");
    kv.put(doc.export({ mode: "snapshot" }), "snap");
    kv.put(authors, "peers");
    kv.put(authors, "retired");
    kv.put(authors, "adopted"); // someone else's: never claimed as this person's comments (claimComments.ts)
    // A commit can abort with no request error (the disk is full, the browser stops it): that ends the wait too.
    await new Promise<void>((ok, err) => {
      tx.oncomplete = () => ok();
      tx.onerror = () => err(tx.error);
      tx.onabort = () => err(tx.error ?? new Error("The browser couldn't save the project."));
    });
  } finally {
    db.close();
  }
}

/**
 * Opens what Togeda Bridge offers. `go` opens a song in this page; `say`
 * tells the person (a toast).
 */
export async function takeOpens(bridge: BridgeClient, current: string, go: (id: string) => void, say: (text: string) => void,
  merge: (song: SongParts, f: Offer) => Promise<unknown>, busy: (on: boolean) => void = () => {}): Promise<void> {
  const files = await bridge.opens().catch(() => []);
  if (files.length) busy(true); // the loader, while the file is read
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
      const known = !!id && ((await haveHere(id)) || (navigator.onLine && (await onServer(id))));
      if (id && known) {
        // Opened from a folder no project keeps (an agent's copy of this one's): the project moves to that folder
        // instead of the app writing elsewhere, so what you opened is what you edit (Leo 2026-11-28).
        if (!f.project && song.project === id && await haveHere(id) && await bridge.songRelink(id, f.token, f.name)) refreshSongFolder();
        // Opened again from its file: out of Trash.
        if (localProjects().find((p) => p.id === id)?.trashed) trashLocalProject(id, false);
        if (isLocalProject(id) && song.versions?.length) await keepLocalVersions(id, song.versions); // its versions (rec 2)
        if (id === current) { await merge(song, offer); continue; }
        await putKept(`open:${id}`, { ...offer, kind: "merge" } satisfies Pending);
        go(id);
        continue;
      }
      // From another computer: a new song here with its history, comments and sounds.
      await openAsNewSong(song, offer, go, f.project && (!song.project || song.project === f.project) && !isLocalProject(f.project) ? f.project : undefined);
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
  // The record stays until the opening has worked, so a bridge that drops partway can be picked up again.
  const done = () => putKept(`open:${project}`, null);
  const again = (rest: Pending) => (rest.tries ?? 0) + 1 < MAX_TRIES ? putKept(`open:${project}`, { ...rest, tries: (rest.tries ?? 0) + 1 } satisfies Pending) : done();
  try {
    if (p.kind === "merge") {
      await steps.merge(await readSongFile(await bridge.openRead(p.token)), { token: p.token, name: p.name, audio: p.audio });
      await done();
      return;
    }
    if (p.kind === "import") {
      await steps.importProject(new File([await bridge.openRead(p.token) as BlobPart], `${p.name}.dawproject`));
      await done();
      return;
    }
    // Its plug-in settings belong to this song now: kept here, and up to the server when it's shared.
    for (const hash of p.plugins ?? []) {
      const b64 = await getKept<string>(`fx:${hash}`);
      if (b64) await storeFxState(project, b64).catch(() => {});
    }
    let n = 0;
    const left = [...p.audio]; // the sounds not in yet: a retry brings only these
    for (const name of p.audio) {
      try {
        await steps.importAudio(new File([await bridge.openRead(p.token, name) as BlobPart], name));
        n++;
        left.splice(left.indexOf(name), 1);
        await putKept(`open:${project}`, { ...p, audio: left } satisfies Pending);
      } catch { /* one unreadable file: the rest still come */ }
    }
    if (left.length) await again({ ...p, audio: left }); else await done();
    steps.say(`Opened “${p.name}” as a project on this computer${n ? ` with ${n} sound${n === 1 ? "" : "s"} from its folder` : ""}. Share puts it online.`);
  } catch (e) {
    await again(p).catch(() => {});
    steps.say(`Couldn't finish opening “${p.name}”: ${e instanceof Error ? e.message : String(e)}`);
  }
}
