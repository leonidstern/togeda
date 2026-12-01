// What the Session View's grid does (ui/Session.tsx), apart from the shared
// data (./session.ts): selection and focus, drops, menus, renames, the
// mixer height and the keys. Selection, focus and the mixer height are this
// browser's (PUX 1.1); the pointer's slot goes out with presence.

import type { SyncClient } from "../sync/client";
import type { Undo } from "./undo";
import { DRAG, placeFiles, type JamDrag, type LibraryFile } from "./browser";
import type { Media } from "./media";
import { RATE } from "./media";
import type { Model } from "./model";
import { SESSION_DRAG, type Session, type SessionClip } from "./session";
import { boundary, type LaunchClip, type Launcher } from "./launcher";
import type { Ctx, LocalState, MenuEntry, Presence } from "./ui/ctx";
import { appState } from "../appState";

type Deps = {
  /** Selects arrangement clips (what Scene to Arrangement made). */
  selectClips: (ids: string[]) => void;
  model: Model; data: Session; sync: SyncClient<Presence>; undo: Undo; media: Media; st: LocalState;
  canEdit: () => boolean; toast: (t: string) => void; invalidate: () => void;
  openMenu: (x: number, y: number, items: MenuEntry[], keyboard?: boolean) => void;
  /** Add Comment… and Ask Agent… on a slot or a scene (rec 1 of the comment menu page). */
  pieceItems?: (piece: { k: "slot"; track: string; scene: string; name: string } | { k: "scene"; scene: string; name: string }) => MenuEntry[];
  launcher: Launcher;
  /** The transport: playing, its position in frames (the playhead when stopped), start it, publish to the engine. */
  transport: { playing(): boolean; position(): number; start(): void; publish(): void };
};
type Item = { hash: string; frames: number; name: string };

const MIXER_KEY = "daw.sessionMixer";
export const MIXER_MIN = 84, MIXER_DEFAULT = 300;
/** A launch is published this far ahead of the frame it starts on (a frame of the UI and an audio quantum, with room). */
const LEAD = Math.round(0.05 * 48000);

