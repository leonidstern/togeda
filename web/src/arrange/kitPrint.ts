// Combine into Kit and Update Kit on the page (sound groups rec 2, kitTracks.ts): the source tracks printed through
// their instruments as Commit Track prints (prints.ts), from a beat before their first note to 6 s after their last.

import type { BridgeClient } from "./bridge/client";
import type { Engine } from "./engine";
import { RATE, type Media } from "./media";
import { instrumentOf, PPQ, type Model } from "./model";
import { chains, printChains, withExportEngine } from "./prints";
import { trackHits, type SourceAudio } from "./kitTracks";
import { BRIDGE } from "./bridge/name";
import { appMakesAudio, tracksInApp } from "./nativeExport";

type KitPrintDeps = { model: Model; media: Media; engine: Engine; bridge: BridgeClient; progress?(done: number): void };

/** Why these tracks can't become pads, or null. */
export function combineProblem(model: Model, ids: string[], bridge: BridgeClient): string | null {
  if (ids.length < 2) return "Select two or more MIDI tracks to combine into a kit.";
  for (const id of ids) {
    const t = model.track(id);
    if (!t || !t.midi || t.group || t.vca) return `${t?.name ?? "That track"}: only MIDI tracks with an instrument become pads.`;
    if (model.shut(id)) return `${t.name} is protected.`;
    if (!t.off && !instrumentOf(t)) return `${t.name} has no instrument plug-in on, so there's nothing to print.`;
    if (!trackHits(model, id).length) return `${t.name} has no notes to cut pads at.`;
  }
  if (bridge.state !== "ready") return `Connect ${BRIDGE} to make a kit: it prints the instruments.`;
  return null;
}

/**
 * The tracks' prints, pre-fader through their plug-ins. Inactive ones (a kit's kept sources, and their group) are
 * made active for the print and inactive again after, with no Undo step of their own (`quiet`).
 */
export function printSources(d: KitPrintDeps, ids: string[], quiet: (fn: () => void) => void): Promise<SourceAudio[]> {
  return withExportEngine("Make Kit", async () => {
    const { model, engine } = d;
    const off: string[] = [];
    for (const id of ids) for (let x: string | null | undefined = id, k = 0; x && k < 16; x = model.track(x)?.parent, k++) if (model.track(x)?.off && !off.includes(x)) off.push(x);
    if (off.length) quiet(() => model.setInactive(off, false));
    try {
      const hits = ids.flatMap((id) => trackHits(model, id));
      if (!hits.length) throw new Error("Those tracks have no notes to cut pads at.");
      const s = Math.max(0, Math.min(...hits.map((h) => h.tick)) - PPQ), e = Math.max(...hits.map((h) => h.end));
      const start = model.ticksToFrames(s), end = model.ticksToFrames(e) + 6 * RATE;
      for (const id of ids) if (!chains(model).some((t) => t.id === id)) throw new Error(`${model.track(id)?.name} has no plug-in on to print.`);
      await engine.warps.idle();
      const m = engine.prepareExport(model, d.media);
      if (!m) throw new Error("Audio isn't ready yet. Try again in a moment.");
      // In the Togeda window the app prints each source pre-fader into Audio Files (as Commit Track does) and
      // the page reads its samples back: the window has no engine of its own to print with (no WebAssembly).
      if (appMakesAudio(d.bridge)) {
        try {
          const out: SourceAudio[] = [];
          for (const [i, id] of ids.entries()) {
            const index = engine.exportIndexOf(id);
            if (index === undefined) throw new Error(`${model.track(id)?.name} didn't print.`);
            const made = await tracksInApp({ bridge: d.bridge, engine, model }, {
              start, end, tail: 0, prints: [id], stampAt: model.startSeconds() + start / RATE,
              passes: [{ key: id, name: `${model.track(id)?.name ?? "Source"} Kit Source.wav`, track: index, channels: 2 }],
            }, (p) => d.progress?.((i + p) / ids.length));
            const f = made?.[0];
            if (!f) throw new Error(`${model.track(id)?.name} didn't print.`);
            const info = await d.media.takeMade(f);
            const chs = await d.media.pcm(info.hash, 0, end - start);
            if (!chs?.length) throw new Error(`${model.track(id)?.name} didn't print.`);
            out.push({ track: id, at: start, chs: [chs[0], chs[1] ?? chs[0]] });
          }
          return out;
        } finally { m._daw_export_end(); }
      }
      try {
        const { set, feed } = await printChains({ model, bridge: d.bridge, engine, m, start, end, tail: 0, only: ids, main: false, progress: d.progress });
        feed.free();
        return ids.map((id) => {
          const p = set.prints.get(engine.exportIndexOf(id)!);
          if (!p) throw new Error(`${model.track(id)?.name} didn't print.`);
          return { track: id, at: set.at, chs: [p.slice(0, set.frames), p.slice(set.frames, 2 * set.frames)] };
        });
      } finally { m._daw_export_end(); }
    } finally {
      if (off.length) quiet(() => model.setInactive(off, true));
    }
  });
}
