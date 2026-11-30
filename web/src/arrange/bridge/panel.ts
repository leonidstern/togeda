// Plug-in actions shared by the inserts in the track headers and Track View:
// insert, the 8 x 2 stress test, parameter moves and saved settings. The
// plug-ins themselves run in Togeda Bridge (Leo 2026-10-26). The old HTML
// Plug-ins panel is gone (design audit, 2026-10-28); Track View replaced it.

import { fxState, storeFxState } from "../fxstates";
import { presetName } from "../presetName";
import { newId, type FxParamInfo, type Model, type Track } from "../model";
import { isInstrument, type BridgeClient, type PluginInfo } from "./client";
import type { Undo } from "../undo";
import { BRIDGE_START } from "./name";

export type PanelHost = {
  bridge: BridgeClient;
  model: Model;
  project: () => string;
  track: () => Track | null;
  canEdit: () => boolean;
  user: () => string;
  toast: (text: string) => void;
  undo: Pick<Undo, "begin" | "hold">;
  /** SyncClient.sendSlowly: own edits go out together for a while. */
  sendSlowly: (ms: number) => void;
  /**
   * A parameter moved while its track records automation (Touch or Latch,
   * playing): the move goes into its lane, and true keeps it out of the
   * project's own value. `end` is the release.
   */
  autoMove?: (track: string, key: string, id: string, v: number, end: boolean) => boolean;
};

// Apple's own effects, on every Mac: the 8 x 2 measurement uses them.
const BENCH = ["AU:aufx:mrev:appl", "AU:aufx:lmtr:appl"];
/** Moves in a plug-in's own window reach collaborators at most this often (saveParam). */
const WINDOW_SEND_MS = 250;

