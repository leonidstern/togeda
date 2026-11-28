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
  /** True when the folder is the new project's now; `resume` puts it back with the project it came from. */
  moveFolder(from: string, to: string, resume?: boolean): Promise<boolean>;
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
  const missing: string[] = [];
  const lost = new Set<string>();
  const have = new Set<string>(), voices = new Map<string, Blob>(), settings = new Map<string, string>();
  const tried = { voice: new Set<string>(), setting: new Set<string>() };
  let n = 0;
  /** Brings down whatever the project uses now that isn't here yet; false when it was all here already. */
  const gather = async (): Promise<boolean> => {
    let more = false;
    const audio = projectAudio(d.song);
    for (const [hash, name] of audio) {
      if (have.has(hash)) continue;
      more = true;
      have.add(hash);
      d.progress(`Copying audio to this Mac: ${++n}…`);
      if (!(await d.keep(hash, name).catch(() => false))) { lost.add(hash); missing.push(name || "an untitled audio file"); }
    }
    for (const hash of voiceNotes(d.comments)) {
      if (tried.voice.has(hash)) continue;
      more = true;
      tried.voice.add(hash);
      const b = await d.voice(hash).catch(() => null);
      if (b) voices.set(hash, b); else missing.push("a voice note");
    }
    for (const hash of usedSettings(d.song)) {
      if (tried.setting.has(hash)) continue;
      more = true;
      tried.setting.add(hash);
      const b64 = await d.setting(hash).catch(() => null);
      if (b64) settings.set(hash, b64); else missing.push("plug-in settings");
    }
    return more;
  };
  /** Everything the project uses right now has been gathered (read without waiting, so it is true for one revision). */
  const stable = () => [...projectAudio(d.song).keys()].every((h) => have.has(h))
    && [...voiceNotes(d.comments)].every((h) => tried.voice.has(h)) && [...usedSettings(d.song)].every((h) => tried.setting.has(h));
  const revision = () => `${hex(d.song.oplogVersion().encode())}|${d.comments ? hex(d.comments.oplogVersion().encode()) : ""}`;

  // Named versions come along as versions saved here (each as the project was then). One that can't be read is tried
  // again, and if it still can't, the person decides before anything closes: the history doesn't recreate its name.
  d.progress("Copying the project's versions…");
  const versions: { name: string; at: number; vv: string }[] = [];
  const list = (await api(`/v1/projects/${d.project}/versions`, { project: d.project, schema: versionsReply })).versions;
  for (const v of list.filter((x) => x.kind === "named" && x.name)) {
    let got = false;
    for (let attempt = 0; attempt < 3 && !got; attempt++) {
      try {
        const doc = new LoroDoc();
        doc.import(new Uint8Array(await api(`/v1/projects/${d.project}/versions/${v.id}/snapshot`, { project: d.project, raw: true })));
        versions.push({ name: v.name!, at: v.at, vv: hex(doc.oplogVersion().encode()) });
        got = true;
      } catch { /* tried again */ }
    }
    if (!got) missing.push(`the version “${v.name}”`);
  }

  // Files first, again and again until the project uses nothing that wasn't looked at: a collaborator may add a clip meanwhile.
  const asked = new Set<string>();
  for (let round = 0; round < 10; round++) {
    await gather();
    const fresh = [...new Set(missing)].filter((m) => !asked.has(m));
    if (fresh.length) {
      if (!(await d.ask(fresh))) return null;
      for (const m of fresh) asked.add(m);
      continue;
    }
    if (stable()) break;
  }

  d.progress("Making the project on this Mac…");
  const id = crypto.randomUUID();
  addLocalProject(d.name, id);
  try {
    // The snapshots and the check that every file of that revision was looked at are one step: nothing waits between them.
    if (!stable()) throw new Error("The project kept changing while it was copied. Try again in a moment.");
    const at = revision(), song = d.song.export({ mode: "snapshot" }), comments = d.comments ? d.comments.export({ mode: "snapshot" }) : null;
    await seed(`daw-${id}`, song);
    if (comments) await seed(`daw-${id}-comments`, comments);
    // If it's shared again, everything goes up from here, as for any project made here.
    for (const hash of have) {
      if (lost.has(hash)) continue;
      await queueUploadFor(id, hash, (await d.size(hash)) ?? 0, projectAudio(d.song).get(hash) || undefined);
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
    // An edit that came in while this ran isn't in the copy yet: bring its files down and copy the project again, up
    // to 3 times, before giving up with the online project still open (Leo 2026-11-28, "do recs": retry, then ask).
    let seen = at;
    const sentVoices = new Set(voices.keys());
    for (let again = 0; revision() !== seen; again++) {
      if (again === 3) throw new Error("Someone kept editing the project while it was copied. Nothing was closed; try again.");
      d.progress("Copying the latest edits…");
      const before = new Set(have);
      await gather();
      const fresh = [...new Set(missing)].filter((m) => !asked.has(m));
      if (fresh.length) {
        if (!(await d.ask(fresh))) { forgetLocalProject(id); return null; }
        for (const m of fresh) asked.add(m);
      }
      if (!stable()) continue;
      seen = revision();
      await seed(`daw-${id}`, d.song.export({ mode: "snapshot" }));
      if (d.comments) await seed(`daw-${id}-comments`, d.comments.export({ mode: "snapshot" }));
      for (const hash of have) {
        if (before.has(hash) || lost.has(hash)) continue;
        await queueUploadFor(id, hash, (await d.size(hash)) ?? 0, projectAudio(d.song).get(hash) || undefined);
      }
      for (const [hash, blob] of voices) {
        if (sentVoices.has(hash)) continue;
        sentVoices.add(hash);
        await putKept(`voice:${hash}`, blob);
        await queueUploadFor(id, hash, blob.size, undefined, "voice");
      }
      for (const b64 of settings.values()) await storeFxState(id, b64).catch(() => {});
    }
    // The folder goes to the new project before the online one closes: a refused move stops here, with nothing closed.
    d.progress("Moving the project's folder…");
    if (!(await d.moveFolder(d.project, id).catch(() => false))) throw new Error("Togeda couldn't hand the project's folder over, so the shared project stays as it was.");
    try {
      d.progress("Closing the online project…");
      await api(`/v1/projects/${d.project}/stop-sharing`, { method: "POST", body: { delete: d.deleteNow }, project: d.project });
    } catch (e) {
      await d.moveFolder(id, d.project, true).catch(() => false); // the folder goes back to the project that is still shared
      throw e;
    }
  } catch (e) {
    forgetLocalProject(id);
    throw e;
  }
  return id;
}
