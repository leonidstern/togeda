// Songs in a folder, like a Pro Tools session (Togeda for Mac, rec 3 of the
// offline-first plan, Leo 2026-11-08): in the Togeda window, the open song is
// copied to ~/Music/Togeda/<Song name>/ by Togeda Bridge
// (native/services/SongFolders.h): <Song name>.togeda (./songFile.ts: the
// song with its whole history, its comments and every plug-in setting it
// uses) a few seconds after edits settle and when the window closes, and
// every sound it uses that this Mac holds into Audio Files, once per file.
// Double-clicking it opens the song (./openFile.ts).
//
// A copy only: browser storage stays the working copy and every edit still
// goes to the server (the backup). Browser tabs never do this (inApp).

import type { LoroDoc } from "loro-crdt/web";
import { inApp, onAppClose, tabs } from "../app";
import type { BridgeClient } from "./bridge/client";
import type { Media } from "./media";
import type { Model } from "./model";
import { loadFxState } from "./fxstates";
import { songFileBlob } from "./songFile";
import { isLocalProject, localProjects, setLocalProject } from "../localProjects";
import { localVersionsNow } from "./localVersions";
import { songAudioFrom, songAudioLanded } from "./songAudio";
import { fromBase64 } from "../bytes";

/** The song open now; null while there's none to copy (a version, a review, no name yet). */
/** The Main a project here is an alternative of: the app keeps it in that folder's Alternatives/. */
const altOfHere = (project: string): string | undefined => localProjects().find((p) => p.id === project)?.altOf;

export type OpenSong = { project: string; name: string; doc: LoroDoc; comments: LoroDoc | null; model: Model; media: Media } | null;

const PIECE = 4 << 20;       // bytes per message (bridge kSongChunk)
const POLL_MS = 2000;
const SETTLE_MS = 4000;      // no edits for this long: write the song
const MOST_MS = 60_000;      // edits that never stop: write at least this often
const AUDIO_EVERY_MS = 30_000;
const CHECK_MS = 500;        // a look for edits from outside (agents): its own timer, so they show in under a second

let current: SongFolder | null = null;
let opened: (project: string) => void = () => {};

/** Called each time a project's folder opens (the window links a picture an agent put there). */
export function onSongFolderOpen(f: (project: string) => void): void { opened = f; }

/**
 * Edits from outside the window (headless agents, Leo 2026-11-28, "do 1"):
 * the song file changed since the app wrote it (`changed`), or another
 * writer put sounds in Audio Files (`audio`, their names). `token` reads the
 * file and those sounds as an opened file does. The page brings the edits in (main.tsx, ./songMerge.ts takeOutside).
 * True when the open song now holds everything the file holds; false when it doesn't (the file couldn't be read,
 * was another project's, or its edits weren't taken), and then the window never writes over the file
 * (Leo 2026-11-28, "do recs" 0: an agent's file once lost the whole song to a window that never had its history).
 */
export type OutsideEdits = (project: string, token: string, changed: boolean, audio: string[]) => Promise<boolean>;

/** Starts copying the open song to its folder; only in the Togeda window. */
export function startSongFolder(bridge: BridgeClient, now: () => OpenSong, outside?: OutsideEdits): void {
  if (!inApp || current) return;
  current = new SongFolder(bridge, now, outside);
}

/**
 * An agent's question for the window (agent comms, Leo 2026-11-29, "do recs and 5"): the window's answer as
 * text (JSON), or it throws. Set by main.tsx (selection, show).
 */
let asked: ((project: string, body: Record<string, unknown>) => Promise<string>) | null = null;
export function onAgentAsk(f: (project: string, body: Record<string, unknown>) => Promise<string>): void { asked = f; }

songAudioFrom((project, hash) => !!current && current.openFor === project && current.holds(hash));

/** The open project's folder changed (songRelink): it is opened again on the next look. */
export function refreshSongFolder(): void {
  if (current) current.openFor = null;
}

/** Writes the open song to its folder now, if it changed (Ask Agent: the agent reads the file). */
export function flushSongFolder(): Promise<void> {
  return current?.flush() ?? Promise.resolve();
}

/**
 * Opens the open project's folder now, instead of on the next 2 s look (Make Playable Copy… and Video from Link
 * write into its Picture/ as a new project's first step). True once the app has the folder.
 */
