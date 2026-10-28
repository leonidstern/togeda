// The picture track on the timeline (video design, sections A to C): its row
// and filmstrip, timecode on the ruler and in the toolbar, adding, linking and
// removing the video, sharing a copy with collaborators (section B), Spot,
// Go to Timecode, nudging by a frame, and snapping to frames and cuts; the
// header's cuts of the picture (v11, v12), Lock and the guide track made from
// the video's own sound. ./video.ts plays the file; main.tsx passes what this
// needs, as for ./autoEdit.ts.

import { askConfirm, askText } from "../ui/ask";
import { signal } from "../ui/store";
import type { PictureDraw, Row, RulerTc } from "./canvas";
import { versionLabel, type Model, type Video } from "./model";
import { PPQ } from "./model";
import { FRAME_SLACK, frameAt, framesToLength, framesToTc, lengthToFrames, nominal, RATES, rateId, rateLabel, tcToFrames, timeOfFrame, type Picture, type Rate } from "./timecode";
import type { MenuEntry } from "./ui/ctx";
import { fmtSize, type PictureTrack } from "./video";
import { fmtBars, parseBars } from "./values";
import { keyLabel } from "./keys";
import { C } from "../palette";

export type PictureDeps = {
  model: Model; pic: PictureTrack; user: () => string;
  /** A person's name, for "Ask Ana to Share". */
  nameOf: (user: string) => string;
  canEdit: () => boolean; invalidate: (model?: boolean) => void; toast: (text: string) => void;
  playhead: () => number; locate: (tick: number) => void;
  pxPerTick: () => number;
  /** The selected clips (not take-lane pieces). */
  selected: () => { id: string; name: string; s: number }[];
  /** Moves clips to new starts, one undo step; `spot` marks them spotted to the picture (they keep their time when the tempo changes). */
  moveClips: (moves: { id: string; s: number }[], spot?: boolean) => void;
  /** Runs `fn` as one undo step. */
  undoGroup: (fn: () => void) => void;
  /** Imports a guide track's file at `tick` as a new track first in the song; returns the track, or null. */
  importGuide: (file: File, tick: number) => Promise<string | null>;
};

/** Pixels within which an edit lands on a picture cut. */
const CUT_SNAP_PX = 8;
const FRAME_STEPS = [1, 2, 5, 10];
const SECOND_STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];

