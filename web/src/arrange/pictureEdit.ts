// The picture track on the timeline (video design, sections A to C): its row
// and filmstrip, timecode on the ruler and in the toolbar, adding, linking and
// removing the video, sharing a copy with collaborators (section B), Spot,
// Go to Timecode, nudging by a frame, and snapping to frames and cuts; the
// header's cuts of the picture (v11, v12), Lock and the guide track made from
// the video's own sound; Set Picture Timecode, the picture window's sizes and
// overlay, going from cut mark to cut mark, head and tail pops with the
// 2-pop check, and Conform to a new cut (picture research 2026-10-29,
// ./conform.ts). ./video.ts plays the file; main.tsx passes what this needs,
// as for ./autoEdit.ts.

import type { Spot2D } from "./collab";
import { askConfirm, askForm, askText } from "../ui/ask";
import { signal } from "../ui/store";
import type { PictureDraw, Row, RulerTc } from "./canvas";
import { versionLabel, type Model, type Video } from "./model";
import { FRAME_SLACK, frameAt, framesToLength, framesToTc, lengthToFrames, nearestRate, nominal, RATES, rateId, rateLabel, tcToFrames, timeOfFrame, type Picture, type Rate } from "./timecode";
import type { MenuEntry } from "./ui/ctx";
import { fmtSize, PictureTrack, type Overlay } from "./video";
import { isCodeName, readCode } from "./codePicture";
import { applyConform, compareCuts, findFlash, unchanged, type Comparison } from "./conform";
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
  /** Runs `fn` as one undo step, named `name` in Undo History. */
  undoGroup: (fn: () => void, name?: string) => void;
  /** The selected range of time, if any. */
  range: () => { s: number; e: number } | null;
  /** Puts `file` (one frame of tone) at each tick on a new track named `name` under the guide track (or first), spotted; returns the track. */
  importPops: (file: File, ticks: number[], name: string, markers: { tick: number; name: string }[]) => Promise<string | null>;
  /** Imports a guide track's file at `tick` as a new track first in the song; returns the track, or null. */
  importGuide: (file: File, tick: number) => Promise<string | null>;
  /** A comment at the frame shown (the picture window's Add Comment Here), and whether this person may comment. */
  /** A comment at the heard frame; with `spot`, on that spot of the picture (Ask Agent its main button with `ask`). */
  commentHere: (spot?: Spot2D, ask?: boolean) => void; canComment: () => boolean;
  /** A command's key in the chosen key set, as menus write it. */
  keyOf: (id: string) => string | undefined;
  /** In the Togeda window on a Mac: its web view can't pop the picture out or keep it on top (no window.open there). */
  inApp: boolean;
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
    if (pic.fetching !== null) return `Downloading the ${v.src ? "picture from its link" : "shared picture"}${pic.fetching ? `, ${Math.round(pic.fetching * 100)}%` : ""}. The audio plays as normal.`;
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
      thumb: (tick, w, h) => {
        // One picture per tile: the tile's first frame, rounded to a whole number of frames so scrolling reuses them.
        const f = Math.max(0, Math.floor((tick - s) * framesPerTick + FRAME_SLACK));
        return pic.thumb(f, w, h);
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
    if (isCodeName(got.file.name)) return addCode(got.file, got.handle, false);
    const probe = await pic.probe(got.file);
    if (!probe) return offerCopy();
    await addFile(got.file, got.handle, probe);
  }
  /** A video file as the project's picture (Add Video…, a link, a playable copy): the first cut, or a new one. */
  async function addFile(file: File, handle: Parameters<PictureTrack["attach"]>[2], probe: NonNullable<Awaited<ReturnType<PictureTrack["probe"]>>>, src?: string) {
    const described = pic.describe(file, probe, d.user());
    if (src) described.video.src = src;
    if (model.video()) { if (!locked("a new cut")) await replaceWith(file, handle, described); return; }
    const { video, rate: r } = described;
    model.setVideo(video, r);
    try { await pic.attach(file, video, handle); } catch (e) {
      // Remembering the file for next time failed (private window, full storage): it still plays now.
      console.warn("attach video", e);
      await pic.attach(file, video, null).catch(() => {});
    }
    // No sheet now (Leo 2026-10-28: "dont bring share window right away"): sharing is in the track's menu, and nothing uploads before Share Copy.
    d.toast(`${video.name} is on the picture track, ${rateLabel(r)}, starting ${framesToTc(video.tc, r)}. ${src ? "Everyone in the project downloads it from the link" : "Your original stays on this computer"}${pic.canShare() ? "; to show it to collaborators, choose Share Picture Copy… in the track's menu" : ""}.`);
    d.invalidate();
  }

  /**
   * Video from Link… (rec 12): an https address of a video file. The Togeda app downloads it into the project's
   * folder; a browser only from a site that allows it. Everyone else downloads it from the same link. Players
   * (YouTube, Vimeo) are refused: they don't hand out the file.
   */
  async function addFromLink() {
    if (!d.canEdit()) { d.toast("Only people who can edit the project can add its video."); return; }
    if (model.video() && locked("a new cut")) return;
    const text = await askText({ title: model.video() ? "New cut from a link" : "Video from a link", label: "The address of an .mp4, .mov, .webm or .mkv file (https)", value: "", ok: "Download", max: 2000 });
    if (!text) return;
    let url: URL;
    try { url = new URL(text.trim()); } catch { d.toast("That isn't a web address."); return; }
    if (url.protocol !== "https:") { d.toast("Use an https:// address."); return; }
    if (/(^|\.)(youtube\.com|youtu\.be|vimeo\.com)$/i.test(url.hostname)) {
      d.toast("YouTube and Vimeo play videos but don't hand out the file. Download it from there, or use a direct link to the file (Dropbox, Frame.io and a web server give one).");
      return;
    }
    // Dropbox's share pages give the file itself with dl=1.
    if (/(^|\.)dropbox\.com$/i.test(url.hostname)) url.searchParams.set("dl", "1");
    const last = decodeURIComponent(url.pathname.split("/").pop() ?? "").replace(/[\\/:*?"<>|\u0000-\u001f]/g, "_").trim().slice(0, 200);
    if (!/\.(mp4|m4v|mov|webm|mkv)$/i.test(last)) { d.toast("The link doesn't end in a video file's name (.mp4, .mov, .webm or .mkv). Use the file's own address."); return; }
    d.toast(`Downloading ${last}…`);
    const got = await pic.fetchLink(url.href, last);
    if (!(got instanceof File)) { d.toast(`Couldn't download ${last}: ${got.error}.`); return; }
    const probe = await pic.probe(got);
    if (!probe) return offerCopy();
    await addFile(got, null, probe, url.href);
  }
  /** After probe turned a file down in the Togeda window: offers Make Playable Copy… at once (rec 11). */
  async function offerCopy() {
    const name = pic.unplayable;
    if (!name || !pic.makeCopy) return;
    const yes = await askConfirm({ title: `Make a playable copy of ${name}?`, message: "Togeda makes an H.264 copy with the same frames and timecode in the project's Picture folder. You choose the file again so the app can read it.", ok: "Make Playable Copy…", cancel: "Not Now" });
    if (yes) await makePlayable();
  }
  /** Make Playable Copy… (rec 11): the Togeda app writes an H.264 copy of a video into Picture/ and it becomes the picture. */
  async function makePlayable() {
    if (!pic.makeCopy || !d.canEdit()) return;
    const got = await pic.makeCopy();
    if (!got) return;
    if (!(got instanceof File)) { d.toast(`Couldn't make the copy: ${got.error}.`); return; }
    const probe = await pic.probe(got);
    if (probe) await addFile(got, null, probe);
  }

  /**
   * An animated SVG or an HTML page as the picture (recs 14-17): its text goes into the project, so everyone has
   * it; `asCut` adds it as a new cut, as Replace with New Cut does for a video.
   */
  async function addCode(file: File, handle: Parameters<PictureTrack["attachCode"]>[1], asCut: boolean) {
    const r = readCode(file.name, await file.text());
    if ("error" in r) { d.toast(`Can't use ${file.name}: ${r.error}.`); return; }
    const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
    const video: Video = { id, name: file.name.slice(0, 255), size: r.text.length, dur: r.dur, w: r.w, h: r.h, tc: 0, by: d.user(), code: r.kind };
    const rate = nearestRate(r.fps);
    const before = model.video();
    model.setVideoCode(id, r.text);
    if (asCut && before) model.addVideoVersion(video, rate); else model.setVideo(video, rate);
    if (r.cuts.length) model.setVideoCuts(id, r.cuts);
    pic.attachCode(video, handle);
    const what = r.kind === "svg" ? "animation" : "page";
    d.toast(`${video.name} is on the picture track, ${rateLabel(rate)}, ${r.dur < 90 ? `${Math.round(r.dur * 10) / 10} seconds` : `${Math.round(r.dur / 60)} minutes`}. The ${what} is in the project, so everyone sees it${handle ? "; saving the file updates it" : ""}.`);
    d.invalidate();
  }
  /** Update from File…: a code picture's file again (a browser that keeps the file then watches it for saves). */
  async function updateCode() {
    const v = model.video();
    if (!v?.code || !d.canEdit()) return;
    const got = await pic.choose();
    if (!got) return;
    if (!isCodeName(got.file.name)) { d.toast(`${got.file.name} isn't an .svg or .html file: choose Replace with New Cut… for a video.`); return; }
    const r = readCode(got.file.name, await got.file.text());
    if ("error" in r) { d.toast(`Can't use ${got.file.name}: ${r.error}.`); return; }
    // Read it again: a collaborator may have changed the cut while the file was picked and read.
    const now = model.video();
    if (now?.id !== v.id) { d.toast(`The picture changed while ${got.file.name} was read: choose Update from File… again.`); return; }
    model.setVideoCode(v.id, r.text);
    model.updateVideo({ ...now, code: r.kind, dur: r.dur, w: r.w, h: r.h, size: r.text.length });
    model.setVideoRate(nearestRate(r.fps));
    model.setVideoCuts(v.id, r.cuts); // none in the new file: the old marks go (the running code may report its own)
    pic.attachCode(model.video() ?? now, got.handle);
    d.toast(got.handle ? `${v.name} is updated, and saving ${got.file.name} updates it again while the project is open here.` : `${v.name} is updated from ${got.file.name}.`);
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
    if (v.code) return updateCode();
    const got = await pic.choose();
    if (!got) return;
    if (pic.matches(got.file, v)) { await pic.attach(got.file, v, got.handle); d.invalidate(); return; }
    const probe = await pic.probe(got.file);
    if (!probe) return offerCopy();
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
    if (isCodeName(got.file.name)) return addCode(got.file, got.handle, true);
    const probe = await pic.probe(got.file);
    if (probe) await replaceWith(got.file, got.handle, pic.describe(got.file, probe, d.user()));
    else await offerCopy();
  }
  /** A new cut: it plays from now on, and the one before stays in the header's list of cuts. */
  async function replaceWith(file: File, handle: Parameters<PictureTrack["attach"]>[2], next: { video: Video; rate: Rate }) {
    const before = model.video();
    model.addVideoVersion(next.video, next.rate);
    await pic.attach(file, next.video, handle);
    const list = model.videoVersions(), was = before ? list.findIndex((x) => x.v.id === before.id) : -1;
    d.toast(`The picture is now ${versionLabel(next.video, list.length - 1)}, ${next.video.name}.${was >= 0 ? ` ${versionLabel(list[was].v, was)} stays in the list of cuts. Togeda compares the two and shows what changed.` : ""} Everyone else links their copy of it.`);
    d.invalidate();
    if (before && was >= 0) void compareWhenRead(before.id, next.video.id);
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
      ...versions().map((x) => ({ id: `pic-cut-${x.id}`, label: `${x.label} · ${x.name}`, checked: x.playing, disabled: ro, edit: true, run: () => useVersion(x.id) })),
      "-",
      { id: "pic-cut-new", label: "Add New Cut…", disabled: ro, edit: true, run: () => void replace(), gesture: true },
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
    const yes = await askConfirm({ title: "Delete the picture track?", message: `${v.name} leaves the project for everyone. Your audio stays as it is, and the file stays on your computer.`, ok: "Delete", danger: true });
    if (!yes) return;
    // The dialog waited: someone may have switched cuts or locked the picture meanwhile.
    if (model.video()?.id !== v.id || !d.canEdit() || locked("removing it")) return;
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
    const now = model.barsText(tickOf(model.videoAt()));
    const v = await askText({ title: "Start the picture at", label: "A bar position (bars.beats.sixteenths) or a time (minutes:seconds)", value: now, ok: "Spot" });
    if (v === null) return;
    let sec: number | null = null;
    const m = /^(\d+):(\d+(?:\.\d+)?)$/.exec(v.trim());
    if (m) sec = Number(m[1]) * 60 + Number(m[2]);
    else { const t = model.parseBarsText(v); if (t !== null) sec = secOf(t); }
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
    if (t === null || t < 0) { d.toast(`Couldn't go to “${v}”: ${f === null ? `type a timecode such as ${framesToTc(model.video()!.tc, r)}` : "that's before the start of the project"}.`); return; }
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
    const c = model.clipById(spotting);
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
    if (t < 0) return "That would put the clip before the start of the project.";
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
  /** The picture track's setup, in parts: the right-click menu (menu) and File › Picture in the Mac's menu bar (setupItems) put them together. */
  function setupParts() {
    const ro = !d.canEdit(), lock = model.videoLocked();
    const place: MenuEntry[] = [
      { id: "pic-spot", label: "Spot Video…", disabled: ro || lock, run: () => void spotVideo() },
      { id: "pic-offset", label: `Offset for You… (${pic.offset} frame${Math.abs(pic.offset) === 1 ? "" : "s"})`, run: () => void setOffset() },
      { id: "pic-rate", label: `Frame Rate (${rateLabel(model.videoRate())})`, items: rateItems() },
    ];
    const timecode: MenuEntry[] = [
      { id: "pic-settc", label: "Set Picture Timecode…", disabled: ro || lock, run: () => void setTimecode() },
      { id: "pic-lock", label: "Lock Picture", checked: lock, disabled: ro, edit: true, run: () => toggleLock() },
    ];
    const sections: MenuEntry = { id: "pic-sections", label: d.range() ? "Sections from Cut Marks in Selection" : "Sections from Cut Marks", disabled: ro || !model.videoCuts().length, run: () => void sectionsFromCuts() };
    const rest: MenuEntry[] = [
      cutMenu(),
      // While a comparison runs the item waits (the info bar says what it compares); it isn't a status line.
      { id: "pic-compare", label: "Compare with Earlier Cut and Conform…", disabled: ro || versions().length < 2 || !!comparing, edit: true, run: () => void compare() },
      { id: "pic-pops", label: "Add Head and Tail Pops…", disabled: ro || !!model.videoPops(), run: () => void addPops() },
      { id: "pic-pop-check", label: "Check 2-Pop Sync", disabled: !model.videoPops(), run: () => void checkPops() },
      { id: "pic-guide", label: "Add Guide Audio from Video", disabled: ro || !!model.videoGuide() || pic.source !== "original" || pic.guiding !== null, run: () => void addGuide() },
      model.videoCopy()
        ? { id: "pic-stop-share", label: "Stop Sharing the Picture…", disabled: ro, run: () => void stopSharing() }
        : { id: "pic-share", label: "Share Picture Copy…", disabled: ro || !pic.canShare() || !!pic.sharing, run: () => openShare() },
      pic.source === "original" ? { id: "pic-replace", label: "Replace with New Cut…", disabled: ro || lock, run: () => void replace(), gesture: true }
        : pic.source === "code" ? { id: "pic-update", label: "Update from File…", disabled: ro || lock, run: () => void updateCode(), gesture: true }
        : { id: "pic-link", label: pic.source === "copy" ? "Link Your Original…" : "Link Video…", run: () => void link(), gesture: true },
      { id: "pic-cut-link", label: "New Cut from Link…", disabled: ro || lock || !!model.video()?.code, run: () => void addFromLink() },
      ...(pic.makeCopy ? [{ id: "pic-playable", label: "Make Playable Copy…", disabled: ro || lock, run: () => void makePlayable() }] : []),
      { id: "pic-unlink", label: "Unlink on This Computer", disabled: pic.source !== "original", run: () => void pic.unlink() },
      { id: "pic-remove", label: "Delete Picture Track", danger: true, disabled: ro || lock, run: () => void remove() },
    ];
    return { place, timecode, sections, rest };
  }
  /** Picture Cut ▸: the cuts (the one playing checked), adding a new one, comparing. "Picture Cut", so it isn't read as the clipboard's Cut. */
  function cutMenu(): MenuEntry {
    return { id: "pic-cuts", label: "Picture Cut", items: versionItems() };
  }
  /**
   * The picture track's right-click menu: what's used while working (the window, cut marks, the cut, spotting,
   * the lock, sharing), then Delete. The one-time setup (timecode, offset, frame rate, pops, guide audio,
   * linking) is in File › Picture ▸ (the Mac's menu bar; More in a browser).
   */
  function menu(): MenuEntry[] {
    if (!model.video()) return [];
    const shown = pic.mode !== "hidden";
    const p = setupParts();
    const by = (id: string) => [...p.place, ...p.timecode, ...p.rest].find((e) => e !== "-" && e.id === id)!;
    return [
      { id: "pic-window", label: shown ? "Hide Picture Window" : "Show Picture Window", keys: d.keyOf("picture-window"), run: () => toggleWindow() },
      { id: "pic-dock", label: pic.mode === "dock" ? "Float Picture Window" : "Dock in Detail View", run: () => pic.setMode(pic.mode === "dock" ? "float" : "dock") },
      "-",
      { id: "pic-cut-next", label: "Go to Next Cut Mark", keys: d.keyOf("cut-next"), run: () => goToCut(1) },
      { id: "pic-cut-prev", label: "Go to Previous Cut Mark", keys: d.keyOf("cut-prev"), run: () => goToCut(-1) },
      "-",
      cutMenu(), by("pic-compare"), by("pic-spot"), by("pic-lock"),
      "-",
      by(model.videoCopy() ? "pic-stop-share" : "pic-share"),
      "-",
      by("pic-remove"),
    ];
  }
  /** File › Picture in the Mac's menu bar: the setup only (the window is in Window, going to cut marks in Transport). */
  function setupItems(): MenuEntry[] {
    if (!model.video()) return [];
    const p = setupParts();
    return [...p.place, ...p.timecode, "-", p.sections, "-", ...p.rest];
  }
  function toggleWindow() {
    if (!model.video()) return;
    pic.setMode(pic.mode === "hidden" ? "float" : "hidden");
  }


  // ---------- Set Picture Timecode (Pro Tools' Current Timecode Position) ----------

  /**
   * For a picture without a timecode track (it reads 00:00:00:00), or with the
   * wrong one: the timecode of the frame at the playhead, read off its
   * burn-in, or of the first frame. Only the labels change; nothing moves.
   */
  async function setTimecode() {
    const v = model.video();
    if (!v || !d.canEdit() || locked("Set Picture Timecode")) return;
    const r = model.videoRate(), f = frameAt(shared(), secOf(d.playhead())), frames = Math.max(1, Math.round(v.dur * r.fps));
    const at = f >= 0 && f < frames ? f : 0;
    const text = await askText({
      title: "Set picture timecode",
      label: at ? `The frame at the playhead (frame ${at + 1} of the picture) is` : "The picture's first frame is",
      value: framesToTc(v.tc + at, r), ok: "Set Timecode",
    });
    if (text === null) return;
    const n = tcToFrames(text, r);
    if (n === null) { d.toast(`Couldn't read “${text}”. Type a timecode such as 01:00:00:00.`); return; }
    const day = nominal(r.fps) * 86400, tc = (((n - at) % day) + day) % day;
    if (model.video()?.id !== v.id) return;
    d.undoGroup(() => model.setVideoTc(tc), "Set Picture Timecode");
    d.toast(`The picture now starts at ${framesToTc(tc, r)}. Nothing moved: the timecode on the ruler, the toolbar and in exports follows.`);
    d.invalidate();
  }

  // ---------- The picture window: sizes, full screen, on top, overlay ----------

  /** Full Screen for the floating or docked picture (Esc goes back). */
  function fullScreen() {
    if (pic.mode === "popout") { d.toast("Double-click the picture in its own window (or press F there) for full screen."); return; }
    if (pic.mode === "hidden") pic.setMode("float");
    pic.fullScreen(document.querySelector<HTMLElement>("[data-picture-host]"));
  }
  /** Pop Out on another display than this one, filling its free area (Chrome and Edge ask once). */
  async function popToScreen() {
    const all = await PictureTrack.screens();
    const other = all.find((x) => !x.current);
    if (!other) {
      d.toast(all.length ? "Togeda finds only this display. Connect another one, or use Pop Out and drag the window." : "To put the picture on another display, allow Window Management for Togeda when the browser asks, or use Pop Out and drag the window there.");
      return;
    }
    if (await pic.popOut({ screen: other })) d.toast(`The picture is on ${other.label}. Double-click it there (or press F) for full screen.`);
  }
  /** How the timecode overlay looks; on or off is its own item beside this (Timecode Overlay ✓). */
  function overlayItems(): MenuEntry[] {
    const o = pic.overlay, set = (x: Partial<Overlay>) => pic.setOverlay(x);
    const sizes = [["small", "Small"], ["medium", "Medium"], ["large", "Large"]] as const;
    const boxes = [[0, "No Box"], [35, "Light Box"], [65, "Dark Box"], [100, "Black Box"]] as const;
    return [
      { id: "ov-top", label: "At the Top", checked: o.top, run: () => set({ top: true, on: true }) },
      { id: "ov-bottom", label: "At the Bottom", checked: !o.top, run: () => set({ top: false, on: true }) },
      "-",
      ...sizes.map(([z, label]) => ({ id: `ov-${z}`, label, checked: o.size === z, run: () => set({ size: z, on: true }) })),
      "-",
      ...boxes.map(([b, label]) => ({ id: `ov-box-${b}`, label, checked: o.box === b, run: () => set({ box: b, on: true }) })),
      "-",
      { id: "ov-bars", label: "Bar Position Under It", checked: o.bars, run: () => set({ bars: !o.bars, on: true }) },
    ];
  }
  /** The picture window's menu (right-click the picture, or its Window ▾): size, a comment at this frame, the overlay, where it sits. */
  /** The picture's menu; from a right-click on the picture, `spot` is where it was, for Add Comment Here… and Ask Agent Here…. */
  function windowItems(spot?: Spot2D): MenuEntry[] {
    const v = model.video();
    if (!v) return [];
    const linked = pic.state === "linked", w = pic.el.videoWidth || v.w || 960;
    const size = (k: number, label: string): MenuEntry => ({
      id: `pic-size-${k}`, label, disabled: !linked,
      checked: pic.mode === "float" && Math.abs(pic.box.w - Math.max(200, Math.round(w * k))) < 2,
      run: () => { pic.setMode("float"); pic.setBox({ ...pic.box, w: Math.max(200, Math.round(w * k)) }, true); },
    });
    const top = PictureTrack.canKeepOnTop();
    return [
      size(0.25, "Quarter Size"), size(0.5, "Half Size"), size(1, "Actual Size"), size(2, "Double Size"),
      { id: "pic-full", label: "Enter Full Screen", disabled: !linked, run: () => fullScreen(), gesture: true },
      "-",
      { id: "pic-comment", label: spot ? "Add Comment Here…" : "Add Comment Here", disabled: !d.canComment(), run: () => d.commentHere(spot) },
      ...(spot ? [{ id: "pic-ask", label: "Ask Agent Here…", disabled: !d.canComment(), run: () => d.commentHere(spot, true) }] : []),
      { id: "pic-pin", label: "Pin a Spot", checked: pic.pinning, disabled: !d.canComment() || !linked, run: () => pic.setPinning(!pic.pinning) },
      "-",
      { id: "ov-on", label: "Timecode Overlay", checked: pic.overlay.on, run: () => pic.setOverlay({ on: !pic.overlay.on }) },
      { id: "pic-overlay", label: "Overlay Style", items: overlayItems() },
      "-",
      { id: "pic-dock", label: pic.mode === "dock" ? "Float Picture Window" : "Dock in Detail View", run: () => pic.setMode(pic.mode === "dock" ? "float" : "dock") },
      { id: "pic-hide", label: "Hide Picture Window", run: () => pic.setMode("hidden") },
      // A browser only: the Mac app's web view has no other windows to put the picture in.
      ...(d.inApp ? [] : [
        "-" as const,
        { id: "pic-pop", label: "Pop Out to Its Own Window", disabled: !linked, run: () => { void pic.popOut(); }, gesture: true },
        { id: "pic-pop-screen", label: "Pop Out to Another Display", disabled: !linked || !("getScreenDetails" in window), run: () => void popToScreen(), gesture: true },
        { id: "pic-top", label: top ? "Keep on Top of Other Apps" : "Keep on Top (Chrome and Edge)", checked: pic.onTop, disabled: !linked || !top,
          run: () => { if (pic.onTop) pic.setMode("float"); else void pic.popOut({ top: true }); }, gesture: true },
      ]),
    ];
  }

  // ---------- Cut marks: going there, sections ----------

  /** The playhead to the next (or previous) cut mark, or the picture's first or last frame: Pro Tools' Tab on a video track. */
  function goToCut(dir: 1 | -1) {
    const v = model.video();
    if (!v) return;
    const at = model.videoAt(), ph = d.playhead();
    const stops = [0, ...model.videoCuts(), v.dur].map((c) => tickAt(at + c));
    const to = dir > 0 ? stops.find((t) => t > ph + 0.5) : [...stops].reverse().find((t) => t < ph - 0.5);
    if (to !== undefined) d.locate(to);
  }
  /** A section at each cut mark (in the selected time, if any), named Shot 1, Shot 2… after the shots of the picture. */
  async function sectionsFromCuts() {
    const v = model.video();
    if (!v || !d.canEdit()) return;
    const cuts = model.videoCuts();
    if (!cuts.length) { d.toast("There are no cut marks yet. They're found when someone who can edit links the video."); return; }
    const r = d.range(), at = model.videoAt();
    const have = new Set(model.markers().map((m) => m.tick));
    const add = [0, ...cuts].map((c, i) => ({ tick: tickAt(at + c), name: `Shot ${i + 1}` }))
      .filter((x) => (!r || (x.tick >= r.s && x.tick < r.e)) && !have.has(x.tick));
    if (!add.length) { d.toast(r ? "There's no cut mark without a section in the selected time." : "Every cut mark already has a section."); return; }
    if (add.length > 40 && !(await askConfirm({ title: `Add ${add.length} sections?`, message: "One at each cut mark. Select a range of time first to add them only there.", ok: "Add Sections" }))) return;
    d.undoGroup(() => { for (const x of add) model.addMarker(x.tick, x.name); }, "Sections from Cut Marks");
    d.toast(`${add.length} section${add.length === 1 ? "" : "s"}, one at each cut mark${r ? " in the selected time" : ""}, named after the shots: ${add[0].name}${add.length > 1 ? `, ${add[1].name}…` : ""}.`);
    d.invalidate(true);
  }

  // ---------- Head and tail pops (2-pop) ----------

  /** One frame of 1 kHz at −20 dBFS, mono, 24-bit, as the 2-pop is made. */
  function popFile(fps: number): File {
    const rate = model.rate(), n = Math.round(rate / fps), out = new DataView(new ArrayBuffer(44 + n * 3));
    const text = (o: number, t: string) => { for (let i = 0; i < t.length; i++) out.setUint8(o + i, t.charCodeAt(i)); };
    text(0, "RIFF"); out.setUint32(4, 36 + n * 3, true); text(8, "WAVE"); text(12, "fmt ");
    out.setUint32(16, 16, true); out.setUint16(20, 1, true); out.setUint16(22, 1, true); out.setUint32(24, rate, true);
    out.setUint32(28, rate * 3, true); out.setUint16(32, 3, true); out.setUint16(34, 24, true); text(36, "data"); out.setUint32(40, n * 3, true);
    for (let i = 0; i < n; i++) {
      const v = Math.round(Math.sin((2 * Math.PI * 1000 * i) / rate) * 0.1 * 8388607);
      out.setUint8(44 + i * 3, v & 255); out.setUint8(45 + i * 3, (v >> 8) & 255); out.setUint8(46 + i * 3, (v >> 16) & 255);
    }
    return new File([out.buffer], "2-Pop.wav", { type: "audio/wav" });
  }
  /** Add Head and Tail Pops…: the 2-pop two seconds before FFOA and the tail pop two seconds after LFOA, with sections at both. */
  async function addPops() {
    const v = model.video();
    if (!v || !d.canEdit()) return;
    const r = model.videoRate(), n = nominal(r.fps), first = v.tc, last = v.tc + Math.max(0, Math.round(v.dur * r.fps) - 1);
    // FFOA: the hour after a leader (01:00:00:00 after 00:59:52:00), else the picture's first frame. The hour is a timecode, so drop-frame's is 107892, not 108000.
    const hourAt = (h: number) => tcToFrames(`${String(h).padStart(2, "0")}:00:00:00`, r);
    const h0 = Number(framesToTc(first, r).slice(0, 2));
    let hour = hourAt(h0) ?? first;
    if (hour < first) hour = hourAt(h0 + 1) ?? first;
    const ffoa0 = hour > first && hour - first <= 60 * n && hour <= last ? hour : first;
    const got = await askForm({
      title: "Add head and tail pops",
      message: "One frame of 1 kHz tone at −20 dBFS two seconds before the first frame of action (the 2-pop) and two seconds after the last, on a track of their own, with sections at FFOA and LFOA. They play in every export.",
      fields: [{ id: "ffoa", label: "First frame of action (FFOA)", value: framesToTc(ffoa0, r) }, { id: "lfoa", label: "Last frame of action (LFOA)", value: framesToTc(last, r) }],
      ok: "Add Pops",
    });
    if (!got) return;
    const f = tcToFrames(got.fields.ffoa ?? "", r), l = tcToFrames(got.fields.lfoa ?? "", r);
    if (f === null || l === null) { d.toast("Type both as timecodes, such as 01:00:00:00."); return; }
    if (l < f) { d.toast("The last frame of action comes before the first. Type them again."); return; }
    const p = shared(), at = (frame: number) => timeOfFrame(p, frame - v.tc);
    const head = at(f - 2 * n), tail = at(l + 2 * n);
    if (head < 0) { d.toast("The 2-pop would be before the start of the project. Spot the picture later (Spot Video… in its menu), then add the pops."); return; }
    const track = await d.importPops(popFile(r.fps), [tickAt(head), tickAt(tail)], "Pops", [{ tick: tickAt(at(f)), name: "FFOA" }, { tick: tickAt(at(l)), name: "LFOA" }]);
    if (!track) return;
    model.setVideoPops(track);
    d.invalidate(true);
    await checkPops();
  }
  /** What the last 2-pop check found, for the picture track's header. */
  let pops: { id: string; ok: boolean; text: string } | null = null;
  /** Check 2-Pop Sync: the picture's flash next to the head pop, frame for frame. */
  async function checkPops() {
    const v = model.video(), t = model.videoPops();
    if (!v) return;
    const head = t ? model.clips().filter((c) => c.span.t === t && !c.lane).sort((a, b) => a.span.s - b.span.s)[0] : undefined;
    if (!head) { d.toast("There's no 2-pop to check. Choose Add Head and Tail Pops… first."); return; }
    const p = shared(), r = p.rate, pop = frameAt(p, secOf(head.span.s)), win = Math.round(r.fps);
    const prints = await pic.printsFor(v, model.videoCopy(), [Math.max(0, (pop - win) / r.fps), (pop + win + 2) / r.fps]);
    if (!prints) { pops = { id: v.id, ok: false, text: "2-pop not checked: link the video" }; sheet.bump(); d.toast(`To check the 2-pop against the picture, link ${v.name} on this computer.`); return; }
    const flash = findFlash(prints, r.fps, pop, win), at = framesToTc(v.tc + pop, r);
    if (flash === null) pops = { id: v.id, ok: false, text: `No flash in the picture near the 2-pop (${at})` };
    else if (flash === pop) pops = { id: v.id, ok: true, text: "2-pop in sync with the picture's flash" };
    else {
      const k = Math.abs(flash - pop);
      pops = { id: v.id, ok: false, text: `2-pop ${k} frame${k === 1 ? "" : "s"} ${pop > flash ? "late" : "early"}: the flash is at ${framesToTc(v.tc + flash, r)}` };
    }
    d.toast(pops.text + ".");
    sheet.bump();
    d.invalidate();
  }
  /** The playhead to where the last play's dropped frames started (the line in the header). */
  function goToPass() {
    const r = pic.lastPass;
    if (r) d.locate(model.framesToTicks(r.at * model.rate()));
  }
  const popInfo = () => (pops && pops.id === model.video()?.id ? pops : null);

  // ---------- Conform to a new cut (./conform.ts) ----------

  type Change = { kind: "shift" | "added" | "removed" | "moved"; at: number; text: string };
  let conform: { fromId: string; fromLabel: string; toId: string; toLabel: string; fps: number; c: Comparison; changes: Change[] } | null = null;
  /** The cut being compared with, while its frames are read. */
  let comparing: string | null = null;
  /** "2 s 6 f", "12 frames". */
  function fmtLen(frames: number): string {
    const n = nominal(model.videoRate().fps), s = Math.floor(frames / n), f = frames % n;
    return s ? `${s} s${f ? ` ${f} f` : ""}` : `${f} frame${f === 1 ? "" : "s"}`;
  }
  function changesOf(c: Comparison, from: Video, to: Video, fromLabel: string): Change[] {
    const r = model.videoRate(), tcNew = (f: number) => framesToTc(to.tc + f, r), tcOld = (f: number) => framesToTc(from.tc + f, r);
    const out: Change[] = [];
    let was = 0;
    for (const run of c.runs.filter((x) => !x.moved)) {
      const by = run.n0 - run.o0;
      if (by !== was) out.push({ kind: "shift", at: run.n0, text: `From ${tcNew(run.n0)} the picture is ${fmtLen(Math.abs(by))} ${by > 0 ? "later" : "earlier"} than in ${fromLabel}` });
      was = by;
    }
    for (const a of c.added) out.push({ kind: "added", at: a.n0, text: `New picture at ${tcNew(a.n0)}, ${fmtLen(a.len)}` });
    for (const run of c.runs.filter((x) => x.moved)) out.push({ kind: "moved", at: run.n0, text: `Moved: ${fmtLen(run.len)} from ${tcOld(run.o0)} in ${fromLabel} to ${tcNew(run.n0)}` });
    for (const x of c.removed) {
      // Listed where it was cut out: after the run that showed the frames before it.
      const before = c.runs.filter((run) => !run.moved && run.o0 + run.len <= x.o0).pop();
      out.push({ kind: "removed", at: before ? before.n0 + before.len : 0, text: `Taken out: ${fmtLen(x.len)} of ${fromLabel} at ${tcOld(x.o0)}` });
    }
    return out.sort((a, b) => a.at - b.at || (a.kind === "removed" ? -1 : 1));
  }
  /**
   * Compare with an earlier cut (the one before by default): reads both
   * cuts' frames on this computer, then opens the Conform sheet with what
   * changed (a toast when nothing did).
   */
  async function compare(fromId?: string) {
    const list = model.videoVersions(), now = model.video();
    if (!now || list.length < 2 || comparing) return;
    const i = list.findIndex((x) => x.v.id === now.id);
    const from = (fromId ? list.find((x) => x.v.id === fromId) : list[i - 1]) ?? list.find((x) => x.v.id !== now.id);
    if (!from || from.v.id === now.id) return;
    const fromLabel = versionLabel(from.v, list.indexOf(from)), toLabel = versionLabel(now, i);
    comparing = fromLabel;
    sheet.bump();
    d.invalidate();
    try {
      const a = await pic.printsFor(from.v, from.copy);
      const b = a && await pic.printsFor(now, model.videoCopy());
      if (!a || !b) {
        d.toast(`To compare the cuts, Togeda needs both files on this computer: link ${!a ? `${fromLabel} (${from.v.name})` : `${toLabel} (${now.name})`}. Switch to that cut in the list of cuts and choose Link Video…`);
        return;
      }
      if (model.video()?.id !== now.id) return;
      const c = compareCuts(a, b, model.videoRate().fps, model.videoCuts());
      if (unchanged(c)) { d.toast(`${toLabel} has the same picture as ${fromLabel}, frame for frame: nothing to conform.`); return; }
      conform = { fromId: from.v.id, fromLabel, toId: now.id, toLabel, fps: model.videoRate().fps, c, changes: changesOf(c, from.v, now, fromLabel) };
    } finally {
      comparing = null;
      sheet.bump();
      d.invalidate();
    }
  }
  /** After Add New Cut: once its frames are read (cut marks found), compare it with the cut before. */
  async function compareWhenRead(fromId: string, toId: string) {
    for (let i = 0; i < 1200 && model.video()?.id === toId; i++) {
      if (pic.state === "linked" && pic.cutsDone === null && (model.videoCuts().length || typeof VideoDecoder === "undefined" || i > 4)) break;
      await new Promise((ok) => setTimeout(ok, 500));
    }
    if (model.video()?.id === toId && d.canEdit()) await compare(fromId);
  }
  function conformInfo() {
    if (!conform || conform.toId !== model.video()?.id || conform.fps !== model.videoRate().fps) return null;
    return { from: conform.fromLabel, to: conform.toLabel, changes: conform.changes };
  }
  function closeConform() { conform = null; sheet.bump(); }
  /**
   * Conform: every clip, automation point, section and comment moves with
   * the picture it was on. Taken-out picture takes its audio with it; new
   * picture gets silence; moved shots take theirs along. One undo step.
   */
  function conformNow() {
    const info = conform;
    if (!info || !d.canEdit() || info.toId !== model.video()?.id) return;
    // Frame numbers in the comparison are at the rate it was made at.
    if (info.fps !== model.videoRate().fps) { conform = null; sheet.bump(); d.toast("The cut's frame rate changed after the comparison. Compare the cuts again, then conform."); return; }
    d.undoGroup(() => applyConform(model, info.c), `Conform to ${info.toLabel}`);
    const n = info.changes.length;
    conform = null;
    sheet.bump();
    d.toast(`Conformed to ${info.toLabel}: ${n} change${n === 1 ? "" : "s"} from ${info.fromLabel}. One Undo puts everything back.`);
    d.invalidate(true);
  }

  return {
    setTimecode, windowItems, overlayItems, fullScreen, goToCut, sectionsFromCuts, addPops, checkPops, popInfo, goToPass,
    compare, compareWhenRead, conformInfo, closeConform, conformNow, comparing: () => comparing,
    addRow, draw, rulerTc, add, addFromLink, makePlayable, link, replace, remove, setOffset, spotVideo, goTo, openSpot, closeSpot, spotInfo, spot,
    nudgeFrame, snapFrame, nearCut, menu, setupItems, rateItems, setRate, toggleWindow, sheet, secOf, tickOf,
    versions, useVersion, versionItems, toggleLock, addGuide,
    openShare, closeShare, shareInfo, shareCopy, stopSharing, askToShare, asking, notNowToAsks,
    me: () => d.user(), nameOf: d.nameOf,
    spotting: () => spotting,
  };
}
export type PictureEdit = ReturnType<typeof createPictureEdit>;