export function openSongFolderNow(): Promise<boolean> {
  return current?.openNow() ?? Promise.resolve(false);
}

/** The project menu's Show in Finder: only in the Togeda window, once its folder is open. */
export function songFolderShown(project: string): boolean {
  return !!current && current.openFor === project;
}
export function showSongInFinder(project: string): void {
  current?.reveal(project);
}
/**
 * Renames a song's folder now (Put Online's clean copy: the song stays here
 * as "<Name> (before sharing)" and the copy takes the name and a new folder).
 */
export function renameSongFolder(project: string, name: string): Promise<void> {
  return current?.rename(project, name) ?? Promise.resolve();
}

/**
 * Stop Sharing (cloud upload pick 7): the project made on this Mac from the
 * shared one takes its folder, with its Audio Files, and this page stops
 * writing the shared one's (it opens the new project next).
 */
export function moveSongFolder(from: string, to: string, resume = false): Promise<boolean> {
  return current?.move(from, to, resume) ?? Promise.resolve(true);
}

/**
 * Lock to This Mac (cloud upload pick 8): the project never goes online and
 * the app uploads nothing of it. Kept in the page's list and in the app;
 * Unlock is said to both.
 */
export async function lockProject(project: string, on: boolean): Promise<void> {
  setLocalProject(project, { locked: on });
  const b = current?.bridgeNow();
  if (b?.state === "ready") await b.songLock(project, on).catch(() => {}); // no folder yet: the page's lock reaches the app when it opens
}

/** Base64 of a part of a blob, without building a string a byte at a time. */
function base64(part: Blob): Promise<string> {
  return new Promise((ok, fail) => {
    const r = new FileReader();
    r.onload = () => { const s = String(r.result); ok(s.slice(s.indexOf(",") + 1)); };
    r.onerror = () => fail(r.error ?? new Error("Couldn't read the file."));
    r.readAsDataURL(part);
  });
}

/** Exported for web/scripts/song-file-test.mjs (a bridge stand-in); the page uses startSongFolder. */
export class SongFolder {
  /** The project whose folder is open (Bridge answered songOpen). */
  openFor: string | null = null;
  private openName = "";
  private have = new Set<string>();
  holds(hash: string): boolean { return this.have.has(hash); }
  private seen = "";         // the song's frontiers at the last look
  private written = "";      // ... when it was last written
  private changedAt = 0;
  private unsavedSince = 0;
  private audioAt = 0;
  private busy: Promise<void> = Promise.resolve();
  private working = false;
  private warned = false;

  /** The project whose file holds history the open song doesn't: not written over until a later look brings it in. */
  private held: string | null = null;
  private checkOff = false; // an app without songCheck: it never answers, so only a few misses in a row say so
  private checkMisses = 0;
  constructor(private bridge: BridgeClient, private now: () => OpenSong, private outside?: OutsideEdits) {
    setInterval(() => this.tick(), POLL_MS);
    // The file another writer changed comes in before anything is written over it (the app also refuses that write).
    // A tab behind looks every 2 s (its agents' asks still come at once through onInboxWaiting).
    let looks = 0;
    if (outside) setInterval(() => { if (tabs.front() || ++looks % 4 === 0) this.look(); }, CHECK_MS);
    // An agent's ask: looked at the moment it lands (headless speed rec 1), the 0.5 s look stays as a fallback.
    bridge.onInboxWaiting = (project) => { if (project === this.openFor) this.look(); };
    onAppClose(() => this.flush());
  }

  /** A name given here wins over the page's until the song changes (the page's list catches up later). */
  private renamed: { project: string; name: string } | null = null;
  rename(project: string, name: string): Promise<void> {
    this.renamed = { project, name };
    return this.run(async () => {
      await this.bridge.songOpen(project, name, altOfHere(project));
      if (this.openFor === project) this.openName = name;
    });
  }

  async openNow(): Promise<boolean> {
    // A new project's window may still be connecting to the app.
    for (let i = 0; i < 50 && this.bridge.state !== "ready"; i++) await new Promise((r) => setTimeout(r, 100));
    for (let i = 0; i < 2; i++) { this.tick(); await this.busy; }
    const now = this.now();
    return !!now && this.openFor === now.project;
  }

