// Stop Sharing (Leo 2026-11-09, cloud upload pick 7): the owner takes a
// shared project back to this Mac at any time. First every file of it comes
// down (originals, voice notes, plug-in settings), then a project that's only
// on this Mac is made from it with its whole history, comments and named
// versions (a new id: the online one can't turn local), it takes the
// project's folder, and only then does the server close the online one
// (services/api/src/projects.rs stop_sharing): nobody else keeps access, review
// links stop, and the online copy goes to Trash, or is deleted at the next
// cleanup. Copies collaborators already have on their computers stay theirs.
//
// Nothing is lost when a step fails: until the server says yes the shared
// project is as it was, and the new one is dropped again.

import { LoroDoc } from "loro-crdt/web";
import { api } from "../account";
import { putKept } from "../kept";
import { addLocalProject, forgetLocalProject } from "../localProjects";
import { queueUploadFor } from "../media";
import { sendOrKeep } from "../outbox";
import { versionsReply } from "../replies";
import { storeFxState } from "./fxstates";
import { seed } from "./openFile";
import { playedAudio, usedSettings, voiceNotes } from "./shareCopy";

const HASH = /^[0-9a-f]{64}$/;

export type StopSharingDeps = {
  project: string;
  name: string;
  song: LoroDoc;
  comments: LoroDoc | null;
  /** The file's original kept in this browser, downloaded first if it isn't here; false if it can't be had. */
  keep(hash: string, name: string): Promise<boolean>;
  size(hash: string): Promise<number | null>;
  /** A voice note's bytes. */
  voice(hash: string): Promise<Blob | null>;
  /** Plug-in settings (base64) by hash. */
  setting(hash: string): Promise<string | null>;
  /** The new project takes the shared one's folder (./songFolder.ts). */
  moveFolder(from: string, to: string): Promise<void>;
  /** What it's doing, for the sheet. */
  progress(text: string): void;
  /** Some files couldn't come down: go on without them? */
  ask(missing: string[]): Promise<boolean>;
  /** The online copy is deleted at the next cleanup instead of waiting in Trash. */
  deleteNow: boolean;
};

/** Every audio file the project has: Project Audio and what clips play (Clip FX steps too). */
export function projectAudio(song: LoroDoc): Map<string, string> {
  const out = new Map<string, string>();
  const files = song.getMap("files");
  for (const h of files.keys()) {
    const f = files.get(h) as { name?: unknown; deleted?: unknown } | undefined;
    if (HASH.test(h) && !f?.deleted) out.set(h, typeof f?.name === "string" ? f.name : "");
  }
  for (const h of playedAudio(song)) if (!out.has(h)) out.set(h, "");
  return out;
}

const hex = (b: Uint8Array) => [...b].map((x) => x.toString(16).padStart(2, "0")).join("");

/** Resolves to the new project's id, or null when the person stopped (missing files). Throws with the reason. */
export async function stopSharing(d: StopSharingDeps): Promise<string | null> {
  const audio = projectAudio(d.song);
  const missing: string[] = [];
  const lost = new Set<string>();
  let n = 0;
  for (const [hash, name] of audio) {
    d.progress(`Copying audio to this Mac: ${++n} of ${audio.size}…`);
    if (!(await d.keep(hash, name).catch(() => false))) { lost.add(hash); missing.push(name || "an untitled audio file"); }
  }
  const voices = new Map<string, Blob>();
  for (const hash of voiceNotes(d.comments)) {
    const b = await d.voice(hash).catch(() => null);
    if (b) voices.set(hash, b);
    else missing.push("a voice note");
  }
  const settings = new Map<string, string>();
  for (const hash of usedSettings(d.song)) {
    const b64 = await d.setting(hash).catch(() => null);
    if (b64) settings.set(hash, b64);
    else missing.push("plug-in settings");
  }
  if (missing.length && !(await d.ask([...new Set(missing)]))) return null;

  // Named versions come along as versions saved here (each as the project was then).
  d.progress("Copying the project's versions…");
  const versions: { name: string; at: number; vv: string }[] = [];
  const list = (await api(`/v1/projects/${d.project}/versions`, { project: d.project, schema: versionsReply })).versions;
  for (const v of list.filter((x) => x.kind === "named" && x.name)) {
    try {
      const doc = new LoroDoc();
      doc.import(new Uint8Array(await api(`/v1/projects/${d.project}/versions/${v.id}/snapshot`, { project: d.project, raw: true })));
      versions.push({ name: v.name!, at: v.at, vv: hex(doc.oplogVersion().encode()) });
    } catch { /* one that can't be read: the history still has it */ }
  }

  d.progress("Making the project on this Mac…");
  const id = crypto.randomUUID();
  addLocalProject(d.name, id);
  try {
    await seed(`daw-${id}`, d.song.export({ mode: "snapshot" }));
    if (d.comments) await seed(`daw-${id}-comments`, d.comments.export({ mode: "snapshot" }));
    // If it's shared again, everything goes up from here, as for any project made here.
    for (const hash of audio.keys()) {
      if (lost.has(hash)) continue;
      await queueUploadFor(id, hash, (await d.size(hash)) ?? 0, audio.get(hash) || undefined);
    }
    for (const [hash, blob] of voices) {
      await putKept(`voice:${hash}`, blob);
      await queueUploadFor(id, hash, blob.size, undefined, "voice");
    }
    for (const b64 of settings.values()) await storeFxState(id, b64).catch(() => {});
    for (const v of versions.sort((a, b) => a.at - b.at)) {
      await sendOrKeep({ kind: "version", method: "POST", path: `/v1/projects/${id}/versions`, project: id,
        body: { name: v.name, kind: "named", id: crypto.randomUUID(), at: v.at, vv: v.vv }, what: `Save version “${v.name}”` });
    }
    d.progress("Closing the online project…");
    await api(`/v1/projects/${d.project}/stop-sharing`, { method: "POST", body: { delete: d.deleteNow }, project: d.project });
  } catch (e) {
    forgetLocalProject(id);
    throw e;
  }
  await d.moveFolder(d.project, id).catch(() => {});
  return id;
}