export function sessionActions(d: Deps): Ctx["session"] {
  const { model, data, sync, undo, media, st, canEdit, toast, invalidate, openMenu, launcher, transport, selectClips } = d;
  let hovered = "";

  const select = (ids: string[], slot: LocalState["slot"]) => {
    st.sessionSel = ids;
    st.slot = slot;
    // The Detail View follows, as in Live: a clip shows the Clip View, an empty slot its track.
    if (slot && slot.track !== "main") { st.selectedTrack = slot.track; st.fx = !ids.length; }
    sync.setPresence({ sel: ids });
    invalidate();
  };
  /** Several undoable writes as one step. */
  const group = <T>(f: () => T): T => undo.step(null, f);

  /** Audio that a browser-panel item or files stand for, ready to place. */
  async function itemsOf(dt: DataTransfer): Promise<Item[] | null> {
    const title = dt.getData("text/plain") || undefined;
    const blob = dt.getData(DRAG.blob);
    if (blob) {
      const a = media.get(blob);
      if (!a) { toast("That audio is still loading. Try again in a moment."); return null; }
      const name = media.name(blob) || title || model.clips().find((c) => c.blob === blob)?.name || "Audio";
      return [{ hash: blob, frames: a.frames, name }];
    }
    const jam = dt.getData(DRAG.jam);
    if (jam) return (JSON.parse(jam) as JamDrag).map((j) => ({ hash: j.hash, frames: media.get(j.hash)?.frames ?? j.frames, name: j.name }));
    const lib = dt.getData(DRAG.library);
    if (lib) {
      const f = JSON.parse(lib) as LibraryFile;
      const frames = f.seconds ? Math.round(f.seconds * RATE) : 0;
      if (!frames) { toast(`${f.name} is still being processed`); return null; }
      if (!(await media.adopt(f.hash, f.size, f.name).catch(() => false))) { toast(`Couldn't add ${f.name}`); return null; }
      return [{ hash: f.hash, frames, name: f.name.replace(/\.[^.]+$/, "") }];
    }
    if (dt.getData(DRAG.plugin) || dt.getData(DRAG.preset)) { toast("Plug-ins go on a track: drop it in the arrangement or the Track View"); return null; }
    const place = dt.getData(DRAG.place);
    const files = place ? [await placeFiles.get(place)!.getFile()] : Array.from(dt.files ?? []).filter((f) => !/\.(dawproject|aaf)$/i.test(f.name));
    if (!files.length) return null;
    const infos = await media.importFiles(files);
    return infos.map((f) => ({ hash: f.hash, frames: f.frames, name: f.name.replace(/\.[^.]+$/, "") }));
  }

  /** Items go into the slot, then the slots below on the same track (as in Live), adding scenes as needed. */
  function placeItems(items: Item[], track: string, scene: string | null) {
    if (!canEdit() || !items.length) return;
    if (model.track(track)?.midi) { toast("A MIDI track's slots hold MIDI clips: drop audio on an audio track"); return; }
    // Checked after the files came in, before any slot is written: the scene may be gone, the audio may have no length.
    if (scene && !data.scenes().some((s) => s.id === scene)) { toast("That scene was deleted while the files came in. Drop them again."); return; }
    const bad = items.find((it) => !((media.get(it.hash)?.frames ?? it.frames) > 0));
    if (bad) { toast(`Couldn't add ${bad.name}: its audio has no length. The slots stay as they were.`); return; }
    const added = group(() => {
      const order = data.scenes().map((s) => s.id);
      let at = scene ? order.indexOf(scene) : order.length;
      const out: string[] = [];
      for (const it of items) {
        const sc = order[at] ?? data.addScene("", order.length);
        if (at >= order.length) order.push(sc);
        const there = data.at(track, sc);
        if (there) data.deleteClips([there.id], false);
        out.push(data.addClip({ track, scene: sc, blob: it.hash, frames: media.get(it.hash)?.frames ?? it.frames, name: it.name.slice(0, 64) }));
        at++;
      }
      return out;
    });
    const first = data.clips().find((c) => c.id === added[0]);
    select(added, first ? { track, scene: first.scene } : null);
  }

  function rename(key: string) { st.sessionRename = key; invalidate(); }

  function clipMenu(track: string, scene: string): MenuEntry[] {
    const clip = data.at(track, scene);
    if (!clip) return [
      { id: "s-add-scene", label: "Insert Scene Here", edit: true, run: () => insertSceneAt(scene) },
      { id: "sc-add", label: "Add Scene", edit: true, run: () => data.addScene() },
    ];
    return [
      { id: "s-rename", label: "Rename Clip…", edit: true, run: () => rename(`clip:${clip.id}`) },
      { id: "s-duplicate", label: "Duplicate to Slot Below", edit: true, run: () => duplicateDown(clip.id) },
      "-",
      { id: "s-delete", label: "Delete Clip", danger: true, edit: true, run: () => { data.deleteClips([clip.id]); select([], { track, scene }); } },
    ];
  }
  function launchScene(scene: string) {
    const at = when(data.quantTicks("global"));
    let any = false;
    for (const t of model.tracks()) {
      const clip = data.at(t.id, scene);
      if (clip) { launcher.launch(t.id, launchable(clip), at); any = true; }
      else launcher.stopTrack(t.id, at); // an empty slot in a launched scene stops its track (Live)
    }
    select([], { track: "main", scene });
    go(any);
  }
  function insertSceneAt(before: string) {
    const i = data.scenes().findIndex((s) => s.id === before);
    data.addScene("", i < 0 ? undefined : i);
  }
  function duplicateDown(id: string) {
    const c = data.clips().find((x) => x.id === id);
    if (!c) return;
    const order = data.scenes().map((s) => s.id);
    const next = order[order.indexOf(c.scene) + 1];
    const out = group(() => data.place(id, c.track, next ?? data.addScene("", order.length, false), true));
    if (out) select([out], { track: c.track, scene: data.clips().find((x) => x.id === out)!.scene });
  }

  // ---------- Launching ----------

  const launchable = (c: SessionClip): LaunchClip =>
    ({ id: c.id, blob: c.blob, o: c.o, n: c.n, ch: c.ch, gainDb: c.gainDb, len: model.ticksToFrames(c.len), loop: c.loop,
      out: Math.floor(model.ticksToFrames(model.srcToTicks(c, c.n, c.o))),
      srcAt: (into) => c.o + model.ticksToSrc(c, model.framesToTicks(into), c.o), warp: c.warp, wb: c.wb, wm: c.wm,
      ...(c.notes ? { notes: c.notes, ...(c.ml ? { ml: c.ml } : {}) } : {}) });
  /** The frame a launch with quantise `q` (ticks) lands on: the next boundary, or the playhead when stopped. */
  function when(q: number): number {
    if (!transport.playing()) return transport.position();
    return boundary(transport.position() + LEAD, q, (f) => model.framesToTicks(f), (t) => model.ticksToFrames(t));
  }
  /** Launching while stopped starts the transport (Live). */
  function go(starts: boolean) {
    if (starts && !transport.playing()) transport.start();
    else transport.publish();
    invalidate();
  }
  function stopTrack(track: string) {
    launcher.stopTrack(track, when(data.quantTicks("global")));
    go(false);
  }

  /** Session clips onto the timeline at `tick` (Bitwig's drag from the launcher): one clip on `track`, or a whole scene. */
  function toArrangement(clips: { id: string; track?: string }[], tick: number, what: string): boolean {
    if (!canEdit() || !clips.length) return false;
    const made = undo.step(what, () => data.toArrangement(clips, Math.max(0, Math.round(tick))));
    if (!made.length) { toast("Nothing to put there: a MIDI clip goes on a MIDI track, audio on an audio track"); return true; }
    if (made.length < clips.length) toast(`Put ${made.length} of ${clips.length} clips on the timeline (protected tracks skipped)`);
    st.sessionSel = [];
    selectClips(made);
    return true;
  }

  function fromSections() {
    if (!canEdit()) return;
    const made = group(() => data.fromSections());
    toast(made ? `Made ${made} scene${made === 1 ? "" : "s"} from the project's sections` : "The arrangement has no audio to make scenes from");
  }

  return {
    data,
    select,
    drop(dt, track, scene) {
      if (!canEdit()) return false;
      void itemsOf(dt).then((items) => { if (items) placeItems(items, track, scene); })
        .catch((e) => toast(`Couldn't add that: ${e instanceof Error ? e.message : e}`));
      return true;
    },
    place(id, track, scene, copy) {
      if (!canEdit()) return;
      const out = group(() => data.place(id, track, scene ?? data.addScene("", undefined, false), copy));
      if (out) {
        const c = data.clips().find((x) => x.id === out);
        select([out], c ? { track, scene: c.scene } : null);
      }
    },
    addScene(at) { if (canEdit()) { const id = data.addScene("", at); select([], { track: "main", scene: id }); } },
    startRename: rename,
    endRename(name) {
      const key = st.sessionRename;
      st.sessionRename = null;
      if (key && name !== null && canEdit()) {
        const [kind, id] = [key.slice(0, key.indexOf(":")), key.slice(key.indexOf(":") + 1)];
        if (kind === "scene") data.renameScene(id, name);
        else if (name) data.renameClip(id, name);
      }
      invalidate();
    },
    deleteSelected() {
      if (!canEdit()) return;
      if (st.sessionSel.length) { data.deleteClips(st.sessionSel); select([], st.slot); return; }
      if (st.slot?.track === "main") {
        const order = data.scenes().map((s) => s.id), i = order.indexOf(st.slot.scene);
        data.deleteScenes([st.slot.scene]);
        const next = order[i + 1] ?? order[i - 1];
        select([], next ? { track: "main", scene: next } : null);
      }
    },
    fromSections,
    dropOnTimeline(dt, track, tick) {
      const clip = dt.getData(SESSION_DRAG.clip), scene = dt.getData(SESSION_DRAG.scene);
      if (clip) return toArrangement([{ id: clip, ...(track ? { track } : {}) }], tick, "Clip to Arrangement");
      if (scene) return toArrangement(data.sceneClips(scene).map((c) => ({ id: c.id })), tick, "Scene to Arrangement");
      return false;
    },
    sceneToArrangement(scene, tick) { toArrangement(data.sceneClips(scene).map((c) => ({ id: c.id })), tick, "Scene to Arrangement"); },
    setLaunchQ(v) { if (canEdit()) data.setLaunchQ(v); },
    slotMenu(track, scene, x, y) {
      const clip = data.at(track, scene);
      if (!clip || !st.sessionSel.includes(clip.id)) select(clip ? [clip.id] : [], { track, scene });
      const name = data.scenes().find((x) => x.id === scene)?.name ?? "";
      openMenu(x, y, [...clipMenu(track, scene), ...(d.pieceItems ? ["-" as const, ...d.pieceItems({ k: "slot", track, scene, name })] : [])]);
    },
    // A scene: launch it, name and add scenes, then Delete Scene last. Main's column head: adding scenes only.
    sceneMenu(scene, x, y) {
      if (scene) select([], { track: "main", scene });
      openMenu(x, y, [
        ...(scene ? [
          { id: "sc-launch", label: "Launch Scene", run: () => launchScene(scene) },
          { id: "sc-to-arrange", label: "Copy Scene to Arrangement at Playhead", edit: true,
            run: () => toArrangement(data.sceneClips(scene).map((c) => ({ id: c.id })), model.framesToTicks(transport.position()), "Scene to Arrangement") },
          "-",
          { id: "sc-rename", label: "Rename Scene…", edit: true, run: () => rename(`scene:${scene}`) },
          { id: "sc-insert", label: "Insert Scene Above", edit: true, run: () => insertSceneAt(scene) },
        ] as MenuEntry[] : []),
        { id: "sc-add", label: "Add Scene", edit: true, run: () => data.addScene() },
        { id: "sc-sections", label: "Make Scenes from Sections", edit: true, run: fromSections },
        ...(scene && d.pieceItems ? ["-", ...d.pieceItems({ k: "scene", scene, name: data.scenes().find((x) => x.id === scene)?.name ?? "" })] as MenuEntry[] : []),
        ...(scene ? [
          "-",
          { id: "sc-delete", label: "Delete Scene", danger: true, edit: true, run: () => { data.deleteScenes([scene]); select([], null); } },
        ] as MenuEntry[] : []),
      ]);
    },
    hover(slot) {
      const k = slot ? slot.join("/") : "";
      if (k === hovered) return;
      hovered = k;
      sync.setPresence({ area: "session", slot });
    },
    resetPeak(id) { peakHold.delete(id); },
    launch(track, scene) {
      const clip = data.at(track, scene);
      if (!clip) { stopTrack(track); return; }
      launcher.launch(track, launchable(clip), when(data.quantTicks(clip.lq)));
      go(true);
    },
    launchScene,
    stopTrack,
    stopAll() { launcher.stopAll(when(data.quantTicks("global"))); go(false); },
    backToArrangement() { launcher.backToArrangement(transport.playing() ? transport.position() + LEAD : 0); go(false); },
    overriding: () => launcher.overriding(),
    overridden: (track) => launcher.overridden(track),
    setClip(id, f) { if (canEdit()) data.setClip(id, f); },
    setMixerHeight(h, commit) {
      st.sessionMixerH = Math.round(Math.max(MIXER_MIN, Math.min(innerHeight * 0.6, h)));
      if (commit) try { appState.setItem(MIXER_KEY, String(st.sessionMixerH)); } catch { /* private window */ }
      invalidate();
    },
  };
}

