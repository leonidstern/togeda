// Printed plug-ins (Pro Tools' Commit and bounce with plug-ins, Leo 2026-10-27): the Togeda app runs every plug-in
// chain an export or a Commit needs offline, in the order the audio flows, and plays those prints in place of the
// chains (./nativeExport.ts). This file keeps what the page decides: which chains play, and that only one export
// or Commit holds the export snapshot at a time.

import { fxOff, type Model, type Track } from "./model";

// Commit Track and an export share the one export snapshot
// (engine.prepareExport), so only one of them runs at a time.
let engineJob: string | null = null;
/** What holds the export snapshot now ("An export", "Commit Track"), or null. */
export const exportJob = () => engineJob;
export async function withExportEngine<T>(what: string, fn: () => Promise<T>): Promise<T> {
  if (engineJob) throw new Error(`${engineJob} is still running. Try again when it's done.`);
  engineJob = what;
  try { return await fn(); } finally { engineJob = null; }
}

/** Tracks, returns and Main (by id) whose plug-ins play: what an export prints. */
export function chains(model: Model): Track[] {
  return model.fxTracks().filter((t) => t.fx.some((s) => !fxOff(t, s)));
}

/** Prints by engine track index, -1 for Main: planar (left, then right), `frames` each, from timeline frame `at`. */
export type PrintSet = { at: number; frames: number; prints: Map<number, Float32Array> };
