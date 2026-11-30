// Tracks from another song (QoL package 2), one copier for three ways in:
// Bring Back Tracks… from a version of this project (History, the Preview
// banner), Import Tracks… from another project (browser panel, Projects;
// Option+Shift+I) and Save as New Project… (track headers), which makes the
// project and has it import the tracks from this one when it opens (?from=).
// The song is read from the api as Loro bytes into a Model of its own; the
// writing is Model.copyTracksFrom, as one undo step.

import { LoroDoc, LoroMap } from "loro-crdt/web";
import * as z from "zod/mini";
import { api } from "../account";
import { holdsClips, Model } from "./model";
import { loadFxState, storeFxState } from "./fxstates";
import { isLocalProject } from "../localProjects";
import { readStored } from "../sync/client";
import { loadLocalVersions, songAt } from "./localVersions";

/** A song read from the api, read only. */
export function songFrom(bytes: Uint8Array, user: string): Model {
  const doc = new LoroDoc();
  doc.import(bytes);
  return new Model(doc, user);
}
export async function versionSong(project: string, version: string, user: string): Promise<Model> {
  if (isLocalProject(project)) return new Model(await localVersionDoc(project, version), user);
  return songFrom(new Uint8Array(await api(`/v1/projects/${project}/versions/${version}/snapshot`, { project, raw: true })), user);
}
/** A version of a project only on this computer (./localVersions.ts): its stored song forked at the version. */
export async function localVersionDoc(project: string, version: string): Promise<LoroDoc> {
  const v = (await loadLocalVersions(project)).find((x) => x.id === version && !x.deleted);
  const doc = v ? await readStored(project) : null;
  if (!v || !doc) throw new Error("That version isn't on this computer.");
  return songAt(doc, v.vv);
}
/** A project's song as it is now (what its people have sent; one only on this computer as its storage holds it). */
export async function projectSong(project: string, user: string): Promise<Model> {
  if (isLocalProject(project)) {
    const doc = await readStored(project);
    if (!doc) throw new Error("not stored here");
    return new Model(doc, user);
  }
  return songFrom(new Uint8Array(await api(`/v1/projects/${project}/snapshot`, { project, raw: true })), user);
}
/** A project's comments doc as it is now (Save as New Project's Bring Their Comments). */
export async function projectComments(project: string): Promise<LoroDoc> {
  if (isLocalProject(project)) return (await readStored(project, true)) ?? new LoroDoc();
  const doc = new LoroDoc();
  doc.import(new Uint8Array(await api(`/v1/projects/${project}/snapshot?doc=comments`, { project, raw: true })));
  return doc;
}

/** One line of the picker: a track of the other song. */
export type PickRow = {
  id: string; name: string; color: number;
  /** "14 clips · 3 plug-ins" */
  info: string;
  /** Against this song (a version of it): what happened to it since. */
  since?: "deleted" | "changed" | "same";
};

/** The picker sheet (ui/TrackCopy.tsx): Bring Back Tracks or Import Tracks. */
export type PickState = {
  kind: "version" | "project";
  title: string;
  sub: string;
  /** Null while the song loads. */
  rows: PickRow[] | null;
  on: string[];
  /** Import Tracks: where they go. */
  place: "time" | "insert";
  busy: boolean;
  error: string;
  /** Import Tracks from the key: the projects to pick from first. */
  projects?: { id: string; name: string }[] | null;
};
/** Save as New Project's sheet. */
export type SaveState = {
  name: string;
  tracks: string[];
  /** "Vocals, Vox Dbl and Harmony, with Return A they send to." */
  summary: string;
  /** The selection's ticks, when there is one, and its words ("bars 33 to 49"). */
  range: [number, number] | null;
  rangeText: string;
  onlyRange: boolean;
  comments: boolean;
  busy: boolean;
  error: string;
};

/** What a track is, for "changed since": its clips, plug-ins and mix. */
function print(m: Model, id: string): string {
  const t = m.track(id);
  if (!t) return "";
  const clips = m.clips().filter((c) => c.span.t === id)
    .map((c) => [c.span.s, c.span.o, c.span.n, c.blob, c.ch, c.gainDb, c.fades, c.lane, c.mute ?? false, c.gp.length])
    .sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b)));
  return JSON.stringify([t.name, t.volumeDb, t.pan, t.mute, t.fx.map((s) => [s.plugin, s.bypass, s.stateHash ?? s.state]), t.sends, clips]);
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The other song's audio tracks; with `here` (this song, for a version of it), each says what happened since. */
export function pickRows(src: Model, here?: Model): PickRow[] {
  const clips = new Map<string, number>(), takes = new Map<string, number>();
  for (const c of src.clips()) { const m = c.lane ? takes : clips; m.set(c.span.t, (m.get(c.span.t) ?? 0) + 1); }
  return src.tracks().filter((t) => holdsClips(t)).map((t) => {
    const n = clips.get(t.id) ?? 0, k = takes.get(t.id) ?? 0;
    const info = [...(n || !k ? [plural(n, "clip")] : []), ...(k ? [plural(k, "take")] : []), ...(t.fx.length ? [plural(t.fx.length, "plug-in")] : [])].join(" · ");
    const row: PickRow = { id: t.id, name: t.name, color: t.color, info };
    if (here) row.since = !here.track(t.id) ? "deleted" : print(here, t.id) === print(src, t.id) ? "same" : "changed";
    return row;
  });
}

/**
 * Makes the tracks' audio and plug-in settings readable in `to` before they
 * are written there: the api adopts the audio from `from` (nothing uploads
 * again), and each plug-in's settings are stored again under `to`. Same
 * project (a version): nothing to do. Answers how many files `to` still
 * can't read.
 */
export async function readyHere(src: Model, ids: string[], from: string, to: string, extraBlobs: string[] = []): Promise<number> {
  if (from === to) return 0;
  const need = src.trackCopyNeeds(ids);
  // Only uploaded files have a hash (the demo song's stems are made on each computer).
  const blobs = [...new Set([...need.blobs, ...extraBlobs])].filter((h) => /^[0-9a-f]{64}$/.test(h));
  let missing = 0;
  // Audio of a project only on this computer is here already (by hash); Put Online sends what the song uses.
  if (!isLocalProject(from) && !isLocalProject(to)) for (let i = 0; i < blobs.length; i += 1000) {
    const part = blobs.slice(i, i + 1000);
    const r = await api("/v1/blobs/adopt", { method: "POST", project: to, body: { project: to, from, hashes: part }, schema: z.object({ hashes: z.array(z.string()) }) });
    missing += part.length - r.hashes.length;
  }
  await Promise.all(need.states.map(async (h) => {
    const b64 = await loadFxState(from, h);
    if (b64) await storeFxState(to, b64).catch(() => {});
  }));
  return missing;
}

/** The voice notes on comments, so a new project can play them (Bring Their Comments). */
export function voiceHashes(comments: LoroDoc): string[] {
  const out: string[] = [];
  const m = comments.getMap("comments");
  for (const id of m.keys()) {
    const t = m.get(id);
    if (!(t instanceof LoroMap)) continue;
    const v = t.get("voice") as { h?: unknown } | null | undefined;
    if (typeof v?.h === "string") out.push(v.h);
    const replies = t.get("replies");
    if (replies instanceof LoroMap) for (const rid of replies.keys()) {
      const r = replies.get(rid), rv = r instanceof LoroMap ? r.get("voice") as { h?: unknown } | null | undefined : null;
      if (typeof rv?.h === "string") out.push(rv.h);
    }
  }
  return out;
}
