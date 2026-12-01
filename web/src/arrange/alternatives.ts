// Alternatives (Leo 2026-11-30, "need better version control to avoid this
// spam", "do recs" 1-6 on the version control page): like Logic's Project
// Alternatives, a variant of a project lives inside it instead of as a copy
// beside it ("Heart Coherence (Claude cut)", "labit kinetic v4 plain").
//
// An alternative is a project on this computer (../localProjects.ts) with
// `altOf`, the id of its project (the Main). It has its own history, versions
// and comments; the Togeda app keeps its song file in the Main's folder,
// Alternatives/<name>/<name>.togeda, sharing its Audio Files, Bounced Files
// and Picture (bridge core/SongFolders.h). Projects shows it under the Main,
// the toolbar names it "Main › Alternative", and switching between a
// project's alternatives keeps the playhead where it was (main.tsx
// switchProject), so the same bar plays in each.
//
// Agents make them with `togeda alt` (web/scripts/headless/togeda.ts); the
// window finds those in the folder (songAlts) and opens one from its file.

import type { LoroDoc } from "loro-crdt/web";
import { addLocalProject, localProjects, setLocalProject, type LocalProject } from "../localProjects";
import { seed } from "./openFile";
import { appState } from "../appState";
export { lookAlikes, suffixName } from "./lookAlikes";

/** The Main this project is an alternative of, or null. */
export function mainOf(id: string): string | null {
  return localProjects().find((p) => p.id === id)?.altOf ?? null;
}

/** The project a family is named after: the Main of an alternative, else the project itself. */
export const familyOf = (id: string): string => mainOf(id) ?? id;

/** A project's alternatives on this computer (not in Trash), oldest first. */
export function alternativesOf(main: string): LocalProject[] {
  return localProjects().filter((p) => p.altOf === main && !p.trashed).sort((a, b) => a.at - b.at);
}

/** The Main's name: from this computer's list, else the server's as last seen (collab.ts keepInfo). */
export function mainName(main: string): string {
  const local = localProjects().find((p) => p.id === main);
  if (local) return local.name;
  try {
    const v = JSON.parse(appState.getItem(`daw.info.${main}`) ?? "null") as { name?: unknown } | null;
    if (v && typeof v.name === "string") return v.name;
  } catch { /* storage blocked */ }
  return "Project";
}

/** "Claude cut" → "Claude cut 2" while the family has that name. */
export function freeAltName(main: string, want: string): string {
  const taken = new Set(alternativesOf(main).map((p) => p.name.toLowerCase()));
  taken.add("main");
  const base = want.trim() || "Alternative";
  let name = base;
  for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${base} ${n}`;
  return name;
}

/**
 * New Alternative: the project as it is now (`doc`, with its history) as a new
 * alternative of `main`, on this computer. Its plug-in settings are this
 * computer's already (../kept.ts, by hash). Resolves to its id; the caller
 * opens it.
 */
export async function makeAlternative(main: string, doc: LoroDoc, name: string): Promise<string> {
  const id = crypto.randomUUID();
  doc.commit();
  await seed(`daw-${id}`, doc.export({ mode: "snapshot" }));
  const p = addLocalProject(freeAltName(main, name), id, { seeded: true });
  setLocalProject(p.id, { altOf: main });
  return p.id;
}

/**
 * An alternative an agent made in the folder (togeda alt, togeda fold), opened
 * from its file: its history goes in under the file's own id (so the agent's
 * file and this one stay one project), then it is listed as the Main's.
 */
export async function adoptAlternative(main: string, id: string, name: string, song: Uint8Array, comments: Uint8Array | null): Promise<void> {
  const known = localProjects().find((p) => p.id === id);
  if (known) { if (known.altOf !== main || known.trashed) setLocalProject(id, { altOf: main, trashed: undefined }); return; }
  await seed(`daw-${id}`, song);
  if (comments) await seed(`daw-${id}-comments`, comments);
  addLocalProject(freeAltName(main, name), id, { seeded: true });
  setLocalProject(id, { altOf: main });
}