export function savedMixerHeight(): number {
  try { const v = Number(appState.getItem(MIXER_KEY)); return v >= MIXER_MIN ? v : MIXER_DEFAULT; } catch { return MIXER_DEFAULT; }
}

// ---------- Peak readouts ----------

/** The loudest level per strip since its last reset, in dB. */
export const peakHold = new Map<string, number>();
/** Called by the meter loop with each strip's level (0..1 linear); updates the readouts in the Session View. */
export function showPeaks(levels: Map<string, number>) {
  const els = document.querySelectorAll<HTMLElement>("[data-peak]");
  if (!els.length) return;
  for (const [id, peak] of levels) {
    if (peak <= 0.00001) continue;
    const db = 20 * Math.log10(peak);
    if (db > (peakHold.get(id) ?? -Infinity)) peakHold.set(id, db);
  }
  for (const el of els) {
    const v = peakHold.get(el.dataset.peak!);
    const text = v === undefined ? "−∞" : `${v > 0 ? "+" : v < 0 ? "−" : ""}${Math.abs(v).toFixed(1)}`;
    if (el.textContent !== text) el.textContent = text;
    el.classList.toggle("text-danger", v !== undefined && v > 0);
  }
}

/**
 * Keys in the Session View: arrows move the focused slot, Enter launches
 * it (or its scene), Delete removes the selected clips (or the focused
 * scene), Esc clears the selection.
 * True when it took the key.
 */