  reveal(project: string) {
    if (this.openFor === project) this.bridge.songReveal(project);
  }

  bridgeNow(): BridgeClient { return this.bridge; }

  private stopped = false;
  /** Whether the app took the folder over. `resume`: this undoes an earlier move, and the folder keeps syncing the project it is back with. */
  move(from: string, to: string, resume = false): Promise<boolean> {
    let moved = false;
    // No app to ask: this Mac holds no folder for the project, so there is nothing to hand over (Leo 2026-11-28, "do recs").
    if (this.bridge.state !== "ready") return Promise.resolve(true);
    return this.run(async () => {
      const s = this.now();
      if (s && s.project === from && this.openFor === from) await this.writeSong(s).catch(() => {});
      this.stopped = true;
      this.openFor = null;
      await this.bridge.songMove(from, to);
      moved = true;
    }).then(() => { if (!moved || resume) this.stopped = false; return moved; });
  }

  /** Writes the song now if it changed since the last write (the window is closing). */
  flush(): Promise<void> {
    return this.run(async () => {
      const s = this.now();
      if (s && this.openFor === s.project) await this.writeSong(s);
    });
  }

  private run(f: () => Promise<void>): Promise<void> {
    this.busy = this.busy.then(async () => {
      this.working = true;
      try { await f(); } catch (e) {
        if (!this.warned) console.warn("song folder:", e);
        this.warned = true;
        this.openFor = null; // open again on the next look (Bridge restarted, folder gone)
      } finally { this.working = false; }
    });
    return this.busy;
  }

  private tick() {
    if (this.working || this.stopped) return;
    const now = this.now();
    if (!now || this.bridge.state !== "ready") { if (this.bridge.state !== "ready") { this.openFor = null; this.checkOff = false; this.checkMisses = 0; } return; } // a new connection asks again
    const s = this.renamed?.project === now.project ? { ...now, name: this.renamed.name } : now;
    const t = Date.now();
    if (this.openFor !== s.project || this.openName !== s.name) {
      void this.run(async () => {
        const r = await this.bridge.songOpen(s.project, s.name, altOfHere(s.project));
        if (this.openFor !== s.project) { this.seen = this.written = ""; this.audioAt = 0; this.held = null; }
        this.openFor = s.project;
        this.openName = s.name;
        this.have = new Set(r.have);
        songAudioLanded();
        this.warned = false;
        // The app keeps Lock to This Mac too, and a lock on either side holds (storage cleared, the app unreachable when it was set).
        const p = localProjects().find((x) => x.id === s.project);
        // Its folder's name, for Projects (copies with one name told apart, Leo 2026-11-28).
        const folderName = r.folder.split(/[\\/]/).filter(Boolean).pop();
        if (p && folderName && p.folder !== folderName) setLocalProject(s.project, { folder: folderName });
        if (p && r.locked === true && !p.locked) setLocalProject(s.project, { locked: true });
        if (p?.locked && r.locked === false) await this.bridge.songLock(s.project, true).catch(() => {});
        // An alternative the app found by its note (an agent's `togeda alt`, a fold) is listed under its Main here too.
        if (p && r.altOf && p.altOf !== r.altOf) setLocalProject(s.project, { altOf: r.altOf });
        opened(s.project);
      });
      return;
    }
    const key = this.key(s);
    if (key !== this.seen) {
      this.seen = key;
      this.changedAt = t;
      if (!this.unsavedSince) this.unsavedSince = t;
    }
    if (key !== this.written && (t - this.changedAt >= SETTLE_MS || t - this.unsavedSince >= MOST_MS)) {
      void this.run(() => this.writeSong(s));
      return;
    }
    if (t - this.audioAt >= AUDIO_EVERY_MS) {
      this.audioAt = t;
      void this.run(() => this.writeAudio(s));
    }
  }