export function createPictureEdit(d: PictureDeps) {
  const { model, pic } = d;
  const rate = () => model.rate();
  const secOf = (tick: number) => model.ticksToFrames(tick) / rate();
  const tickOf = (sec: number) => model.framesToTicks(sec * rate());
  /**
   * The first whole tick at or after `sec`: where an edit put on a frame
   * lands. Rounding to the nearest tick could land just before the frame
   * (half a tick is 0.3 ms at 120 bpm) and read as the frame before it.
   */
  const tickAt = (sec: number) => Math.ceil(tickOf(sec) - 1e-6);
  /**
   * Where the project's picture is, without this person's offset: the
   * timeline (filmstrip, cut marks, ruler), edits and readouts use this, so
   * everyone's land on the same frames. The offset only moves the picture
   * this person sees (./video.ts).
   */
  const shared = (): Picture => ({ ...pic.place(), offset: 0 });
  /** The Spot sheet's clip, while open. */
  let spotting: string | null = null;
  const sheet = signal();
  /** The Share the Picture sheet's video, while open. */
  let sharingSheet: string | null = null;

  /** Lock is on: says what waits for Unlock and returns true. */
  function locked(what: string): boolean {
    if (!model.videoLocked()) return false;
    d.toast(`The picture is locked, so ${what} waits until it's unlocked. Press Lock in the picture track's header to unlock it.`);
    return true;
  }

  /** The picture track's row, first in the arrangement, when the project has a video. */
  function addRow(rows: Row[], y: number, h: number): number {
    if (!model.video()) return y;
    rows.push({ key: "picture", kind: "picture", trackId: "picture", y, h, color: C.text });
    return y + h;
  }

  function linkText(v: Video): string | null {
    if (pic.state === "linked") return null;
    if (pic.fetching !== null) return `Downloading the shared picture, ${Math.round(pic.fetching * 100)}%. The audio plays as normal.`;
    if (pic.state === "permission") return `${v.name} was linked on this computer before: choose Allow Access in the track's header to see the picture.`;
    if (model.videoCopy()) return "The shared picture didn't download. Open the project again to try again. The audio plays as normal.";
    // Safari and Firefox keep a copy of the original in the browser (./video.ts); without one, "another computer" would be wrong there.
    if (!("showOpenFilePicker" in window) && v.by === d.user()) return `${v.name} · This browser doesn't have its copy of the video any more. Link it again to see the picture. The audio plays as normal.`;
    if (v.by === d.user()) return `${v.name} · You added this video on another computer. Link it here to see the picture. The audio plays as normal.`;
    return `${d.nameOf(v.by)} hasn't shared the picture yet. The audio plays as normal.`;
  }

  function draw(rows: Row[]): PictureDraw | null {
    const v = model.video(), row = rows.findIndex((r) => r.kind === "picture");
    if (!v || row < 0) return null;
    const p = shared();
    const s = tickOf(p.at), e = tickOf(p.at + v.dur);
    const framesPerTick = p.rate.fps * secOf(1);
    return {
      row, s, e, aspect: v.w && v.h ? v.w / v.h : 16 / 9, text: linkText(v),
      cuts: model.videoCuts().map((c) => tickOf(p.at + c)),
      thumb: (tick) => {
        // One picture per tile: the tile's first frame, rounded to a whole number of frames so scrolling reuses them.
        const f = Math.max(0, Math.floor((tick - s) * framesPerTick + FRAME_SLACK));
        return pic.thumb(f);
      },
    };
  }

  /** Timecode labels for the ruler: whole seconds (or frames, zoomed in) of the picture's clock. */
  const rulerTc = (): RulerTc | null => {
    if (!model.video()) return null;
    return (t0, t1, minTicks) => {
      const p = shared(), n = nominal(p.rate.fps), minFrames = secOf(minTicks) * p.rate.fps;
      const step = FRAME_STEPS.find((f) => f >= minFrames) ?? (SECOND_STEPS.find((sec) => sec * n >= minFrames) ?? 3600) * n;
      const f0 = Math.floor((secOf(t0) - p.at) * p.rate.fps - p.offset) + p.tc, f1 = Math.ceil((secOf(t1) - p.at) * p.rate.fps - p.offset) + p.tc;
      const out: { tick: number; label: string }[] = [];
      for (let f = Math.ceil(f0 / step) * step; f <= f1 && out.length < 400; f += step) {
        out.push({ tick: tickOf(timeOfFrame(p, f - p.tc)), label: framesToTc(f, p.rate) });
      }
      return out;
    };
  };

  // ---------- Adding, linking, removing ----------

  /** Add Video…: a file from this computer becomes the project's picture. */
  async function add() {
    if (!d.canEdit()) { d.toast("Only people who can edit the project can add its video."); return; }
    const got = await pic.choose();
    if (!got) return;
    const probe = await pic.probe(got.file);
    if (!probe) return;
    const { video, rate: r } = pic.describe(got.file, probe, d.user());
    model.setVideo(video, r);
    try { await pic.attach(got.file, video, got.handle); } catch (e) {
      // Remembering the file for next time failed (private window, full storage): it still plays now.
      console.warn("attach video", e);
      await pic.attach(got.file, video, null).catch(() => {});
    }
    // No sheet now (Leo 2026-10-28: "dont bring share window right away"): sharing is in the track's menu, and nothing uploads before Share Copy.
    d.toast(`${video.name} is on the picture track, ${rateLabel(r)}, starting ${framesToTc(video.tc, r)}. Your original stays on this computer${pic.canShare() ? "; to show it to collaborators, choose Share Picture Copy… in the track's menu" : ""}.`);
    d.invalidate();
  }

  // ---------- Sharing a copy (section B) ----------

  /** The Share the Picture sheet: what Share Copy uploads and why. */
  function openShare() {
    const v = model.video();
    if (!v || !d.canEdit() || !pic.canShare() || model.videoCopy()) return;
    sharingSheet = v.id;
    sheet.bump();
  }
  function closeShare() { sharingSheet = null; sheet.bump(); }
  /** What the sheet shows: the file, and about how big the copy is (1.2 Mbps at 720p). */
  function shareInfo() {
    const v = model.video();
    if (!v || sharingSheet !== v.id) return null;
    const lines = Math.min(720, v.h), mb = (v.dur * 1.2e6 * Math.max(0.25, (lines * lines * 16) / 9 / (1280 * 720))) / 8 / 1e6;
    return { name: v.name, size: fmtSize(v.size), rate: rateLabel(model.videoRate()), lines, copy: fmtSize(Math.max(1e6, mb * 1e6)), length: v.dur < 90 ? `${Math.max(1, Math.round(v.dur))}-second` : `${Math.round(v.dur / 60)}-minute` };
  }
  function shareCopy() {
    closeShare();
    void pic.shareCopy(d.user());
  }
  /** Stop Sharing: collaborators without the file see the picture track empty again. */
  async function stopSharing() {
    if (!model.videoCopy() || !d.canEdit()) return;
    const yes = await askConfirm({ title: "Stop sharing the picture?", message: "Collaborators who don't have the video file stop seeing the picture. Their audio plays as normal. You can share it again later.", ok: "Stop Sharing", danger: true });
    if (yes) { model.setVideoCopy(null); d.invalidate(); }
  }
  /** Ask Ana to Share: puts this person on the video's list of askers. */
  function askToShare() {
    if (!d.canEdit()) return;
    model.askForVideoCopy(d.user());
    d.invalidate();
  }
  /** People who asked for the picture, for someone who can share it and hasn't said Not Now to them. */
  function asking(): string[] {
    const v = model.video(), asks = model.videoAsks();
    if (!v || !asks.length || !d.canEdit() || !pic.canShare() || model.videoCopy() || pic.sharing) return [];
    let seen = 0;
    try { seen = Number(localStorage.getItem(`daw.pictureAsks.${v.id}`) ?? 0); } catch { /* private window */ }
    return asks.length > seen ? asks.filter((u) => u !== d.user()) : [];
  }
  function notNowToAsks() {
    const v = model.video();
    if (!v) return;
    try { localStorage.setItem(`daw.pictureAsks.${v.id}`, String(model.videoAsks().length)); } catch { /* private window */ }
    d.invalidate();
  }

  /** Link Video…: this person's copy of the project's video. A different file can replace it, for everyone. */
  async function link() {
    const v = model.video();
    if (!v) return add();
    const got = await pic.choose();
    if (!got) return;
    if (pic.matches(got.file, v)) { await pic.attach(got.file, v, got.handle); d.invalidate(); return; }
    const probe = await pic.probe(got.file);
    if (!probe) return;
    const theirs = rateLabel(model.videoRate()), mine = pic.describe(got.file, probe, d.user());
    if (!d.canEdit()) {
      d.toast(`This file doesn't match: ${fmtSize(got.file.size)}, ${rateLabel(mine.rate)}. The project's video is ${v.name}, ${fmtSize(v.size)}, ${theirs}.`);
      return;
    }
    const yes = await askConfirm({
      title: "This file doesn't match",
      message: `${got.file.name} is ${fmtSize(got.file.size)}, ${rateLabel(mine.rate)}. The project's video is ${v.name}, ${fmtSize(v.size)}, ${theirs}. Replacing it changes the picture for everyone in the project.`,
      ok: "Replace Project's Video", cancel: "Cancel",
    });
    if (yes && !locked("a new cut")) await replaceWith(got.file, got.handle, mine);
  }

  async function replace() {
    if (!d.canEdit() || locked("a new cut")) return;
    const got = await pic.choose();
    if (!got) return;
    const probe = await pic.probe(got.file);
    if (probe) await replaceWith(got.file, got.handle, pic.describe(got.file, probe, d.user()));
  }
  /** A new cut: it plays from now on, and the one before stays in the header's list of cuts. */
  async function replaceWith(file: File, handle: Parameters<PictureTrack["attach"]>[2], next: { video: Video; rate: Rate }) {
    const before = model.video();
    model.addVideoVersion(next.video, next.rate);
    await pic.attach(file, next.video, handle);
    const list = model.videoVersions(), was = before ? list.findIndex((x) => x.v.id === before.id) : -1;
    d.toast(`The picture is now ${versionLabel(next.video, list.length - 1)}, ${next.video.name}.${was >= 0 ? ` ${versionLabel(list[was].v, was)} stays in the list of cuts.` : ""} Everyone else links their copy of it.`);
    d.invalidate();
  }

  // ---------- Cuts of the picture, Lock, guide audio ----------

  /** The header's list of cuts, oldest first. */
  function versions() {
    const now = model.video()?.id;
    return model.videoVersions().map((x, i) => ({ id: x.v.id, label: versionLabel(x.v, i), name: x.v.name, playing: x.v.id === now, shared: !!x.copy }));
  }
  /** Plays another cut, with its own cut marks and shared copy. */
  function useVersion(id: string) {
    if (!d.canEdit() || id === model.video()?.id || locked("switching cuts")) return;
    model.useVideoVersion(id);
    void pic.refresh();
    d.invalidate();
  }
  function versionItems(): MenuEntry[] {
    const ro = !d.canEdit();
    return [
      ...versions().map((x) => ({ id: `pic-cut-${x.id}`, label: `${x.label} · ${x.name}`, checked: x.playing, disabled: ro, run: () => useVersion(x.id) })),
      "-",
      { id: "pic-cut-new", label: "Add New Cut…", disabled: ro, run: () => void replace(), gesture: true },
    ];
  }
  /** Lock: Spot Video, Frame Rate, new cuts and removing the track wait until it's unlocked, for everyone. */
  function toggleLock() {
    if (!d.canEdit() || !model.video()) return;
    model.setVideoLocked(!model.videoLocked());
    d.invalidate();
  }
  /** + Guide audio: the video's own sound as a new track first in the song, lined up with the picture. */
  async function addGuide() {
    const v = model.video();
    if (!v || !d.canEdit()) return;
    const g = model.videoGuide();
    if (g) { d.toast(`${model.track(g)?.name ?? "The guide track"} already has this cut's sound.`); return; }
    if (pic.source !== "original") { d.toast(`The guide audio comes from the video file: link ${v.name} first${pic.source === "copy" ? " (the shared copy has no sound)" : ""}.`); return; }
    const file = await pic.readSound();
    if (!file || model.video()?.id !== v.id) return;
    const track = await d.importGuide(file, Math.round(tickOf(model.videoAt())));
    if (!track) return;
    model.setVideoGuide(track);
    d.toast(`${file.name.replace(/\.wav$/, "")} is the first track. It moves with Spot Video.`);
    d.invalidate();
  }

  async function remove() {
    const v = model.video();
    if (!v || !d.canEdit() || locked("removing it")) return;
    const yes = await askConfirm({ title: "Remove the picture track?", message: `${v.name} leaves the project for everyone. Your audio stays as it is, and the file stays on your computer.`, ok: "Remove", danger: true });
    if (!yes) return;
    model.setVideo(null);
    await pic.unlink();
    d.invalidate();
  }

  // ---------- Spot, offsets, Go to Timecode ----------

  async function setOffset() {
    const v = await askText({ title: "Picture offset for you", label: "Frames: positive shows the picture later, negative earlier", value: String(pic.offset), ok: "Set Offset" });
    if (v === null) return;
    const n = Number(v.replace(",", "."));
    if (!Number.isFinite(n) || Math.abs(n) > 1000) { d.toast("Couldn't set the offset: type a number of frames, such as 2 or -1."); return; }
    pic.setOffset(n);
    d.invalidate();
  }

  /** Spot Video…: where the picture's first frame plays, as a song position or a time. */
  async function spotVideo() {
    if (!d.canEdit() || locked("Spot Video")) return;
    const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
    const now = fmtBars(tickOf(model.videoAt()), tpb, beat);
    const v = await askText({ title: "Start the picture at", label: "A song position (bars.beats.sixteenths) or a time (minutes:seconds)", value: now, ok: "Spot" });
    if (v === null) return;
    let sec: number | null = null;
    const m = /^(\d+):(\d+(?:\.\d+)?)$/.exec(v.trim());
    if (m) sec = Number(m[1]) * 60 + Number(m[2]);
    else { const t = parseBars(v, tpb, beat); if (t !== null) sec = secOf(t); }
    if (sec === null) { d.toast(`Couldn't read “${v}”. Type a position such as 3.1.1, or a time such as 0:04.5.`); return; }
    // The guide track's clips move with the picture, in the same undo step.
    const g = model.videoGuide(), shift = Math.round(tickOf(sec) - tickOf(model.videoAt()));
    const moves = g && shift ? model.clips().filter((c) => c.span.t === g).map((c) => ({ id: c.id, span: { ...c.span, s: Math.max(0, c.span.s + shift) } })) : [];
    const at = sec;
    d.undoGroup(() => { model.setVideoAt(at); if (moves.length) model.placeClips(moves); });
    d.invalidate();
  }

  async function goTo() {
    if (!model.video()) return;
    const r = model.videoRate();
    const v = await askText({ title: "Go to timecode", label: "Timecode (HH:MM:SS:FF)", value: pic.tc(secOf(d.playhead())), ok: "Go" });
    if (v === null) return;
    const f = tcToFrames(v, r);
    const t = f === null ? null : timeOfFrame(shared(), f - (model.video()?.tc ?? 0));
    if (t === null || t < 0) { d.toast(`Couldn't go to “${v}”: ${f === null ? `type a timecode such as ${framesToTc(model.video()!.tc, r)}` : "that's before the start of the song"}.`); return; }
    d.locate(tickAt(t));
  }

  function openSpot() {
    const sel = d.selected();
    if (!model.video() || sel.length !== 1) { d.toast("Select one clip to spot it to a timecode."); return; }
    spotting = sel[0].id;
    sheet.bump();
  }
  function closeSpot() { spotting = null; sheet.bump(); }
  /** The clip's start as a timecode, and the frame inside it that should land there. */
  function spotInfo() {
    if (!spotting || !model.video()) return null;
    const c = model.clips().find((x) => x.id === spotting);
    if (!c) return null;
    // The playhead inside the clip (on the door's impact, say): the sync point there, to the sample.
    const ph = d.playhead(), into = ph > c.span.s && ph < c.span.s + model.lengthTicks(c) ? (secOf(ph) - secOf(c.span.s)) * model.videoRate().fps : null;
    return { id: c.id, name: c.name, start: tcOfTick(c.span.s), playhead: tcOfTick(ph), syncAtPlayhead: into === null ? null : framesToLength(into, model.videoRate()) };
  }
  const tcOfTick = (tick: number) => framesToTc((model.video()?.tc ?? 0) + frameAt(shared(), secOf(tick)), model.videoRate());
  /** Places the clip so its sync point (frames into it) lands on `startTc`. Returns an error to show, or null. */
  function spot(id: string, startTc: string, syncTc: string): string | null {
    const r = model.videoRate(), v = model.video();
    if (!v) return "There's no picture in this project.";
    const f = tcToFrames(startTc, r), sp = syncTc.trim() ? lengthToFrames(syncTc, r) : 0;
    if (f === null) return `Type the start as a timecode, such as ${framesToTc(v.tc, r)}.`;
    if (sp === null) return "Type the sync point as a timecode into the clip, such as 00:00:00:03 or 00:00:00:03.50, or in milliseconds, such as 125 ms.";
    const t = timeOfFrame(shared(), f - v.tc) - sp / r.fps;
    if (t < 0) return "That would put the clip before the start of the song.";
    d.moveClips([{ id, s: tickAt(t) }], true);
    closeSpot();
    return null;
  }

  /** Option+arrows: the selected clips (or the playhead) by one frame. */
  function nudgeFrame(dir: number) {
    if (!model.video()) return;
    const sel = d.selected();
    if (!sel.length) { d.locate(byFrame(d.playhead(), dir)); return; }
    if (!d.canEdit()) return;
    if (sel.some((c) => byFrame(c.s, dir) === c.s)) return; // the first clip is at the start of the song
    d.moveClips(sel.map((c) => ({ id: c.id, s: byFrame(c.s, dir) })));
  }
  /**
   * `dir` frames on from `tick`: from a frame's start to the next frame's
   * start, so repeated nudges stay on frames; from between frames, by a
   * frame's length. Never before the start of the song.
   */
  function byFrame(tick: number, dir: number): number {
    const p = shared(), x = (secOf(tick) - p.at) * p.rate.fps, f = Math.round(x);
    const onFrame = Math.abs(tickOf(timeOfFrame(p, f)) - tick) < 1;
    const to = onFrame ? tickAt(timeOfFrame(p, f + dir)) : Math.round(tick + dir * tickOf(1 / p.rate.fps));
    return Math.max(0, to);
  }

  // ---------- Snapping ----------

  /** The start of the frame nearest `tick`. */
  function snapFrame(tick: number): number {
    const p = shared(), f = Math.round((secOf(tick) - p.at) * p.rate.fps);
    return Math.max(0, tickAt(timeOfFrame(p, f)));
  }
  /** A cut mark within a few pixels of `tick`, or null. */
  function nearCut(tick: number): number | null {
    const v = model.video();
    if (!v) return null;
    // Without this person's offset: an edit snapped to a cut lands on the same frame for everyone.
    const at = model.videoAt(), range = CUT_SNAP_PX / d.pxPerTick();
    let best: number | null = null;
    for (const c of model.videoCuts()) {
      const t = tickAt(at + c);
      if (Math.abs(t - tick) <= range && (best === null || Math.abs(t - tick) < Math.abs(best - tick))) best = t;
    }
    return best;
  }

  // ---------- Menus ----------

  function rateItems(): MenuEntry[] {
    const now = rateId(model.videoRate());
    return RATES.map((r) => ({ id: `rate-${r.id}`, label: r.label, checked: r.id === now, disabled: !d.canEdit() || model.videoLocked(), run: () => setRate(r.rate) }));
  }
  function setRate(r: Rate) {
    if (!d.canEdit() || locked("the frame rate")) return;
    model.setVideoRate(r);
    d.invalidate();
  }
  function menu(): MenuEntry[] {
    const v = model.video();
    if (!v) return [];
    const ro = !d.canEdit(), linked = pic.state === "linked", lock = model.videoLocked();
    const shown = pic.mode !== "hidden";
    return [
      { id: "pic-window", label: shown ? "Hide Picture Window" : "Show Picture Window", keys: keyLabel("Alt+V"), run: () => toggleWindow() },
      { id: "pic-dock", label: pic.mode === "dock" ? "Float Picture Window" : "Dock in Detail View", run: () => pic.setMode(pic.mode === "dock" ? "float" : "dock") },
      { id: "pic-pop", label: "Pop Out to Its Own Window", disabled: !linked, run: () => { pic.popOut(); }, gesture: true },
      "-",
      { id: "pic-spot", label: "Spot Video…", disabled: ro || lock, run: () => void spotVideo() },
      { id: "pic-offset", label: `Offset for You… (${pic.offset} frame${Math.abs(pic.offset) === 1 ? "" : "s"})`, run: () => void setOffset() },
      { id: "pic-rate", label: `Frame Rate (${rateLabel(model.videoRate())})`, items: rateItems() },
      { id: "pic-goto", label: "Go to Timecode…", keys: keyLabel("Alt+G"), run: () => void goTo() },
      { id: "pic-lock", label: lock ? "Unlock Picture" : "Lock Picture", disabled: ro, run: () => toggleLock() },
      "-",
      { id: "pic-cuts", label: `Cut (${versions().find((x) => x.playing)?.label ?? ""})`, items: versionItems() },
      { id: "pic-guide", label: "Add Guide Audio from Video", disabled: ro || !!model.videoGuide() || pic.source !== "original" || pic.guiding !== null, run: () => void addGuide() },
      model.videoCopy()
        ? { id: "pic-stop-share", label: "Stop Sharing the Picture…", disabled: ro, run: () => void stopSharing() }
        : { id: "pic-share", label: pic.sharing ? "Sharing the Picture…" : "Share Picture Copy…", disabled: ro || !pic.canShare() || !!pic.sharing, run: () => openShare() },
      pic.source === "original" ? { id: "pic-replace", label: "Replace with New Cut…", disabled: ro || lock, run: () => void replace(), gesture: true }
        : { id: "pic-link", label: pic.source === "copy" ? "Link Your Original…" : "Link Video…", run: () => void link(), gesture: true },
      { id: "pic-unlink", label: "Unlink on This Computer", disabled: pic.source !== "original", run: () => void pic.unlink() },
      { id: "pic-remove", label: "Remove Picture Track", danger: true, disabled: ro || lock, run: () => void remove() },
    ];
  }
  function toggleWindow() {
    if (!model.video()) return;
    pic.setMode(pic.mode === "hidden" ? "float" : "hidden");
  }

  return {
    addRow, draw, rulerTc, add, link, replace, remove, setOffset, spotVideo, goTo, openSpot, closeSpot, spotInfo, spot,
    nudgeFrame, snapFrame, nearCut, menu, rateItems, setRate, toggleWindow, sheet, secOf, tickOf,
    versions, useVersion, versionItems, toggleLock, addGuide,
    openShare, closeShare, shareInfo, shareCopy, stopSharing, askToShare, asking, notNowToAsks,
    me: () => d.user(), nameOf: d.nameOf,
    spotting: () => spotting,
  };
}
export type PictureEdit = ReturnType<typeof createPictureEdit>;