export function createPluginPanel(h: PanelHost) {
  const ui = { slot: null as string | null, dragging: false };
  const saves = new Map<string, number>(); // "track|key" -> latest settings save, so an older upload can't win
  const warned = new Set<string>(); // slots whose settings were too big to save, told once
  let lastParamCommit = 0;
  let endDrag: ((keep?: boolean) => void) | null = null;
  /** The parameter a knob drag moves, for its release into automation. */
  let dragged: { track: string; key: string; id: string; v: number } | null = null;
  /** Moves in a plug-in's own window have no release: a pause this long is one. */
  const windowRelease = new Map<string, ReturnType<typeof setTimeout>>();
  // "Rhodes: Omnisphere preset → Humble Rhodes": a patch or preset picked in the plug-in's own window is a named
  // edit in history (Leo 2026-11-28). Only when the name changed, so a knob turn isn't one more line.
  const settingsMessage = (tr: string, k: string, b64: string) => {
    const t = h.model.fxTracks().find((x) => x.id === tr), s = t?.fx.find((x) => x.key === k);
    if (!t || !s) return undefined;
    const name = presetName(b64), was = presetName(s.state ?? (s.stateHash ? fxState(s.stateHash) : null));
    return name && name !== was ? `${t.name}: ${s.name} preset → ${name}` : undefined;
  };
  function saveInline(track: string, key: string, plugin: string, data: string, params: (FxParamInfo & { v: number })[], kept?: Record<string, number>, laned?: Set<string>) {
    if (h.model.setFxState(track, key, plugin, data, params, settingsMessage(track, key, data), kept, laned) || warned.has(`${track}|${key}`)) return;
    warned.add(`${track}|${key}`);
    const name = h.model.fxTracks().find((t) => t.id === track)?.fx.find((s) => s.key === key)?.name ?? "This plug-in";
    h.toast(`${name}'s settings are too big to share (${Math.round((data.length * 3) / 4 / 1024)} KB). Others get its knob values only.`);
  }

  /** Adds `p` to the track's chain, at the end or at `index`, as one undo step. */
  function insert(p: PluginInfo, trackId = h.track()?.id, index?: number) {
    if (!trackId || !h.canEdit()) return;
    const key = newId(), inst = isInstrument(p), track = h.model.track(trackId);
    // An instrument plays a MIDI track's notes from its first slot (Leo 2026-11-28, "just instrument on track").
    if (inst && !track?.midi) return h.toast(`${p.name} is an instrument: put it on a MIDI track.`);
    if (inst && track?.fx.some((s) => s.inst)) return h.toast(`${track.name} has an instrument already: swap it, or add another MIDI track.`);
    h.model.addFx(trackId, { key, plugin: p.id, name: p.name, vendor: p.vendor, format: p.format, ...(inst ? { inst: true } : {}) }, index === undefined || inst);
    if (index !== undefined && !inst) h.model.placeFx(trackId, key, index);
    ui.slot = key;
  }

  // 8 tracks x 2 plug-ins (brief item 7): copies of the demo stems fill up to
  // eight tracks, then Apple's Matrix Reverb and Peak Limiter go on each.
  function bench() {
    const m = h.model;
    const ids = BENCH.filter((id) => h.bridge.plugins.some((p) => p.id === id));
    const fx = ids.length === 2 ? ids : h.bridge.plugins.filter((p) => p.category === "Effect").slice(0, 2).map((p) => p.id);
    if (fx.length < 2) return h.toast(`${BRIDGE_START} lists fewer than two effects.`);
    let tracks = m.tracks().filter((t) => m.clips().some((c) => c.span.t === t.id));
    if (!tracks.length) return h.toast("Add some audio first (Load Demo Song works).");
    const sources = tracks.filter((t) => !t.lanes.length);
    for (let i = 0; tracks.length < 8 && sources.length; i++) {
      const src = sources[i % sources.length];
      const id = m.addTrack(`${src.name} ${Math.floor(i / sources.length) + 2}`, src.color);
      for (const c of m.clips().filter((c) => c.span.t === src.id && !c.lane))
        m.addClip({ track: id, tick: c.span.s, blob: c.blob, frames: c.span.n, name: c.name, offset: c.span.o, ch: c.ch }, false);
      m.doc.commit();
      tracks = m.tracks().filter((t) => m.clips().some((c) => c.span.t === t.id));
    }
    for (const t of tracks.slice(0, 8)) {
      for (const id of fx) {
        const p = h.bridge.plugins.find((x) => x.id === id)!;
        m.addFx(t.id, { key: newId(), plugin: p.id, name: p.name, vendor: p.vendor, format: p.format }, false);
      }
      m.doc.commit();
    }
    h.toast("Added two effects to 8 tracks. Play for a minute, then read the numbers.");
  }

  /** A user's parameter move: to the plug-in now, and into the project (p:<id>). */
  function setParam(track: string, key: string, index: number, v: number) {
    if (!h.canEdit()) return;
    const id = h.bridge.setParam(track, key, index, v);
    // Surfing presets: a knob moves the sound only this person hears; Keep takes it with the sound (../surf.ts).
    if (h.bridge.isSurfing(track, key)) return;
    if (id && h.autoMove?.(track, key, id, v, !ui.dragging)) {
      if (ui.dragging) dragged = { track, key, id, v };
      return;
    }
    // Collaborators hear a drag about ten times a second; it ends with a commit on release.
    const now = performance.now(), live = !ui.dragging || now - lastParamCommit > 100;
    if (id) h.model.setFxParam(track, key, id, v, live);
    if (live) lastParamCommit = now;
  }

  return {
    insert,
    bench,
    setParam,
    /**
     * Slider drags: hold the parameter list still until release. The drag,
     * with the commits collaborators hear it by, is one undo step; `keep`
     * false is Esc (the knob has put the value back).
     */
    setDragging(on: boolean, keep = true) {
      if (on === ui.dragging) return;
      ui.dragging = on;
      if (on) { endDrag = h.undo.begin("Plug-in Parameter"); dragged = null; return; }
      if (dragged) { const d = dragged; dragged = null; h.autoMove?.(d.track, d.key, d.id, d.v, true); }
      h.model.doc.commit();
      endDrag?.(keep);
      endDrag = null;
    },
    /**
     * Saved settings for a slot (from the bridge's "state" reply): stored in
     * the bucket and only their hash written into the project. Offline, the
     * blob itself goes in, as before.
     */
    saveState(track: string, key: string, plugin: string, data: string, params: (FxParamInfo & { v: number })[]) {
      if (!h.canEdit()) return;
      // The state reply has no step counts; the slot's live parameter list does.
      const live = new Map((h.bridge.params.get(`${track}|${key}`) ?? []).map((p) => [p.id, p.steps]));
      const withSteps = params.map((p) => ({ ...p, steps: live.get(p.id) }));
      const k = `${track}|${key}`, n = (saves.get(k) ?? 0) + 1;
      saves.set(k, n);
      const latest = () => saves.get(k) === n && h.canEdit();
      // The kept values as the reply came: one changed while the settings are stored is newer and stays.
      const kept = { ...(h.model.fxTracks().find((t) => t.id === track)?.fx.find((s) => s.key === key)?.params ?? {}) };
      const laned = h.model.lanedParams(track, key); // the reply has these lanes' values, even if Read turns off meanwhile
      storeFxState(h.project(), data).then(
        (hash) => { if (latest()) h.model.setFxStateHash(track, key, plugin, hash, withSteps, settingsMessage(track, key, data), kept, laned); },
        () => { if (latest()) saveInline(track, key, plugin, data, withSteps, kept, laned); });
    },
    /**
     * A parameter the plug-in changed itself (its own window): into the
     * project. The plug-in sends a turn 12-20 times a second with no end, and
     * each update sent is a row on the server and a re-read on every
     * collaborator's page (perf check D2, 2026-10-29). So each move is
     * committed here as before, but collaborators get them together
     * WINDOW_SEND_MS apart; the last one goes out that long after the last
     * move. A run of moves is one undo step. `automated`: its lane plays it,
     * so it counts only when Touch or Latch records it.
     */
    saveParam(track: string, key: string, id: string, v: number, automated = false) {
      if (!h.canEdit()) return;
      if (h.autoMove?.(track, key, id, v, false)) {
        const k = `${track}|${key}|${id}`;
        clearTimeout(windowRelease.get(k));
        windowRelease.set(k, setTimeout(() => { windowRelease.delete(k); h.autoMove?.(track, key, id, v, true); }, 400));
        return;
      }
      // Its lane plays it and I'm not recording: the lane's value, not the project's.
      if (automated) return;
      if (!ui.dragging) h.undo.hold(`fx:${track}|${key}`, "Plug-in Parameter");
      h.sendSlowly(WINDOW_SEND_MS);
      h.model.setFxParam(track, key, id, v);
    },
  };
}