export function sessionKey(ev: KeyboardEvent, s: Ctx["session"], st: LocalState, tracks: string[]): boolean {
  if (ev.metaKey || ev.ctrlKey || ev.altKey) return false;
  const scenes = s.data.scenes().map((x) => x.id);
  const cols = [...tracks, "main"];
  const at = st.slot ?? (scenes[0] ? { track: cols[0], scene: scenes[0] } : null);
  const move = (dc: number, dr: number) => {
    if (!at || !scenes.length) return;
    const c = Math.max(0, Math.min(cols.length - 1, cols.indexOf(at.track) + dc));
    const r = Math.max(0, Math.min(scenes.length - 1, scenes.indexOf(at.scene) + dr));
    const track = cols[c], scene = scenes[r];
    const clip = track !== "main" ? s.data.at(track, scene) : undefined;
    s.select(clip ? [clip.id] : [], { track, scene });
    // The grid follows the slot, down past the mixer too (the grid's scroll padding keeps it clear).
    // A slot far off the view is in the page only once the grid has drawn it again (Session.tsx keeps the focused slot's).
    const show = () => {
      const el = document.querySelector(track === "main" ? `#session [data-scene="${scene}"]` : `#session [data-slot="${track}/${scene}"]`);
      el?.scrollIntoView({ block: "nearest", inline: "nearest" });
      return !!el;
    };
    if (!show()) requestAnimationFrame(() => { show(); });
  };
  switch (ev.key) {
    case "ArrowLeft": move(-1, 0); return true;
    case "ArrowRight": move(1, 0); return true;
    case "ArrowUp": move(0, -1); return true;
    case "ArrowDown": move(0, 1); return true;
    case "Delete": case "Backspace": s.deleteSelected(); return true;
    case "Escape": s.select([], null); return true;
    case "Enter": {
      if (!at) return false;
      if (at.track === "main") s.launchScene(at.scene); else s.launch(at.track, at.scene);
      return true;
    }
    default: return false;
  }
}