  /** What the app's heartbeat says about unsaved edits (rec 2): told when it changes. */
  private saidDirty: boolean | null = null;
  private dirtyDoc: unknown = null;
  private sayDirty() {
    const s = this.now();
    if (!s || s.project !== this.openFor || this.bridge.state !== "ready") return;
    // A local edit says so at once, not at the next look: an agent reading right after it still gets it.
    if (this.dirtyDoc !== s.doc) {
      this.dirtyDoc = s.doc;
      (s.doc as unknown as { subscribeLocalUpdates?: (f: () => void) => unknown }).subscribeLocalUpdates?.(() => { if (this.saidDirty !== true && this.dirtyDoc === s.doc) { this.saidDirty = true; this.bridge.songDirty(s.project, true); } });
    }
    // An open plug-in window counts as unsaved: its settings are read only when an agent asks.
    const dirty = this.key(s) !== this.written || this.bridge.editors.size > 0;
    if (dirty !== this.saidDirty) { this.saidDirty = dirty; this.bridge.songDirty(s.project, dirty); }
  }

  private look() {
    this.sayDirty();
    if (this.working || this.stopped || this.checkOff || !this.openFor || this.bridge.state !== "ready") return;
    const now = this.now();
    if (now?.project !== this.openFor) return;
    void this.run(() => this.check(now.project));
  }

  private async check(project: string) {
    const r = await this.bridge.songCheck(project).catch(() => null);
    if (!r) { if (++this.checkMisses >= 3) this.checkOff = true; return; } // an older app never answers; a busy or reconnecting one does the next time
    this.checkMisses = 0;
    if (this.openFor !== project) return;
    if ((r.changed || r.audio.length) && r.token) {
      const took = await this.outside!(project, r.token, r.changed, r.audio).catch((e) => { console.warn("song folder: outside edits", e); return false; });
      // (A file whose history the song doesn't hold now isn't written over: live agent edits, "do recs" 0.)
      if (r.changed) this.held = took ? null : project;
      if (r.audio.length) for (const h of (await this.bridge.songOpen(project, this.openName, altOfHere(project)).catch(() => null))?.have ?? []) this.have.add(h);
    }
    // Agents while the window has the project open (Leo 2026-11-28, "do recs" 2 and 3): "flush" asks for the song
    // as it is now, unsaved edits and plug-in settings included; "edit" is an agent's edits, brought in here (the
    // window stays the song file's one writer), then written. Each is answered so the agent goes on.
    let write = false;
    for (const it of r.inbox) {
      let error: string | undefined;
      try {
        if (it.kind === "ask") {
          if (!asked) throw new Error("this window can't answer that yet");
          const answer = await asked(project, JSON.parse(it.body ?? "{}"));
          await this.bridge.songInboxDone(project, it.id, undefined, answer).catch(() => {});
          continue;
        } else if (it.kind === "edit") {
          // An agent's edits: answered once they're in (rec 3), the file is written right after, below.
          if (!it.token) throw new Error("no token");
          if (!(await this.outside!(project, it.token, true, []))) throw new Error("the window didn't take it (another project's file, or one it can't read)");
          write = true;
          this.sayDirty(); // not in the file yet: an agent's next read asks for the save
        } else {
          // A read: what's in a plug-in's open window counts too, and the file must be written before answering.
          await this.bridge.readOpenEditors().catch(() => {});
          const s = this.now();
          if (s && s.project === project) await this.writeSong(s);
        }
      } catch (e) { error = (e as Error).message || "the window couldn't take it"; }
      await this.bridge.songInboxDone(project, it.id, error).catch(() => {});
    }
    if (write) { const s = this.now(); if (s && s.project === project) await this.writeSong(s); }
    this.sayDirty();
  }

  /** The song's frontiers and its comments': what the song file holds. */
  private key(s: NonNullable<OpenSong>) {
    return JSON.stringify([s.doc.frontiers(), s.comments?.frontiers() ?? null, localVersionsNow(s.project).map((v) => `${v.id}${v.ed ?? ""}`).join()]);
  }

  private async writeSong(s: NonNullable<OpenSong>) {
    const key = this.key(s);
    if (key === this.written || this.held === s.project) return;
    // Every plug-in setting the song uses goes in too, so the file opens complete anywhere (./songFile.ts).
    const all = s.model.tracks().map((t) => t.id);
    const hashes = new Set(s.model.trackCopyNeeds(all).states);
    for (const f of s.model.masterTrack()?.fx ?? []) if (f.stateHash) hashes.add(f.stateHash);
    // The snapshots are taken together with the list of settings, before the first wait: a change meanwhile
    // can't leave a file whose snapshot names a setting the file doesn't hold (the next write has it).
    const song = s.doc.export({ mode: "snapshot" }), comments = s.comments ? s.comments.export({ mode: "snapshot" }) : null;
    // A project on this computer keeps its versions in the file too (rec 2); an online one's are the server's.
    const versions = isLocalProject(s.project) ? localVersionsNow(s.project) : [];
    try {
      if (this.bridge.can?.has("songAssemble")) {
        // The app writes the file (rec 21): only the settings its song file doesn't hold yet are read and sent.
        const need = new Set(await this.bridge.songParts(s.project, [...hashes]));
        const kept: string[] = [];
        for (const h of hashes) {
          if (!need.has(h)) { kept.push(h); continue; }
          const b64 = await loadFxState(s.project, h);
          if (!b64) continue; // not on this computer: left out, as before
          await this.put(s.project, "part", new Blob([fromBase64(b64) as BlobPart]), undefined, `plugins/${h}`);
          kept.push(h);
        }
        await this.put(s.project, "part", new Blob([song as BlobPart]), undefined, "song.loro");
        if (comments) await this.put(s.project, "part", new Blob([comments as BlobPart]), undefined, "comments.loro");
        // An app that knows alternatives takes versions.json as a part too (older ones refuse it).
        if (versions.length && this.bridge.can?.has("songAlts"))
          await this.put(s.project, "part", new Blob([JSON.stringify({ versions })]), undefined, "versions.json");
        // The doc's peers and acks go with it, so the app's working copy is whole (docs/dev/doc-store.md).
        let kv: { kv: string; commentsKv?: string } | undefined;
        if (this.bridge.can?.has("docHandover")) {
          const { readStoredKv } = await import("../sync/client");
          kv = { kv: await readStoredKv(s.project), ...(comments ? { commentsKv: await readStoredKv(s.project, true) } : {}) };
        }
        await this.bridge.songAssemble(s.project, s.name, !!comments, kept, kv);
      } else {
        const plugins = new Map<string, string>();
        for (const h of hashes) {
          const b64 = await loadFxState(s.project, h);
          if (b64) plugins.set(h, b64);
        }
        await this.put(s.project, "song", songFileBlob({ project: s.project, name: s.name, song, comments, plugins, versions }));
      }
    } catch (e) {
      // Changed outside meanwhile: bring that in on the next look, then write.
      if ((e as { code?: string }).code === "song-changed") return; // the next look brings it in, then the next tick writes
      throw e;
    }
    this.written = key;
    this.unsavedSince = 0;
    this.sayDirty();
  }

  /** Every sound the song uses that this Mac holds and the folder doesn't have yet. */
  private async writeAudio(s: NonNullable<OpenSong>) {
    const all = s.model.trackCopyNeeds(s.model.tracks().map((t) => t.id)).blobs.filter((h) => /^[0-9a-f]{64}$/.test(h));
    for (const hash of all) {
      if (this.have.has(hash) || this.openFor !== s.project) continue;
      const file = await s.media.original(hash).catch(() => null);
      if (!file) continue; // not on this Mac yet: the next look tries again
      // Taken from the disk (a Finder drop, File › Import, Places): the app copies it from there (rec 17).
      if (!(await this.bridge.songAdopt(s.project, hash, file.name, file.blob.size)))
        await this.put(s.project, "audio", file.blob, hash, file.name);
      this.have.add(hash);
      songAudioLanded();
    }
  }

  private async put(project: string, kind: "song" | "audio" | "part", blob: Blob, hash?: string, name?: string) {
    const size = blob.size;
    for (let offset = 0; offset === 0 || offset < size; offset += PIECE) {
      const data = await base64(blob.slice(offset, offset + PIECE));
      const r = await this.bridge.songWrite({ project, kind, hash, name, offset, size, data });
      if (r.skipped || r.done) return;
    }
  }
}

/**
 * Empty Trash on an alternative (rec 1): its folder in the Main's Alternatives/ goes to the Trash too. A project with
 * a folder of its own keeps it, as before. Nothing without the app.
 */
export async function forgetSongFolder(project: string): Promise<void> {
  const b = current?.bridgeNow();
  if (b?.state === "ready") await b.songForget(project).catch(() => {});
}

/** The app here, ready: Combine into One Project (rec 5) and the folder's alternatives need it. */
export function songFolderBridge(): BridgeClient | null {
  const b = current?.bridgeNow();
  return b?.state === "ready" ? b : null;
}