// ---------- Play states in the grid ----------

/**
 * Called by the frame loop: marks each Session clip playing, about to start
 * or about to stop ([data-lclip], data-state), moves its loop position bar
 * ([data-progress]) and lights each track's stop button while it plays.
 */
export function showLaunches(l: Launcher, pos: number) {
  const states = new Map<string, ReturnType<Launcher["state"]>>();
  const of = (t: string) => states.get(t) ?? states.set(t, l.state(t, pos)).get(t)!;
  const live = new Set(Object.keys(l.summary(pos - 48000)));
  // Only slots on tracks that play or wait, and slots still lit from before, need a look (P1).
  for (const el of document.getElementsByClassName("lclip") as HTMLCollectionOf<HTMLElement>) {
    const t = el.dataset.ltrack!;
    if (!live.has(t) && !el.dataset.state) continue;
    const s = of(t), id = el.dataset.lclip!;
    const v = s.playing === id ? (s.stopping || (s.pending && s.pending !== id) ? "stopping" : "playing") : s.pending === id ? "pending" : "";
    if ((el.dataset.state ?? "") !== v) el.dataset.state = v;
    // Set only when it grows by a pixel or so; the bar keeps its size and repaints.
    const bar = el.querySelector<HTMLElement>("[data-progress]");
    const x = `${v === "playing" || v === "stopping" ? Math.floor(s.phase * 128) / 1.28 : 0}%`;
    if (bar && bar.style.getPropertyValue("--p") !== x) bar.style.setProperty("--p", x);
  }
  for (const el of document.getElementsByClassName("lstop") as HTMLCollectionOf<HTMLElement>) {
    const t = el.dataset.lstop!;
    if (!live.has(t) && !el.dataset.state) continue;
    const v = of(t).playing ? "on" : "";
    if ((el.dataset.state ?? "") !== v) el.dataset.state = v;
  }
}
