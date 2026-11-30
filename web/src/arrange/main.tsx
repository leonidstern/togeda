// Arrangement view (product-ux.md sections 2, 4, 6, 9): the shell around
// the CanvasKit arrangement canvas (./canvas.ts), the shared Loro model
// (./model.ts, synced by ../sync/client.ts) and the Wasm engine
// (./engine.ts). The panels are React (./ui/); this file owns the state,
// the canvas input, the frame loop and the actions the panels call.
// Design: https://claude.ai/artifact/Cbx4bVXe1CdE556RwaRtdR
// Dev: arrange.html?dev_user=anna (relay without SUPABASE_URL).
// A share link, /p/<song-name>/<code> (../links.ts), is opened first: the
// api says which project it is. Its preview card is drawn here (sendCard).
// Sharing, comments and versions: ./collab.ts. ?version=<id> opens an
// earlier version read-only. A reviewer's link (/r/<token>) opens this page
// in review mode (REVIEW, ../review/): only the picture and the printed mix,
// comments with pins (reviewers only comment, no approvals).

import { PlayedBuffer, placeStopped, toTake, type Take } from "./midiRecord";
import "../theme.css";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { api, ApiError, signedIn, signInWithGoogle, devUser as savedDevUser, knownUserId, displayName, homeUrl, openLink, projectFromUrl, projectUrl, rememberProject } from "../account";
import { clock, reviewCard, songCard, type CardTrack } from "../shareCard";
import { Ended } from "../ui/Ended";
import { loroReady, openProject, openSnapshot } from "../sync/client";
import { C, PEOPLE, TRACK } from "../palette";
import { panelSignal, signal } from "../ui/store";
import { applyState, mountCollab, type Anchor, type Collab } from "./collab";
import { adoptAlternative, alternativesOf, familyOf as altFamily, freeAltName, mainName, mainOf, makeAlternative } from "./alternatives";
import { SIZE } from "../ui/sizes";
import { ArrangeCanvas, loadCanvasKit, contentY, MARKERS_H, RULER_H, rowTop, type DrawClip, type Hit, type Pin, type Row, type Scene, type View } from "./canvas";
import { Overview, type OverviewData } from "./overview";
import { Engine, dbToGain, preloadEngine, type LocalPlayState } from "./engine";
import { LOCATE_CUE_S } from "./streamer";
import { fmtDb as fmtLoud, render as renderExport, sweepExportFiles, type ExportContext, type ExportOptions, type ExportPicture } from "./export";
import { loadFxState, storeFxState } from "./fxstates";
import { importAaf } from "./aaf/apply";
import { importDawproject, type ImportReport } from "./dawproject/apply";
import { dragEnded, dragging, dragStarted, fileDrag, sessionDrag } from "./drags";
import { audioLoad, Media, RATE, type Audio } from "./media";
import { MediaPipeline } from "../media";
import { AppMedia } from "../media/app";
import { ScratchRecorder } from "../media/recorder";
import { RECORDING, STREAMING } from "./features";
import { ENGINE_RATE, HIGH_LATENCY_MS } from "./latency";
import { MIC, inputPair, interfacePairs, pairInput, pairName } from "./inputs";
import { editPlaces, openAgentEdits } from "./agentEdits";
import { exportMid, importMid, readNotes } from "./midiOps";
import { revertAgentEdits, withoutEdit } from "./ui/agentRevert";
import { withOffer } from "./offers";
import { playedIn, TRACK_ROLES, type TrackRole } from "./model";
import { autoValueAt, DEFAULT_FADE_FRAMES, Points, fitsTrack, gainLineDb, holdsClips, isWarped, tidyGainPts, MAX_RETURNS, Model, PPQ, SEND_OFF_DB, bendOf, returnLetter, sendKey, type AutoTarget, type Clip, type Fades, type Marker, type Span, type Track, type Warp, type WarpMode } from "./model";
import { AutoRecorder, fxNames, fxTarget, lanePts, parseFxTarget, replaceRange, TARGETS, targetName } from "./automation";
import { createAutoEdit } from "./autoEdit";
import { bpmFromAcidFile, fmtBpm, guessTempo, LOOP_SECONDS, settleBeats, type TempoGuess } from "./tempo";
import { MAX_MARKERS, WarpMap, type WarpMarker } from "./warpmap";
import { fadesOf } from "./ui/ClipEditor";
import { INSERT_LINE } from "./ui/Inserts";
import { units } from "./ui/TrackView";
import { BridgeClient, type AppUpload, type AppUploadState } from "./bridge/client";
import { DropoutLog, LinkDropWatch } from "./dropouts";
import { commitProblem, commitTrack, commitTracks } from "./commit";
import { originalsFirst } from "./ui/QuickWait";
import { clipPeaks, consolidate, padFiles, pieceAudio, reverseClips } from "./clipTools";
import { keysText, kitLayout, kitPlan, padsText, placeKit, type KitPiece } from "./kitMake";
import { familyOf, keepSources, kitFromAudio, kitSourceTracks, kitStateOf, padAgain, tidyPlan } from "./kitTracks";
import { combineProblem, printSources } from "./kitPrint";
import { isKit } from "./sampler";
import { hitSound } from "./drumSort";
import { accountPresets, localPresets, savePresets, type FadesApi, type FadeSettings } from "./fadePresets";
import { levels, loudParts, separateParts, STRIP_BLOCK, STRIP_DEFAULTS, type StripSettings } from "./strip";
import { processClips, versionLabel } from "./process";
import { chains } from "./prints";
import { createPluginPanel } from "./bridge/panel";
import { catalog } from "./bridge/catalog";
import { App } from "./ui/App";
import { ALT, COMMENT_NEXT, COMMENT_PREV, IMPORT_TRACKS, isMac, keyLabel, matches, menuLabel, RIGHT_CLICK, type Command } from "./keys";
import { askConfirm, askForm, askText, askWords } from "../ui/ask";
import { accountKeySet, commentKey, type KeySet, localKeySet, saveKeySet } from "./keySet";
import { loadAccountCollections } from "./collections";
import { loadPreset, loadPresets, presets, presetsFor, presetsLoaded, presetState, rackPresets, unitIndex, type PresetHost } from "./presets";
import { flushOutbox, onOutboxRefused, sendOrKeep, waiting } from "../outbox";
import { askAndSave } from "./ui/Presets";
import type { Calibration, Ctx, LocalState, LoopApi, MenuEntry, Presence, QuantizeApi } from "./ui/ctx";
import { keepRollPrefs, rollPrefs } from "./rollPrefs";
import { fmtBars, meterPct, plural } from "./values";
import { fromBase64 } from "../bytes";
import { info } from "./info";
import { clipPreviewAt, stopClipPreview } from "./ui/ProcessView";
import { agentHook, trace, traceBusy, traceProject } from "../traced";
import { keepStorage, registerServiceWorkerLater } from "../offline";
import { agentLinkText } from "../agentLink";
import { moveSongFolder, onAgentAsk, onSongFolderOpen, openSongFolderNow, renameSongFolder, showSongInFinder, songFolderShown, startSongFolder } from "./songFolder";
import { agentWorking, anyAgentWorking, askAgent, canAskAgent, startAgentAsk } from "./agentAsk";
import { heldByAgents, NOTHING_HELD } from "./agentHold";
import { sharePlan, shareCleanCopy } from "./shareCopy";
import { missingPlugins } from "./missingPlugins";
import { pluginProgress, progressText, waitForPlugins, type OpenProgress } from "./openWait";
import { openAsNewSong, runPendingOpen, takeOpens, type Offer } from "./openFile";
import { agentsNow, bringIn, holds, placeAgent, takeOutside, type PeerOwners } from "./songMerge";
import { readSongFile, type SongParts } from "./songFile";
import { putKept } from "../kept";
import { keepLocalVersions } from "./localVersions";
import { LoroDoc } from "loro-crdt/web";
import { BridgePlayback, BUFFER_SIZES } from "./native";
import { inApp } from "../app";
import { holdReload, onBeforeReload, reloadWouldStop, watchForUpdates } from "../update";
import { blockNativeMenu } from "../ui/nativeMenu";
import { AUDIO_FILE, DRAG, Preview, clipWav, decodeFile, loadLibrary, placeFiles, saveBlob, whenAt, type JamDrag, type LibraryFile } from "./browser";
import { localVersionDoc, pickRows, projectComments, projectSong, readyHere, versionSong, voiceHashes, type PickState, type SaveState } from "./trackCopy";
import { Session } from "./session";
import { savedMixerHeight, sessionActions, sessionKey, showPeaks, showLaunches } from "./sessionActions";
import { launcherShown } from "./ui/Launcher";
const LAUNCHER_KEY = "togeda.launcher";
import { Launcher } from "./launcher";
import { PictureTrack } from "./video";
import { appReadsPictures, appSaves, guideInApp, copyInApp, pictureInApp, saveToBounced } from "./nativeExport";
import type { Video } from "./model";
import { framesToTc, rateLabel } from "./timecode";
import { stampFromFile } from "./bwf";
import { readSource, type MovSource } from "./movwrite";
import { probeShare } from "./mp4share";
import { readPcm, soundTracks } from "./mov";
import { VoiceRecorder, spoken } from "./voice";
import { createPictureEdit } from "./pictureEdit";
import { createTempoEdit } from "./tempoEdit";
import { energyBars, LINES, locksIn, readPagePlan } from "./plan";
import { createPlanEdit } from "./planEdit";
import { alikeIn, bestLoops, placeLoop } from "./loopPlace";
import type { LoopFound } from "./loops";
import { editHits, gridLines, normalGains, piecesAt, PRE_HIT, type HitEdits } from "./cutting";
import { cuts, DEFAULT_QUANTIZE, hitDb, moves as quantMoves, type Hit as QuantHit, type QuantizeSettings } from "./quantize";
import { MidiControl } from "./midi/control";
import { fmtTime, peaksOf, REVIEW, reviewTitle } from "../review/data";
import { LISTEN, ListenPlayer, listenFirst, setListen } from "./listen";
import { buildReviewDoc, reviewInfo } from "../review/doc";
import { createdReply, meReply, projectsReply, reviewCreatedReply, reviewersAddedReply, versionsReply } from "../replies";
import type { FromWorker, ReviewMix } from "./video-worker";
import type { CopyOnline, ReviewSender, StopSharer } from "../ShareDialog";
import { stopSharing } from "./stopSharing";
import { decodeMix } from "../review/mix";
import { type Done, partsOf, Undo } from "./undo";
import { BRIDGE, PLUGINS_HERE } from "./bridge/name";
import { addLocalProject, deleteLocalProject, isLocalProject, isLocked, localProjects, localSync, putOnline, renameLocalProject, reviewOnly, trashLocalProject } from "../localProjects";
import { albumMix } from "../albumMix";
import { checkForUpdates, inTabs, inWinApp, onAppEvent, openOutside, recentProjects, setBusy, setKeyMap, setKeyState, setMenus, tabs, win, windowState, type AppMenu, type AppMenuItem } from "../app";
import { appCombos, fakeKey, keyMapOf, withUserKeys } from "./appKeys";
import { mountTabBar } from "../tabBar";
import { mountWinBar } from "../winBar";
import { lifted } from "./ui/ctx";
import { menuProblems, tidy } from "./menuRules";
import { SmoothClock } from "./smoothClock";
// Made before anything runs: panels read the playhead (heardTick) while the module is still loading, and a
// const further down threw "before initialization", so no project opened (2026-11-28).
const heardClock = new SmoothClock(); // the engine's position runs on the display's clock: the playhead glides

const params = new URLSearchParams(location.search);
const devUser = savedDevUser();
// The page's WebAssembly starts loading now, beside the project's own loading (openLink, openProject): Loro's, the
// timeline's CanvasKit and the engine (not for the listen view, which plays the mix in an <audio>). Each is still
// awaited where it was (openProject, the canvas below).
void loroReady().catch(() => {});
void loadCanvasKit().catch(() => {});
// The Togeda window on a Mac loads no engine: the app does the audio (Leo 2026-11-30, no WebAssembly; `appOnly` below).
if (!(inApp && isMac && !REVIEW) && !listenFirst(projectFromUrl(), { review: !!REVIEW, version: params.get("version"), dev: !!devUser }, true)) preloadEngine();
const linked = REVIEW ? "none" : await openLink();
if (linked === "gone" || linked === "error") {
  createRoot(document.getElementById("root")!).render(<Ended text={linked === "gone"
    ? "This link is off, or a newer link replaced it. Ask the person who sent it for a new one."
    : "Couldn't open this link. Check your connection, then reload the page."} />);
  await new Promise(() => {}); // nothing more on this page
}
if (!REVIEW && !projectFromUrl() && !devUser) location.replace(homeUrl());
// A review has no project here: its own id names this page's storage (the picture's copy).
// `let`: another project opens in this page with no reload (switchProject below, Leo 2026-10-28).
let project = REVIEW?.data.id ?? projectFromUrl() ?? "00000000-0000-4000-8000-00000000da00"; // db/seeds/dev.sql
watchForUpdates();
// Recorded and imported audio stays on this computer: ask the browser to keep it (first click, as Firefox asks the person).
addEventListener("pointerdown", () => void keepStorage(), { once: true, capture: true });
if (params.has("project")) { // an older /arrange?project=… link: show the short form
  const url = new URL(location.href);
  url.searchParams.delete("project");
  history.replaceState(null, "", `/p/${project}${url.search}`);
}
const version = params.get("version");
const relayUrl = params.get("relay") ?? (import.meta.env.VITE_RELAY_URL as string | undefined) ?? "ws://localhost:8080/v1";
const apiUrl = (import.meta.env.VITE_API_URL as string | undefined) ?? "http://localhost:8081";
const mediaUrl = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";

const { track: TRACK_H, take: LANE_H, main: MASTER_H, picture: PICTURE_H } = SIZE; // ../ui/sizes.ts, the same as the headers
/** The mix lane on a reviewer's page: the main thing on it, so a tall waveform. */
const REVIEW_TRACK_H = SIZE.reviewMix;

const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector(s) as T;

// ---------- Startup ----------

// Where you were, this browser's per project (saveView below); the Session View is read this early for presence.
let VIEW_KEY = `daw.view.${project}`;
const savedViewOf = () => { try { return JSON.parse(localStorage.getItem(VIEW_KEY) ?? "null")?.view === "session" ? "session" as const : "arrange" as const; } catch { return "arrange" as const; } };
const initialOf = (): Omit<Presence, "colorIdx" | "user"> => ({ area: savedViewOf() === "session" ? "session" : "arr", cursor: null, sel: [], drag: null, play: null, slot: null });
const initial = initialOf();
// The review's mix, at 48 kHz: the clip is this long and the decoded mix is cut to it.
const reviewFrames = REVIEW ? Math.round(REVIEW.data.duration * 48000) : 0;
let sync = REVIEW
  ? await openSnapshot<Presence>(project, null, (d) => buildReviewDoc(d, REVIEW!.data, reviewFrames), initial, reviewTitle(REVIEW.data))
  : version
  ? await openSnapshot<Presence>(project, devUser, isLocalProject(project) ? (await localVersionDoc(project, version)).export({ mode: "snapshot" })
    : new Uint8Array(await api(`/v1/projects/${project}/versions/${version}/snapshot`, { project, raw: true })), initial)
  : await openProject<Presence>({ project, relayUrl, devUser, local: localSync(project) }, initial);
let { doc, me } = sync;
onBeforeReload(() => sync.flush());
let model = new Model(doc, sync.user);
// Undo and Redo: named steps, and collaborators' newer values spared (./undo.ts).
const newUndo = () => {
  const u = new Undo(doc, sync.undo, (peer) => (sync.presence.get(peer) as Presence | undefined)?.user || null, // presence carries display names
    (): PastSel => ({ selection: st.selection, range: st.range })); // each step keeps the selection (Ardour)
  // Steps go in the feedback trace; a command's own step goes on its cmd line instead (cmdRun, under "Commands").
  u.onStep = (x) => {
    if (cmdRun) { cmdRun.w = x.roots.length; return; }
    trace.event("step", { name: x.name ?? "", w: x.roots.length, ms: Math.round(x.ms) });
  };
  return u;
};
/** The command running now, for its cmd line in the feedback trace: the parts of the project its step wrote. */
let cmdRun: { w: number } | null = null;
/** Where the next command run comes from: the key handler and act.command say; menus and buttons are the rest. */
let cmdFrom: "key" | "menu" | "panel" = "menu";
let undo = newUndo();
let sessionData = new Session(model, sync.user);
// Launched Session clips: this browser's, like the transport (./launcher.ts).
let launcher = new Launcher();
// Native playback in the Togeda window, on a Mac and on Windows (W2, 2026-11-10); always on since B1 (2026-11-30).
const nativeHere = inApp && (isMac || inWinApp) && !REVIEW;
/**
 * No WebAssembly in the window on a Mac (Leo 2026-11-30, "so can all be native instead and remove webassembly?",
 * pick 1): the app imports, decodes, keeps and plays every file (bridge core/MediaStore.h, ../media/app.ts), makes
 * warped clips' renders and finds beats and hits, and prints; the page loads no engine and never plays itself.
 * When Native can't start, the Audio menu says why (no browser engine to fall back to).
 */
const appOnly = inApp && isMac && !REVIEW;
const appMedia = appOnly ? new AppMedia(async () => {
  await Promise.resolve(); // `bridge` is made below
  return (await bridge.untilReady(60_000)) ? bridge.mediaKey() : null;
}) : undefined;
/** Why Native isn't playing in the Togeda window (it couldn't start); null while it plays or hasn't tried yet. */
let nativeWhy: string | null = null;
/** Native handed the output to the browser engine for a microphone take or Calibrate, and comes back after (B1). */
let handBack = false;
// The engine asks for 48 kHz, so that is the device rate (ENG-87 later).
// In the Togeda window on a Mac the app makes each file's quick copy from the song's folder (cloud upload pick 5).
const quickCopies = inApp && isMac && !REVIEW ? {
  make: (hash: string) => (bridge.state === "ready" ? bridge.songQuick(project, hash) : Promise.resolve(null)),
  order(hashes: string[]) {
    const first = new Map<string, number>();
    for (const c of model.clips()) if (c.blob && !c.lane && (first.get(c.blob) ?? Infinity) > c.span.s) first.set(c.blob, c.span.s);
    const at = (h: string) => first.get(h) ?? Number.MAX_SAFE_INTEGER;
    return hashes.sort((a, b) => at(a) - at(b));
  },
} : undefined;
// ... and sends the originals from it, also with the window closed (cloud upload pick 6).
// The pipeline is made before the Bridge client below: what the app says reaches it through here.
let appUploadsHeard: ((items: AppUploadState[]) => void) | null = null;
const appUploads = inApp && isMac && !REVIEW ? {
  send: (job: AppUpload) => (bridge.state === "ready" ? bridge.songUpload(job) : Promise.resolve(false)),
  on(fn: (items: AppUploadState[]) => void) { appUploadsHeard = fn; },
} : undefined;
// Download Originals (Leo 2026-11-09, cloud upload pick 9): in the Togeda
// window a shared project asks before more than 2 GB of originals come down;
// a yes is kept per project. Quick copies and proxies play meanwhile.
const ORIGINALS_OK = "togeda.originalsOk";
const originalsOk = (id: string) => { try { return (JSON.parse(localStorage.getItem(ORIGINALS_OK) ?? "[]") as unknown[]).includes(id); } catch { return false; } };
function downloadOriginals() {
  try { localStorage.setItem(ORIGINALS_OK, JSON.stringify([...new Set([...(JSON.parse(localStorage.getItem(ORIGINALS_OK) ?? "[]") as string[]), project])].slice(-500))); } catch { /* asked again next time */ }
  media.releaseOriginals();
}
// The listen view never decodes: its pipeline has no media worker and loads no media.wasm (./listen.ts).
const listening = listenFirst(project, { review: !!REVIEW, version, dev: !!devUser });
const newPipe = () => {
  const p = new MediaPipeline({ noWorker: listening, api: apiUrl, media: mediaUrl, project, rate: 48000, auth: () => sync.auth(), localOnly: () => isLocalProject(project), quick: quickCopies, app: appUploads,
    ...(inApp && isMac && !REVIEW ? { askAbove: { bytes: 2e9, ok: () => originalsOk(project) }, convert: (f: File) => bridge.convertAudio(f) } : {}),
    ...(appMedia ? { backend: appMedia } : {}) });
  p.addEventListener("originals", () => ui.bump());
  return p;
};
let pipe = newPipe();
// Long files play from their decoded copy on disk when this browser can read it (./streamer.ts).
function newMedia() {
  const m = new Media(pipe);
  m.appOnly = appOnly;
  if (STREAMING && !REVIEW && !appOnly) m.diskOk = async (hash, f, frames) => { await engine.loaded; return engine.streamer.open(hash, f, frames); };
  return m;
}
let media = newMedia();
// The listen view in a browser (./listen.ts, Leo 2026-11-30 B2): the newest mix plays; the tracks' audio doesn't load.
if (listening) {
  setListen(new ListenPlayer(project, pipe));
  void LISTEN!.load();
}
if (REVIEW) {
  const r = REVIEW.data;
  pipe.useTokens({ ...r.media.voices, [r.mix]: r.media.mix, ...(r.picture && r.media.picture ? { [r.picture]: r.media.picture } : {}) }, r.media.expires);
  const peaks = peaksOf(r);
  media.hold(r.mix, peaks, reviewFrames / Math.max(1, peaks.length));
}
const engine = new Engine();
// Plug-in tracks through Togeda Bridge (bridge/ in the repo).
const bridge = new BridgeClient();
bridge.onUploads = (items) => appUploadsHeard?.(items);
/** Dropouts heard while playing, with where and why (./dropouts.ts): the Audio menu and the ruler show them. */
const drops = new DropoutLog();
{ // each dropout goes in the feedback trace too
  const add = drops.add.bind(drops);
  drops.add = (d, now) => { trace.event("dropout", { cause: d.cause, track: d.track, n: d.n }); add(d, now); };
}
const linkDrops = new LinkDropWatch();

// ---------- Local state (PUX 1.1: never shared) ----------

/** This browser's state for the project, fresh (another project opening here starts from this too). */
const freshState = (): LocalState => ({
  selection: [],
  range: null,
  laneSel: null,
  selectedTrack: null,
  trackSel: [],
  closedGroups: new Set<string>(),
  armed: null,
  solo: new Set<string>(),
  audition: null,
  takeFocus: null,
  takesShown: new Set<string>(), // take lanes start hidden, as Pro Tools' Playlists view and Live's take lanes
  heights: new Map<string, number>(),
  detailHidden: (() => { try { return localStorage.getItem("daw.detailHidden") === "1"; } catch { return false; } })(),
  loop: { on: false, s: 0, e: 0 },
  rollFold: "off",
  rollDraw: false,
  trackClick: null,
  ...rollPrefs(),
  noteSel: { clip: "", ids: [] },
  rollFocus: null,
  notesOver: null,
  tryEdit: null,
  tryOffer: null,
  held: NOTHING_HELD,
  stopTick: 0,
  snap: "16",
  nudge: "grid",
  pxPerTick: 48 / (PPQ * 4),           // 48 px per 4/4 bar
  scrollTick: 0,
  scrollY: 0,
  sidebar: true,
  fx: false,
  process: false,
  fxSel: [],
  insertEdit: null,
  macroMap: null,
  clock: "bars",
  liveVol: new Map<string, number>(),
  livePan: new Map<string, number>(),
  dropRow: null,
  trackDrop: null,
  loading: true,
  opening: null,
  menu: null,
  shortcuts: false,
  renaming: null,
  settings: false,
  findTrack: false,
  hidden: new Set<string>(),
  inlineEdit: null,
  view: savedViewOf(),
  sessionSel: [],
  slot: null,
  sessionMixerH: savedMixerHeight(),
  launcher: (() => { try { const v = localStorage.getItem(LAUNCHER_KEY); return v === "1" ? true : v === "0" ? false : null; } catch { return null; } })(),
  sessionRename: null,
  mono: false,
  bypass: false,
  autoShow: false,
  autoShown: new Map(),
  tempoShow: null,
  tempoSel: null,
  planShow: null,
  planSel: null,
  planAsks: [],
  autoMode: new Map(),
  autoSel: null,
  autoFollows: savedFollows(),
});
const st: LocalState = freshState();
if (REVIEW) {
  // Review mode: the timeline alone, its clock as the sender chose (Leo 2026-10-28).
  st.sidebar = false;
  st.detailHidden = true;
  st.clock = REVIEW.data.times === "bars" ? "bars" : "time";
  st.view = "arrange";
}
/** The bridge link a track plays through: none while every plug-in is bypassed (only I hear that). */
const linkFor = (id: string) => (st.bypass ? -1 : bridge.linkOf(id));
// Automation (./automation.ts, ./autoEdit.ts): Touch and Latch return to the line over 100 ms, values at least 10 ms apart.
const newAutoRec = () => new AutoRecorder(model, () => model.ticksFor(playheadTick(), model.rate() * 0.1), () => model.ticksFor(playheadTick(), model.rate() * 0.01));
let autoRec = newAutoRec();
const autoNode = (track: string) => (track === "master" ? model.masterId() : track);
/** A track's plug-in slot by its key (Main's too). */
const fxSlotOf = (track: string, key: string) => (track === "master" ? model.masterTrack() : model.track(track))?.fx.find((f) => f.key === key);
/** A plug-in parameter's own value: the project's, else what the plug-in host says, else the middle. */
function fxValue(track: string, key: string, param: string): number {
  const v = fxSlotOf(track, key)?.params[param];
  if (v !== undefined) return v;
  const id = track === "master" ? model.masterId() : track;
  return bridge.params.get(`${id}|${key}`)?.find((p) => p.id === param)?.v ?? 0.5;
}
const staticAuto = (track: string, target: AutoTarget) => {
  const fx = parseFxTarget(target);
  if (fx) return fxValue(track, fx.slot, fx.param);
  return target === "pan" ? model.track(track)?.pan ?? 0 : track === "master" ? model.master().volumeDb : model.track(track)?.volumeDb ?? 0;
};
// Plug-in lanes are named "<plug-in> <parameter>", from the project's saved names, else the plug-in host's list.
fxNames.name = (node, t) => {
  const fx = parseFxTarget(t);
  if (!fx || !node) return null;
  const tr = node === model.masterId() ? model.masterTrack() : model.track(node);
  const s = tr?.fx.find((f) => f.key === fx.slot);
  const p = s?.info?.find((x) => x.id === fx.param)?.name ?? bridge.params.get(`${node}|${fx.slot}`)?.find((x) => x.id === fx.param)?.name;
  return s ? `${s.name} ${p ?? fx.param}` : null;
};
/** What I hear from a control now: held, else its lane in Read, else its static value. */
function heardAuto(track: string, target: AutoTarget): number {
  const live = target === "vol" ? st.liveVol.get(track) : target === "pan" ? st.livePan.get(track) : undefined;
  if (live !== undefined) return live;
  const node = autoNode(track), lane = node ? model.autoPlays(node, target) : undefined;
  return lane ? autoValueAt(lane.pts, target, playheadTick()) : staticAuto(track, target);
}
const newAutoEdit = () => createAutoEdit({
  model, st, rec: autoRec, rows: () => rows, view: () => view(), snap: (t, free) => snap(t, free), canEdit: () => canEdit(),
  invalidate: (m) => { if (scene) scene.auto = autoEdit.draw(rows); invalidate(m); }, toast: (t) => toast(t), playhead: () => playheadTick(),
  staticValue: staticAuto, heardValue: heardAuto,
  fxParams: (track) => {
    const id = autoNode(track), tr = track === "master" ? model.masterTrack() : model.track(track);
    return (tr?.fx ?? []).filter((f) => !f.plugin.startsWith("Hardware:")).map((f) => {
      const live = bridge.params.get(`${id}|${f.key}`);
      const params = live?.length ? live.filter((p) => !p.id.startsWith("__")).map((p) => ({ id: p.id, name: p.name || p.id }))
        : (f.info ?? []).map((p) => ({ id: p.id, name: p.name || p.id }));
      return { key: f.key, name: f.name, params };
    });
  },
});
let autoEdit = newAutoEdit();
// The tempo track (./tempoEdit.ts): tempo and signature changes.
const newTempoEdit = () => createTempoEdit({
  model, st, rows: () => rows, snap: (t, free) => snap(t, free), canEdit: () => canEdit(),
  invalidate: (m) => { if (scene) scene.tempo = tempoEdit.draw(rows); invalidate(m); }, toast: (t) => toast(t),
  extra: () => [protectItem(["tempo"])],
});
let tempoEdit = newTempoEdit();
// The Plan row (./planEdit.ts): the person's intent in words for Claude, and asks about its bars.
const newPlanEdit = () => createPlanEdit({
  model, st, rows: () => rows, canEdit: () => canEdit(),
  invalidate: (m) => { if (scene) scene.plan = planEdit.draw(rows); invalidate(m); }, toast: (t) => toast(t),
  playhead: () => playheadTick(), playing: () => engine.playing(), agentColor: () => personColor("Claude"),
  ask: (from, to) => askClaude(from, to), working: (thread) => agentWorking(thread),
});
let planEdit = newPlanEdit();
/** What the plan already says for bars `from`-`to`, shown above the Ask box (critics' rec 3): vibe words, marks, the line, locks. */
function planHere(from: number, to: number): string[] {
  const p = readPagePlan(model), map = model.tempoMap(), barOf = (t: number) => Math.floor(map.barAt(t) + 1e-9) + 1;
  const ms = model.markers(), out: string[] = [];
  ms.forEach((m, i) => {
    const a = barOf(m.tick), z = ms[i + 1] ? barOf(ms[i + 1].tick) - 1 : Infinity, v = p.vibes[m.id];
    if (v && a <= to && z >= from) out.push(`${m.name}: ${v}`);
  });
  for (const k of p.marks) if (k.bar >= from && k.bar <= to) out.push(`Bar ${k.bar}: ${k.text}`);
  if (p.energy.length) {
    const lv = energyBars(p.energy, to).level.slice(from - 1, to).filter(Number.isFinite), L = LINES[p.line];
    if (lv.length) { const lo = Math.min(...lv), hi = Math.max(...lv), f = (x: number) => Math.round(x * 10) / 10; out.push(`${L.label} ${lo === hi ? f(lo) : `${f(lo)} to ${f(hi)}`} of 10 (0 ${L.low}, 10 ${L.high})`); }
  }
  for (const l of locksIn(p.locks, from, to)) out.push(`Bars ${Math.max(l.from, from)}-${Math.min(l.to, to)} locked from Claude`);
  return out;
}
/** Ask Claude about bars (the Plan row): quick words or a line, posted as a comment on those bars and, in the Togeda app, sent to the agent. */
async function askClaude(from: number, to: number): Promise<string | null> {
  if (!collab) return null;
  const words = await askWords({ title: `Ask Claude about Bars ${from}-${to}`, words: [], label: "What you want there", context: planHere(from, to) }); // no quick words (Leo 2026-11-30, "no need")
  if (!words) return null;
  const map = model.tempoMap(), s = map.tickOfBar(from - 1), e = map.tickOfBar(to);
  const app = canAskAgent(), body = app ? words : `@Claude ${words}`;
  const thread = await collab.postAt({ k: "time", s, e, track: null }, body);
  if (!thread) return null;
  if (!app) { toast("Posted for Claude: Ask Agent runs in the Togeda app."); return null; }
  await askAgent(project, thread, `${words} (bars ${from}-${to}; the Plan row: \`togeda plan .\`)`).catch((err) => toast(`Couldn't ask the agent: ${(err as Error).message}`));
  return thread;
}
// The picture track (./video.ts plays the file, ./pictureEdit.ts the timeline side).
function newPic() {
  const p = new PictureTrack(project, model);
  p.notify = (t) => toast(t);
  p.onChange = () => invalidate();
  p.onThumb = () => invalidate(false);
  p.media = pipe;
  // A cut from a link downloads here only on a yes: the address is the other person's, not this computer's.
  p.confirmLink = (v, url) => {
    let host = url;
    try { host = new URL(url).host; } catch { /* shown whole */ }
    const who = v.by === sync.user ? "You" : collab?.nameOf(v.by) ?? "Someone";
    return askConfirm({ title: `Download ${v.name}?`, ok: "Download",
      message: `${who} added this cut from a link on ${host}. Togeda downloads it to this computer once, then keeps it here.` });
  };
  // In the Togeda window: a picture an agent attached is read from the project's folder (Picture/), no Link Video click.
  if (inApp && !REVIEW) p.fromFolder = async (v) => {
    if (bridge.state !== "ready" || !songFolderShown(project)) return null; // looked for again once the folder is open
    const f = await bridge.songPicture(project, v.name);
    // A code picture's size changes with each save: its file is whatever Picture/ holds now.
    if (!f || (!v.code && v.size && f.size !== v.size)) return null; // another file by that name: not this cut
    return new File([await bridge.openRead(f.token) as BlobPart], v.name, { type: v.code === "svg" ? "image/svg+xml" : v.code ? "text/html" : /\.webm$/i.test(v.name) ? "video/webm" : /\.mov$/i.test(v.name) ? "video/quicktime" : "video/mp4" });
  };
  // The picture read by the app (rec 6, ./nativeExport.ts): the cut in Picture/ or picked in Link Video, this very file.
  if (inApp && !REVIEW) {
    const token = async (v: Video) => {
      if (v.code || !appReadsPictures(bridge) || !songFolderShown(project)) return null;
      const f = await bridge.songPicture(project, v.name);
      return f && (!v.size || f.size === v.size) ? f.token : null;
    };
    p.appRead = {
      cuts: async (v, progress) => { const t = await token(v); return t ? pictureInApp(bridge, project, t, "cuts", undefined, progress) : undefined; },
      prints: async (v, range, progress) => { const t = await token(v); return t ? (await pictureInApp(bridge, project, t, "prints", range, progress)).prints : undefined; },
      sound: async (v, name, progress) => { const t = await token(v); return t ? guideInApp(bridge, project, t, name, progress) : undefined; },
      copy: async (v, o, progress) => { const t = await token(v); return t ? copyInApp(bridge, project, t, o, progress) : undefined; },
    };
  }
  // A video from a link and Make Playable Copy… (recs 12 and 11): the app downloads and copies into Picture/.
  if (inApp && !REVIEW) {
    const read = async (token: string, name: string) => new File([await bridge.openRead(token) as BlobPart], name, { type: /\.webm$/i.test(name) ? "video/webm" : /\.mkv$/i.test(name) ? "video/x-matroska" : /\.mov$/i.test(name) ? "video/quicktime" : "video/mp4" });
    p.appDownload = async (url, name) => {
      const origin = project; // the project it started in, even if another opens meanwhile
      await openSongFolderNow();
      if (bridge.state !== "ready" || !bridge.can.has("songDownload")) return { error: "this version of the Togeda app can't download links: update it" };
      const r = await bridge.songDownload(origin, url, name);
      return "error" in r ? r : await read(r.token, name);
    };
    p.makeCopy = async () => {
      const origin = project;
      await openSongFolderNow();
      if (bridge.state !== "ready" || !bridge.can.has("songPlayableCopy")) return { error: "this version of the Togeda app can't make copies: update it" };
      bridge.onCopying = (f) => { p.fetching = f; p.onChange(); };
      toast("Choose the video to copy…");
      try {
        const r = await bridge.songPlayableCopy(origin);
        return !r ? null : "error" in r ? r : await read(r.token, r.name);
      } finally { bridge.onCopying = () => {}; p.fetching = null; p.onChange(); }
    };
  }
  p.canEdit = () => canEdit() && !version;
  if (REVIEW && p.mode === "dock") p.setMode("float"); // a reviewer's page has no Detail View to dock in
  return p;
}
let pic = newPic();
const newPicEdit = () => createPictureEdit({
  commentHere: (spot, ask) => (spot ? collab?.commentOnPicture(heardTick(), spot, { ask }) : collab?.commentAt(heardTick())), canComment: () => !!collab?.canComment(), inApp, keyOf: (id) => keyOfId(id),
  model, pic, user: () => sync.user, nameOf: (u) => (u === sync.user ? "You" : collab?.nameOf(u) ?? u), canEdit: () => canEdit(), invalidate: (m) => invalidate(m), toast: (t) => toast(t),
  playhead: () => playheadTick(), locate: (t) => locate(t), pxPerTick: () => st.pxPerTick,
  selected: () => selectedClips().map((c) => ({ id: c.id, name: c.name, s: c.span.s })),
  moveClips: (moves, spot) => {
    const all = model.clips();
    const place = () => placeFollowing(moves.flatMap((m) => { const c = all.find((x) => x.id === m.id); return c ? [{ id: c.id, span: { ...c.span, s: Math.max(0, m.s) } }] : []; }));
    if (!spot) { select(undo.step("Move Clip", place)); return; }
    undo.step("Spot Clip", () => { const ids = place(); model.setSpotted(ids); select(ids); });
  },
  undoGroup: (fn, name) => undo.step(name ?? null, fn),
  range: () => st.range,
  importGuide: (f, tick) => importGuide(f, tick),
  importPops: (f, ticks, name, markers) => importPops(f, ticks, name, markers),
});
let picEdit = newPicEdit();
let picSeen: string | null = null;
let size = { w: 800, h: 400 };
let rows: Row[] = [];
let scene: Scene;
let fileGhost: { row: number; s: number; e: number } | null = null;
/** Where a Session clip or scene dragged from the clip launcher would land, one per clip. */
let launchGhosts: { row: number; s: number; e: number }[] = [];
/** A press on a locked clip: if it turns into a drag, a toast says why nothing moves. */
let lockedPress: { x0: number; y0: number; n: number } | null = null;
window.addEventListener("pointerup", () => { lockedPress = null; });
const lockedToast = (n: number) => toast(`${n === 1 ? "That clip is" : `${n} clips are`} locked and stayed put: Unlock Clips in the clip menu frees ${n === 1 ? "it" : "them"}.`);
/** Live's insert marker: where a click on the tracks landed, as a thin line on that row (Leo 2026-10-28). */
let mark: { tick: number; row: string } | null = null;
let drag: null | {
  kind: "clips"; mode: "move" | "left" | "right" | "slip" | "stretch-l" | "stretch-r"; x0: number; y0: number; row0: number; tick0: number; copy: boolean;
  orig: Map<string, Span>; preview: Map<string, Span>; moved: boolean; primary: string;
  /** Takes dragged to another lane of their track, or onto the track itself (null). */
  lanes?: Map<string, string | null>;
  roll?: string; // Option-drag on an edit between two clips: the other clip's edge moves with it (Pro Tools' rolling edit)
  locked?: number; // selected clips left behind because they're locked (Lock Clips): said once the drag moves
  /** A stretch's preview (Pro Tools' TCE Trim): the clip's Seg. BPM and markers as they'll be. */
  stretch?: { wb: number; wm: WarpMarker[]; warp: Warp; pct: number };
} | {
  kind: "marker"; id: string; x0: number; tick0: number; at: number; moved: boolean; // a section's pill on the ruler
} | {
  kind: "loop"; tick0: number; moved: boolean; loop0: LocalState["loop"];
  at: number; move?: number; // where the press was (a click locates there); move: grabbed inside the loop, ticks from its start
  held?: number; // a new loop: when the press began, as it only draws after loopHold (a slip while clicking isn't a loop)
} | {
  kind: "zoom"; x0: number; y0: number; tick: number; px0: number; scroll0: number; moved: boolean; // the bar numbers (Live)
} | {
  kind: "pan"; x0: number; y0: number; scrollTick: number; scrollY: number; // Space+drag (hand)
} | {
  kind: "range"; tick0: number; row0: number; x0: number; y0: number; moved: boolean; free: boolean; // Pro Tools' Selector
  onClip: boolean; // pressed in a clip's top half
  keep?: [number, number]; // a range being extended or its edge dragged: the rows it covers stay in it
  flag?: boolean; // dragged by its flag on the bar numbers: the same tracks, only the time changes
} | {
  kind: "comp"; track: string; lane: string; tick0: number; free: boolean; moved: boolean; // a range on a take (Pro Tools' playlists)
} | {
  kind: "height"; id: string | string[] | null; h0: number; y0: number; last: number; // a track's bottom edge (Alt: every track, Alt+Shift: the selected ones)
} | {
  kind: "fade"; clip: string; which: "in" | "out"; fades: Fades; moved: boolean; // a fade handle on a clip
  bend?: { y0: number; b0: number }; // its curve's diamond: up or down bends it (Live)
} | {
  kind: "repeat"; root: string; min: number; end: number; moved: boolean; // a clip's loop corner (Logic's loop pointer)
} = null;
/** A section being dragged, drawn where it will go. */
let markerDraft: { id: string; tick: number } | null = null;
/** The fade being dragged, drawn before it is written. */
let fadeDraft: { clip: string; fades: Fades } | null = null;
let hoverClip: string | null = null;
let collab: Collab | null = null;
// Whose playback this page follows (Follow, below at setFollowing).
let following: { key: string; user: string } | null = null;
let followDriving = false, leaderLast: number | null = null, leaderView = "";
let exporting: ExportContext | null = null;
let importReport: ImportReport | null = null;
// Tracks from another song (./trackCopy.ts): the picker, the song it reads, Save as New Project's sheet.
let pick: PickState | null = null;
let pickSrc: { model: Model; project: string; name: string } | null = null;
let saveAs: SaveState | null = null;
let importing = false;
const ui = panelSignal();
/** The tempo and signature where the playhead is changed (the toolbar shows them; the tempo map moves them along the song). */
const here = signal();
const selTime = signal();
const layout = signal();
/** The rows the headers and the clip launcher keep in the page (rowWin, in row space), bumped when scrolling moves it. */
const rowWindow = signal();
let rowWin: readonly [number, number] = [-1e9, 1e9]; // all of them until the first frame
const ROW_STEP = 240;
function moveRowWindow() {
  const b = Math.floor(st.scrollY / ROW_STEP), h = Math.ceil(size.h / ROW_STEP);
  const w0 = (b - h) * ROW_STEP, w1 = (b + 2 * h + 1) * ROW_STEP;
  if (w0 !== rowWin[0] || w1 !== rowWin[1]) { rowWin = [w0, w1]; rowWindow.bump(); }
}
let hereKey = "";
const toastListeners = new Set<(text: string) => void>();

const myColor = () => PEOPLE[sync.colorIdx() % PEOPLE.length];
// Kept until the current task ends: Session View asks once per slot (300 slots read presence 300 times, 14 ms; panels-bench).
let othersNow: [string, Presence][] | null = null;
const others = () => {
  if (!othersNow) {
    othersNow = Object.entries(sync.presence.getAllStates()).filter(([k, v]) => k !== me && v) as [string, Presence][];
    queueMicrotask(() => { othersNow = null; });
  }
  return othersNow;
};
const trackColor = (t: { color: number }) => TRACK[((t.color % 12) + 12) % 12];
/** A clip's color on the timeline: grey when muted (Pro Tools), its own color, else its track's. */
const clipLook = (c: Clip, t: { color: number }) => (c.mute ? MUTED_CLIP : c.color !== undefined ? TRACK[c.color] : trackColor(t));
const MUTED_CLIP = "#7a7a80";
let switching = false; // another project is opening in this page (switchProject): no edits meanwhile
/** Stops a long Undo History jump where it is (undoTo); null when none runs. */
let jumping: (() => void) | null = null;
const canEdit = () => !switching && !jumping && sync.canEdit(); // an edit mid-jump would become a step the jump undoes
const projectName = () => REVIEW?.data.project ?? collab?.info?.name ?? "Project";
const rec = {
  on: false, saving: false, track: "", from: null as string | null, tick0: 0,
  // MIDI from a controller (pick 1): the take's messages at the ticks they were heard.
  midi: false, played: [] as { tick: number; d: number[] }[],
  native: false, pair: null as number | null,  // the app records (Native), and from which interface input pair
  mic: false,  // the app records the microphone (rec 18): a mono take
  // Loop recording: the loop in frames while it runs.
  loop: null as { s: number; e: number } | null,
};
/** The take now being recorded, for the timeline: where it started and the loop it goes round. */
function recordingDraw(rowOf: Map<string, number>) {
  if (!rec.on || !rowOf.has(rec.track)) return null;
  return { row: rowOf.get(rec.track)!, s: rec.tick0, loop: rec.loop ? { s: model.framesToTicks(rec.loop.s), e: model.framesToTicks(rec.loop.e) } : null };
}
const commands: Command[] = []; // filled under "Commands" below; the panels read it
let keySet: KeySet = localKeySet(); // Pro Tools or Live keys (LIVE_KEYS below); the panels read it from the first paint

// Browser panel state (see "Browser panel" below).
const preview = new Preview(() => ui.bump());
let previewOn = (() => { try { return localStorage.getItem("daw.previewOn") !== "0"; } catch { return true; } })();
let library: { files: LibraryFile[] | null; error: string; loading: boolean } = { files: null, error: "", loading: false };
const previewWanted = new Set<string>();        // library files fetched only to preview them
let pendingPreview: { key: string; hash: string; title: string } | null = null;
const outFiles = new Map<string, string | null>(); // drag to the desktop: hash -> DownloadURL value (null while readying)

// ---------- Panels (React, ./ui/) ----------

const fxPanel = createPluginPanel({
  bridge, get model() { return model; }, canEdit, toast, project: () => project,
  track: () => (st.selectedTrack === "master" ? model.masterTrack() : model.track(st.selectedTrack)) ?? null,
  user: () => sync.user,
  get undo() { return undo; },
  sendSlowly: (ms) => sync.sendSlowly(ms),
  autoMove: (track, key, id, v, end) => fxAutoMove(track, key, id, v, end),
});
engine.warps.onChange = () => ui.bump();
// Voice notes recorded by the app in the window (rec 16), else by the web view.
VoiceRecorder.app = () => (inApp ? bridge.voice() : null);
// Beats and hits found in the app when it can (rec 11, bridge core/Analyze.h), else in the page's worker.
engine.warps.inApp = async (blob, what) => {
  if (!inApp) return null;
  const m = await bridge.analyze(blob, what);
  return m?.at ? { at: m.at, bpm: m.bpm, downbeat: m.downbeat, confidence: m.confidence } : null;
};
drops.onChange(() => { ui.bump(); invalidate(false); });
// MIDI controllers through Togeda Bridge (./midi/): ctx is read when a controller moves, after it's made.
const midi = new MidiControl({
  get model() { return model; }, st, bridge, get session() { return sessionData; }, canEdit,
  volume: setVolume, pan: setPan, send: setSend, mute: toggleMute, solo: toggleSolo,
  selectTrack: (id) => ctx.act.selectTrack(id),
  playing: () => engine.playing(),
  play: () => ctx.act.play(),
  stop: () => ctx.act.stop(),
  toggleLoop,
  launch: (track, scene) => ctx.session.launch(track, scene),
  launchScene: (scene) => ctx.session.launchScene(scene),
  stopAll: () => ctx.session.stopAll(),
  playingClip: (track) => launcher.state(track, engine.position()).playing,
});
midi.onChange = () => ui.bump();
// Played on a controller (pick 1): kept for Capture, and for the take while recording MIDI. Where it was heard:
// the heard playhead less how long ago the app got it.
const played = new PlayedBuffer();
midi.onPlay = (d, ageMs) => {
  const now = performance.now() - ageMs, playing = engine.playing();
  const tick = playing ? heardTick() - (ageMs / 1000) * (model.bpmAt(heardTick()) / 60) * PPQ : null;
  if (!midiTarget()) return;
  played.add({ at: now, tick, d });
  if (rec.on && rec.midi && tick !== null) rec.played.push({ tick, d });
};
/** The MIDI track a controller plays (pick 1): the armed one, else the selected one if it's a MIDI track. */
function midiTarget(): string | null {
  const ok = (id: string | null) => !!id && !!model.track(id)?.midi && holdsClips(model.track(id)!);
  return ok(st.armed) ? st.armed : !st.armed && ok(st.selectedTrack) ? st.selectedTrack : null;
}
// Its instrument plays along (the app sends it the controllers directly): kept up to date as arming and selection change.
setInterval(() => bridge.midiThru(midiTarget()), 200);
// The tracks I'm touching play with a short lead (Leo 2026-11-29, live edits), with the plug-ins they play into: the selected track and
// the one my controller plays (plus any with its plug-in window open, which the client adds).
setInterval(() => {
  if (!tabs.front()) return; // a tab behind plays nothing
  const touched = [st.selectedTrack, midiTarget()].map((t) => t && autoNode(t)).filter((t): t is string => !!t);
  bridge.focus(touched, (t) => engine.downstream([t]));
}, 200);
// The Fades dialog's state, here as the page's first render asks for it (applyFades and the rest are with the commands).
let fadesOpen = false;
let lastFades: FadeSettings | null = null;
let fadePresets = localPresets();
void accountPresets().then((p) => { if (p) { fadePresets = p; ui.bump(); } }).catch(() => {});
/** The clips and edits the dialog works on: the range's, else the selected clips. */
function fadeTargets() {
  const r = st.range;
  return { r, clips: (r ? rangeClips(r) : selectedClips()).filter((c) => !c.lane && !!c.blob), edits: editsHere() };
}
function openFades() {
  if (!canEdit()) return;
  const { clips } = fadeTargets();
  if (!clips.length) { toast("Select clips, or a range of time, to fade."); return; }
  fadesOpen = true;
  ui.bump();
}
const fadesApi: FadesApi = {
  info() {
    if (!fadesOpen) return null;
    const { r, clips, edits: ed } = fadeTargets();
    if (!clips.length) return null;
    const c = clips[0], f = fadesOf(c, media.get(c.blob!)?.frames), ms = (fr: number) => Math.round((fr / model.rate() / model.warpSpeed(c)) * 1000);
    const start: FadeSettings = lastFades ?? {
      fin: { on: !ed.length, ms: c.fades && f[0] > DEFAULT_FADE_FRAMES ? ms(f[0]) : XFADE_MS, shape: c.fades ? f[2] : "lin" },
      fout: { on: !ed.length, ms: c.fades && f[1] > DEFAULT_FADE_FRAMES ? ms(f[1]) : XFADE_MS, shape: c.fades ? f[3] : "lin" },
      xf: { on: ed.length > 0, ms: XFADE_MS, place: "before", link: "auto" },
    };
    return { clips: clips.length, edits: ed.length, range: !!r, start };
  },
  close() { fadesOpen = false; ui.bump(); },
  apply(v) {
    const text = applyFades(v);
    if (text.ok) { lastFades = v; fadesOpen = false; toast(text.text); ui.bump(); }
    return text;
  },
  presets: () => fadePresets,
  savePreset(name, v) {
    fadePresets = [...fadePresets.filter((p) => p.name !== name), { name: name.trim().slice(0, 40), v }];
    savePresets(fadePresets);
    ui.bump();
  },
  deletePreset(name) { fadePresets = fadePresets.filter((p) => p.name !== name); savePresets(fadePresets); ui.bump(); },
};
// Strip Silence's panel (./strip.ts, ui/StripPanel.tsx): open, its settings, and the levels it reads.
let stripOpen = false;
let stripV: StripSettings = (() => {
  try { return { ...STRIP_DEFAULTS, ...JSON.parse(localStorage.getItem("daw.strip") ?? "{}") }; } catch { return { ...STRIP_DEFAULTS }; }
})();
// Files that play from disk hold no samples here: zoomed in to the sample
// line, the canvas gets the part on screen (and a screen either side), read
// when the view moves past it; the loudness inside the peaks is read a slice
// at a time (canvas.ts levelsOf).
const diskViews = new Map<string, { v: number; from: number; to: number; pcm: Float32Array[] | null; reading: boolean }>();
const diskReads = new Map<string, NonNullable<DrawClip["wave"]>["read"]>();
function diskWave(blob: string, a: Audio, perPeak: number, srcPerTick: number, s: number, srcAt: (ticksAfterS: number) => number) {
  let read = diskReads.get(`${blob}#${a.version}`);
  if (!read) diskReads.set(`${blob}#${a.version}`, read = { frames: a.frames, channels: a.count, at: (start, n) => media.pcm(blob, start, n) });
  if (srcPerTick / st.pxPerTick >= perPeak / 2) return { pcm: undefined, from: undefined, read };
  const t0 = Math.max(0, st.scrollTick - s), t1 = Math.max(t0, st.scrollTick + size.w / st.pxPerTick - s);
  const f0 = Math.max(0, Math.floor(Math.min(srcAt(t0), srcAt(t1)))), f1 = Math.min(a.frames, Math.ceil(Math.max(srcAt(t0), srcAt(t1))));
  let v = diskViews.get(blob);
  if (v && v.v !== a.version) v = undefined;
  if (v?.pcm && v.from <= f0 && v.to >= f1) return { pcm: v.pcm, from: v.from, read };
  if (!v?.reading) {
    const from = Math.max(0, f0 - (f1 - f0)), to = Math.min(a.frames, f1 + (f1 - f0));
    const got = { v: a.version, from, to, pcm: v?.pcm ?? null, reading: true };
    if (v) { got.from = v.from; got.to = v.to; } // the old part shows until the new one is in
    diskViews.set(blob, got);
    void media.pcm(blob, from, to - from).then((pcm) => {
      if (diskViews.get(blob) !== got) return;
      diskViews.set(blob, { v: a.version, from, to, pcm, reading: false });
      invalidate(false);
    });
  }
  return v?.pcm ? { pcm: v.pcm, from: v.from, read } : { pcm: undefined, from: undefined, read };
}
/** base64 of little-endian float32s (the app's levels) as floats. */
function b64Floats(b64: string): Float32Array {
  const bin = atob(b64), out = new Float32Array(Math.floor(bin.length / 4)), u8 = new Uint8Array(out.buffer);
  for (let i = 0; i < out.length * 4; i++) u8[i] = bin.charCodeAt(i);
  return out;
}
const stripLevels = new Map<string, { v: number; lv: Float32Array; block: number }>();
const diskLevels = new Map<string, { v: number; lv: Float32Array | null }>();
/** Counts the disk levels that have arrived: a Strip Silence plan made from peaks while they were read is stale then. */
let stripEpoch = 0;
/** The levels of a file that plays from disk: read once in the background, null until then (then a redraw). */
function diskLevelsOf(blob: string, ch: number | null, v: number): Float32Array | null {
  const key = `${blob}|${ch ?? ""}`, had = diskLevels.get(key);
  if (had?.v === v) return had.lv;
  diskLevels.set(key, { v, lv: null });
  // In the window the app reads them from the project's folder (rec 11): the page doesn't hold the whole file.
  const fromApp = inApp ? bridge.analyze(blob, "levels", ch).then((m) => (m?.levels ? b64Floats(m.levels) : null), () => null) : Promise.resolve(null);
  void fromApp.then(async (lv) => lv ?? await media.pcm(blob).then((pcm) => (pcm ? levels(pcm, ch) : null))).then((lv) => {
    if (!lv || diskLevels.get(key)?.v !== v) return;
    diskLevels.set(key, { v, lv });
    stripEpoch++;
    ui.bump();
    invalidate(false);
  });
  return null;
}
/** A clip's level, from its decoded audio, else the waveform's peaks while that comes. */
function levelsOf(c: Clip): { lv: Float32Array; block: number } | null {
  const a = media.get(c.blob!), key = `${c.blob}|${c.ch ?? ""}`;
  if (a) {
    const had = stripLevels.get(key);
    if (had && had.v === a.version) return had;
    const lv = a.channels ? levels(a.channels, c.ch) : diskLevelsOf(c.blob!, c.ch, a.version);
    if (lv) {
      const got = { v: a.version, lv, block: STRIP_BLOCK };
      stripLevels.set(key, got);
      return got;
    }
  }
  const w = media.wave(c.blob!);
  return w ? { lv: w.peaks, block: w.perPeak } : null;
}
type StripPart = { c: Clip; from: number; to: number; keep: [number, number][] };
let stripMemo: { key: string; parts: StripPart[]; waiting: string } | null = null;
/** What Strip Silence would do now: per clip (the range's, else the selected), the stretch it looks at and what stays. */
function stripPlan(): { parts: StripPart[]; waiting: string } {
  const r = st.range;
  const cs = (r ? rangeClips(r) : selectedClips()).filter((c) => !c.lane && !!c.blob);
  const key = JSON.stringify([stripEpoch, stripV, r && [r.s, r.e], cs.map((c) => [c.id, c.span, c.gainDb, c.blob, c.ch, media.get(c.blob!)?.version ?? -1])]);
  if (stripMemo?.key === key) return stripMemo;
  const parts: StripPart[] = [];
  let waiting = "";
  for (const c of cs) {
    const L = levelsOf(c);
    if (!L) { waiting ||= c.name; continue; }
    const o = c.span.o, end = o + c.span.n, len = model.lengthTicks(c);
    const from = r ? o + model.ticksToSrc(c, Math.max(0, r.s - c.span.s)) : o;
    const to = r ? Math.min(end, o + model.ticksToSrc(c, Math.min(len, r.e - c.span.s))) : end;
    if (to > from) parts.push({ c, from, to, keep: loudParts(L.lv, L.block, from, to, stripV, model.rate(), c.gainDb) });
  }
  stripMemo = { key, parts, waiting };
  return stripMemo;
}
/** The pieces each clip becomes: Strip keeps the loud stretches, Separate cuts there and keeps all. Outside a range, clips stay whole. */
function stripPieces(parts: StripPart[], separate: boolean): Map<string, [number, number][]> {
  const out = new Map<string, [number, number][]>();
  for (const { c, from, to, keep } of parts) {
    const o = c.span.o, end = o + c.span.n;
    const inner = separate ? separateParts(keep, from, to) : keep;
    const ps: [number, number][] = [];
    for (const p of [...(from > o ? [[o, from] as [number, number]] : []), ...inner, ...(to < end ? [[to, end] as [number, number]] : [])]) {
      const last = ps.at(-1);
      if (last && !separate && last[1] >= p[0]) last[1] = Math.max(last[1], p[1]); else ps.push([p[0], p[1]]);
    }
    out.set(c.id, ps);
  }
  return out;
}
/** The preview on the timeline: dark where audio goes, an outline round each stretch that stays. */
function stripDraw(rowOf: Map<string, number>): Scene["strip"] {
  if (!stripOpen) return undefined;
  const out: NonNullable<Scene["strip"]> = [];
  for (const { c, from, to, keep } of stripPlan().parts) {
    const row = rowOf.get(c.span.t);
    if (row === undefined) continue;
    const tick = (f: number) => c.span.s + model.srcToTicks(c, f - c.span.o);
    let at = from;
    for (const [a, e] of keep) {
      if (a > at) out.push({ row, s: tick(at), e: tick(a), keep: false });
      out.push({ row, s: tick(a), e: tick(e), keep: true });
      at = e;
    }
    if (to > at) out.push({ row, s: tick(at), e: tick(to), keep: false });
  }
  return out;
}
function openStrip() {
  if (!canEdit()) return;
  if (!(st.range ? rangeClips(st.range) : selectedClips()).some((c) => !c.lane && c.blob)) { toast("Select clips, or a range of time, to strip the silence from."); return; }
  if (quantOpen) quantizeApi.close(); // one side panel at a time
  stripOpen = true;
  invalidate();
  ui.bump();
}
function applyStrip(separate: boolean) {
  if (!canEdit()) return;
  const { parts, waiting } = stripPlan();
  if (waiting) { toast(`The audio of “${waiting}” is still loading. Try again in a moment.`); return; }
  if (!parts.length) { toast("Select clips, or a range of time, to strip the silence from."); return; }
  const pieces = stripPieces(parts, separate);
  const before = parts.length;
  let cut = 0;
  for (const { c } of parts) cut += c.span.n - (pieces.get(c.id) ?? []).reduce((n, [a, e]) => n + e - a, 0);
  const ids = model.cutInto(pieces);
  select(ids, st.range);
  const n = (k: number, one: string) => `${k} ${one}${k === 1 ? "" : "s"}`;
  toast(separate ? `Separated ${n(before, "clip")} into ${n(ids.length, "clip")}. ${keyLabel("Mod+Z")} undoes it.`
    : cut > 0 ? `Stripped ${(cut / model.rate()).toFixed(1)} s of silence: ${n(ids.length, "clip")} left. ${keyLabel("Mod+Z")} undoes it.`
    : `Nothing under ${stripV.db} dB to strip.`);
}
const stripApi: Ctx["strip"] = {
  info() {
    if (!stripOpen) return null;
    const { parts, waiting } = stripPlan();
    const pieces = stripPieces(parts, false);
    let cut = 0, kept = 0;
    for (const { c } of parts) { const ps = pieces.get(c.id) ?? []; kept += ps.length; cut += c.span.n - ps.reduce((n, [a, e]) => n + e - a, 0); }
    return { clips: parts.length, tracks: new Set(parts.map((p) => p.c.span.t)).size, kept, cut: cut / model.rate(), range: !!st.range, waiting };
  },
  settings: () => stripV,
  set(v) {
    stripV = v;
    try { localStorage.setItem("daw.strip", JSON.stringify(v)); } catch { /* private window */ }
    invalidate();
    ui.bump();
  },
  close() { stripOpen = false; invalidate(); ui.bump(); },
  apply: (separate) => applyStrip(separate),
};
function newSession() {
  return sessionActions({
    model, data: sessionData, sync, undo, media, st, canEdit, toast,
    selectClips: (ids) => select(ids),
    invalidate: () => invalidate(),
    openMenu: (x, y, items, keyboard) => openMenu(x, y, items, keyboard),
    pieceItems: (piece) => askItems({ k: "song", piece }, { comment: true }),
    launcher,
    transport: {
      playing: () => engine.playing(),
      position: () => (engine.playing() ? engine.position() : model.ticksToFrames(st.stopTick)),
      start: () => play(),
      publish: () => { dirtyEngine = true; },
    },
  });
}
// ---------- Quantize Audio (./quantize.ts, ui/QuantizeSheet.tsx) ----------

let quantOpen = false;
/** What Quantize Audio's preview draws (Scene.quant): the tracks and the moves. */
let quantView: { tracks: string[]; moves: { from: number; to: number }[] } | null = null;
/** Scene.quant from quantView: the rows of its tracks. */
const quantDraw = (rs: Row[]) => quantView && { rows: rs.flatMap((r, i) => (r.kind === "track" && quantView!.tracks.includes(r.trackId) ? [i] : [])), moves: quantView.moves };
/** What Quantize Audio works on: the range, or the selected clips' tracks from the first one's start to the last one's end. */
function quantTarget(): { tracks: string[]; s: number; e: number } | null {
  const r = st.range;
  if (r && r.e > r.s && r.tracks.length) return { tracks: r.tracks, s: r.s, e: r.e };
  const sel = selectedClips().filter((c) => !c.lane && !!c.blob);
  if (!sel.length) return null;
  return { tracks: [...new Set(sel.map((c) => c.span.t))], s: Math.min(...sel.map((c) => c.span.s)), e: Math.max(...sel.map((c) => c.span.s + model.lengthTicks(c))) };
}
/** The hits in the target's audio, or the name of a clip whose hits are still being found. */
function quantHits(q: { tracks: string[]; s: number; e: number }): { hits: QuantHit[]; waiting: string } {
  const hits: QuantHit[] = [];
  let waiting = "";
  for (const c of model.clips()) {
    if (c.lane || !c.blob || c.mute || !q.tracks.includes(c.span.t)) continue;
    const c0 = c.span.s, c1 = c0 + model.lengthTicks(c);
    if (c1 <= q.s || c0 >= q.e) continue;
    const on = engine.warps.onsets(media, c.blob), a = media.get(c.blob);
    // A file on disk: its attacks' loudness from its levels (to within 3 ms).
    const lv = a && !a.channels ? diskLevelsOf(c.blob, null, a.version) : null;
    if (!on || (a && !a.channels && !lv)) { waiting = c.name; continue; }
    const db = (f: number) => {
      if (a?.channels) return hitDb(a.channels, f, RATE);
      if (!lv) return 0;
      let peak = 0;
      for (let b = Math.floor(f / STRIP_BLOCK), end = Math.min(lv.length, Math.ceil((f + RATE * 0.01) / STRIP_BLOCK)); b < end; b++) peak = Math.max(peak, lv[b]);
      return peak > 0 ? 20 * Math.log10(peak) : -120;
    };
    for (const f of on) if (f >= c.span.o && f < c.span.o + c.span.n)
      hits.push({ track: c.span.t, tick: c0 + model.srcToTicks(c, f - c.span.o), db: db(f) });
  }
  return { hits, waiting };
}
/** The cuts and moves the settings make on the target. */
function quantPlan(v: QuantizeSettings) {
  const q = quantTarget();
  if (!q) return null;
  const { hits, waiting } = quantHits(q);
  const tm = model.tempoMap();
  const merge = Math.max(model.ticksFor(q.s, RATE * 0.03), v.grid / 2);
  const found = cuts(hits, { lead: v.lead && q.tracks.includes(v.lead) ? v.lead : null, sensitivity: v.sensitivity, merge, s: q.s, e: q.e });
  // Hits fixed by hand (pick 3) hold while the panel is open on the same selection.
  const key = `${q.tracks.join(",")}:${q.s}:${q.e}`;
  if (key !== quantKey) { quantKey = key; quantEdits = { add: [], remove: [] }; }
  const points = editHits(found, { add: quantEdits.add.filter((t) => t > q.s && t < q.e), remove: quantEdits.remove }, 1);
  return { q, waiting, hits: hits.length, points, moves: quantMoves(points, (t) => tm.barStart(t), v) };
}
/**
 * Hits you fix by hand in the preview (Beat Detective's Edit, sample cutting pick 3): a click on a
 * yellow line takes that hit out, an Option-click puts one in. Kept until the selection changes.
 */
let quantEdits: HitEdits = { add: [], remove: [] }, quantKey = "", quantLast: QuantizeSettings | null = null;
/** The hit line under the pointer while Quantize Audio is open (within 4 px), on one of its tracks. */
function quantHitAt(row: Row | null, tick: number): number | null | undefined {
  if (!quantOpen || !quantView || row?.kind !== "track" || !quantView.tracks.includes(row.trackId)) return undefined;
  const q = quantTarget();
  if (!q || tick <= q.s || tick >= q.e) return undefined;
  let best: number | null = null;
  for (const m of quantView.moves) if (Math.abs(m.from - tick) * st.pxPerTick <= 4 && (best === null || Math.abs(m.from - tick) < Math.abs(best - tick))) best = m.from;
  return best;
}
/** A press on the preview: takes a hit out or (Option) puts one in. True when it did. */
function quantClick(row: Row | null, tick: number, alt: boolean): boolean {
  const at = quantHitAt(row, tick);
  if (at === undefined || !canEdit() || (at === null && !alt)) return false;
  if (alt) quantEdits.add.push(Math.round(snap(tick, true)));
  else if (quantEdits.add.some((t) => Math.abs(t - at!) <= 1)) quantEdits.add = quantEdits.add.filter((t) => Math.abs(t - at!) > 1);
  else quantEdits.remove.push(at!);
  if (quantLast) quantizeApi.preview(quantLast);
  ui.bump();
  return true;
}
/** The info bar over the preview. */
function quantHover(row: Row | null, tick: number): string {
  const at = quantHitAt(row, tick);
  if (at === undefined) return "";
  return at !== null ? `Hit at ${fmtPos(at)}: click to take it out · ${ALT}-click: add a hit` : `Quantize Audio's hits: ${ALT}-click to add a hit here · click a yellow line to take one out`;
}
const quantizeApi: QuantizeApi = {
  info() {
    if (!quantOpen) return null;
    const q = quantTarget();
    if (!q) return null;
    const names = q.tracks.map((t) => model.track(t)?.name ?? "Track");
    return { tracks: q.tracks.map((id, i) => ({ id, name: names[i] })), where: `${fmtPos(q.s)} to ${fmtPos(q.e)}`, start: lastQuantize ?? { ...DEFAULT_QUANTIZE, grid: snapTicks() && snapTicks() <= PPQ ? snapTicks() : PPQ / 4 },
      edits: { added: quantEdits.add.length, removed: quantEdits.remove.length }, alt: ALT };
  },
  preview(v) {
    quantLast = v;
    const p = quantPlan(v);
    quantView = p && { tracks: p.q.tracks, moves: p.moves };
    if (scene) scene.quant = quantDraw(rows); // a redraw only: the scene isn't built again for this
    invalidate(false);
    if (!p) return { hits: 0, cuts: 0, moving: 0, waiting: "" };
    return { hits: p.hits, cuts: p.moves.length, moving: p.moves.filter((m) => m.to !== m.from).length, waiting: p.waiting };
  },
  close() { quantOpen = false; quantView = null; quantEdits = { add: [], remove: [] }; quantKey = ""; if (scene) scene.quant = null; invalidate(false); ui.bump(); },
  clearEdits() { quantEdits = { add: [], remove: [] }; if (quantLast) quantizeApi.preview(quantLast); ui.bump(); },
  separate(v) {
    // Beat Detective's Separate: the same hits cut on every track, nothing moved.
    const p = quantPlan(v);
    if (!p || !canEdit()) return { ok: false, text: "Select a range of time, or clips, to separate." };
    if (p.waiting) return { ok: false, text: `Still finding the hits in “${p.waiting}”. Try again in a moment.` };
    if (!p.points.length) return { ok: false, text: "No hits found here. Turn up Sensitivity, or pick another track to find the hits in." };
    const pre = model.ticksFor(p.q.s, PRE_HIT), at = p.points.map((t) => t - pre);
    const clips = model.clips().filter((c) => !c.lane && !!c.blob && !c.notes && p.q.tracks.includes(c.span.t));
    const pieces = piecesAt(model, clips, () => at, p.q);
    if (!pieces.size) return { ok: false, text: "The hits are too close to the clips' edges to cut." };
    let ids: string[] = [];
    undo.step("Separate Clip at Transients", () => { ids = model.cutInto(pieces); });
    lastQuantize = v;
    quantizeApi.close();
    select(ids);
    const text = `Separated ${plural(pieces.size, "clip")} into ${ids.length} at ${plural(p.points.length, "hit")}, the same places on each track. ${keyLabel("Mod+Z")} undoes it.`;
    toast(text);
    return { ok: true, text };
  },
  apply(v) {
    const p = quantPlan(v);
    if (!p || !canEdit()) return { ok: false, text: "Select a range of time, or clips, to quantize." };
    if (p.waiting) return { ok: false, text: `Still finding the hits in “${p.waiting}”. Try again in a moment.` };
    if (!p.moves.length) return { ok: false, text: "No hits found here. Turn up Sensitivity, or pick another track to find the hits in." };
    undo.step("Quantize Audio", () => {
      if (v.method === "warp") pinHits(p.q, p.moves);
      else {
        // Each cut a little ahead of its hit, so no attack is cut into; the piece still moves by the hit's distance to its line.
        const pre = model.ticksFor(p.q.s, RATE * 0.002);
        const cutAt = p.moves.map((m) => ({ from: m.from - pre, to: m.to - pre }));
        model.sliceAudio(p.q.tracks, p.q.s, p.q.e, cutAt, { fill: v.fill, xf: Math.round((v.xfadeMs / 1000) * RATE) });
      }
      model.doc.commit();
    });
    lastQuantize = v;
    quantizeApi.close();
    select([]);
    const n = p.moves.filter((m) => m.to !== m.from).length;
    const how = v.method === "warp" ? "with warp markers at the same places on each" : "cut in the same places on each";
    const text = `Quantized ${n} hit${n === 1 ? "" : "s"} on ${p.q.tracks.length === 1 ? "1 track" : `${p.q.tracks.length} tracks`}, ${how}. ${keyLabel("Mod+Z")} undoes it.`;
    toast(text);
    return { ok: true, text };
  },
};
/**
 * Quantize by warp markers (step 5c): on each clip in the target, a marker
 * at every cut, its beat where the cut goes, and one at each edge of the
 * range (or the clip) so the audio outside it stays put. A clip that isn't warped is
 * warped first at the song's tempo where it starts, so it plays as before.
 */
function pinHits(q: { tracks: string[]; s: number; e: number }, mv: { from: number; to: number }[]) {
  for (const c0 of model.clips()) {
    if (c0.lane || !c0.blob || !q.tracks.includes(c0.span.t)) continue;
    const a0 = c0.span.s, a1 = a0 + model.lengthTicks(c0);
    if (a1 <= q.s || a0 >= q.e) continue;
    const inside = mv.filter((m) => m.from > Math.max(q.s, a0) && m.from < Math.min(q.e, a1));
    if (!inside.length) continue;
    if (!isWarped(c0)) model.setWarp(c0.id, { ...(c0.warp ?? WARP_ON), on: true, mode: c0.warp?.mode ?? "beats" }, model.bpmAt(a0));
    const c = model.clipById(c0.id);
    const w = c && model.warpMap(c);
    if (!c || !w) continue;
    const srcAt = (t: number) => c.span.o + model.ticksToSrc(c, t - a0);
    const b0 = w.beat(c.span.o), beatOf = (t: number) => b0 + (t - a0) / PPQ;
    const lo = Math.max(q.s, a0), hi = Math.min(q.e, a1), fLo = srcAt(lo), fHi = srcAt(hi);
    const next: WarpMarker[] = c.wm.filter((m) => m.f < fLo || m.f > fHi);
    next.push({ f: fLo, b: beatOf(lo) }, { f: fHi, b: beatOf(hi) });
    for (const m of inside) next.push({ f: srcAt(m.from), b: beatOf(m.to) });
    const a = media.get(c.blob!);
    model.setWarpMarkers(c.id, next, a?.frames);
  }
}
let lastQuantize: QuantizeSettings | null = null;
function openQuantize() {
  if (!canEdit()) return;
  const q = quantTarget();
  if (!q) { toast("Select a range of time on the tracks to quantize, or their clips."); return; }
  // The preview shows on the timeline, left of the sheet: zoom so the range fills the room there.
  const room = size.w > 900 ? size.w - 490 : size.w;
  st.pxPerTick = clampZoom((room * 0.9) / Math.max(PPQ, q.e - q.s));
  st.scrollTick = Math.max(0, q.s - (room * 0.05) / st.pxPerTick);
  if (stripOpen) stripApi.close();
  invalidate(false);
  quantOpen = true;
  ui.bump();
}

// ---------- Find Loop (./loops.ts, ./loopPlace.ts, ui/LoopSheet.tsx; sample cutting pick 4) ----------

/** What Find Loop shows: the clip, how far it got, and the loops found (best of each length first). */
let loopState: { clip: string; name: string; status: "finding" | "ready" | "error"; text: string; loops: LoopFound[]; ch: Float32Array[]; bpb: number } | null = null;
let loopWorker: Worker | null = null, loopAsk = 0;
const LOOP_MAX = 8;
/** The bars and hits of the selected clip's take, then its loops, found in a worker. */
async function openFindLoop() {
  if (!canEdit()) return;
  const c = selectedClips().find((x) => !x.lane && !!x.blob && !x.notes);
  if (!c) { toast("Select an audio clip of a long take first: Find Loop finds the cleanest 1 to 16 bar loops in it."); return; }
  const sig = model.sig(), bpb = Math.max(2, Math.round((sig[0] * 4) / sig[1]));
  const me = ++loopAsk;
  loopState = { clip: c.id, name: c.name, status: "finding", text: `Finding the bars in “${c.name}”…`, loops: [], ch: [], bpb };
  if (stripOpen) stripApi.close();
  if (quantOpen) quantizeApi.close();
  ui.bump();
  const fail = (text: string) => { if (me === loopAsk && loopState) { loopState = { ...loopState, status: "error", text }; ui.bump(); } };
  try {
    await media.ensure(c.blob!);
    const all = await media.pcm(c.blob!);
    if (!all?.length) return fail(`The audio of “${c.name}” isn't loaded yet. Try again in a moment.`);
    const ch = c.ch != null ? [all[c.ch] ?? all[0]] : all.slice(0, 2);
    const grid = await engine.warps.beats(media, c.blob!);
    let on = engine.warps.onsets(media, c.blob!);
    for (let i = 0; !on && i < 150 && me === loopAsk; i++) { await new Promise((r) => setTimeout(r, 200)); on = engine.warps.onsets(media, c.blob!); }
    if (me !== loopAsk) return;
    if (!grid || grid.beats.length < bpb * 2) return fail(`No steady beat in “${c.name}”, so there are no bars to loop.`);
    const beats = Array.from(grid.beats), bars: number[] = [];
    for (let j = grid.downbeat % bpb; j < beats.length; j += bpb) bars.push(beats[j]);
    loopWorker ??= new Worker(new URL("./loops-worker.ts", import.meta.url), { type: "module" });
    const found = await new Promise<{ loops?: LoopFound[]; error?: string }>((done) => {
      const w = loopWorker!;
      w.onmessage = (e: MessageEvent<{ id: number; loops?: LoopFound[]; error?: string }>) => { if (e.data.id === me) done(e.data); };
      w.onerror = () => done({ error: "Find Loop stopped working. Try again." });
      w.postMessage({ id: me, input: { ch, rate: RATE, bars, beats, downbeat: grid.downbeat, onsets: on ? Array.from(on) : [], beatsPerBar: bpb, from: c.span.o, to: c.span.o + c.span.n, xfMs: 15 } });
    });
    if (me !== loopAsk || !loopState) return;
    if (found.error) return fail(found.error);
    const loops = bestLoops(found.loops ?? [], LOOP_MAX);
    if (!loops.length) return fail(`No loop found in “${c.name}”: it's shorter than a whole bar, or quiet.`);
    loopState = { ...loopState, status: "ready", text: "", loops, ch };
    ui.bump();
  } catch (e) { fail((e as Error).message); }
}
/** A loop's place on the timeline now (it's found in the clip's audio). */
function loopTicks(x: LoopFound): { s: number; e: number } | null {
  const c = loopState && model.clipById(loopState.clip);
  if (!c) return null;
  return { s: c.span.s + model.srcToTicks(c, x.s - c.span.o), e: c.span.s + model.srcToTicks(c, x.e - c.span.o) };
}
const loopApi: LoopApi = {
  info() {
    if (!loopState) return null;
    const clock = (f: number) => { const t = f / RATE, m = Math.floor(t / 60); return `${m}:${(t - m * 60).toFixed(1).padStart(4, "0")}`; };
    return {
      name: loopState.name, status: loopState.status, text: loopState.text,
      rows: loopState.loops.map((x, i) => ({
        n: i + 1, bars: x.bars, where: x.bars === 1 ? `Bar ${x.bar + 1}` : `Bars ${x.bar + 1}–${x.bar + x.bars}`,
        time: `${clock(x.s)}–${clock(x.e)}`, bpm: Math.round(x.bpm * 10) / 10, score: Math.round(x.score), notes: x.notes, tail: x.notes.some((t) => t.startsWith("cuts a tail")),
        also: alsoAt(x.also),
      })),
    };
  },
  listen(n) {
    const x = loopState?.loops[n - 1], t = x && loopTicks(x);
    if (!t) return;
    st.loop = { on: true, s: t.s, e: t.e };
    applyLoop();
    locate(t.s);
    if (!engine.playing()) play();
    ui.bump();
  },
  make(n, o) {
    const x = loopState?.loops[n - 1], c = loopState && model.clipById(loopState.clip);
    if (!x || !c || !loopState || !canEdit()) return { ok: false, text: "The clip isn't there any more." };
    const ch = loopState.ch, bpb = loopState.bpb;
    let got: ReturnType<typeof placeLoop> | null = null;
    try {
      undo.step("Make Loop", () => { got = placeLoop(model, c, x, { times: o.times, wrap: o.ring ? true : undefined, alike: alikeIn(ch), beatsPerBar: bpb, rate: RATE }); });
    } catch (e) { return { ok: false, text: (e as Error).message }; }
    const made = got as ReturnType<typeof placeLoop> | null;
    if (!made) return { ok: false, text: "Couldn't make the loop." };
    loopApi.close();
    select([made.id, ...made.reps]);
    reveal(made.track, model.clipById(made.id)?.span.s ?? null);
    const text = `Made a ${plural(x.bars, "bar")} loop of “${c.name}” on ${model.track(made.track)?.name ?? "a new track"}, ${plural(made.reps.length + 1, "time")}. ${keyLabel("Mod+Z")} undoes it.`;
    toast(text);
    return { ok: true, text };
  },
  close() { loopAsk++; loopState = null; ui.bump(); },
};

/**
 * Pro Tools' Edit › Separate Clip › At Transients and On Grid (sample cutting pick 1): the selected
 * clips, or the range, cut at every hit in each track's own audio (Quantize Audio's sensitivity) or
 * at every grid line (Snap's grid, else beats). Nothing moves; one undo step; the pieces stay selected.
 */
/** Where else the same loop plays, in words ("also at bars 9 and 13"), or "". */
function alsoAt(also: number[] | undefined): string {
  if (!also?.length) return "";
  const b = also.slice(0, 6).map((x) => x + 1), more = also.length - b.length;
  const list = b.length === 1 ? `${b[0]}` : `${b.slice(0, -1).join(", ")}${more ? ", " + b[b.length - 1] : ` and ${b[b.length - 1]}`}`;
  return `also at ${b.length === 1 && !more ? "bar" : "bars"} ${list}${more ? ` and ${more} more` : ""}`;
}

/** Where the selected clips (or the range) would be cut at their hits or on the grid: source-frame pieces per clip, or null after a toast. */
function cutPlan(how: "transients" | "grid", verb: string): { pieces: Map<string, [number, number][]>; free: Clip[]; r: typeof st.range } | null {
  const r = st.range;
  const clips = (r ? rangeClips(r) : selectedClips()).filter((c) => !c.lane && !!c.blob && !c.notes);
  if (!clips.length) { toast(`Select audio clips, or a range of time on audio tracks, to ${verb} ${how === "grid" ? "on the grid" : "at their hits"}.`); return null; }
  const free = movable(clips);
  if (!free.length) return null;
  const s = r?.s ?? Math.min(...free.map((c) => c.span.s)), e = r?.e ?? Math.max(...free.map((c) => model.clipEnd(c)));
  const tracks = [...new Set(free.map((c) => c.span.t))];
  let at: (c: Clip) => number[];
  if (how === "grid") {
    const step = st.snap === "off" || st.snap === "frame" ? model.beatTicksAt(s) : snapTicks();
    const lines = gridLines(s, e, step, model.tempoMap());
    at = () => lines;
  } else {
    const { hits, waiting } = quantHits({ tracks, s, e });
    if (waiting) { toast(`Still finding the hits in “${waiting}”. Try again in a moment.`); return null; }
    const sens = (lastQuantize ?? DEFAULT_QUANTIZE).sensitivity, merge = model.ticksFor(s, RATE * 0.03), pre = model.ticksFor(s, PRE_HIT);
    const per = new Map(tracks.map((t) => [t, cuts(hits, { lead: t, sensitivity: sens, merge, s, e }).map((x) => x - pre)]));
    at = (c) => per.get(c.span.t) ?? [];
  }
  const pieces = piecesAt(model, free, at, r ?? undefined);
  if (!pieces.size) { toast(how === "grid" ? "No grid lines cross those clips: pick a finer grid in Snap." : "No hits found in those clips. Quantize Audio… lets you turn up Sensitivity and add hits by hand."); return null; }
  return { pieces, free, r };
}

function separateAt(how: "transients" | "grid") {
  if (!canEdit()) return;
  const plan = cutPlan(how, "separate");
  if (!plan) return;
  const { pieces, r } = plan;
  let ids: string[] = [];
  undo.step(how === "grid" ? "Separate Clip on Grid" : "Separate Clip at Transients", () => { ids = model.cutInto(pieces); });
  select(ids, r);
  toast(`Separated ${plural(pieces.size, "clip")} into ${ids.length} ${how === "grid" ? "on the grid" : "at their hits"}. ${keyLabel("Mod+Z")} undoes it.`);
}

/**
 * Slice to MIDI Track (Live's Slice to New MIDI Track) and New Drum Kit (sample cutting pick 5): the pieces become
 * pads of an AUSampler kit on a new MIDI track, played by a MIDI clip where the audio was; the audio clips are
 * muted. In the Togeda window on a Mac only: the app gives AUSampler the project's own slice files.
 */
async function makeKit(how: "transients" | "grid" | "clips") {
  if (!canEdit()) return;
  if (!(inApp && isMac)) { toast("Drum kits play through Apple's AUSampler: use Togeda for Mac."); return; }
  let pieces: KitPiece[];
  if (how === "clips") {
    const clips = movable(selectedClips().filter((c) => !c.lane && !!c.blob && !c.notes));
    if (!clips.length) { toast("Select the audio clips to make pads of: one pad a clip."); return; }
    pieces = clips.map((c) => ({ clip: c, a: c.span.o, b: c.span.o + c.span.n }));
  } else {
    const plan = cutPlan(how, "slice");
    if (!plan) return;
    const r = plan.r;
    pieces = [];
    for (const c of plan.free) {
      const list = plan.pieces.get(c.id) ?? [[c.span.o, c.span.o + c.span.n] as [number, number]];
      for (const [a, b] of list) {
        const t = c.span.s + model.srcToTicks(c, a - c.span.o);
        if (!r || (t >= r.s - 1 && t < r.e)) pieces.push({ clip: c, a, b });
      }
    }
  }
  let plan: ReturnType<typeof kitPlan>;
  try { plan = kitPlan(model, pieces); } catch (e) { toast((e as Error).message); return; }
  const first = plan.pieces[0].clip, name = `${first.name.replace(/ Slice \d+$/, "")} Kit`;
  // At transients the hits are sorted into a drum kit (drumSort.ts), from clips a pad a clip, on the grid in order.
  const mode = how === "transients" ? "drums" : how === "clips" ? "clips" : "chops";
  let layout: ReturnType<typeof kitLayout>, hashes: string[];
  try {
    // Warped clips: their renders at the song's tempo, made first if they aren't yet.
    const warpOf = (c: Clip) => (isWarped(c) ? engine.warps.play(media, c, warpTempoOf(c)) : null);
    if (plan.pieces.some((p) => isWarped(p.clip))) { plan.pieces.forEach((p) => warpOf(p.clip)); await engine.warps.idle(); }
    const audio = await Promise.all(plan.pieces.map((p) => pieceAudio(toolDeps, p, warpOf(p.clip))));
    layout = kitLayout(plan, mode, mode === "chops" ? undefined : audio.map((x) => hitSound(x.chs, RATE, x.before)));
    toast(`Making ${plural(layout.pads.length, "pad")}…`);
    hashes = await padFiles(toolDeps, layout.pads.map((p) => ({ chs: audio[plan.pieces.indexOf(p.piece)].chs, name: p.name })), first.name);
  } catch (e) { toast((e as Error).message); return; }
  let made: ReturnType<typeof placeKit> | null = null;
  try {
    undo.step(how === "clips" ? "New Drum Kit" : "Slice to MIDI Track", () => {
      made = placeKit(model, layout, hashes, { name, after: first.span.t });
      model.setClipLook([...new Set(pieces.map((p) => p.clip.id))], { mute: true });
    });
  } catch (e) { toast((e as Error).message); return; }
  if (!made) return;
  select([(made as ReturnType<typeof placeKit>).clip]);
  const what = padsText(layout);
  toast(`${name}: ${plural(layout.pads.length, "pad")}${what ? ` (${what})` : ""} ${keysText(layout)}, played where the audio was (now muted). ${keyLabel("Mod+Z")} undoes it.`);
}

/**
 * Combine into Kit (sound groups rec 2, kitTracks.ts): the selected MIDI tracks printed through their instruments,
 * cut at their own notes into pads of one AUSampler kit on a new MIDI track, a pad a sound named after its track;
 * the sources go into a closed, inactive "<kit> Sources" group. One undo step. Togeda for Mac only, as kits are.
 */
const kitBusy = new Set<string>();
async function combineKit(ids: string[]) {
  if (!canEdit()) return;
  if (!(inApp && isMac)) { toast("Kits play through Apple's AUSampler: use Togeda for Mac."); return; }
  const problem = combineProblem(model, ids, bridge);
  if (problem) { toast(problem); return; }
  if (ids.some((id) => kitBusy.has(id))) return;
  ids.forEach((id) => kitBusy.add(id));
  const release = holdReload("Combine into Kit");
  const plan = tidyPlan(model, { notKit: [] });
  const name = plan.kit && plan.kit.ids.every((id) => ids.includes(id)) ? plan.kit.name : `${familyOf(model.track(ids[0])!.name)?.name ?? "One-Shots"} Kit`;
  try {
    toast(`Printing ${plural(ids.length, "track")} for ${name}…`);
    const prints = await printSources({ model, media, engine, bridge }, ids, (fn) => undo.quiet("kit", fn));
    const made = kitFromAudio(model, prints, name, RATE);
    toast(`Making ${plural(made.layout.pads.length, "pad")}…`);
    const hashes = await padFiles(toolDeps, made.layout.pads.map((p, i) => ({ chs: made.audio[i], name: p.name })), name);
    const first = model.track(ids[0])!;
    let kit: ReturnType<typeof placeKit> | null = null;
    undo.step("Combine into Kit", () => {
      kit = placeKit(model, made.layout, hashes, { name, after: first.id, drums: false, color: first.color });
      keepSources(model, kit.track, kit.key, made.from, hashes);
    });
    if (!kit) return;
    st.trackSel = [];
    st.selectedTrack = (kit as ReturnType<typeof placeKit>).track;
    toast(`${name}: ${plural(made.layout.pads.length, "pad")} ${keysText(made.layout)} from ${ids.map((id) => model.track(id)?.name).join(", ")}. The sources are kept, inactive, in ${name} Sources; ${keyLabel("Mod+Z")} undoes it.`);
  } catch (e) {
    toast(`Couldn't make ${name}: ${(e as Error).message}`);
  } finally { ids.forEach((id) => kitBusy.delete(id)); release(); }
}

/** Update Kit: a kit made from tracks prints its sources again into the same pads; notes and pad levels stay. */
async function updateKit(kitId: string) {
  if (!canEdit()) return;
  if (!(inApp && isMac)) { toast("Kits play through Apple's AUSampler: use Togeda for Mac."); return; }
  const t = model.track(kitId), slot = t?.fx.find((x) => isKit(x));
  if (!t || !slot) return;
  const { ids, gone } = kitSourceTracks(model, kitId);
  if (!ids.length) { toast(`${t.name}'s source tracks are gone, so there's nothing to print again.`); return; }
  if (bridge.state !== "ready") { toast(`Connect ${BRIDGE} to update the kit: it prints the instruments.`); return; }
  if (kitBusy.has(kitId)) return;
  kitBusy.add(kitId);
  const release = holdReload("Update Kit");
  try {
    toast(`Printing ${plural(ids.length, "source")} of ${t.name}…`);
    const prints = await printSources({ model, media, engine, bridge }, ids, (fn) => undo.quiet("kit", fn));
    const from = model.kitSources(kitId), fresh = from.filter((k) => ids.includes(k.track));
    const hashes = await padFiles(toolDeps, fresh.map((k) => ({ name: k.name, chs: padAgain(model, prints.find((p) => p.track === k.track)!, k) })), t.name);
    fresh.forEach((k, i) => { k.hash = hashes[i]; });
    undo.step("Update Kit", () => {
      model.setKitSources(kitId, from, false);
      model.setKit(kitId, slot.key, kitStateOf(from));
    });
    toast(`${t.name}: ${plural(fresh.length, "pad")} printed again${gone.length ? `; ${from.filter((k) => gone.includes(k.track)).map((k) => k.name).join(", ")} kept as they were (source deleted)` : ""}.`);
  } catch (e) {
    toast(`Couldn't update ${t.name}: ${(e as Error).message}`);
  } finally { kitBusy.delete(kitId); release(); }
}

const ctx: Ctx = {
  ui, here, selTime, layout, rowWindow, rowWin: () => rowWin, playing: () => engine.playing(), model, sync, undo, media, bridge, fxPanel, st, rec, midi, // model, sync, undo and media change with the project (switchProject)
  undoTo,
  collab: () => collab,
  rows: () => rows,
  selectedTracks: () => selectedTracks(),
  inClosedGroup: (t) => inClosedGroup(t) || isHidden(t),
  parsePos: (text) => parsePos(text),
  canEdit, myColor, others, following: () => following, trackColor, personColor, fmtPos, audioState, fxTrouble, projectName, alternatives: () => { const m = mainOf(project); return { main: m && altsHere() ? mainName(m) : null, items: altItems() }; }, projectId: () => project, toast,
  warpPending: (c) => isWarped(c) && engine.warps.pending(c, warpTempoOf(c)),
  warpFailed: (c) => isWarped(c) && engine.warps.failedFor(c, warpTempoOf(c)),
  onsets: (blob) => engine.warps.onsets(media, blob),
  playhead: () => heardTick(), // what is heard: a playing playhead runs ahead by the output latency
  snap: (tick, free) => snap(tick, free),
  toasts: { listen(f) { toastListeners.add(f); return () => toastListeners.delete(f); } },
  exporting: () => exporting,
  audio: () => ({ ...engine.audioStatus(), started: engine.started, recording: rec.on }),
  menuTree: () => browserMenus(),
  drops,
  loudness: (reset) => engine.loudness(reset),
  autoNode,
  autoShownOf: (track) => autoEdit.shown(track),
  importReport: () => importReport,
  copy: {
    pick: () => pick,
    toggle(id) { if (pick) pickSet({ on: pick.on.includes(id) ? pick.on.filter((x) => x !== id) : [...pick.on, id] }); },
    all(on) { if (pick?.rows) pickSet({ on: on ? pick.rows.map((r) => r.id) : [] }); },
    place(p) { pickSet({ place: p }); },
    choose(id, name) { void importFrom(id, name); },
    importFrom(id, name) { void importFrom(id, name); },
    bringBack(v) { void bringBack(v); },
    go() { void pickGo(); },
    close() { if (!pick?.busy) { pick = null; pickSrc = null; ui.bump(); } },
    save: () => saveAs,
    setSave(patch) { if (saveAs) { saveAs = { ...saveAs, ...patch }; ui.bump(); } },
    create() { void createFromTracks(); },
    closeSave() { if (!saveAs?.busy) { saveAs = null; ui.bump(); } },
  },
  commands,
  keySet: () => keySet,
  picture: { track: pic, edit: picEdit },
  tempo: tempoEdit,
  plan: planEdit,
  fades: fadesApi,
  strip: stripApi,
  quantize: quantizeApi,
  loops: loopApi,
  session: newSession(),
  browse: {
    preview,
    previewOn: () => previewOn,
    setPreviewOn(on) {
      previewOn = on;
      try { localStorage.setItem("daw.previewOn", on ? "1" : "0"); } catch { /* private window */ }
      if (!on) preview.stop();
      ui.bump();
    },
    play: (key, type, data, title) => void playItem(key, type, data, title),
    add: (type, data, track, tick) => void addItem(type, data, track ?? null, tick ?? null),
    drop: dropItem,
    selectClips(ids) { select(ids); },
    importOnly(files, folder) { void importOnly(files, folder); },
    library: () => library,
    loadLibrary: () => void refreshLibrary(),
    save: (hash) => void saveFile(hash),
    prepareOut,
    out: (hash) => outFiles.get(hash) ?? null,
  },
  act: {
    play() { if (!engine.playing()) playFromCursor(); },
    stop() {
      // Stop ends a Clip FX preview first, and only that: the playhead stays (Pro Tools' AudioSuite Preview).
      if (stopClipPreview() && !engine.playing()) { invalidate(false); return; }
      if (rec.on) { void stopRecording(); return; }
      if (engine.playing()) st.stopTick = stopPlace();
      stop();
    },
    stopForPreview() { if (engine.playing() && !rec.on) { st.stopTick = stopPlace(); stop(); } },
    record() { void (rec.on ? stopRecording() : startRecording()); },
    toggleLoop,
    setLoop(s, e) { if (e > s) { st.loop = { on: true, s: Math.max(0, s), e }; applyLoop(); ui.bump(); } },
    toggleClock() { st.clock = st.clock === "bars" ? "time" : "bars"; clockChosen = true; invalidate(false); },
    setSnap(v) { st.snap = v; ui.bump(); },
    setNudge(v) { st.nudge = v; ui.bump(); },
    setTempo,
    warp: setWarpOn,
    autoWarp: (id) => void autoWarpSong(id),
    warpMode: setWarpMode,
    segBpm: setSegBpm,
    warpSet: setWarpParts,
    setSig(n, d) {
      // The signature where the playhead is: the change in force there, or the song's first.
      const map = model.tempoMap(), bar = Math.floor(map.barAt(playheadTick()) + 1e-9), ch = map.sigs.filter((x) => x.bar <= bar).at(-1);
      const [n0, d0] = ch ? [ch.n, ch.d] : model.sig();
      if (!canEdit() || (n === n0 && d === d0)) { ui.bump(); return; }
      if (ch) model.editSigs([{ id: ch.id, bar: ch.bar, n, d }]); else model.setSig(n, d);
    },
    toggleSidebar() { st.sidebar = !st.sidebar; ui.bump(); },
    openProject: (id) => openProjectTab(id),
    replaceProject: (id) => { if (inTabs && tabs.list().length > 1) tabs.close(tabs.me()); else void switchProject(id); },
    sendAlbumMix: (id) => void (async () => {
      if (id !== project) await switchProject(id);
      if (id === project) collab?.openShare("review");
    })(),
    async renameProject(name: string) {
      const n = name.trim(), info = collab?.info;
      if (!n || !info || n === info.name) return;
      try {
        if (isLocalProject(project)) renameLocalProject(project, n); // not on the server yet: it goes up with this name
        else await api(`/v1/projects/${project}`, { method: "PATCH", body: { name: n }, project });
        info.name = n;
        document.title = `${n} · Togeda`;
        bridge.sync(heardModel(), project, n);
        window.dispatchEvent(new Event("togeda:projects")); // the Projects list in the browser shows the new name
        ui.bump();
      } catch {
        toast("Couldn't rename the project. Check your connection and try again.");
      }
    },
    setView,
    setDetail(view) { st.fx = view === "track"; st.process = view === "process"; showDetail(true); }, // "process": Clip View, picker open
    locate: (tick) => locate(tick),
    selectRange(r) { st.range = r && r.e > r.s ? r : null; if (st.range) { st.selection = rangeClips(st.range).map((c) => c.id); st.fxSel = []; } sync.setPresence({ sel: st.selection }); invalidate(); },
    toggleFx() { st.fx = !st.fx; st.process = false; showDetail(true); },
    exportDialog,
    projectSettings(open) { st.settings = open; ui.bump(); },
    sendReview: (o) => sendReview(o),
    reviewCover: (id) => reviewCover(id),
    shareCard: () => void sendCard(),
    get copyOnline() { return copyOnline; },
    get stopSharing() { return stopShare; },
    downloadOriginals,
    importFiles(files) { void importAt(files, null, 0); },
    addTrack(kind) { if (kind === "midi") newMidiTrack(); else newTrack(); },
    loadDemo,
    trackHeight: setTrackHeight,
    fold(id) { st.takesShown.has(id) ? st.takesShown.delete(id) : st.takesShown.add(id); invalidate(); },
    foldGroup(id) { st.closedGroups.has(id) ? st.closedGroups.delete(id) : st.closedGroups.add(id); invalidate(); },
    mute: (id, all) => {
      const on = !model.track(id)?.mute;
      if (!all) { forTracks(id, (x) => { if (!!model.track(x)?.mute !== on) toggleMute(x); }, true); return; }
      undo.step("Mute", () => { for (const t of model.allTracks()) if (!!t.mute !== on) toggleMute(t.id); });
    },
    solo: (id, all) => {
      const on = !st.solo.has(id);
      if (!all) { forTracks(id, (x) => { if (st.solo.has(x) !== on) toggleSolo(x); }, true); return; }
      if (on) for (const t of model.allTracks()) st.solo.add(t.id); else st.solo.clear();
      invalidate();
    },
    soloSafe: (id) => toggleSoloSafe(id),
    section(key, op) {
      if (op === "go") { const x = model.sections().find((s) => s.key === key); if (x) { locate(x.start); reveal(st.selectedTrack ?? model.tracks()[0]?.id ?? "", x.start); } }
      else if (op === "duplicate") duplicateSection(key);
      else deleteSectionTime(key);
    },
    moveSection(key, target, after, copy = false) {
      const t = after ? sectionTime(target)?.e : model.sections().find((s) => s.key === target)?.start;
      if (t === undefined) return;
      if (copy) copySectionTo(key, t);
      else if (key !== target) moveSectionTo(key, t);
    },
    hideTracks: (ids, hide) => hideTracks(ids, hide),
    showTrack(id) { if (st.hidden.has(id)) hideTracks([id], false); selectTrack(id); reveal(id, null); },
    follow: (key) => setFollowing(key),
    goToPlayhead: (key) => { const p = others().find(([k]) => k === key)?.[1]; if (p && typeof p.play === "number") { locate(p.play); showTick(p.play); } },
    findTrack(open) { st.findTrack = open; ui.bump(); },
    arm(id) { if (!rec.on) { setArmed(st.armed === id ? null : id); invalidate(); } },
    audition: toggleAudition,
    openFx(id) { st.selectedTrack = id; st.fx = true; invalidate(); },
    selectTrack, // as in Live: a track header shows its devices
    selectFx(unit, add = false) {
      st.fxSel = !unit ? [] : !add ? [unit] : st.fxSel.includes(unit) ? st.fxSel.filter((u) => u !== unit) : [...st.fxSel, unit];
      if (unit && st.selection.length) select([]);
      ui.bump();
    },
    groupFx: groupFx,
    ungroupFx: ungroupFx,
    macroMap(v) { st.macroMap = v; ui.bump(); },
    midiMap(on) { midi.setMapping(on ?? !midi.mapping); },
    rename(id, name) { if (canEdit()) model.setTrack(id, { name }); },
    volume: (id, db, commit) => relative(id, db, commit, (x) => x === "master" ? model.master().volumeDb : model.track(x)?.volumeDb ?? 0, -60, 6, setVolume, true),
    dropLive(key) { st.liveVol.delete(key); st.livePan.delete(key); dirtyEngine = true; invalidate(false); ui.bump(); },
    send: setSend,
    sendPre(track, ret, pre) {
      const s = model.tracks().find((t) => t.id === track)?.sends[ret];
      if (canEdit()) model.setSend(track, ret, s?.[0] ?? SEND_OFF_DB, pre);
    },
    addReturn,
    audioTo(track, to) {
      if (!canEdit()) return;
      // With several tracks selected, every one of them goes to the same place (Logic), except the place itself.
      const ids = editTargets(track).filter((x) => x !== to && model.track(x)?.kind === "audio");
      const bad = ids.filter((x) => to !== null && !model.canRoute(x, to));
      if (bad.includes(track) || (ids.length === 1 && bad.length)) { toast("That would make a feedback loop, so the Output stays as it was."); return; }
      undo.step("Output", () => { for (const x of ids) if (!bad.includes(x)) model.setAudioTo(x, to); });
      if (bad.length) toast(`${bad.length === 1 ? "One selected track" : `${bad.length} selected tracks`} would make a feedback loop, so ${bad.length === 1 ? "its" : "their"} Output stays as it was.`);
    },
    audioFrom(track, from) { if (canEdit() && from !== track) model.setAudioFrom(track, from); },
    pan: (id, v, commit) => relative(id, v, commit, (x) => model.track(x)?.pan ?? 0, -1, 1, setPan),
    copyToMain(track, lane) { copyToMain(track, lane); },
    updateKit(id) { void updateKit(id); },
    toggleMono() { st.mono = !st.mono; engine.setMono(st.mono); ui.bump(); },
    toggleBypass() { st.bypass = !st.bypass; dirtyEngine = true; invalidate(false); ui.bump(); },
    toggleAuto() { st.autoShow = !st.autoShow; if (!st.autoShow) st.autoSel = null; invalidate(); },
    autoTarget: (track, from, to) => autoEdit.setTarget(track, from, to),
    autoLaneShown: (track, target, on) => autoEdit.setShown(track, target, on),
    autoMode: (track, mode) => autoEdit.setMode(track, mode),
    autoMenu(track, target, x, y) { openMenu(x, y, laneMenu(track, target, null)); },
    clipGain(db) { const id = st.selection[0]?.split("@")[0]; if (id && canEdit()) model.setClip(id, { gainDb: db }); },
    closeExport() { exporting = null; ui.bump(); },
    setLatency(mode) { if (!rec.on) void engine.setMode(mode); },
    calibrate: () => void calibrateLatency(),
    inputMonitoring: () => monitorOn,
    setInputMonitoring(on) {
      monitorOn = on;
      try { localStorage.setItem("togeda.inputMonitor", on ? "1" : "0"); } catch { /* private window */ }
      syncMonitor();
      ui.bump();
    },
    calibration: () => {
      const l = recorder?.hasInput ? recorder.latency() : null;
      return { ...calibration, takeMs: l ? (l.frames * 1000) / ENGINE_RATE : null, source: l?.source ?? null };
    },
    startNative: () => void startNative(),
    playbackEngine: () => (nativeHere ? (engine.nativeOn ? "native" : "browser") : null),
    nativeWhy: () => (nativeHere && !engine.nativeOn && !handBack ? nativeWhy : null),
    nativeOut: () => (engine.nativeOn ? bridge.nativeOutInfo : null),
    setNativeBuffer: (frames) => setNativeBuffer(frames),
    nativeExclusive: () => nativeExclusive(),
    setNativeExclusive: (on) => setNativeExclusive(on),
    closeImportReport() { importReport = null; ui.bump(); },
    trackMenu(id, x, y) { st.selectedTrack = id; openMenu(x, y, trackMenu(id)); invalidate(); },
    pieceItems: (anchor, o) => askItems(anchor, o),
    insertMenu(sel, track, unit, x, y) { st.selectedTrack = sel; st.fx = true; st.fxSel = [unit]; openMenu(x, y, fxMenu(sel, track, unit)); invalidate(); },
    fxMenu: (track, unit, o) => forRole(fxMenu(track === model.masterId() ? "master" : track, track, unit, o)),
    moveTrack(id, before) { if (canEdit()) model.moveTrack(id, before); },
    closeMenu() { st.menu = null; ui.bump(); },
    openMenu: (x, y, items, keyboard) => openMenu(x, y, items, keyboard),
    setShortcuts(open) { st.shortcuts = open; ui.bump(); },
    setKeySet(set) { setKeySet(set); saveKeySet(set); },
    endEdit(value) {
      const e = st.inlineEdit;
      st.inlineEdit = null;
      ui.bump();
      if (e && value && value !== e.value && canEdit()) e.commit(value.slice(0, 64));
    },
    invalidate: () => invalidate(),
  },
};
const root = createRoot($("#root"));
flushSync(() => root.render(<App ctx={ctx} project={project} />));
const canvasEl = $<HTMLCanvasElement>("#canvas");
const timeline = $("#timeline");
// The playhead's tag at the window's edge: back to the playhead, and Follow starts again.
$("#playhead-tag").addEventListener("click", () => {
  st.scrollTick = Math.max(0, playheadTick() - (size.w * (follow === "center" ? 0.5 : 0.1)) / st.pxPerTick);
  followPaused = false;
  invalidate(false);
});
let canvas!: ArrangeCanvas; // set once CanvasKit has loaded (end of this file)

// ---------- Song overview (./overview.ts) ----------

const OVERVIEW_KEY = "daw.overview";
/** Show or hide the clip launcher beside the timeline (ui/Launcher.tsx), mine; the frame loop sees the width change. */
function toggleLauncher() {
  st.launcher = !launcherShown({ ...st, view: "arrange" });
  try { localStorage.setItem(LAUNCHER_KEY, st.launcher ? "1" : "0"); } catch { /* private window */ }
  if (st.view === "session") setView("arrange");
  ui.bump();
  invalidate(false);
}
let overviewOn = (() => { try { return localStorage.getItem(OVERVIEW_KEY) !== "0"; } catch { return true; } })();
const overview = new Overview($<HTMLCanvasElement>("#overview"), { setView: setViewRange, fit: fitSong });
$("#overview-row").hidden = !overviewOn || !!REVIEW;
function toggleOverview() {
  overviewOn = !overviewOn;
  try { localStorage.setItem(OVERVIEW_KEY, overviewOn ? "1" : "0"); } catch { /* private window */ }
  $("#overview-row").hidden = !overviewOn || !!REVIEW;
  invalidate(false);
}
/** Shows ticks s to e across the timeline (the overview's box); past the zoom's limits the `keep` end stays put. */
function setViewRange(s: number, e: number, keep: "s" | "e" = "s") {
  st.pxPerTick = clampZoom(size.w / Math.max(PPQ / 4, e - s));
  st.scrollTick = Math.max(0, keep === "e" ? e - size.w / st.pxPerTick : s);
  if (engine.playing()) followPaused = true; // as a scroll: Follow waits until the playhead is back in view
  invalidate(false);
}
// The song's part of the overview, made again only with a new scene (an edit,
// a collaborator): read from the project every frame, it cost scrolling 2-3 ms a frame.
let ovSong: { scene: Scene | null; bar: number; songEnd: number; tracks: OverviewData["tracks"]; sections: [number, number][] } =
  { scene: null, bar: 0, songEnd: 0, tracks: [], sections: [] };
const samePairs = (a: [number, number][], b: [number, number][]) => a.length === b.length && a.every((p, i) => p[0] === b[i][0] && p[1] === b[i][1]);
const sameTracks = (a: OverviewData["tracks"], b: OverviewData["tracks"]) =>
  a.length === b.length && a.every((t, i) => t.color === b[i].color && samePairs(t.clips, b[i].clips));
function overviewData(ph: number): OverviewData {
  if (ovSong.scene !== scene) {
    const bar = model.ticksPerBar(), songEnd = Math.max(model.songEndTick(), 16 * bar);
    const byRow = new Map<number, [number, number][]>();
    for (const c of scene.clips) if (!c.dim) (byRow.get(c.row) ?? byRow.set(c.row, []).get(c.row)!).push([c.s, c.e]);
    const tracks = scene.rows.flatMap((r, i) => r.kind === "track" ? [{ color: r.color, clips: byRow.get(i) ?? [] }] : []);
    const sections = model.sections().map((x) => [x.start, Number.isFinite(x.end) ? x.end : songEnd] as [number, number]);
    // The same lists while they say the same (a new scene for a selection): the overview draws its tracks again only for new ones.
    ovSong = { scene, bar, songEnd,
      tracks: sameTracks(tracks, ovSong.tracks) ? ovSong.tracks : tracks,
      sections: samePairs(sections, ovSong.sections) ? ovSong.sections : sections };
  }
  const { bar, songEnd, tracks, sections } = ovSong;
  const view: [number, number] = [st.scrollTick, st.scrollTick + size.w / st.pxPerTick];
  // The song and a little after it, and my view past it.
  const total = Math.max(songEnd + 4 * bar, view[1]);
  return {
    total, tracks, view, playhead: ph, sections,
    loop: st.loop.e > st.loop.s ? st.loop : null,
    pins: collab?.pinTicks() ?? [],
  };
}
// What I'm looking at, for collaborators' overviews: sent when it settles.
let viewSent = "", viewTimer = 0;
function sendView() {
  const v: [number, number] = [Math.round(st.scrollTick), Math.round(st.scrollTick + size.w / st.pxPerTick)];
  const k = v.join(",");
  if (k === viewSent || viewTimer) return;
  viewTimer = window.setTimeout(() => { viewTimer = 0; viewSent = k; sync.setPresence({ view: [Math.round(st.scrollTick), Math.round(st.scrollTick + size.w / st.pxPerTick)] }); }, 200);
}

// ---------- Time and values ----------

/** The song's tempo where a warped clip plays (model.ts warpTempo). */
const warpTempoOf = (c: Clip) => model.warpTempo(c, (c.blob && media.get(c.blob)?.frames) || c.span.o + c.span.n);
function snapTicks(): number {
  if (st.snap === "off") return 0;
  if (st.snap === "frame") return model.video() ? model.framesToTicks(model.rate() / model.videoRate().fps) : PPQ / 4;
  if (st.snap === "bar") return model.ticksPerBarAt(playheadTick());
  // Triplets ("8t"): three in the time of two (Leo's pick 6, 2026-10-28).
  if (st.snap.endsWith("t")) return ((PPQ * 4) / Number(st.snap.slice(0, -1))) * (2 / 3);
  return (PPQ * 4) / Number(st.snap);
}
function snap(t: number, free = false): number {
  // Picture cuts pull edits to them, and the Frame grid snaps to the picture's frames (video design A).
  if (!free && st.snap !== "off" && model.video()) {
    const cut = picEdit.nearCut(t);
    if (cut !== null) return Math.max(0, cut);
    if (st.snap === "frame") return picEdit.snapFrame(t);
  }
  // Zoomed in past the grid (the super zoom), edits go where you put them.
  const g = snapTicks() * st.pxPerTick > size.w ? 0 : snapTicks();
  if (free || !g) return Math.max(0, Math.round(t));
  const map = model.tempoMap();
  if (map.oneSig) return Math.max(0, Math.round(t / g) * g);
  // With signature changes the grid starts again at each bar line.
  const bar = Math.floor(map.barAt(t) + 1e-9), bs = map.tickOfBar(bar), next = map.tickOfBar(bar + 1);
  if (st.snap === "bar") return Math.max(0, t - bs < next - t ? bs : next);
  const c = bs + Math.round((t - bs) / g) * g;
  return Math.max(0, Math.round(Math.abs(next - t) < Math.abs(c - t) ? next : c));
}
const LOOP_SKIP = new Set(["loop"]);
/** What the last drag step snapped to besides the grid, for the drag's tag and the info bar ("" for the grid). */
let magnetHit = "";
const MAGNET_PX = 8;
/**
 * Ardour's snap targets: with Snap on, an edge within 8 px of another clip's
 * start or end, a section, the loop or the playhead goes there instead of to
 * the grid. `ticks` are the dragged edges (a moved clip's start and end);
 * the result is how far to shift them. `skip` leaves out what is being
 * dragged (clip and section ids, "loop").
 */
function magnetFor(ticks: number[], skip?: Set<string>): { delta: number; label: string } | null {
  if (st.snap === "off" || !ticks.length) return null;
  const reach = MAGNET_PX / st.pxPerTick, v0 = st.scrollTick - reach, v1 = st.scrollTick + size.w / st.pxPerTick + reach;
  let best: { delta: number; label: string } | null = null, bd = reach;
  const consider = (t: number, label: string) => {
    if (t < v0 || t > v1) return;
    for (const a of ticks) if (Math.abs(t - a) < bd) { bd = Math.abs(t - a); best = { delta: t - a, label }; }
  };
  // Clip edges: the nearest found by binary search among them, sorted once per drag (clipEdges);
  // first in clip order, then start before end, wins a tie, as walking them all did.
  const { clips, pts } = clipEdges(skip);
  let bk = Infinity, hit = -1, hd = 0;
  ticks.forEach((a, ai) => {
    for (const id of pts.between(a - bd, a + bd)) {
      const c = clips[id >> 1], t = id & 1 ? model.clipEnd(c) : c.span.s;
      if (t < v0 || t > v1) continue;
      const d = Math.abs(t - a), key = id * ticks.length + ai;
      if (d < bd || (hit >= 0 && d === bd && key < bk)) { bd = d; bk = key; hit = id; hd = t - a; }
    }
  });
  if (hit >= 0) { const c = clips[hit >> 1]; best = { delta: hd, label: `${hit & 1 ? "end" : "start"} of “${c.name}”` }; }
  for (const m of model.markers()) if (!skip?.has(m.id)) consider(m.tick, `section “${m.name}”`);
  if (st.loop.e > st.loop.s && !skip?.has("loop")) { consider(st.loop.s, "loop start"); consider(st.loop.e, "loop end"); }
  consider(playheadTick(), "playhead");
  return best;
}
/**
 * The clips' starts and ends as snap targets (not take lanes, not `skip`),
 * sorted once while the song and `skip` stay the same, so a drag's pointer
 * moves search them instead of walking every clip (and working out every
 * clip's end) each time. Point 2i is clip i's start, 2i+1 its end.
 */
let edgesMemo: { at: string; skip: Set<string> | undefined; clips: Clip[]; pts: Points } | null = null;
function clipEdges(skip?: Set<string>): { clips: Clip[]; pts: Points } {
  const at = model.stamp();
  if (edgesMemo && edgesMemo.at === at && edgesMemo.skip === skip) return edgesMemo;
  const clips = model.clips().filter((c) => !c.lane && !skip?.has(c.id));
  const ticks: number[] = [];
  model.reading(() => { for (const c of clips) ticks.push(c.span.s, model.clipEnd(c)); });
  edgesMemo = { at, skip, clips, pts: new Points(ticks) };
  return edgesMemo;
}
/** What a drag leaves out of the snap targets, made once per drag (clipEdges keeps its sorted targets for it). */
const dragSkips = new WeakMap<object, Set<string>>();
function skipFor(d: object, make: () => Iterable<string>): Set<string> {
  let s = dragSkips.get(d);
  if (!s) dragSkips.set(d, (s = new Set(make())));
  return s;
}
/** snap() with the snap targets first; Shift (free) skips both. */
function snapTo(t: number, free: boolean, skip?: Set<string>): number {
  const m = free ? null : magnetFor([t], skip);
  if (m) { magnetHit = m.label; return Math.max(0, Math.round(t + m.delta)); }
  return snap(t, free);
}
function fmtPos(t: number): string {
  // A review sent with the picture's timecode reads in timecode (the sender's choice).
  if (REVIEW?.data.times === "timecode" && st.clock === "time") return fmtTime(REVIEW.data, model.ticksToFrames(t) / model.rate());
  if (st.clock === "time") {
    const s = model.tempoMap().frameAt(t) / model.rate();
    return `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, "0")}`;
  }
  return barPos(t);
}
/** Bars and beats through the tempo map's signatures: "5.1.1". */
function barPos(t: number): string {
  const p = model.tempoMap().pos(t), beatT = (PPQ * 4) / p.d;
  return `${p.bar + 1}.${p.beat + 1}.${Math.floor(p.ticks / (beatT / 4)) + 1}`;
}

function playheadTick(): number {
  return engine.playing() ? model.framesToTicks(engine.position()) : st.stopTick;
}
/** How long after the engine plays a sample it is heard: the output latency (Bluetooth 150-250 ms). */
function heardLagMs(): number {
  const o = engine.nativeOn ? bridge.nativeOutInfo : null;  // Native: the Mac output's buffer and its own latency
  if (o && o.rate > 0) return (o.buffer / o.rate) * 1000 + o.deviceMs;
  const a = engine.audioStatus();
  return (a.baseMs ?? 0) + (a.outputMs ?? 0);
}
/**
 * Where the playhead is heard: the engine's position less the output latency.
 * Touch and Latch write here, and the playhead, clock and meters show it
 * (Ardour aligns its clock with the output latency). Just after Play or a
 * jump it waits at the start until the sound gets there.
 */
function heardTick(): number {
  if (LISTEN) return model.framesToTicks(LISTEN.time() * model.rate());
  const playing = engine.playing();
  if (!playing) { heardClock.read(0, false, 0); return st.stopTick; }
  const raw = engine.position(), pos = heardClock.read(raw, playing, model.rate()), lag = heardLagMs() / 1000 * model.rate();
  if (pos >= engine.from && pos - engine.from < lag) return model.framesToTicks(engine.from);
  const L = st.loop;
  let t = model.framesToTicks(pos - lag);
  // The glide runs a little ahead of a stepping engine: it waits at the loop's end for the wrap.
  if (L.on && L.e > L.s && !launcher.playing() && model.framesToTicks(raw) < L.e) t = Math.min(t, L.e);
  if (L.on && L.e > L.s && !launcher.playing() && t < L.s && model.framesToTicks(raw) >= L.s) t = L.e - (L.s - t); // just after a wrap: still the loop's end
  return Math.max(0, t);
}

// ---------- Scene ----------

/** Whether I've hidden a track, or the group it's in (the Tracks list in the browser panel). */
function isHidden(t: Track): boolean {
  if (!st.hidden.size) return false;
  for (let x: Track | undefined = t, k = 0; x && k < 16; x = x.parent ? model.track(x.parent) : undefined, k++) if (st.hidden.has(x.id)) return true;
  return false;
}
let HIDDEN_KEY = `daw.hidden.${project}`;
/** Hides or shows tracks for me only (Pro Tools' Tracks list); kept in this browser per project. */
function hideTracks(ids: string[], hide: boolean) {
  for (const id of ids) if (id !== "master") { if (hide) st.hidden.add(id); else st.hidden.delete(id); }
  try { localStorage.setItem(HIDDEN_KEY, JSON.stringify([...st.hidden])); } catch { /* private window */ }
  if (hide) {
    const gone = (id: string | null) => { const t = id ? model.track(id) : undefined; return !!t && isHidden(t); };
    if (gone(st.selectedTrack)) st.selectedTrack = null;
    st.trackSel = st.trackSel.filter((x) => !gone(x));
    if (st.range) { const tracks = st.range.tracks.filter((x) => !gone(x)); st.range = tracks.length ? { ...st.range, tracks } : null; }
    if (mark && gone(rows.find((r) => r.key === mark!.row)?.trackId ?? null)) mark = null;
    toast(`${ids.length === 1 ? `${model.track(ids[0])?.name ?? "The track"} is` : `${ids.length} tracks are`} hidden for you. The Tracks list in the browser panel shows ${ids.length === 1 ? "it" : "them"} again.`);
  }
  invalidate();
}
/** Groups made closed that this screen has seen (main.tsx rows): after that, opening them is the person's own. */
const seenClosed = new Set<string>();
/** Whether a track is inside a group that's closed (folded) on this screen. */
function inClosedGroup(t: Track): boolean {
  for (let p = t.parent, k = 0; p && k < 16; p = model.track(p)?.parent, k++) if (st.closedGroups.has(p)) return true;
  return false;
}

/** Source frames of a clip's audio after its end (Infinity until the file is in). */
const audioAfter = (c: Clip) => { const f = c.blob ? media.get(c.blob)?.frames : undefined; return f === undefined ? Infinity : f - (c.span.o + c.span.n); };
/** Others' drag ghosts, cursors and playheads: a cursor move redraws these only (frame). */
function scenePeople(clips = model.clips(), rowOf = new Map(rows.map((r, i) => [r.key, i]))): Pick<Scene, "ghosts" | "cursors" | "others"> {
  const ghosts: Scene["ghosts"] = [];
  const cursors: Scene["cursors"] = [];
  const playheads: Scene["others"] = [];
  // Agent cursors (Leo 2026-11-29, "5"): where each agent at work last changed something, in its color, like a
  // collaborator's playhead; gone after 2 quiet minutes (songMerge.ts).
  for (const a of agentsNow()) if (a.place) playheads.push({ tick: a.place.tick, color: personColor(a.name), initial: (a.name[0] ?? "A").toUpperCase() });
  for (const [, p] of others()) {
    const color = PEOPLE[p.colorIdx % 12];
    if (p.drag) {
      const c = clips.find((x) => x.id === p.drag!.target);
      const row = c?.lane ? rowOf.get(`${p.drag.value.t}/${c.lane}`) : rowOf.get(p.drag.value.t);
      if (row !== undefined) ghosts.push({ row, s: p.drag.value.s, e: p.drag.value.s + (c ? model.srcToTicks({ ...c, span: p.drag.value }, p.drag.value.n) : model.ticksFor(p.drag.value.s, p.drag.value.n)), color });
    }
    if (p.cursor) {
      const row = rowOf.get(p.cursor[1]);
      if (row !== undefined) cursors.push({ tick: p.cursor[0], y: rows[row].y + rows[row].h / 2 - 4, color, name: p.user });
    }
    if (typeof p.play === "number") playheads.push({ tick: p.play, color, initial: (p.user[0] ?? "?").toUpperCase() });
  }
  return { ghosts, cursors, others: playheads };
}
/** Others' selections (rings on clips): when only this stays the same, presence needs no new scene. */
const peopleSelKey = () => others().map(([k, p]) => `${k}:${p.colorIdx}:${p.sel?.join(",")}`).join("|");
let peopleSel = "";
/**
 * Each clip's drawing as last built, with what it was built from: the clip
 * and track as read (a new object when they change), its row, its audio and
 * waveform as loaded, the tempo map, Waveform Zoom, whether I can edit and
 * whether a launch overrides the track. All the same: the drawing is kept.
 */
type DrawMemo = { no?: LocalState["notesOver"]; c: Clip; t: Track; row: number; a: unknown; pcm: unknown; wv: unknown; map: unknown; zoom: number; edit: boolean; over: boolean; ld: string; dc: DrawClip };
let drawMemo = new Map<string, DrawMemo>();
/** The scene, read with the song held as it is (the tempo map read once, not once per clip). */
function buildScene(): Scene { return model.reading(sceneNow); }
function sceneNow(): Scene {
  const tracks = model.tracks();
  const clips = model.clips();
  const mine = new Set(st.selection);
  const theirs = new Map<string, Presence>();
  for (const [, p] of others()) for (const id of p.sel ?? []) theirs.set(id, p);
  rows = [];
  let y = picEdit.addRow(rows, 0, st.heights.get("picture") ?? PICTURE_H);
  if (!REVIEW) y = tempoEdit.addRow(rows, y);
  if (!REVIEW) y = planEdit.addRow(rows, y);
  const rowOf = new Map<string, number>();
  const foldedInto = new Map<string, number>(); // a track in a closed group -> the row its clips show on, dimmed (Logic)
  // A group made closed (tidy, Combine into Kit) starts closed here the first time this screen sees it.
  for (const t of tracks) if (t.closed && !seenClosed.has(t.id)) { seenClosed.add(t.id); st.closedGroups.add(t.id); }
  for (const t of tracks) {
    if (isHidden(t)) continue; // hidden for me (the Tracks list)
    if (inClosedGroup(t)) { // a closed group shows only its own row
      let g = t.parent ? model.track(t.parent) : undefined, row: number | undefined;
      for (let k = 0; g && k < 16; g = g.parent ? model.track(g.parent) : undefined, k++) if (st.closedGroups.has(g.id)) row = rowOf.get(g.id); // the outermost closed one
      if (row !== undefined) foldedInto.set(t.id, row);
      continue;
    }
    rowOf.set(t.id, rows.length);
    const h = st.heights.get(t.id) ?? autoHeight(t.id);
    rows.push({ key: t.id, kind: "track", trackId: t.id, y, h, color: trackColor(t) });
    y += h;
    if (t.lanes.length && st.takesShown.has(t.id)) {
      for (const l of t.lanes) {
        rowOf.set(`${t.id}/${l.id}`, rows.length);
        rows.push({ key: `${t.id}/${l.id}`, kind: "lane", trackId: t.id, laneId: l.id, y, h: LANE_H, color: trackColor(t) });
        y += LANE_H;
      }
    }
    y = autoEdit.addRows(rows, y, t.id, trackColor(t));
  }
  if (!REVIEW) { // a review has no Main to show: the mix is the whole song
    const mh = st.heights.get("master") ?? autoHeight("master"); // Main's header can be made taller for its inserts too
    rows.push({ key: "master", kind: "master", trackId: "master", y, h: mh, color: C.text });
    autoEdit.addRows(rows, y + mh, "master", C.text);
  }

  const trackById = new Map(tracks.map((t) => [t.id, t]));
  const out: DrawClip[] = [];
  const preview = drag?.kind === "clips" ? drag.preview : null;
  // Mine show as Live's light blue (DrawClip.sel), not a border; others' selections keep a ring in their color.
  const ring = (key: string) => (mine.has(key) ? null : theirs.has(key) ? PEOPLE[theirs.get(key)!.colorIdx % 12] : null);
  const tag = (key: string) => {
    const p = theirs.get(key);
    return p && !mine.has(key) ? { text: p.user, color: PEOPLE[p.colorIdx % 12] } : null;
  };
  /** A MIDI clip's notes as they sit on the timeline (its loop repeated), and where its loop starts over, for drawing. */
  const midiDraw = (c: Clip, span: Span): Pick<DrawClip, "notes" | "repeats"> => {
    const fpt = model.midiFramesPerTick(), o = span.o / fpt, end = o + span.n / fpt;
    const notes = playedIn(c, o, end).filter((n) => !n.off).map((n) => ({ s: span.s + Math.max(n.t, o) - o, e: span.s + Math.min(n.t + n.d, end) - o, p: n.p, v: n.v }));
    const repeats: number[] = [];
    if (c.ml && c.ml[1] > 0) {
      const [ls, ll] = c.ml;
      for (let t = ls + Math.max(1, Math.floor((o - ls) / ll) + 1) * ll; t < end && repeats.length < 4096; t += ll) if (t > o) repeats.push(span.s + t - o);
    }
    return { notes, repeats };
  };
  const wave = (c: Clip, s: number) => {
    const w = c.blob ? media.wave(c.blob) : undefined;
    if (!w) return null;
    const frameAtS = c.span.o + model.ticksToSrc(c, s - c.span.s), map = c.wm.length ? model.warpMap(c) : null;
    const a = media.get(c.blob!);
    const disk = a?.disk ? diskWave(c.blob!, a, w.perPeak, model.srcPerTick(c), s,
      map ? (t) => map.frame(map.beat(frameAtS) + t / PPQ) : (t) => c.span.o + model.ticksToSrc(c, s - c.span.s + t)) : null;
    return { peaks: w.peaks, perPeak: w.perPeak, frameAtS, framesPerTick: model.srcPerTick(c), gain: dbToGain(c.gainDb) * waveZoom,
      line: c.gp.length ? { at: (f: number) => dbToGain(gainLineDb(c, f) - c.gainDb), sig: JSON.stringify(c.gp),
        pts: c.gp.map(([f]): [number, number] => [c.span.s + model.srcToTicks(c, f - c.span.o), gainLineDb(c, f)]) } : undefined,
      pcm: disk ? disk.pcm : a?.channels ?? undefined, pcmFrom: disk?.from, read: disk?.read,
      warped: map ? { at: (t: number) => map.frame(map.beat(frameAtS) + t / PPQ), sig: map.sig() }
        // Unwarped audio across a tempo change: a tick isn't the same length all along the clip.
        : !isWarped(c) && !model.tempoMap().steadyOver(s, c.span.s + model.lengthTicks(c))
          ? { at: (t: number) => c.span.o + model.ticksToSrc(c, s - c.span.s + t), sig: `${model.mapHash()}@${c.span.s}` } : undefined };
  };
  const usedBy = new Map<string, { s: number; e: number; label: string }[]>();
  const sliver = model.framesToTicks(model.rate() / 10); // no tag for a sliver (F4)
  for (const t of tracks) {
    if (!rowOf.has(t.id)) continue; // inside a closed group
    for (const p of model.compPieces(t, clips)) {
      const lane = t.lanes.find((l) => l.id === p.clip.lane)!;
      const key = `${p.clip.id}@${p.section.key}`;
      // One "Used" tag per stretch of the take that plays, however many copies or sections it spans.
      const list = usedBy.get(p.clip.id) ?? [];
      const last = list.at(-1);
      if (last && p.s <= last.e) last.e = Math.max(last.e, p.e);
      else list.push({ s: p.s, e: p.e, label: "Used" });
      usedBy.set(p.clip.id, list);
      out.push({
        key, clipId: p.clip.id, row: rowOf.get(t.id)!, s: p.s, e: p.e,
        name: `${lane.name}${lane.by ? ` · ${lane.by}` : ""}`,
        color: clipLook(p.clip, t), muted: t.mute || !!t.off || launcher.overridden(t.id) || !!p.clip.mute, pending: missing(p.clip.blob),
        wave: wave(p.clip, p.s), ring: ring(key), sel: mine.has(key), tag: null, editable: false,
      });
    }
  }
  // Crossfades as they play: the clip after the edit draws none of its own fade-in there, the one before none of its fade-out.
  const xfades = model.crossfades(clips, audioAfter);
  const xin = new Set(xfades.map((x) => x.b.id)), xout = new Set(xfades.map((x) => x.a.id));
  const looping = drag?.kind === "repeat" ? drag : null;
  const map = model.tempoMap(), editing = canEdit(), memoNext: typeof drawMemo = new Map();
  for (const c0 of clips) {
    const t = trackById.get(c0.span.t);
    if (!t) continue; // CD-37: unknown or deleted track
    if (looping && c0.lg === looping.root) continue; // drawn below as they'll be
    const span = preview?.get(c0.id) ?? c0.span;
    const sw = drag?.kind === "clips" && drag.stretch && drag.primary === c0.id ? drag.stretch : null;
    const toLane = drag?.kind === "clips" ? drag.lanes?.get(c0.id) : undefined;
    const c = span === c0.span && !sw && toLane === undefined ? c0
      : { ...c0, span, ...(sw ? { warp: sw.warp, wb: sw.wb, wm: sw.wm } : {}), ...(toLane !== undefined ? { lane: toLane } : {}) }; // the same object while it isn't dragged: its end and warp map stay worked out
    const row = c.lane ? rowOf.get(`${t.id}/${c.lane}`) : rowOf.get(span.t);
    if (row === undefined) {
      const g = c.lane ? undefined : foldedInto.get(span.t);
      // A closed group shows its tracks' clips on its own row, dimmed, to see but not edit.
      if (g !== undefined) out.push({ key: `${c.id}^`, clipId: c.id, row: g, s: span.s, e: span.s + model.lengthTicks(c), name: c.name,
        color: clipLook(c, t), muted: t.mute || !!t.off || !!c.mute, pending: missing(c.blob), wave: wave(c, span.s), ring: null, tag: null, dim: true, editable: false });
      continue; // folded lane
    }
    // A clip whose drawing can't have changed keeps it: only who selected it and its fade handles are
    // set again (a range or height drag rebuilt every clip of the song on each pointer move).
    const a = c.blob ? media.get(c.blob) : undefined, wv = c.blob ? media.wave(c.blob) : undefined;
    const ld = loadingOf(c.blob), over = launcher.overridden(t.id), quick = !ld && !!c.blob && media.quick(c.blob);
    const ldKey = ld ? `${ld.done}|${ld.text}` : quick ? "quick" : "";
    const old = drawMemo.get(c.id);
    const keepIt = c === c0 && !c.lane && fadeDraft?.clip !== c.id && !a?.disk;
    const handles = editing && (hoverClip === c.id || mine.has(c.id) || fadeDraft?.clip === c.id);
    if (keepIt && old && old.c === c && old.t === t && old.row === row && old.a === a && old.pcm === a?.channels && old.wv === wv
      && old.map === map && old.zoom === waveZoom && old.edit === editing && old.over === over && old.ld === ldKey && old.no === st.notesOver) {
      const dc = old.dc;
      dc.ring = ring(c.id); dc.sel = mine.has(c.id); dc.tag = tag(c.id);
      if (c.offers) dc.offers = offerCount(c); // a sound tried changes no clip
      if (dc.fade) { dc.fade.handles = handles; dc.fade.xin = xin.has(c.id); dc.fade.xout = xout.has(c.id); }
      memoNext.set(c.id, old);
      out.push(dc);
      continue;
    }
    const s = span.s, e = model.clipEnd(c);
    const fades = fadeDraft?.clip === c.id ? fadeDraft.fades : c.blob ? fadesOf(c, a?.frames) : null;
    const dc: DrawClip = {
      // A processed clip says which version plays, in full (ui/ProcessView.tsx).
      key: c.id, clipId: c.id, row, s, e, name: `${c.lock ? "Locked · " : ""}${c.mute ? "Muted · " : ""}${c.pv?.on ? `${c.name} (${versionLabel(c.pv)})` : c.name}`,
      color: clipLook(c, trackById.get(span.t) ?? t), muted: t.mute || !!t.off || over || !!c.mute,
      pending: missing(c.blob), loading: ld, quick, alias: !!c.alias, offers: offerCount(c), wave: wave(c, s), ring: ring(c.id), sel: mine.has(c.id), tag: tag(c.id),
      dim: !!c.lane, highlights: c.lane ? (usedBy.get(c.id) ?? []).filter((h) => h.e - h.s > sliver) : undefined, editable: true, top: !!preview?.has(c.id), loop: !c.lane && editing && (!!c.blob || !!c.notes),
      ...(c.notes ? midiDraw(st.notesOver?.map.has(c.id) ? { ...c, notes: st.notesOver.map.get(c.id)! } : c, span) : {}),
      fade: fades ? { fin: model.srcToTicks(c, fades[0]), fout: model.srcToTicks(c, fades[1], span.o + span.n - fades[1]), inShape: fades[2], outShape: fades[3],
        handles, xin: xin.has(c.id), xout: xout.has(c.id) } : undefined,
    };
    if (keepIt) memoNext.set(c.id, { c, t, row, a, pcm: a?.channels, wv, map, zoom: waveZoom, edit: editing, over, ld: ldKey, no: st.notesOver, dc });
    out.push(dc);
  }
  drawMemo = memoNext;

  const root = looping && clips.find((c) => c.id === looping.root);
  if (looping && root) {
    const t = trackById.get(root.span.t), row = rowOf.get(root.span.t);
    if (t && row !== undefined) model.repeatSpans(root, looping.end).forEach(({ s, n }, i) => {
      const c = { ...root, span: { ...root.span, s, n } };
      out.push({ key: `${root.id}~${i}`, clipId: root.id, row, s, e: s + model.lengthTicks(c), name: root.name, color: clipLook(root, t),
        muted: t.mute || !!t.off || !!root.mute, pending: missing(root.blob), wave: wave(c, s), ...(root.notes ? midiDraw(c, c.span) : {}), ring: null, tag: null, editable: false, top: true });
    });
  }

  const { ghosts, cursors, others: playheads } = scenePeople(clips, rowOf);
  if (fileGhost) ghosts.push({ ...fileGhost, color: C.accent }); // drop marks are the app's blue (Leo 2026-10-28)
  for (const g of launchGhosts) ghosts.push({ ...g, color: C.accent });
  peopleSel = peopleSelKey();
  syncMonitor(); // the armed track or its Input may have changed
  return {
    rows, clips: out, ticksPerBeat: (PPQ * 4) / model.sig()[1], ticksPerBar: model.ticksPerBar(), bpm: model.bpm(), map: model.tempoMap(),
    markers: model.markers().map((m) => ({ ...m, tick: markerDraft?.id === m.id ? markerDraft.tick : m.tick,
      color: m.color !== undefined ? TRACK[((m.color % 12) + 12) % 12] : undefined })), loop: st.loop, playhead: playheadTick(), drops: drops.list, others: playheads, cursors, ghosts,
    accent: C.accent, dropRow: st.dropRow, trackDrop: st.trackDrop, selectedRows: (() => { const sel = selectedTracks(); return rows.filter((r) => r.kind !== "lane" && r.kind !== "auto" && sel.includes(r.trackId)).map((r) => r.key); })(), guide: dragGuide(out), snapLine: drag ? null : snapHover,
    recording: recordingDraw(rowOf),
    auto: autoEdit.draw(rows), tempo: tempoEdit.draw(rows), plan: planEdit.draw(rows),
    picture: picEdit.draw(rows), rulerTc: picEdit.rulerTc(),
    xfades: xfades.flatMap((x) => { const row = rowOf.get(x.b.span.t); return row === undefined ? [] : [{ row, s: x.s, e: x.e, lin: x.lin }]; }),
    strip: stripDraw(rowOf),
    quant: quantDraw(rows),
    range: st.range ? { s: st.range.s, e: st.range.e, rows: rows.flatMap((r, i) => (r.kind === "track" && st.range!.tracks.includes(r.trackId) ? [i] : [])) }
      : st.laneSel ? { s: st.laneSel.s, e: st.laneSel.e, rows: rows.flatMap((r, i) => (r.key === `${st.laneSel!.track}/${st.laneSel!.lane}` ? [i] : [])) } : null,
  };
}

/**
 * The hovered clip shows its fade handles (as in Live): only the clips that
 * were or are hovered change, in the scene as it is (not a new scene of
 * every clip for each clip the pointer crosses).
 */
function showHandles(ids: (string | null)[]) {
  const mine = new Set(st.selection);
  for (const c of scene.clips) if (c.fade && c.editable && !c.dim && ids.includes(c.clipId))
    c.fade.handles = canEdit() && (hoverClip === c.clipId || mine.has(c.key) || fadeDraft?.clip === c.clipId);
}
/** Where the dragged edge is, for the line and tag on the timeline (C3). */
function dragGuide(clips: Scene["clips"]): Scene["guide"] {
  const d = drag;
  if (fileGhost && fileGhost.row < rows.length) return { tick: fileGhost.s, row: fileGhost.row, text: fmtPos(fileGhost.s) }; // a file over a track (N7)
  if (d?.kind !== "clips" || !d.moved) return null;
  const p = d.preview.get(d.primary), c = clips.find((x) => x.clipId === d.primary && x.editable);
  if (!p || !c) return null;
  const pc = model.clipById(d.primary);
  const sw = d.stretch ? { warp: d.stretch.warp, wb: d.stretch.wb, wm: d.stretch.wm } : {};
  const s = p.s, e = p.s + (pc ? model.srcToTicks({ ...pc, span: p, ...sw }, p.n) : model.ticksFor(p.s, p.n));
  const at = magnetHit ? ` · ${magnetHit}` : "";
  if (d.mode === "move") return { tick: s, row: c.row, text: `${fmtPos(s)}${at}` };
  if (d.mode === "slip") return null; // nothing moves on the timeline
  if (d.mode === "stretch-l" || d.mode === "stretch-r") {
    const tick = d.mode === "stretch-l" ? s : e;
    return { tick, row: c.row, text: `${fmtPos(tick)} · ${fmtLen(e - s, s)} · ${d.stretch?.pct ?? 100}%` };
  }
  const tick = d.mode === "left" ? s : e;
  const edge = pc ? fileEdge(pc, p, d.mode) : "";
  return { tick, row: c.row, text: `${fmtPos(tick)} · ${fmtLen(e - s, s)}${at}${edge ? ` · ${edge}` : ""}` };
}
/**
 * A trimmed edge on the start or end of its audio file, which a trim can't
 * pass (Ardour's one-way trim cursor), in words; "" elsewhere.
 */
function fileEdge(c: Clip, span: Span, side: "left" | "right"): string {
  if (side === "left") return span.o <= 0 ? "the file starts here" : "";
  const frames = c.blob ? media.get(c.blob)?.frames : undefined;
  return frames !== undefined && span.o + span.n >= frames ? "the file ends here" : "";
}
/** A length in bars.beats.sixteenths, or in seconds on the time clock. */
function fmtLen(t: number, from = 0): string {
  if (st.clock === "time") return `${((model.tempoMap().frameAt(from + t) - model.tempoMap().frameAt(from)) / model.rate()).toFixed(2)} s`;
  const tpb = model.ticksPerBarAt(from), beatT = model.beatTicksAt(from);
  return `${Math.floor(t / tpb)}.${Math.floor((t % tpb) / beatT)}.${Math.floor((t % beatT) / (beatT / 4))}`;
}

// The pointer over the timeline (the zoom keys zoom there, waveforms sharpen there first).
let overTimeline = false, pointerX: number | null = null;
const view = (): View => ({ pxPerTick: st.pxPerTick, scrollTick: st.scrollTick, scrollY: st.scrollY, width: size.w, height: size.h, pin: pinOf(),
  focusX: overTimeline && pointerX !== null ? pointerX : undefined });
/** Main and its lanes: where they start and how tall they are together. */
function mainBlock(): { y: number; h: number } | null {
  const i = rows.findIndex((r) => r.kind === "master"), last = rows.at(-1);
  return i < 0 || !last ? null : { y: rows[i].y, h: last.y + last.h - rows[i].y };
}
/** With more tracks than fit, Main stays at the bottom of the view and the tracks scroll behind it (Leo 2026-10-28). */
function pinOf(): Pin | undefined {
  const b = mainBlock();
  const shift = b ? Math.min(0, st.scrollY + size.h - RULER_H - b.h - b.y) : 0;
  return b && shift < 0 ? { y: b.y, shift } : undefined;
}

// ---------- Helpers for the panels ----------

// A plug-in on the track isn't running (bridge off, not installed, still loading).
function fxTrouble(t: Track): boolean {
  if (!t.fx.length) return false;
  const c = bridge.chains.get(t.id);
  return bridge.state !== "ready" || !c || c.slots.some((s) => s.status !== "ok");
}

function personColor(name: string): string {
  if (name === sync.user) return myColor();
  for (const [, p] of others()) if (p.user === name) return PEOPLE[p.colorIdx % 12];
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PEOPLE[h % 12];
}

const missing = (blob: string | null) => !!blob && !media.get(blob) && !media.wave(blob);
/** A clip whose audio isn't in this browser yet: how far its download is, for the timeline (Leo's pick A, 2026-10-28). */
function loadingOf(blob: string | null): DrawClip["loading"] {
  if (!blob || media.get(blob)) return undefined;
  const s = media.state(blob), done = media.downloading(blob) ?? null;
  if (s?.state === "waiting") return { done: null, text: s.holderName ? `Waiting for audio from ${s.holderName}` : "Waiting for audio" };
  return { done, text: done === null ? "Loading" : `Loading ${Math.round(done * 100)}%` };
}
/** The clip badge text (CD-86, PUX-52). */
function audioState(blob: string | null): string {
  if (!blob) return "None";
  if (blob.startsWith("gen:")) return "Demo audio";
  const s = media.state(blob);
  const here = media.get(blob) ? "on this device" : media.wave(blob) ? "loading" : "";
  switch (s?.state) {
    case "local": return "On this device, waiting to upload";
    case "uploading": return `Uploading ${Math.round((s.progress ?? 0) * 100)}%`;
    case "verifying": return "Checking upload";
    case "ready": return here !== "on this device" ? "Downloading" : media.quick(blob) ? "Plays a quick copy until the original is here" : "Ready";
    case "waiting": return s.holderName ? `Waiting for audio from ${s.holderName}` : "Waiting for audio";
    case "failed": return "Upload failed. Togeda retries when you're online.";
    case "invalid": return "Not a readable audio file";
    default: return here ? `Audio ${here}` : "Waiting for audio";
  }
}

// ---------- Frame loop ----------

let dirtyModel = true, dirtyEngine = true, dirtyPresence = false, frameQueued = false;
// dirtyLocal: something of mine changed too, not only the doc (collaborators' edits, undo) or presence.
let dirtyLocal = true, soundSeen = "", shapeSeen = "";
// dirtyScene: the scene needs building again, once, in the next frame (download progress, drag steps).
let dirtyScene = false;
function sceneLater() { dirtyScene = true; invalidate(false); }
// Changes only to what I see (a time selection or a track height being dragged): the timeline's
// scene and the panels that show them, after the rows are built; never the edit path (engine,
// Togeda Bridge, downloads, every panel), which made each pointer move cost 77 ms in a 5,000-clip
// song. `panels`: the selected clips or tracks changed too, which other panels show.
let dirtyView = false, dirtyLayout = false, dirtyPanels = false;
function viewChanged(what: { rows?: boolean; panels?: boolean } = {}) {
  dirtyView = true;
  if (what.rows) dirtyLayout = true;
  if (what.panels) dirtyPanels = true;
  sceneLater();
}
let autoSelSeen = "";
function invalidate(model = true) {
  sayRefused();
  if (model) { dirtyModel = true; dirtyEngine = true; dirtyLocal = true; }
  if (frameQueued) return;
  frameQueued = true;
  // A hidden tab gets no animation frames; it still has to hand collaborators' edits to the engine.
  if (document.hidden) setTimeout(frame, 100);
  else requestAnimationFrame(frame);
}
document.addEventListener("visibilitychange", () => { if (document.hidden && frameQueued) setTimeout(frame, 100); });
// What the panels show of collaborators (Toolbar avatars); cursors and playheads only move on the canvases.
const presenceKey = () => others().map(([k, p]) => `${k}:${p.user}:${p.colorIdx}:${p.sel?.join(",")}:${p.area}:${p.slot?.join("/")}:${p.launch ? Object.values(p.launch).join(",") : ""}`).join("|");
let lastPresenceKey = "";
let lastPresencePlay = 0;
let followPaused = false; // the user scrolled away while playing (as in Live, scrolling stops Follow)
const FOLLOW_KEY = "daw.follow";
/** How the view follows the playhead: Page (by the window), Center (Pro Tools' Continuous Scrolling) or Off; this browser's. */
let follow: "page" | "center" | "off" = (() => { try { const v = localStorage.getItem(FOLLOW_KEY); return v === "center" || v === "off" ? v : "page"; } catch { return "page"; } })();
let followLast: "page" | "center" = follow === "center" ? "center" : "page";
function setFollow(v: typeof follow) {
  follow = v;
  if (v !== "off") followLast = v;
  followPaused = false;
  try { localStorage.setItem(FOLLOW_KEY, v); } catch { /* private window */ }
  toast(v === "off" ? "Follow is off: the view stays where you put it while playing." : v === "center" ? "Follow: the playhead stays in the middle and the project scrolls under it." : "Follow: the view pages along with the playhead.");
  invalidate(false);
  ui.bump();
}
/** The playhead's tag at the window's edge when it is off screen: a click brings it back into view and follows again. */
function placeTag(ph: number) {
  const el = document.getElementById("playhead-tag");
  if (!el) return;
  const x = (ph - st.scrollTick) * st.pxPerTick;
  const side = st.view === "session" || st.loading ? "" : x < 0 ? "left" : x > size.w ? "right" : "";
  if (el.dataset.side !== side) { el.dataset.side = side; el.hidden = !side; }
  const text = `${side === "left" ? "◂ " : ""}Playhead ${fmtPos(ph)}${side === "right" ? " ▸" : ""}`;
  if (side && el.textContent !== text) el.textContent = text;
}
// Bookkeeping after an edit that the frame doesn't need: run once the frame is drawn.
let laterWork: "media" | "picture" | null = null;
function later(what: "media" | "picture") {
  if (laterWork === "media") return;
  const queued = laterWork !== null;
  laterWork = what;
  if (!queued) setTimeout(afterFrame, 0);
}
function afterFrame() {
  const what = laterWork;
  laterWork = null;
  if (what === "media") openMedia();
  const v = model.video();
  // A code picture's size is shared too: a new w or h resizes everyone's frame (refresh's same-cut path).
  const picKey = `${v?.id ?? ""}:${model.videoCopy()?.hash ?? ""}${v?.code ? `:${v.w}x${v.h}` : ""}`;
  if (picKey !== picSeen) { picSeen = picKey; void pic.refresh(); }
  pic.findCuts(canEdit() && !version);
}
/** Playing or not, as last put in the feedback trace. */
let tracedPlay = false;
/**
 * What an agent added and is still building plays muted (tracks) or bypassed (plug-ins) for this person until it's
 * done (Leo 2026-11-30, ../agentHold.ts). Read again when the project changes and every second while an agent works;
 * true when that changed what's heard.
 */
function readHeld(): boolean {
  const now = Date.now();
  const busy = anyAgentWorking() || agentsNow().some((a) => now - a.at <= 10_000);
  const next = busy || st.held.key ? heldByAgents(model, project, now) : NOTHING_HELD;
  if (next.key === st.held.key) return false;
  st.held = next;
  bridge.held = new Set(next.slots.keys());
  dirtyEngine = true;
  return true;
}
// (a tab behind reads it again when it comes to the front: the next second)
setInterval(() => { if (tabs.front() && readHeld()) { dirtyModel = true; ui.bump(); invalidate(); } }, 1000);
/**
 * The project as it's heard: without an agent's edit while its card's Before is on (take A), made again when the
 * project changed since. The engine and the plug-ins both play it (Leo 2026-11-30, "not sure if before after
 * works": plug-in settings an agent changed kept playing their new values on Before).
 */
/** "2 of 4" on a clip with offered sounds (../offers.ts): the one this person tries, else the one it plays. */
function offerCount(c: Clip): string | undefined {
  if (!c.offers || c.offers.length < 2) return undefined;
  const tried = st.tryOffer?.place.kind === "clip" && st.tryOffer.place.clip === c.id ? st.tryOffer.id : null;
  const at = c.offers.findIndex((x) => x.id === (tried ?? c.offerOn));
  return `${Math.max(0, at) + 1} of ${c.offers.length}${tried ? " (trying)" : ""}`;
}
function heardModel(): Model {
  const tried = st.tryEdit;
  if (tried) { const at = JSON.stringify(model.doc.frontiers()); if (at !== tried.at) st.tryEdit = { ...tried, model: withoutEdit(model, tried.edit), at }; }
  const base = st.tryEdit?.model ?? model, off = st.tryOffer;
  if (!off) return base;
  // A clip's or pad's option tried (ui/Offers.tsx): on top of what's heard, made again after any change.
  const at = `${JSON.stringify(base.doc.frontiers())}|${st.tryEdit?.key ?? ""}`;
  if (!off.model || off.at !== at) st.tryOffer = { ...off, model: withOffer(base, off.place, off.id), at };
  return st.tryOffer!.model!;
}
function frame() {
  frameQueued = false;
  if (!canvas) return;
  if (dirtyModel) { if (readHeld()) ui.bump(); bridge.sync(heardModel(), project, projectName()); }
  // Only plug-in parameter values changed (a knob, mine or a collaborator's: Model.knob): the plug-ins have them
  // from the sync above and the panels from a bump; the engine, media and the timeline read none of them. A plug-in
  // lane with no points draws at its parameter's value, so the lanes draw again.
  if (dirtyModel && !dirtyLocal && !dirtyEngine && model.shapeStamp() === shapeSeen) {
    dirtyModel = false;
    if (scene) scene.auto = model.reading(() => autoEdit.draw(rows));
    ui.shared();
  }
  if (dirtyModel) {
    dirtyModel = dirtyPresence = dirtyScene = false;
    if (canEdit() && !version && sessionData.settle()) return void invalidate(); // two clips in one slot (CD-35)
    shapeSeen = model.shapeStamp();
    const sound = model.soundStamp();
    if (sound !== soundSeen) { soundSeen = sound; dirtyEngine = true; }
    // Downloads and the picture's cut marks wait until the frame is drawn (Ardour's idle handlers).
    later(dirtyEngine ? "media" : "picture");
    scene = buildScene();
    lastPresenceKey = presenceKey();
    if (dirtyLocal) ui.bump();
    else ui.shared(); // the track headers skip a clip edit (Headers.tsx)
    dirtyLocal = dirtyPanels = false;
  } else if (dirtyPresence || dirtyScene) {
    // Cursors, playheads, others' selections and drags: the scene only, no media, engine or bridge work;
    // only the people in it when their selections stayed (a cursor moves up to 30 times a second each).
    const people = dirtyPresence, rebuild = dirtyScene || peopleSelKey() !== peopleSel;
    dirtyPresence = dirtyScene = false;
    if (!rebuild) {
      Object.assign(scene, scenePeople());
      if (fileGhost) scene.ghosts.push({ ...fileGhost, color: C.accent });
      for (const g of launchGhosts) scene.ghosts.push({ ...g, color: C.accent });
    } else scene = buildScene();
    const k = people ? presenceKey() : lastPresenceKey;
    if (k !== lastPresenceKey) { lastPresenceKey = k; ui.shared(); }
  }
  if (dirtyLayout) { dirtyLayout = false; layout.bump(); }
  if (dirtyView) { dirtyView = false; selTime.bump(); }
  if (dirtyPanels) { dirtyPanels = false; ui.bump(); }
  const ak = st.autoSel?.ids.length ? `${st.autoSel.node}/${st.autoSel.target}/${st.autoSel.ids.join(",")}` : "";
  if (ak !== autoSelSeen) { autoSelSeen = ak; ui.bump(); } // the Detail View shows the selected points
  if (dirtyEngine && engine.ready) {
    dirtyEngine = false;
    engine.sync(heardModel(), media, localPlay(), st.liveVol, st.livePan, linkFor);
  }
  const playing = engine.playing();
  if (playing !== tracedPlay) { tracedPlay = playing; trace.event("play", { to: playing ? "start" : "stop" }); }
  const ph = playheadTick(), heard = playing ? heardTick() : ph;
  frameLaunches(playing);
  if (!playing) engine.parked(model.ticksToFrames(st.stopTick));
  if (playing) autoRec.tick(heard);
  scene.playhead = heard;
  scene.loop = st.loop; // a loop drag or the toolbar's loop fields move it without rebuilding the scene
  scene.loopWait = st.loop.on && launcher.playing();
  if (playing && stopAt !== null && ph >= stopAt) { const back = playStart ?? ph; togglePlay(); locate(back); } // Play Selection's end
  if (playing) {
    // Follow (Pro Tools' Page or Continuous scrolling): page along when the playhead leaves the view, or keep it in the middle.
    const x = (heard - st.scrollTick) * st.pxPerTick;
    if (followPaused && x >= 0 && x <= size.w) followPaused = false; // back in view: follow again
    if (!drag && !followPaused && follow === "page" && (x > size.w * 0.92 || x < 0)) st.scrollTick = Math.max(0, heard - (size.w * 0.08) / st.pxPerTick);
    // In whole device pixels (Ardour's Stationary Playhead): the grid doesn't shimmer between pixels.
    if (!drag && !followPaused && follow === "center") st.scrollTick = Math.max(0, Math.round((heard * st.pxPerTick - size.w * 0.5) * devicePixelRatio) / devicePixelRatio / st.pxPerTick);
    if (performance.now() - lastPresencePlay > 200) { lastPresencePlay = performance.now(); sync.setPresence({ play: Math.round(heard) }); }
  }
  placeTag(heard);
  // A Clip FX preview: a yellow line moves over the part of the clip it plays; my playhead stays.
  const pvAt = clipPreviewAt();
  scene.preview = null;
  if (pvAt) {
    const dc = scene.clips.find((x) => x.clipId === pvAt.clip);
    if (dc) {
      const f0 = model.ticksToFrames(pvAt.s);
      scene.preview = { row: dc.row, s: model.framesToTicks(f0 + pvAt.o), e: model.framesToTicks(f0 + pvAt.o + pvAt.n), tick: model.framesToTicks(f0 + pvAt.at) };
    }
  }
  if (st.view !== "session") canvas.draw(scene, view()); // hidden behind the Session View (test rerun P1)
  placeMark();
  if (st.view !== "session" && overviewOn && !REVIEW) overview.draw(overviewData(heard));
  if (!REVIEW) sendView();
  collab?.frame(view());
  const pos = fmtPos(heard), posEl = $("#position");
  if (posEl.textContent !== pos) posEl.textContent = pos;
  const tm = model.tempoMap(), hk = `${tm.bpmAt(heard).toFixed(2)}|${tm.sigAt(heard).join("/")}`;
  if (hk !== hereKey) { hereKey = hk; here.bump(); if (engine.ready) engine.tempoHere(model, ph); }
  // Moving or trimming a clip, the picture shows the frame at the dragged edge (Ardour); back to the playhead after.
  syncPicture(playing, !playing && drag?.kind === "clips" && drag.moved && scene.guide ? scene.guide.tick : ph);
  $("#play").classList.toggle("on", playing);
  updateMeters();
  $("#header-rows").style.transform = `translateY(${-st.scrollY}px)`;
  moveRowWindow();
  const lr = document.getElementById("launcher-rows"); // the clip launcher's cells follow the rows (ui/Launcher.tsx)
  if (lr) lr.style.transform = `translateY(${-st.scrollY}px)`;
  const pin = pinOf(), hr = $("#header-rows"); // Main's headers follow its rows (Headers.tsx)
  hr.style.setProperty("--pin", `${pin?.shift ?? 0}px`);
  hr.style.setProperty("--pin-line", pin ? "var(--color-ink)" : "transparent");
  if (lr) { lr.style.setProperty("--pin", `${pin?.shift ?? 0}px`); lr.style.setProperty("--pin-line", pin ? "var(--color-ink)" : "transparent"); }
  if (drag || autoEdit.dragging() || tempoEdit.dragging() || planEdit.dragging()) edgeScroll();
  if (playing || pvAt || drag || autoEdit.dragging() || tempoEdit.dragging() || planEdit.dragging()) invalidate(false);
  else if (metersActive && !meterLoop) { meterLoop = true; requestAnimationFrame(meterFrame); }
}

/**
 * Ardour's autoscroll: a drag held at the timeline's edge (the last 24 px, or
 * past it) scrolls the view, faster the further out the pointer is; the drag
 * goes on as if the pointer moved. Moves and ranges also scroll up and down.
 */
const EDGE_PX = 24;
function edgeScroll() {
  const ev = lastMove, d = drag;
  if (!ev || !pressAt) return;
  if (d && (d.kind === "pan" || d.kind === "height" || d.kind === "zoom" || (d.kind === "fade" && d.bend))) return;
  const { x, y } = local(ev);
  if (Math.hypot(x - pressAt.x, y - pressAt.y) < 6) return; // not until the pointer has left the press
  const speed = (over: number) => Math.sign(over) * Math.min(48, 2 + Math.abs(over) * 0.75);
  const over = x > size.w - EDGE_PX ? x - (size.w - EDGE_PX) : x < EDGE_PX && st.scrollTick > 0 ? x - EDGE_PX : 0;
  const crossTracks = d?.kind === "clips" && d.mode === "move" || d?.kind === "range";
  const overY = !crossTracks ? 0 : y > size.h - EDGE_PX ? y - (size.h - EDGE_PX) : y < RULER_H + EDGE_PX && st.scrollY > 0 ? y - (RULER_H + EDGE_PX) : 0;
  if (!over && !overY) return;
  if (over) st.scrollTick = Math.max(0, st.scrollTick + speed(over) / st.pxPerTick);
  if (overY) scrollYBy(speed(overY));
  if (engine.playing()) pauseFollow();
  onMove(ev);
  if (drag) info.drag(dragText());
}

/** The insert line is a DOM line over the canvas, so its soft pulse costs no canvas redraws. */
function placeMark() {
  const el = $("#insert-mark");
  const r = mark && st.view !== "session" ? rows.find((x) => x.key === mark!.row) : null;
  const x = r ? Math.round((mark!.tick - st.scrollTick) * st.pxPerTick) : -1;
  const t = r ? rowTop(view(), r) : 0, top = r ? Math.max(RULER_H, t) : 0, bottom = r ? Math.min(size.h, t + r.h - 1) : 0;
  const show = !!r && x >= 0 && x < size.w && bottom > top;
  el.hidden = !show;
  // On a lit clip (light blue) the line is dark, as the grid lines there are.
  const ri = r ? rows.indexOf(r) : -1;
  el.classList.toggle("lit", show && scene.clips.some((c) => c.row === ri && c.sel && mark!.tick >= c.s && mark!.tick < c.e));
  if (show) { el.style.transform = `translate(${x}px, ${top}px)`; el.style.height = `${bottom - top}px`; }
}

/** The picture follows what is heard: the engine's position less the output latency. */
function syncPicture(playing: boolean, ph: number) {
  if (!model.video()) return;
  const a = playing ? engine.audioStatus() : null;
  const t = playing ? engine.position() / model.rate() - ((a?.baseMs ?? 0) + (a?.outputMs ?? 0)) / 1000 : model.ticksToFrames(ph) / model.rate();
  pic.sync(playing, t);
  const tc = pic.tc(Math.max(0, t)), off = pic.framesOff();
  const els = pictureElements();
  for (const el of els.tc) if (el.textContent !== tc) el.textContent = tc;
  const pop = pic.popupTc();
  if (pop) pop.textContent = tc;
  // The overlay's song position, under the timecode when chosen (Timecode Overlay in the picture's menu).
  const bars = pic.overlay.on && pic.overlay.bars ? barPos(playing ? model.framesToTicks(Math.max(0, t) * model.rate()) : ph) : "";
  for (const el of [...document.querySelectorAll<HTMLElement>("[data-picture-bars]"), ...(pic.popupBars() ? [pic.popupBars()!] : [])]) if (el.textContent !== bars) el.textContent = bars;
  // Before or after the picture: the windows are black (./video.ts), with this line in the middle.
  const outside = pic.outsideText(), popOut = pic.popupOutside();
  for (const el of [...els.outside, ...(popOut ? [popOut] : [])]) if (el.textContent !== outside) el.textContent = outside;
  for (const el of els.sync) {
    const state = pic.state !== "linked" ? "none" : off > 1 ? "off" : "in";
    // Also when the playhead leaves or comes back to the picture, which keeps the state "in".
    if (el.dataset.state !== state || el.dataset.outside !== String(pic.outside) || (state === "off" && el.dataset.frames !== String(off))) {
      el.dataset.state = state;
      el.dataset.outside = String(pic.outside);
      el.dataset.frames = String(off);
      el.textContent = state === "off" ? `Out of Sync by ${off} Frames` : state === "in" ? (pic.outside === "before" ? "Before the Picture" : pic.outside === "after" ? "After the Picture" : "In Sync") : "Not Linked";
    }
  }
  // The header's Sync box: grey "Sync", red with the frames ("−2 f": the picture is behind) when out of sync.
  const drift = pic.framesDrift();
  for (const el of els.box) {
    const state = pic.state !== "linked" ? "none" : off > 1 ? "off" : "in";
    const text = state === "off" ? `${drift > 0 ? "+" : "−"}${off} f` : "Sync";
    if (el.dataset.state !== state || el.textContent !== text) { el.dataset.state = state; el.textContent = text; }
  }
}

// The picture's timecode and sync fields, found again only after the panels change (as the meters are).
let picEls: Record<"tc" | "outside" | "sync" | "box", HTMLElement[]> | null = null;
function pictureElements() {
  const all = (q: string) => [...document.querySelectorAll<HTMLElement>(q)];
  return picEls ??= { tc: all("[data-picture-tc]"), outside: all("[data-picture-outside]"), sync: all("[data-picture-sync]"), box: all("[data-picture-sync-box]") };
}
let metersActive = false, meterLoop = false;
const meterHold = new Map<string, number>();
const meterShown = new Map<string, number>();
let meterAt = 0;
// The meter elements by track, found again only after the panels change.
let meterEls: Map<string, { ms: HTMLElement[][]; bars: HTMLElement[][] }> | null = null;
// Text changes (the peak readouts, every frame) add text nodes only: they keep the cache (test rerun P1).
const elementsMoved = (rs: MutationRecord[]) => rs.some((r) => [...r.addedNodes, ...r.removedNodes].some((n) => n.nodeType === Node.ELEMENT_NODE));
new MutationObserver((rs) => { if (elementsMoved(rs)) meterEls = picEls = null; }).observe(document.body, { childList: true, subtree: true });
function meterElements(id: string) {
  if (!meterEls) {
    meterEls = new Map();
    const get = (k: string) => meterEls!.get(k) ?? meterEls!.set(k, { ms: [], bars: [] }).get(k)!;
    for (const vol of document.querySelectorAll<HTMLElement>("[data-vol]")) get(vol.dataset.vol!).ms.push([...vol.querySelectorAll<HTMLElement>(".m")]); // the header and the Track View
    for (const vm of document.querySelectorAll<HTMLElement>("[data-meter]")) get(vm.dataset.meter!).bars.push([...vm.querySelectorAll<HTMLElement>("b")]);
  }
  return meterEls.get(id);
}
// Peaks wait here until they're heard (the output latency), as the playhead does (heardTick).
const meterQueue: { at: number; peaks: Map<string, number> }[] = [];
function updateMeters() {
  const now = performance.now();
  // At most 60 times a second (120 Hz screens): the engine keeps the peak since the last read, and the fall is timed.
  if (now - meterAt < 15) return;
  metersActive = false;
  // Fall at 20 dB/s (PUX-125); the meter's scale is 66 dB.
  const fall = (Math.min(100, now - meterAt) / 1000) * 20 * (100 / 66);
  meterAt = now;
  const ids = [...model.allTracks().map((t) => t.id), "master"];
  const taken = new Map<string, number>();
  for (const id of ids) taken.set(id, engine.peak(id === "master" ? null : id));
  meterQueue.push({ at: now, peaks: taken });
  const due = now - (engine.playing() ? heardLagMs() : 0);
  const levels = new Map<string, number>();
  while (meterQueue.length && (meterQueue[0].at <= due || meterQueue.length > 120)) {
    for (const [id, p] of meterQueue.shift()!.peaks) levels.set(id, Math.max(levels.get(id) ?? 0, p));
  }
  if (meterQueue.length) metersActive = true; // still to show
  for (const id of ids) {
    const peak = levels.get(id) ?? 0;
    const pct = Math.max(Math.max(0, (meterHold.get(id) ?? 0) - fall), meterPct(peak));
    meterHold.set(id, pct);
    if (pct > 0) metersActive = true;
    const shown = Math.round(pct * 2) / 2;
    if (meterShown.get(id) === shown && meterEls) continue;
    meterShown.set(id, shown);
    const els = meterElements(id);
    if (!els) continue;
    for (const ms of els.ms) ms.forEach((m, i) => { m.style.width = `${Math.max(0, shown - i * 3)}%`; m.classList.toggle("hot", shown > 90); });
    for (const bars of els.bars) bars.forEach((b, i) => { b.style.setProperty("--lv", `${Math.max(0, shown - i * 3)}%`); });
  }
  if (st.view === "session") showPeaks(levels);
}
/** After Stop the meters fall on their own frames, without redrawing the timeline. */
function meterFrame() {
  if (engine.playing() || drag) { meterLoop = false; return; }
  updateMeters();
  if (metersActive) requestAnimationFrame(meterFrame);
  else meterLoop = false;
}

// Cold open (CD-84): every clip's audio, the visible ones and those nearest the playhead first.
function openMedia() {
  if (LISTEN) return; // the listen view plays the mix, not the tracks
  const ph = playheadTick();
  const v0 = st.scrollTick, v1 = st.scrollTick + size.w / st.pxPerTick;
  const items = new Map<string, { hash: string; distance: number; visible: boolean }>();
  for (const c of model.clips()) {
    if (!c.blob) continue;
    // Its offered sounds (../offers.ts): ready to play the moment ‹ › reaches them, as near as the clip.
    const also = c.offers?.flatMap((x) => (x.b && x.b !== c.blob ? [x.b] : [])) ?? [];
    for (const b of also) media.ensure(b);
    media.ensure(c.blob);
    const s = c.span.s, e = s + model.lengthTicks(c);
    const distance = model.ticksToFrames(s <= ph && ph < e ? 0 : Math.min(Math.abs(s - ph), Math.abs(e - ph))) / 48000;
    const prev = items.get(c.blob);
    items.set(c.blob, { hash: c.blob, distance: Math.min(distance, prev?.distance ?? Infinity), visible: (prev?.visible ?? false) || (e > v0 && s < v1) });
    for (const b of also) { const was = items.get(b); items.set(b, { hash: b, distance: Math.min(distance, was?.distance ?? Infinity), visible: false }); }
  }
  for (const c of sessionData.clips()) { // Session clips: shown in the grid, so needed on screen there
    if (!c.blob || items.has(c.blob)) continue;
    media.ensure(c.blob);
    items.set(c.blob, { hash: c.blob, distance: st.view === "session" ? 0 : 3600, visible: st.view === "session" });
  }
  for (const h of previewWanted) if (!items.has(h)) items.set(h, { hash: h, distance: 0, visible: false });
  if (pendingPreview && !items.has(pendingPreview.hash)) items.set(pendingPreview.hash, { hash: pendingPreview.hash, distance: 0, visible: false });
  media.open([...items.values()]);
  // Files clips made here play that the shared song doesn't have yet go up from here (cloud upload pick 4).
  const fresh = [...model.clips(), ...sessionData.clips()].filter((c) => c.blob && !offeredFiles.has(c.blob));
  if (fresh.length) {
    const own = new Set(sync.ownPeers());
    for (const c of fresh) offeredFiles.add(c.blob as string);
    void pipe.offerLocal(fresh.filter((c) => own.has(String(model.clipMap.getLastEditor(c.id)))).map((c) => c.blob as string));
  }
  neededAudio = new Set(items.keys());
  if (engine.prune(media, neededAudio)) invalidate(); // out of memory: free what deleted clips used, at once
}
// Files the project uses; the rest is freed after a while (engine.ts prune, N6).
let neededAudio = new Set<string>();
/** Files openMedia already looked at for pipe.offerLocal. */
let offeredFiles = new Set<string>();

// Once in: remember this project, so studio.togeda.app opens it next time
// (../home/main.tsx), and fill a first project's demo song (?demo=1, from
// there). Leo 2026-10-27: no projects page, start in a demo project.
let arrived = false;
let demoQueued = false;                  // Load Demo Song pressed before the project opened
let switched = false;                    // another project opened in this page since it loaded
/** Listens to the project's sync and media (again for each project opened here). */
function wireProject() {
  sync.onBlob((json) => pipe.onBlobFrame(json));
  // A tab behind (project tabs): someone else's edit, a collaborator's or an agent's, puts a dot on it in their color.
  if (inTabs) doc.subscribe((e) => {
    if (e.by !== "import" || tabs.front() || tabChanged) return;
    const p = others()[0]?.[1];
    tabChanged = p ? PEOPLE[p.colorIdx % PEOPLE.length] : personColor("Claude");
    reportTab();
  });
  // Every plug-in's saved settings, read all at once as the project opens (Leo 2026-11-28, "do recs" 6): the plug-in
  // host gets each chain as soon as it's connected, instead of tracks waiting for their settings one by one.
  if (!REVIEW) for (const t of model.fxTracks()) for (const s of t.fx) if (s.stateHash) void loadFxState(project, s.stateHash).catch(() => null);
  // The feedback trace (../traced.ts): this project's session in this browser,
  // and the save connection's trouble (not each Saving… and Saved).
  traceProject(project);
  let syncSeen = "saved";
  sync.onChange((w) => {
    if (!w.status) return;
    const s = sync.statusState(), quiet = (x: string) => x === "saved" || x === "online";
    if (s !== syncSeen && !(quiet(s) && quiet(syncSeen))) trace.event("sync", { state: s, why: s === "problem" ? sync.statusText() : undefined });
    syncSeen = s;
  });
  sync.onChange(() => {
    // A song only on this computer never joins the relay: it has arrived once it's open.
    if (arrived || version || REVIEW || (!sync.joined() && !isLocalProject(project)) || !model.masterId()) return;
    arrived = true;
    rememberProject(project);
    if (demoQueued) loadDemo();
    // Save as New Project (?from=) and the Preview banner's Bring Back Tracks (?bringBack=).
    if (params.has("from") && !switched) void startFromTracks();
    if (params.has("bringBack") && !switched) {
      const v = params.get("bringBack")!, url = new URL(location.href);
      url.searchParams.delete("bringBack");
      history.replaceState(null, "", url.pathname + url.search);
      void bringBack(v);
    }
    if (params.has("demo") && !switched) {
      // An empty window (its storage cleared) opens the newest project this Mac keeps a folder for, as if opened from
      // the Finder, instead of a new "Demo Song 2" (rec 6, Leo 2026-11-30); the empty Demo Song is then dropped.
      if (folderHeld === project) void (async () => {
        const demo = project;
        for (let i = 0; i < 30 && bridge.state !== "ready"; i++) await new Promise((r) => setTimeout(r, 100));
        const offered = bridge.state === "ready" && await bridge.songLatest().catch(() => false);
        if (!offered) { folderHeld = null; if (project === demo && canEdit() && !model.clips().length) loadDemo(); return; }
        const drop = () => { if (project !== demo) { removeEventListener("togeda:opened", drop); deleteLocalProject(demo); window.dispatchEvent(new Event("togeda:projects")); } };
        addEventListener("togeda:opened", drop);
      })();
      else if (canEdit() && !model.clips().length) loadDemo();
      const url = new URL(location.href);
      url.searchParams.delete("demo");
      history.replaceState(null, "", url.pathname + url.search);
    }
  });
  sync.onChange((w) => {
    if (w.doc) {
      // Clips an undo or a collaborator took away leave the selection ("2 clips selected" after undoing a split).
      if (st.selection.length) {
        const ids = new Set(model.clips().map((c) => c.id));
        const kept = st.selection.filter((k) => ids.has(k.split("@")[0]));
        if (kept.length !== st.selection.length) { st.selection = kept; sync.setPresence({ sel: kept }); }
      }
      // A rename or a recolor redraws, but leaves the engine and media alone (model.soundStamp).
      dirtyModel = true;
      invalidate(false);
    } else if (w.presence) { dirtyPresence = true; invalidate(false); followStep(); }
    if (w.status && !w.doc) ui.bump(); // save and connection status in the toolbar
  });
  media.onImportFailed((name, error) => toast(`Couldn't add ${name}: ${importReason(error)}`));
  media.onAdded(listFile(model));
  // A download moved on: the clips on that file fill a little more.
  media.onProgress(sceneLater); // up to 50 times per file, several files at once
  media.onReady((hash) => {
    if (pendingPreview?.hash === hash && media.get(hash)) {
      const p = pendingPreview;
      pendingPreview = null;
      startPreview(p.key, hash, p.title);
    }
    invalidate();
  });
}
wireProject();

// ---------- Feedback trace (issue #218; ../trace/, ../traced.ts) ----------
// Where the person is, read only when Send Feedback makes a bundle: ids,
// counts and positions in bars, no names. Names go only when they tick
// "Include names"; otherwise free text (toasts, the info bar's words) has
// them swapped for ids.

trace.state(() => {
  const range = st.range;
  return {
    view: st.view, detail: st.detailHidden ? "hidden" : st.fx ? "track" : "clip", project, version: version ?? null, review: !!REVIEW,
    role: collab?.info?.role ?? null, canEdit: canEdit(), save: sync.statusState(),
    selection: { clips: st.selection.length, clipIds: st.selection.slice(0, 20), track: st.selectedTrack, tracks: st.trackSel.slice(0, 20),
      at: st.selection.slice(0, 10).map((id) => { const c = model.clipById(id); return c ? `${id} on ${c.span.t} at ${model.barsText(c.span.s)}` : null; }).filter(Boolean),
      range: range ? { from: model.barsText(range.s), to: model.barsText(range.e), tracks: range.tracks.length } : null,
      automation: st.autoSel ? { node: st.autoSel.node, points: st.autoSel.ids.length } : null },
    playhead: model.barsText(playheadTick()), playing: engine.playing(),
    loop: st.loop.on ? { from: model.barsText(st.loop.s), to: model.barsText(st.loop.e) } : null,
    tracks: model.tracks().length, clips: model.clips().length, hiddenTracks: st.hidden.size,
    bpm: model.bpm(), tempoMap: model.tempoMap().points.length > 0 || model.tempoMap().sigs.length > 0, picture: !!model.video(),
    bridge: { state: bridge.state, version: bridge.version || null, safe: bridge.safe, plugins: [...bridge.chains.values()].reduce((n, c) => n + c.slots.length, 0) },
    engine: { ready: engine.ready, started: engine.started }, dropouts: drops.total(),
    people: others().length, keySet, snap: st.snap, nudge: st.nudge, clock: st.clock, zoom: Math.round(st.pxPerTick * 1e4) / 1e4,
  };
});
// The trace's draw sense samples no frame while playing (it costs a frame's worth of checks).
traceBusy.playing = () => engine.playing();
// What a key, press or command can change, read before and after each one (the trace's watchEffects):
// a few short values, ids and bars only, nothing that walks the project. The playhead only while stopped
// ("moving from" where play started or last jumped to, while playing: round 10's "→none" read as a fault,
// and round 11's plain "moving" hid a jump).
trace.glance(() => {
  const r = st.range, some = (ids: readonly string[]) => (ids.length ? `${ids.slice(0, 3).join(",")}${ids.length > 3 ? ` +${ids.length - 3}` : ""}` : null);
  return {
    view: st.view, detail: st.detailHidden ? "hidden" : st.fx ? "track" : "clip", browser: st.sidebar ? "open" : "closed",
    track: st.selectedTrack, tracks: st.trackSel.length > 1 ? some(st.trackSel) : null, clips: some(st.selection),
    // where the selected clips are, so a drag's step says where a clip went ("t3 13.1.1→t6 13.1.2")
    at: some(st.selection.slice(0, 3).map((id) => { const c = model.clipById(id); return c ? `${c.span.t} ${model.barsText(c.span.s)}` : "?"; })),
    range: r ? `${model.barsText(r.s)}-${model.barsText(r.e)} on ${r.tracks.length}` : null,
    insert: mark ? `${model.barsText(mark.tick)} on ${mark.row}` : null,
    slot: st.slot ? `${st.slot.track}/${st.slot.scene}` : null, sessionClips: some(st.sessionSel),
    points: st.autoSel ? st.autoSel.ids.length : null, devices: some(st.fxSel),
    playing: engine.playing(), playhead: engine.playing() ? `moving from ${model.barsText(st.stopTick)}` : model.barsText(playheadTick()),
    loop: st.loop.on ? `${model.barsText(st.loop.s)}-${model.barsText(st.loop.e)}` : null,
    scroll: `${model.barsText(st.scrollTick)} ${Math.round(st.scrollY)}px`, zoom: Math.round(st.pxPerTick * 1e4) / 1e4,
    solo: st.solo.size || null, armed: st.armed, automation: st.autoShow ? "shown" : null,
    // what's in the song, so a write outside a named step (New Return Track) still shows (cached lists)
    audioTracks: model.tracks().length, returnTracks: model.returns().length, songClips: model.clips().length,
    // round 8: a mute, a fader key, an opened panel or a rename read "nothing changed"
    panel: collab?.panel ? `${collab.panel}/${collab.panel === "comments" ? collab.commentsTab : collab.historyTab}` : null,
    soloed: some([...st.solo]), names: trackNames(), edits: myEdits(),
    ...mixGlance(),
  };
});
// Headless agents read the project as data (../traced.ts agentHook): names included, it's their own run.
agentHook.project = () => {
  const track = (t: Track) => ({
    id: t.id, name: t.name, kind: t.kind, volumeDb: t.volumeDb, pan: t.pan, mute: t.mute, solo: st.solo.has(t.id), out: t.out, input: t.input,
    plugins: t.fx.map((f) => ({ name: f.name, vendor: f.vendor, format: f.format, bypass: f.bypass })),
    clips: model.clips().filter((c) => c.span.t === t.id).map((c) => ({ id: c.id, name: c.name, at: model.barsText(c.span.s), frames: c.span.n, gainDb: c.gainDb, muted: !!c.mute })),
  });
  return {
    project, name: (model.meta.get("name") as string) || projectName(), bpm: model.bpm(), playing: engine.playing(), playhead: model.barsText(playheadTick()), view: st.view,
    loop: st.loop.on ? { from: model.barsText(st.loop.s), to: model.barsText(st.loop.e) } : null,
    selection: { clips: [...st.selection], track: st.selectedTrack },
    tracks: model.tracks().map(track), returns: model.returns().map(track),
  };
};
/** My own writes to the song so far (my peer's op count): any edit shows, a named step or not. */
function myEdits(): number | null { try { return doc.oplogVersion().get(doc.peerIdStr) ?? 0; } catch { return null; } }
/** The tracks' names as a short hash: a rename shows without the name. */
function trackNames(): string {
  let h = 0x811c9dc5;
  for (const t of model.tracks()) for (let i = 0; i < t.name.length; i++) h = Math.imul(h ^ t.name.charCodeAt(i), 0x01000193);
  return (h >>> 0).toString(16).padStart(8, "0");
}
/** Each track's fader, pan and mute ("mix t2": "-3.5dB L20 M"), the first 48 tracks: one moved shows which. */
function mixGlance(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const t of [...model.tracks(), ...model.returns()].slice(0, 48)) {
    const pan = Math.round(t.pan * 100);
    out[`mix ${t.id}`] = `${Math.round(t.volumeDb * 10) / 10}dB ${pan === 0 ? "C" : pan < 0 ? `L${-pan}` : `R${pan}`}${t.mute ? " M" : ""}`;
  }
  return out;
}
trace.pointer(() => info.text());
info.sig.subscribe(() => trace.pointed(info.text()));
/** The names in this song (project, tracks, clips, people), longest first, as one search; made at most every 2 s. */
let namesSeen: { at: number; re: RegExp | null; to: Map<string, string> } = { at: 0, re: null, to: new Map() };
function songNames() {
  if (Date.now() - namesSeen.at < 2000) return namesSeen;
  const to = new Map<string, string>([[projectName(), "<project>"]]);
  for (const t of model.tracks()) if (t.name) to.set(t.name, `<track ${t.id}>`);
  for (const c of model.clips()) if (c.name && !to.has(c.name)) to.set(c.name, `<clip ${c.id}>`);
  for (const [, p] of others()) if (p.user) to.set(p.user, "<person>");
  for (const p of collab?.info?.people ?? []) if (p.name) to.set(p.name, "<person>");
  const names = [...to.keys()].filter((n) => n.trim().length >= 2).sort((a, b) => b.length - a.length);
  const re = names.length ? new RegExp(names.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|"), "g") : null;
  namesSeen = { at: Date.now(), re, to };
  return namesSeen;
}
trace.redact((text) => { const { re, to } = songNames(); return re ? text.replace(re, (m) => to.get(m) ?? m) : text; });
trace.names(() => {
  const out: Record<string, string> = { project: projectName() };
  for (const t of model.tracks()) out[t.id] = t.name;
  for (const id of st.selection.slice(0, 20)) { const c = model.clip(id.split("@")[0]); const n = c?.get("name"); if (typeof n === "string") out[id] = n; }
  return out;
});
// What's on screen: the view, Detail View, the browser panel, automation, a right-click menu.
const viewOf = (): Record<string, string> => ({ view: st.view, detail: st.detailHidden ? "hidden" : st.fx ? "track" : "clip",
  browser: st.sidebar ? "open" : "closed", automation: st.autoShow ? "shown" : "hidden", menu: st.menu ? "open" : "closed" });
let viewSeen = viewOf();
ui.subscribe(() => {
  const v = viewOf();
  for (const k of Object.keys(v)) if (v[k] !== viewSeen[k]) trace.event("view", { what: k, to: v[k] });
  viewSeen = v;
});
// Join the room as soon as something listens: the relay's catch-up downloads while the page builds and signs in to comments.
sync.connect();
// The engine's reasons (engine/src/media/decode.cpp) in plain words, with the formats it reads (I3).
const FORMATS = "WAV, AIFF, FLAC, MP3, OGG or M4A";
const importReason = (error: string) =>
  /quota|storage/i.test(error) ? "this browser is out of storage. Delete unused files in Project Audio, or free disk space"
  : error === "unsupported format" ? `Togeda can't read this file. Use ${FORMATS}`
  : /corrupt/.test(error) ? "the file is damaged, or its audio is encoded in a way Togeda can't read"
  : /rate or channel/.test(error) ? "its sample rate or number of channels isn't supported"
  : /2 GB/.test(error) ? "it's over 2 GB, the largest file Togeda takes. Split it into shorter files"
  : error;

// ---------- Transport (local, ENG-117) ----------

/** Where play started: Stop goes back there when Stop returns (Pro Tools' Insertion Follows Playback off, Leo 2026-10-29). */
let playStart: number | null = null;
/** Play Selection (Option+[) stops at the selection's end. */
let stopAt: number | null = null;
/** Play Selection is one pass: the arrangement loop waits while it runs and comes back when it ends or is canceled. */
function endStopAt() { if (stopAt === null) return; stopAt = null; applyLoop(); }
const RETURN_KEY = "daw.stopReturn";
/**
 * Stop returns to where play started: this browser's choice (Control+N switches it), off to start in every key set
 * (Leo 2026-11-30, "should be exact moment": Stop leaves the playhead where it stopped, Pro Tools keys too).
 */
function stopReturns(): boolean {
  try { const v = localStorage.getItem(RETURN_KEY); if (v) return v === "1"; } catch { /* private window */ }
  return false;
}
function toggleStopReturn() {
  const on = !stopReturns();
  try { localStorage.setItem(RETURN_KEY, on ? "1" : "0"); } catch { /* private window */ }
  toast(on ? "Stop now returns the playhead to where play started." : "Stop now leaves the playhead where it stopped.");
  ui.bump();
}
/**
 * Where a Stop leaves the playhead: where it is shown and heard at that moment (heardTick), not the engine's own
 * position, which runs ahead of what's heard by the output latency (more with Bluetooth), so the playhead jumped.
 */
const stopPlace = () => (stopReturns() && playStart !== null ? playStart : heardTick());
/** A Play waiting for the start of long files to be read from disk (Engine.cue); a Stop or a second Play drops it. */
let cueing: object | null = null;
function play() {
  if (LISTEN) { LISTEN.play(); return; }
  stopClipPreview(); // the transport takes over from a Clip FX preview
  if (!engine.ready || cueing) return;
  if (!engine.started) engine.start();
  if (model.clips().some((c) => c.notes?.some((n) => n.c !== undefined || n.r))) engine.reroll(); // a new roll of chance and velocity range each play
  engine.sync(model, media, localPlay(model.ticksToFrames(st.stopTick)), st.liveVol, st.livePan, linkFor);
  const go = () => {
    engine.play(model.ticksToFrames(st.stopTick));
    playStart = st.stopTick;
    followPaused = false;
    invalidate(false);
  };
  const wait = engine.cue(model.ticksToFrames(st.stopTick));
  if (!wait) go();
  else {
    const me = (cueing = {});
    void wait.then(() => { if (cueing === me) { cueing = null; go(); } });
  }
  // Play in a project with no audio yet says why it's quiet (I6).
  if (!model.clips().some((c) => c.blob || c.notes?.length) && !sessionData.clips().length) toast("Nothing to play yet: drag audio files onto a track, use Import…, or Load Demo Song.");
}
// Scrolling away while playing stops Follow (as in Live): said once, so it isn't a mystery (I6).
let followTold = false;
function pauseFollow() {
  if (!followPaused && !followTold) { followTold = true; toast("Follow is paused while you look around. Scroll back to the playhead and it follows again."); }
  followPaused = true;
}
let launchSeen = 0, launchSent = "", overSeen = false;
/** Launched clips each frame: more loop passes for the engine, the arrangement loop, presence and the grid's play states. */
function frameLaunches(playing: boolean) {
  const pos = playing ? engine.position() : model.ticksToFrames(st.stopTick);
  if (playing) {
    launcher.prune(pos - 48000);
    if (launcher.needsMore(pos)) dirtyEngine = true;
  }
  // A track the Session took over draws its arrangement clips dimmed, as in Live.
  // The grid's play states are drawn straight into the DOM (showLaunches), so the panels only
  // re-render when Back to Arrangement comes or goes (test rerun P1: a launch re-rendered every slot).
  if (launcher.version !== launchSeen) {
    launchSeen = launcher.version; applyLoop(); dirtyPresence = true;
    if (launcher.overriding() !== overSeen) { overSeen = launcher.overriding(); ui.bump(); }
  }
  const sum = JSON.stringify(launcher.summary(pos));
  if (sum !== launchSent) { launchSent = sum; sync.setPresence({ launch: JSON.parse(sum) }); }
  if (st.view === "session" || document.getElementById("launcher")) showLaunches(launcher, pos);
}
/** What this browser alone hears: solo, the auditioned take, launched Session clips from `pos` on. */
function localPlay(pos = engine.playing() ? engine.position() : model.ticksToFrames(st.stopTick)): LocalPlayState {
  return { solo: st.solo, audition: st.audition, launch: { pieces: launcher.pieces(pos), cuts: launcher.cuts() }, notesOver: st.notesOver?.map ?? null,
    held: st.held.tracks.size ? new Set(st.held.tracks.keys()) : undefined };
}
function stop() {
  if (LISTEN) { LISTEN.pause(); return; }
  ownTransport();
  cueing = null;
  locating = null;
  autoStop();
  launcher.stopped();
  dirtyEngine = true;
  endStopAt();
  if (engine.playing()) { engine.stop(); showTick(st.stopTick); }
  else { st.stopTick = 0; st.scrollTick = 0; playheadWins = { mark, range: st.range }; } // a second Stop (or a double-click) returns to the start, as in Live, and shows it
  sync.setPresence({ play: null });
  invalidate(false);
}
/**
 * Play while stopped starts at the start of the selected time, else at the insert line, as in Live
 * (Leo 2026-11-03, picks 1 and 2): Space, the Play button and a mapped Play key. A playhead moved
 * after them (bar numbers, a section, Go to Position, a second Stop) wins until the next click.
 */
let playheadWins: { mark: { tick: number; row: string } | null; range: typeof st.range } | null = null;
function playFromCursor() {
  const from = st.range ? Math.min(st.range.s, st.range.e) : mark?.tick;
  const moved = playheadWins && playheadWins.mark === mark && playheadWins.range === st.range;
  if (from !== undefined && !moved && !cueing) { locate(from); playheadWins = null; }
  play();
}
function togglePlay() {
  if (LISTEN) { LISTEN.toggle(); return; }
  if (cueing) { cueing = null; return; }
  locating = null;
  if (!engine.playing()) { playFromCursor(); return; }
  autoStop(); st.stopTick = stopPlace(); endStopAt(); launcher.stopped(); dirtyEngine = true; engine.stop(); sync.setPresence({ play: null });
  showTick(st.stopTick);
  invalidate(false);
}
/** Option+[ (Pro Tools' Play Edit Selection): the selection plays once and the playhead goes back to its start; with none, from the insert line. */
function playSelection() {
  const r = selectionRange();
  const from = r ? r[0] : mark?.tick ?? playheadTick();
  if (engine.playing()) togglePlay();
  locate(from);
  play();
  stopAt = r ? r[1] : null;
  if (stopAt !== null) applyLoop();
}
/** A stopped playhead off screen comes into view (Pro Tools: the window follows a locate). */
function showTick(t: number) {
  const w = size.w / st.pxPerTick;
  if (t < st.scrollTick || t > st.scrollTick + w * 0.95) st.scrollTick = Math.max(0, t - w * 0.1);
}
/**
 * A locate while playing waiting for the start of long files at the new place
 * to be read from disk (Engine.cue, as Play waits): the old place plays on
 * meanwhile, then the engine jumps with its crossfade (Ardour comparison
 * 2026-10-29, option 11: each track was silent about 330 ms after a jump).
 * A newer locate, a Stop or Play/Stop drops it.
 */
let locating: object | null = null;
function locate(tick: number) {
  if (LISTEN) { LISTEN.seek(model.ticksToFrames(Math.max(0, tick)) / model.rate()); return; }
  st.stopTick = Math.max(0, tick);
  endStopAt();
  locating = null;
  if (!engine.playing()) { showTick(st.stopTick); playheadWins = { mark, range: st.range }; }
  else playStart = st.stopTick;
  if (engine.playing()) {
    autoStop();
    const to = model.ticksToFrames(st.stopTick);
    const jump = () => {
      // Launched clips play on through the jump, at the same place in their loops.
      launcher.jump(engine.position(), to);
      engine.sync(model, media, localPlay(to), st.liveVol, st.livePan, linkFor);
      engine.play(to);
      invalidate(false);
    };
    const wait = engine.cue(to, LOCATE_CUE_S);
    if (!wait) jump();
    else {
      const me = (locating = {});
      void wait.then(() => { if (locating === me && engine.playing()) { locating = null; jump(); } });
    }
  }
  invalidate(false);
}
function applyLoop() {
  // Launched clips keep their own loops, so the arrangement loop waits while one plays; tracks the
  // Session only left off the arrangement don't stop it (Leo 2026-11-30, "loop suddenly stopped working").
  engine.setLoop(st.loop.on && st.loop.e > st.loop.s && !launcher.playing() && stopAt === null, model.ticksToFrames(st.loop.s), model.ticksToFrames(st.loop.e));
  invalidate(false);
}

// ---------- Scratch recording (MVP: one mono take over playback, PUX takes) ----------

let recorder: ScratchRecorder | null = null;
/** Copy Link for Agent (Leo 2026-11-28): the project's link and what an agent on this computer runs (../agentLink.ts). */
function copyAgentLink(id: string, name: string) {
  const here = songFolderShown(id);
  void navigator.clipboard?.writeText(agentLinkText(id, name, here)).then(
    () => toast(here ? "Copied the link for agents. Paste it into an agent on this computer." : "Copied the link for agents. Open the project in the Togeda app once so agents there can find it."),
    () => toast("Couldn't copy the link."));
}
function toast(text: string) { trace.event("toast", { text }); toastListeners.forEach((f) => f(text)); }
catalog.notify = toast;
// A latency change replaces the AudioContext: the microphone opens again on the next take.
// The engine heap (2 GB, ENG-69) holds every decoded source whole, except long files, which stream from disk (./streamer.ts).
engine.onMemoryFull(() => drops.add({ tick: playheadTick(), cause: "memory" }));
engine.onMemoryFull(() => toast("Out of audio memory: some clips won't play. Togeda holds about 2 GB of audio at a time for now; remove long files you don't need."));
engine.onChange(() => { if (recorder && !rec.on) { recorder.closeInput(); recorder = null; } ui.bump(); });
setInterval(() => {
  if (engine.checkDropouts(rec.on)) toast("Audio dropped out at low latency, so it switched to Safe. Change it in the Audio menu.");
  const heard = engine.takeDropouts();
  if (heard) drops.add({ tick: heardTick(), cause: "output", n: heard });
  const slow = engine.takeDiskMisses();
  if (slow) drops.add({ tick: heardTick(), cause: "disk" }); // frames played silent this second: one dropout
  // Native: what the app heard (the Mac's overloads, plug-ins back late, long files not read in time).
  const nd = bridge.takeNativeDrops();
  if (engine.nativeOn) {
    if (nd.over) drops.add({ tick: heardTick(), cause: "output", n: nd.over });
    if (nd.plugins) drops.add({ tick: heardTick(), cause: "plugins", n: nd.plugins });
    if (nd.disk) drops.add({ tick: heardTick(), cause: "disk" });
  }
  for (const l of linkDrops.take(bridge.linkStats)) drops.add({ tick: heardTick(), cause: "plugins", track: l.track, n: l.n, plugin: bridge.heaviest(l.track) });
  if (engine.prune(media, neededAudio)) invalidate();
}, 1000);
// Once per opened input: slow outputs (ENG-120) and separate input and output clocks.
async function warnAboutDevices(r: ScratchRecorder) {
  const a = engine.audioStatus();
  const total = (a.baseMs ?? 0) + (a.outputMs ?? 0);
  if (total > HIGH_LATENCY_MS) {
    toast(`Your output adds ${Math.round(total)} ms, likely Bluetooth. Record with wired headphones or your audio interface.`);
  } else if ((await r.sameDevice()) === false) {
    toast("Your microphone and speakers are different devices, so long takes can drift. An audio interface for both avoids it.");
  }
}
/** The track a take on `trackId` records from (its Input), or null: the microphone, an interface pair or None. */
function recordSource(trackId: string): string | null {
  const t = model.tracks().find((x) => x.id === trackId);
  const from = t?.input ?? null;
  return from && from !== trackId && model.track(from) ? from : null;
}
// Track heights are this browser's view, kept per project (C5): drag a
// header's or the timeline's line under a track (Option/Alt for every track),
// or Taller/Shorter Tracks. A double-click on the line resets it.
const TRACK_MIN_H = 36, TRACK_MAX_H = 200;
/** How long a press on the play strip is held before dragging draws a new loop (Leo 2026-10-28: no loops from misclicks). */
let loopHold = 300;
let HEIGHTS_KEY = `daw.heights.${project}`;
/**
 * A track's height until someone sets one: tall enough for all its inserts and the + under them
 * (Leo 2026-10-28, instead of "N more in Track View"), never below the default. Main's too.
 */
function autoHeight(id: string): number {
  const base = id === "master" ? MASTER_H : id === "picture" ? PICTURE_H : REVIEW ? REVIEW_TRACK_H : TRACK_H;
  const t = id === "picture" || REVIEW ? null : id === "master" ? model.masterTrack() : model.track(id);
  if (!t) return base;
  const route = id === "master" ? undefined : model.routes().get(id);
  const tail = (route?.to ? 1 : 0) + (route?.problem === "loop" ? 1 : 0) + (RECORDING && t.input && t.input !== t.id ? 1 : 0);
  const lines = units(t).length + (canEdit() ? 1 : 0) + tail;
  // insertLines (ui/Inserts.tsx) backwards: the name line, then a line each; Main has its loudness line too.
  return Math.max(base, (id === "master" ? 35 : 22) + INSERT_LINE * lines);
}
function setTrackHeight(id: string | string[] | null, h: number, commit: boolean) {
  const v = Math.round(Math.max(TRACK_MIN_H, Math.min(TRACK_MAX_H, h)));
  for (const t of Array.isArray(id) ? id : id ? [id] : model.tracks().map((x) => x.id)) {
    // Back at the default (a double-click on the edge) or the inserts' own height: sized by its inserts again.
    if (v === (t === "master" ? MASTER_H : t === "picture" ? PICTURE_H : TRACK_H) || v === autoHeight(t)) st.heights.delete(t); else st.heights.set(t, v);
  }
  // While dragging, the timeline, the headers and the pins; when it's set, everything.
  if (commit) invalidate(); else viewChanged({ rows: true });
  if (commit) saveHeights();
}
/** Arrangement or Session View (Cmd+=, PUX-220): this browser's, kept per project. */
function setView(v: LocalState["view"]) {
  if (st.view === v) return;
  st.view = v;
  st.sessionRename = null;
  $("#arrangement").hidden = v === "session";
  sync.setPresence({ area: v === "session" ? "session" : "arr", slot: null, sel: v === "session" ? st.sessionSel : st.selection });
  invalidate();
}
$("#arrangement").hidden = st.view === "session";

/** Folds the Detail View away for more timeline, or brings it back (N9). */
function showDetail(on: boolean) {
  st.detailHidden = !on;
  try { localStorage.setItem("daw.detailHidden", on ? "0" : "1"); } catch { /* private window */ }
  invalidate();
}
function saveHeights() { try { localStorage.setItem(HEIGHTS_KEY, JSON.stringify([...st.heights])); } catch { /* private window */ } }
function zoomTracks(f: number) {
  for (const t of model.tracks()) setTrackHeight(t.id, (st.heights.get(t.id) ?? autoHeight(t.id)) * f, false);
  saveHeights();
}
/** Cmd+Option+= and - (and the track menu's Height): only the selected tracks taller or shorter; 0: standard height. */
function heightSelected(f: number, ids = selectedTracks()) {
  for (const id of ids) setTrackHeight(id, f === 0 ? (id === "master" ? MASTER_H : TRACK_H) : (st.heights.get(id) ?? autoHeight(id)) * f, false);
  saveHeights();
}
/** The selected tracks share the window's height (Pro Tools' Fit to Window on a selection). */
function fitSelected(ids = selectedTracks()) {
  if (!ids.length) return;
  const room = size.h - RULER_H - (ids.includes("master") ? 0 : st.heights.get("master") ?? autoHeight("master"));
  setTrackHeight(ids, room / ids.length, true);
  reveal(ids[0], null);
}

// The armed track is this browser's, kept per project across reloads.
let ARMED_KEY = `daw.armed.${project}`;
function setArmed(id: string | null) {
  st.armed = id;
  try { if (id) localStorage.setItem(ARMED_KEY, id); else localStorage.removeItem(ARMED_KEY); } catch { /* private window */ }
}

// Bars or time: chosen here before, or (for people who only view or comment) time on their first visit.
let clockChosen = false;
// Where you were (Leo 2026-10-27: a reload puts you back): view, playhead, loop,
// selection and panels, this browser's per project. Saved as the page goes away.
function saveView() {
  if (LISTEN) return; // the listen view keeps the editor's view as it was
  const { view, scrollTick, pxPerTick, scrollY, loop, selection, selectedTrack, fx, sidebar, snap, nudge, clock } = st;
  // While playing, where it plays now: Preview of a version (a reload) then opens at the same spot, for an A/B.
  const stopTick = engine.playing() ? heardTick() : st.stopTick;
  try { localStorage.setItem(VIEW_KEY, JSON.stringify({ view, scrollTick, pxPerTick, scrollY, stopTick, loop, selection, selectedTrack, fx, sidebar, snap, nudge, clock })); } catch { /* private window */ }
}
addEventListener("pagehide", saveView);
document.addEventListener("visibilitychange", () => { if (document.hidden) saveView(); });
/** Track heights, the armed track and where you were, this browser's for the project. */
function restoreView() {
  if (LISTEN) { st.clock = "time"; clockChosen = true; return; } // comments' places in minutes and seconds, as the mix
  try { for (const [k, v] of JSON.parse(localStorage.getItem(HEIGHTS_KEY) ?? "[]")) st.heights.set(k, v); } catch { /* private window */ }
  try { st.armed = localStorage.getItem(ARMED_KEY); } catch { /* private window */ }
  try { for (const id of JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? "[]")) if (typeof id === "string") st.hidden.add(id); } catch { /* private window */ }
  try {
    const v = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "null");
    const num = (x: unknown, d: number) => (typeof x === "number" && Number.isFinite(x) && x >= 0 ? x : d);
    if (v && typeof v === "object") {
      st.scrollTick = num(v.scrollTick, 0);
      st.pxPerTick = num(v.pxPerTick, 0) || st.pxPerTick;
      st.scrollY = num(v.scrollY, 0);
      st.stopTick = num(v.stopTick, 0);
      if (v.loop && typeof v.loop.on === "boolean") st.loop = { on: v.loop.on, s: num(v.loop.s, 0), e: num(v.loop.e, 0) };
      if (Array.isArray(v.selection)) st.selection = v.selection.filter((x: unknown) => typeof x === "string");
      if (typeof v.selectedTrack === "string") st.selectedTrack = v.selectedTrack;
      for (const k of ["fx", "sidebar"] as const) if (typeof v[k] === "boolean") st[k] = v[k];
      if (typeof v.snap === "string") st.snap = v.snap;
      if (typeof v.nudge === "string") st.nudge = v.nudge;
      if (v.clock === "bars" || v.clock === "time") { st.clock = v.clock; clockChosen = true; }
    }
  } catch { /* private window or an old value */ }
}
restoreView();
/** The recorder on the page's engine, with the input open when `input`; false (and a toast) when the input won't open. */
async function openRecorder(input: boolean): Promise<boolean> {
  if (appOnly) { toast(nativeWhy ? `Can't record: ${nativeWhy}.` : "Can't record until the Togeda app's engine plays."); return false; }
  if (!engine.started) engine.start(); // inside the click: browsers start audio only on a gesture
  try {
    const h = engine.handle()!;
    for (let i = 0; i < 60 && !h._daw_node(); i++) await new Promise((r) => setTimeout(r, 50));
    if (!recorder) recorder = new ScratchRecorder(h, pipe);
    if (input && !recorder.hasInput) {
      await recorder.openInput();
      void warnAboutDevices(recorder);
    }
    return true;
  } catch (e) {
    recorder = null;
    toast(`Can't open the microphone: ${e instanceof Error ? e.message : e}`);
    return false;
  }
}
/**
 * Calibrate Latency (Audio menu, ENG-77; Ardour and Pro Tools measure it the
 * same way): a test sound goes out and comes back in through a cable, and the
 * round trip is kept in this browser for this input, output and buffer, so a
 * take from the input lands exactly instead of by the browser's estimate.
 */
let calibration: Calibration = { state: "idle" };
async function calibrateLatency() {
  if (!canEdit() || rec.on || rec.saving || calibration.state === "running") return;
  if (engine.playing()) stop();
  calibration = { state: "running" };
  ui.bump();
  // Native (rec 18): the app beeps out of the Mac's output into its microphone and keeps the round trip.
  if (engine.nativeOn && bridge.can.has("nativeMic")) {
    try {
      calibration = { state: "done", ms: (await bridge.nativeMicCalibrate()) / ENGINE_RATE * 1000 };
    } catch (e) {
      calibration = { state: "error", text: e instanceof Error ? e.message : String(e) };
    }
    ui.bump();
    return;
  }
  borrowBrowser(); // the microphone's round trip, through the web view's engine (B1)
  ui.bump();
  try {
    if (!(await openRecorder(true))) { calibration = { state: "idle" }; return; }
    const r = await recorder!.calibrate();
    calibration = r.status === "ok" ? { state: "done", ms: r.latencyMs } : { state: r.status };
  } catch (e) {
    calibration = { state: "error", text: e instanceof Error ? e.message : String(e) };
  } finally {
    giveBackNative();
    ui.bump();
  }
}
/** A Record press waits for the input to open: a second press, or a switch to another project, can't start a take meanwhile. */
let recStarting = false;
async function startRecording() {
  if (!canEdit() || rec.on || rec.saving || recStarting || !engine.ready) return;
  recStarting = true;
  const origin = project;
  try { await beginRecording(origin); } finally {
    recStarting = false;
    if (!rec.on) giveBackNative(); // the take didn't start
  }
}
async function beginRecording(origin: string) {
  const mt = midiTarget();
  if (mt && (st.armed === mt || !st.armed)) { beginMidiRecording(mt); return; }
  // Nothing armed: the selected track if it has no audio yet, so a take never
  // replaces what another track plays (B8). A track's Input is None until
  // picked (Leo 2026-11-10), so a new track would record nothing.
  const empty = (id: string | null) => id && holdsClips(model.track(id)) && !model.track(id)?.midi && !model.clips().some((c) => c.span.t === id);
  // Takes are audio: a MIDI track (armed before MIDI and audio were kept apart) doesn't record.
  const track = (st.armed && model.track(st.armed) && !model.track(st.armed)?.midi ? st.armed : null) ?? (empty(st.selectedTrack) ? st.selectedTrack : null);
  if (!track) { toast("Pick a track's Input, then click its red dot (Record Enable) to record on it."); return; }
  const input = model.track(track)?.input ?? null;
  const from = recordSource(track), pair = inputPair(input);
  if (!input || (input !== MIC && pair === null && from === null)) {
    toast(`${model.track(track)?.name ?? "This track"} has no Input. Pick one in its right-click menu › Input, or on its strip in Session View.`);
    return;
  }
  setArmed(track);
  reveal(track, null);
  // The microphone: recorded by the app in Native (rec 18); else it is the web view's input, and the browser engine
  // plays while it records (B1), Native again after.
  const micInApp = input === MIC && from === null && engine.nativeOn && bridge.can.has("nativeMic");
  if (input === MIC && from === null && !micInApp) borrowBrowser();
  // Native (recording recs 1 and 2): the app records, from the interface or a track's output, on the interface's clock.
  if (engine.nativeOn) {
    const src = from === null ? undefined : engine.trackIndexOf(from);
    if (!micInApp && pair === null && src === undefined) { toast(`${model.track(from ?? "")?.name ?? "That track"} isn't playing yet: try again in a moment.`); return; }
    try { await bridge.nativeRecord(micInApp ? { mic: true } : pair !== null ? { pair } : { track: src! }); } catch (e) { toast(`Can't record: ${e instanceof Error ? e.message : e}`); return; }
    if (project !== origin) { void bridge.nativeRecordStop().catch(() => {}); return; } // another project opened while the input started
  } else if (pair !== null) {
    toast(nativeHere ? `${pairName(pair)} records through Native, which isn't playing: Audio menu › Try Native.` : `${pairName(pair)} records only in the Togeda app.`);
    return;
  } else if (!(await openRecorder(!from))) return;
  if (project !== origin || !engine.ready) return; // another project opened while the input opened
  rec.on = true;
  rec.native = engine.nativeOn;
  rec.mic = micInApp;
  rec.track = track;
  rec.from = from;
  rec.pair = pair;
  // Loop recording (Pro Tools, Logic, Ardour): with Loop on, each pass round
  // the loop becomes a take on its own lane; a play that starts after the loop
  // runs straight on, as playback does.
  const looping = st.loop.on && st.loop.e > st.loop.s && !launcher.playing();
  play();
  rec.tick0 = playheadTick();
  rec.loop = looping && rec.tick0 < st.loop.e ? { s: model.ticksToFrames(st.loop.s), e: model.ticksToFrames(st.loop.e) } : null;
  // After play: the take's first frame is where playback starts.
  const src = from === null ? undefined : engine.trackIndexOf(from);
  if (!rec.native) { if (src !== undefined) recorder!.startTrack(src); else recorder!.start(); }
  ui.bump();
  invalidate();
}
/**
 * A take recorded over a loop, cut into its passes. The recording runs on
 * from where play started: the first pass ends at the loop's end, then every
 * pass is the loop's length from its start. `offset` is where a pass starts in
 * the recording, `frame` where it goes in the song. A last pass under a second
 * (stopped just after the loop went round) is dropped.
 */
function loopPasses(take: { startFrame: number; latency: { frames: number } }, total: number,
  loop: { s: number; e: number } | null, rate: number) {
  const out: { frame: number; offset: number; frames: number; whole: boolean }[] = [];
  const at = take.startFrame + take.latency.frames; // the song's frame where recording started
  if (!loop || at >= loop.e) return [{ frame: take.startFrame, offset: 0, frames: total, whole: true }];
  const len = loop.e - loop.s;
  let k = Math.min(total, take.latency.frames + loop.e - at); // the second pass starts here in the recording
  out.push({ frame: take.startFrame, offset: 0, frames: k, whole: k < total });
  for (; k < total; k += len) {
    const frames = Math.min(len, total - k);
    if (frames < rate && out.length) break;
    out.push({ frame: loop.s, offset: k, frames, whole: frames === len });
  }
  return out;
}
// Input Monitoring in Native (recording rec 8, Leo 2026-11-10): the armed
// track's interface input plays into Main at its fader and pan, a few ms
// late, as Pro Tools' input monitoring. On unless turned off on this Mac.
let monitorOn = (() => { try { return localStorage.getItem("togeda.inputMonitor") !== "0"; } catch { return true; } })();
function syncMonitor() {
  if (!engine.nativeOn) return;
  const t = st.armed ? model.track(st.armed) : undefined, pair = inputPair(t?.input);
  const i = RECORDING && monitorOn && t && pair !== null ? engine.trackIndexOf(t.id) : undefined;
  bridge.nativeMonitor(i ?? -1, i === undefined ? -1 : pair!);
}
/** The take the app recorded in Native: float32 stereo from where play started, no latency to take off (the app did). */
async function nativeTake(name: string) {
  const t = await bridge.nativeRecordStop();
  if (!t.pcm.length || t.start < 0) throw new Error("Nothing was recorded");
  if (t.lost) toast("The take lost some audio: the Mac was too busy. Try a larger Buffer Size (Audio menu).");
  // The microphone's take is mono (its first channel), as the browser records it.
  const pcm = rec.mic ? t.pcm.filter((_, i) => i % 2 === 0) : t.pcm;
  const meta = await pipe.importTake(pcm, rec.mic ? 1 : 2, name);
  return { meta, startFrame: t.start, frames: meta.frames, rate: ENGINE_RATE, latency: { frames: 0, source: "calibrated" as const } };
}
/** Record on a MIDI track (pick 1): what the controller plays while the song plays becomes notes and lanes. */
function beginMidiRecording(track: string) {
  setArmed(track);
  reveal(track, null);
  rec.on = true; rec.midi = true; rec.native = false; rec.mic = false; rec.track = track; rec.from = null; rec.pair = null; rec.played = [];
  play();
  rec.tick0 = playheadTick();
  rec.loop = null;
  ui.bump();
  invalidate();
}
/**
 * A MIDI take into the project, one Undo step: into the MIDI clip it falls inside (merged with its notes and its
 * lanes), else a new clip over its whole bars. Returns the clip's id, or null when nothing was played.
 */
function putMidiTake(track: string, take: Take, name: string): string | null {
  if (!take.notes.length && !Object.keys(take.cc).length) return null;
  const bar0 = model.tempoMap().barStart(take.s), end = Math.max(take.e, take.s + 1);
  let id: string | null = null;
  undo.step(name, () => {
    const host = model.clips().find((c) => c.span.t === track && c.notes && c.span.s <= take.s && model.clipEnd(c) >= end);
    if (host) {
      id = host.id;
      const src = (t: number) => model.midiSourceTick(host, t);
      model.editNotes(host.id, { put: take.notes.map((n) => ({ ...n, t: Math.round(src(n.t)) })) }, false);
      for (const [lane, pts] of Object.entries(take.cc)) {
        const a = src(take.s), b = src(end), was = host.cc?.[lane] ?? [];
        model.setClipCC(host.id, lane, [...was.filter(([t]) => t < a || t > b), ...pts.map(([t, v]) => [src(t), v] as [number, number])].sort((x, y) => x[0] - y[0]), false);
      }
    } else {
      let e = bar0;
      while (e < end) e += model.ticksPerBarAt(e);
      id = model.addMidiClip({ track, tick: bar0, ticks: e - bar0, name, notes: take.notes.map((n) => ({ ...n, t: n.t - bar0 })) }, false);
      if (id) for (const [lane, pts] of Object.entries(take.cc)) model.setClipCC(id, lane, pts.map(([t, v]) => [t - bar0, v] as [number, number]), false);
    }
    model.doc.commit();
  });
  if (id) { st.selection = [id]; invalidate(); }
  return id;
}
/** Capture MIDI (Live's, Logic's Capture as Recording): the last thing played on the MIDI track, kept without Record. */
function captureMidi() {
  const track = midiTarget();
  if (!track || !canEdit()) { toast("Select or arm a MIDI track, play something on your controller, then Capture MIDI."); return; }
  const ph = played.phrase();
  if (!ph.length) { toast("Nothing played to capture: play on your controller first (through the Togeda app's MIDI)."); return; }
  const start = st.stopTick;
  const evs = ph[0].tick !== null ? ph.map((p) => ({ tick: p.tick!, d: p.d }))
    : placeStopped(ph, model.tempoMap().barStart(start), (model.bpmAt(start) / 60 / 1000) * PPQ);
  const last = Math.max(...evs.map((e) => e.tick));
  const take = toTake(evs, last + PPQ / 4);
  if (putMidiTake(track, take, "Capture MIDI")) { played.clear(); toast(`Captured ${take.notes.length} note${take.notes.length === 1 ? "" : "s"} on ${model.track(track)?.name ?? "the track"}.`); }
}
async function stopRecording() {
  if (rec.on && rec.midi) {
    rec.on = false; rec.midi = false;
    const end = heardTick();
    engine.stop();
    sync.setPresence({ play: null });
    applyLoop();
    const take = toTake(rec.played, Math.max(end, ...rec.played.map((p) => p.tick)));
    rec.played = [];
    const t = model.track(rec.track);
    if (!putMidiTake(rec.track, take, `Record MIDI on ${t?.name ?? "a track"}`)) toast("Nothing was played: no MIDI recorded.");
    ui.bump();
    return;
  }
  if (!rec.on || (!recorder && !rec.native)) return;
  rec.on = false;
  rec.saving = true;
  engine.stop();
  sync.setPresence({ play: null });
  applyLoop();
  ui.bump();
  try {
    const t = model.tracks().find((x) => x.id === rec.track);
    const n = (t?.lanes.length ?? 0) + 1;
    const take = rec.native ? await nativeTake(`${t?.name ?? "Audio"} take ${n}`) : await recorder!.stop(`${t?.name ?? "Audio"} take ${n}`);
    const info = await media.added(take.meta);
    if (!t) return;
    const src = rec.from ? model.track(rec.from) : undefined;
    const passes = loopPasses(take, info.frames, rec.loop, take.rate);
    // The newest whole pass plays wherever it was recorded (Pro Tools' loop record).
    let main = passes.length - 1;
    while (main > 0 && !passes[main].whole) main--;
    passes.forEach((p, i) => {
      // The latency correction can put the start before the song: trim the head.
      const head = Math.max(0, -p.frame);
      const tick = model.framesToTicks(Math.max(0, p.frame));
      const frames = p.frames - head;
      const lane = model.addLane(t.id, { name: `Take ${n + i}`, by: sync.user,
        src: (src ? `Recorded from ${src.name}` : rec.pair !== null ? `Recorded from ${pairName(rec.pair)}` : "Scratch take") + (passes.length > 1 ? `, loop pass ${i + 1}` : "") }, false);
      const name = passes.length > 1 ? `${t.name} take ${n + i}` : info.name;
      model.addClip({ track: t.id, tick, blob: take.meta.hash, frames, offset: p.offset + head, name, lane }, false);
      if (i === main) model.copyToMain(t.id, tick, tick + model.framesToTicks(frames), lane, false);
    });
    doc.commit();
    toast(passes.length > 1 ? `Saved Takes ${n} to ${n + passes.length - 1} on ${t.name}, one per loop pass` : `Saved Take ${n} on ${t.name}`);
  } catch (e) {
    toast(`Recording not saved: ${e instanceof Error ? e.message : e}`);
  } finally {
    rec.saving = false;
    giveBackNative();
    ui.bump();
    invalidate();
  }
}
function toggleLoop() {
  if (st.loop.e <= st.loop.s) {
    const map = model.tempoMap(), bar = Math.floor(map.barAt(st.stopTick) + 1e-9);
    st.loop = { on: true, s: map.tickOfBar(bar), e: map.tickOfBar(bar + 4) };
  }
  else st.loop.on = !st.loop.on;
  applyLoop();
  ui.bump();
}
// PUX-72: audio does not stretch in R1. The tempo changes at once (undo
// brings it back) and says so once per project, not in a dialog each time
// (Leo 2026-10-27, N1).
let TEMPO_NOTE_KEY = `daw.tempoNote.${project}`;
function setTempo(v: number) {
  if (!canEdit() || !(v >= 20 && v <= 999)) { ui.bump(); return; }
  // A take is recorded on one timeline: its audio is a run of frames and its notes' ticks come from the tempo.
  if (rec.on) { toast("Stop recording to change the tempo"); ui.bump(); return; }
  // The tempo where the playhead is: the first tempo, or the tempo point in force there.
  const at = playheadTick();
  if (v === model.tempoMap().bpmAt(model.tempoMap().points.filter((p) => p.tick <= at).at(-1)?.tick ?? 0)) return;
  undo.step("Change Tempo", () => model.setTempo(v, at));
  // While playing, the playhead stays on its beat (Logic, Live): the same tick at the new tempo, crossfaded.
  // Play Selection's start and end (ticks) stay.
  if (engine.playing()) {
    const end = stopAt, from = playStart;
    locate(at);
    playStart = from;
    if (end !== null) { stopAt = end; applyLoop(); }
  }
  let noted = false;
  try { noted = !!localStorage.getItem(TEMPO_NOTE_KEY); localStorage.setItem(TEMPO_NOTE_KEY, "1"); } catch { /* private window */ }
  if (model.clips().some((c) => !isWarped(c)) && !noted) toast(`Clips without Warp keep their speed when the tempo changes. ${keyLabel("Mod+Z")} brings the old tempo back.`);
}

/**
 * Undo and redo say which step ran and what it changed (N4): a step can be
 * far from view. "Undo Duplicate: 4 clips removed", as Pro Tools' Edit menu
 * names the step; a step with no name says what changed.
 */
function undoRedo(what: "Undo" | "Redo") {
  jumping?.();
  // With nothing left, say so: the last step's message must not stay up as if it ran again (Mac test 2026-10-28).
  if (!(what === "Undo" ? undo.canUndo() : undo.canRedo())) { toast(`Nothing to ${what.toLowerCase()}`); return; }
  runUndo(what, () => {
    const d = what === "Undo" ? undo.undo() : undo.redo();
    if (d) trace.event(what === "Undo" ? "undo" : "redo", { name: d.name ?? "", kept: d.kept || undefined });
    return d ? [d] : [];
  }, () => { if (what === "Undo") undo.redo(); else undo.undo(); });
}
/** A click in the Undo History list: back (or forward) to just after step `id`, or to the start with null. */
function undoTo(id: number | null) {
  jumping?.();
  const { undo: back, redo } = undo.steps();
  const was = back.at(-1)?.id ?? null;
  if (id === was) return;
  const what = id === null || back.some((s) => s.id === id) ? "Undo" : "Redo";
  if (what === "Redo" && !redo.some((s) => s.id === id)) return;
  const total = undo.distance(id);
  if (total <= 8) { runUndo(what, () => undo.to(id), () => undo.to(was)); return; }
  // A long jump runs a few steps per frame so the page keeps up: each step
  // older than a big change (an import, a collaborator's paste) takes Loro
  // tens of ms. Esc stops it where it is; the song redraws as it goes.
  const end = startUndo(what), done: Done[] = [];
  const finish = () => { jumping = null; end(done, () => undo.to(was)); };
  const tick = () => {
    if (jumping !== finish) return;
    const t0 = performance.now();
    while (performance.now() - t0 < 12) {
      const d = undo.toward(id);
      if (!d) { finish(); return; }
      done.push(d);
    }
    toast(`${what === "Undo" ? "Going back" : "Going forward"} ${total} steps: ${done.length} done. Press Esc to stop here.`);
    if (document.hidden) setTimeout(tick, 0); else requestAnimationFrame(tick);
  };
  jumping = finish;
  tick();
}
/** Runs undo steps and says what they did; `putBack` reverses them when the picture is locked. */
function runUndo(what: "Undo" | "Redo", run: () => Done[], putBack: () => void) {
  const end = startUndo(what);
  end(run(), putBack);
}
/** Notes what the song looks like before undo steps run; the returned function says what they did. */
function startUndo(what: "Undo" | "Redo") {
  const before = editSnapshot();
  const locked = model.videoLocked(), picture = pictureState();
  return (done: Done[], putBack: () => void) => {
    if (!done.length) return;
    // Lock holds the picture for everyone: a step that would move or change it is put back.
    if (locked && model.videoLocked() && pictureState() !== picture) {
      putBack();
      toast(`The picture is locked, so ${what} waits until it's unlocked. Press Lock in the picture track's header to unlock it.`);
      return;
    }
    // The selection the last step had (Ardour): what was selected before it, or for Redo when it was undone.
    const sel = [...done].reverse().find((d) => d.sel)?.sel as PastSel | undefined;
    if (sel) showSelection(sel);
    const keptN = done.reduce((n, d) => n + d.kept, 0), by = [...new Set(done.flatMap((d) => d.by))];
    // Nothing in view changed and nothing was kept: say which parts of the song it was.
    const said = describeEdit(before, editSnapshot()) || (keptN ? "" : rootsChanged(done.flatMap((d) => d.roots)));
    const head = done.length > 1 ? `${what} ${done.length} steps` : done[0].name ? `${what} ${done[0].name}` : what;
    const kept = !keptN ? "" : ` Kept ${keptN === 1 ? "a newer change" : `${keptN} newer changes`} by ${by.length ? listNames(by) : "a collaborator"}.`;
    toast(`${said ? `${head}: ${said}` : head}.${kept}`.replace(/\.\./g, "."));
  };
}
const listNames = (names: string[]) => (names.length < 3 ? names.join(" and ") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`);
/** What a step changed when nothing in the snapshot shows it, from the parts of the song it wrote (./undo.ts). */
function rootsChanged(roots: string[]): string {
  const parts = partsOf(roots);
  return parts.length ? `${listNames(parts)} changed` : "";
}
/** What Lock holds: the picture, where it starts and its frame rate. */
const pictureState = () => JSON.stringify([model.video()?.id ?? null, model.videoAt(), model.videoRate()]);
function editSnapshot() {
  return {
    tracks: new Map(model.allTracks().map((t) => [t.id, JSON.stringify(t)])),
    clips: new Map(model.clips().map((c) => [c.id, JSON.stringify(c)])),
    markers: JSON.stringify(model.markers()), bpm: model.bpm(), tempo: model.tempoMap().sig(),
    files: JSON.stringify([model.files(), model.folders()]),
  };
}
function describeEdit(a: ReturnType<typeof editSnapshot>, b: ReturnType<typeof editSnapshot>): string {
  const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
  const diff = (x: Map<string, string>, y: Map<string, string>) => ({
    added: [...y.keys()].filter((k) => !x.has(k)).length,
    removed: [...x.keys()].filter((k) => !y.has(k)).length,
    changed: [...y.keys()].filter((k) => x.has(k) && x.get(k) !== y.get(k)).length,
  });
  const t = diff(a.tracks, b.tracks), c = diff(a.clips, b.clips);
  // What changed on the clips or tracks, by name when it's one, as Live's
  // "Undo Move Clip" (I5): "Bass moved", "3 clips: fades".
  const what = (x: Map<string, string>, y: Map<string, string>, words: Record<string, string>) => {
    const ids = [...y.keys()].filter((k) => x.has(k) && x.get(k) !== y.get(k));
    const found = new Set<string>();
    for (const id of ids) {
      const p = JSON.parse(x.get(id)!), q = JSON.parse(y.get(id)!);
      // Keys on either side: Undo of Clip Mute removes the key.
      for (const k of new Set([...Object.keys(p), ...Object.keys(q)])) {
        if (JSON.stringify(p[k]) === JSON.stringify(q[k]) || words[k] === "") continue;
        found.add(k === "mute" && words.$ === "clips" ? (q.mute ? "muted" : "unmuted") : words[k] ?? "changed");
      }
      if (p.span && q.span && (p.span.s !== q.span.s || p.span.t !== q.span.t)) found.add("moved");
      if (p.span && q.span && (p.span.n !== q.span.n || p.span.o !== q.span.o)) found.add("trimmed");
    }
    found.delete("span");
    if (!found.size) return "";
    const verbs = [...found].join(" and ");
    return ids.length === 1 ? `${JSON.parse(y.get(ids[0])!).name} ${verbs}` : `${ids.length} ${words.$}: ${verbs}`;
  };
  const parts: string[] = [];
  if (t.added) parts.push(`${count(t.added, "track")} restored`);
  if (t.removed) parts.push(`${count(t.removed, "track")} removed`);
  if (c.added) parts.push(`${count(c.added, "clip")} restored`);
  if (c.removed) parts.push(`${count(c.removed, "clip")} removed`);
  // Which clip plays on top (ct) changes with a move but isn't news on its own.
  if (c.changed) parts.push(what(a.clips, b.clips, { $: "clips", span: "span", ct: "", name: "renamed", gainDb: "gain changed", fades: "fades changed",
    warp: "warp changed", wb: "warp changed", wm: "warp markers changed", lane: "moved to another take", ch: "channel changed", mute: "muted", color: "color changed" }));
  if (t.changed && !t.added && !t.removed) parts.push(what(a.tracks, b.tracks, { $: "tracks", name: "renamed", color: "color changed",
    volumeDb: "volume changed", pan: "pan changed", mute: "turned on or off", lanes: "takes changed", comp: "take choice changed",
    fx: "plug-ins changed", racks: "racks changed", sends: "sends changed", out: "output changed", input: "input changed" }));
  if (a.bpm !== b.bpm) parts.push(`tempo ${b.bpm} BPM`);
  else if (a.tempo !== b.tempo) parts.push("tempo map changed");
  if (a.markers !== b.markers) parts.push("sections changed");
  if (a.files !== b.files && !parts.length) parts.push("Project Audio changed");
  return parts.filter(Boolean).join(", ");
}

// ---------- Canvas input ----------

function local(ev: MouseEvent) {
  const r = canvasEl.getBoundingClientRect();
  return { x: ev.clientX - r.left, y: ev.clientY - r.top };
}
/** Rows that can hold clips (a group's row sums its tracks, a VCA's moves them: neither holds any). */
function trackRows(): number[] { return rows.map((r, i) => (r.kind === "track" && holdsClips(model.track(r.trackId)) ? i : -1)).filter((i) => i >= 0); }

canvasEl.addEventListener("pointerdown", (ev) => {
  const { x, y } = local(ev);
  closeMenu();
  // The hand: hold Space and drag, drag with the middle button, or Cmd+Option+drag as in Live.
  if (space || ev.button === 1 || (ev.button === 0 && ev.altKey && (ev.metaKey || ev.ctrlKey))) {
    ev.preventDefault();
    if (space) space.used = true;
    drag = { kind: "pan", x0: x, y0: y, scrollTick: st.scrollTick, scrollY: st.scrollY };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    setCursor();
    return;
  }
  // Pro Tools' Control+Cmd+drag (Ctrl+Shift+drag off a Mac): inside a clip it slips the audio, on an edge it stretches it.
  const slipKeys = ev.button === 0 && !ev.altKey && ev.ctrlKey && (isMac ? ev.metaKey : ev.shiftKey);
  if (ev.button !== 0 || (isMac && ev.ctrlKey && !slipKeys)) return; // right button or Ctrl-click: the context menu
  const edge = heightEdge(y);
  if (edge) {
    ev.preventDefault();
    // Option: every track; Option+Shift: the selected tracks (Pro Tools).
    const sel = selectedTracks();
    drag = { kind: "height", id: ev.altKey && ev.shiftKey && sel.includes(edge.trackId) ? sel : ev.altKey ? null : edge.trackId, h0: edge.h, y0: y, last: edge.h };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  const h = canvas.hit(scene, view(), x, y);
  if (h.area === "markers") {
    // A section's pill: a click goes there, a drag moves it, Option-click deletes it (Pro Tools' markers).
    const m = model.markers()[canvas.markerAt(scene, view(), x)];
    if (!m) return;
    if (ev.altKey && canEdit()) { model.deleteMarker(m.id); toast(`Deleted the section “${m.name}”. ${keyLabel("Mod+Z")} brings it back.`); return; }
    drag = { kind: "marker", id: m.id, x0: x, tick0: m.tick, at: m.tick, moved: false };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  const fl = h.area === "bars" ? rangeFlag(x, y) : null;
  if (fl && st.range) {
    // A selection flag (Pro Tools' selection markers, Ardour's range ends on the ruler): drag it to move that edge.
    const [a, b] = rangeRows();
    drag = { kind: "range", tick0: fl === "s" ? st.range.e : st.range.s, row0: a, x0: x, y0: y, moved: true, free: ev.shiftKey, onClip: false, keep: [a, b], flag: true };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  if (h.area === "bars") {
    // The bar numbers, as in Live: drag down to zoom in, up to zoom out, sideways to scroll; a click places the playhead.
    drag = { kind: "zoom", x0: x, y0: y, tick: h.tick, px0: st.pxPerTick, scroll0: st.scrollTick, moved: false };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  if (h.area === "play") {
    // The play strip: a click plays from there; on a loop edge the other edge stays put; inside the loop the whole loop moves (C6).
    const edge = loopEdge(x), L = st.loop;
    const inside = L.e > L.s && h.tick > L.s && h.tick < L.e;
    const tick0 = edge === "s" ? L.e : edge === "e" ? L.s : snap(h.tick);
    drag = { kind: "loop", tick0, at: snap(h.tick), moved: false, loop0: { ...L }, move: !edge && inside ? h.tick - L.s : undefined,
      held: !edge && !inside ? performance.now() : undefined };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  if (h.area !== "lane") return;
  const row = h.row !== null ? rows[h.row] : null;
  if (quantClick(row, h.tick, ev.altKey)) { ev.preventDefault(); return; } // Quantize Audio's hits, fixed by hand
  if (row?.kind === "auto") {
    if (row.over && row.trackId !== "master") st.selectedTrack = row.trackId; // the lane is the track's own row
    if (autoEdit.down(h.row!, h.tick, x, y, ev)) { canvasEl.setPointerCapture(ev.pointerId); dragStarted(() => autoEdit.cancel()); }
    return;
  }
  if (row?.kind === "tempo") {
    if (tempoEdit.down(h.row!, h.tick, x, y, ev)) { canvasEl.setPointerCapture(ev.pointerId); dragStarted(() => tempoEdit.cancel()); }
    return;
  }
  if (row?.kind === "plan") {
    if (planEdit.down(h.row!, h.tick, x, y, ev)) { canvasEl.setPointerCapture(ev.pointerId); dragStarted(() => planEdit.cancel()); }
    return;
  }
  if (st.planSel) { st.planSel = null; scene.plan = planEdit.draw(rows); }
  if (st.tempoSel) { st.tempoSel = null; scene.tempo = tempoEdit.draw(rows); }
  if (st.autoSel) autoEdit.clearSel();
  if (row?.kind === "picture") { locate(snap(h.tick)); return; } // a click on the filmstrip shows that frame
  if (row && row.kind !== "master") { st.selectedTrack = row.trackId; if (!ev.shiftKey && !st.trackSel.includes(row.trackId)) st.trackSel = []; }
  const onTracks = !!row && (row.kind === "track" || row.kind === "lane");
  const inner = slipKeys && row?.kind === "track" && !!h.clip?.editable;
  // Shift+click extends the range, or the insert line, to here: in time and across tracks (Pro Tools).
  if (onTracks && !inner && ev.shiftKey && (st.range || mark) && (!h.clip || h.part === "select")) {
    if (extendRange(h.tick, x, y)) { canvasEl.setPointerCapture(ev.pointerId); dragStarted(cancelDrag); }
    return;
  }
  // A range's edge: drag it to change the range (Pro Tools' Selector at the selection's edge).
  const re = onTracks ? rangeEdge(x, h.row) : null;
  if (re && !inner && st.range && (!h.clip || h.part === "select" || h.part === "body")) {
    const [a, b] = rangeRows();
    drag = { kind: "range", tick0: re === "s" ? st.range.e : st.range.s, row0: a, x0: x, y0: y, moved: true, free: ev.shiftKey, onClip: false, keep: [a, b] };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  if (row?.kind === "lane" && row.laneId && (!h.clip || h.part === "select" || !canEdit())) {
    // A take lane selects a range on that take for Copy Selection to Main (Pro Tools' playlists, Leo 2026-10-28):
    // below a take's name bar or between takes. The name bar, edges and fades edit the take (Leo 2026-11-08).
    select([]);
    focusSection(row.trackId, h.tick);
    drag = { kind: "comp", track: row.trackId, lane: row.laneId, tick0: h.tick, free: ev.shiftKey, moved: false };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    invalidate();
    return;
  }
  if (!h.clip) {
    // Empty space: a click places the playhead, a drag selects a range of time on the tracks it covers (Pro Tools).
    select([]);
    if (row?.kind === "lane") focusSection(row.trackId, h.tick);
    drag = { kind: "range", tick0: h.tick, row0: h.row ?? -1, x0: x, y0: y, moved: false, free: ev.shiftKey, onClip: false };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    invalidate();
    return;
  }
  const clip = h.clip;
  if (!inner && (h.part === "curve-in" || h.part === "curve-out") && canEdit()) {
    const c = model.clipById(clip.clipId);
    if (c?.blob) {
      const fades = fadesOf(c, media.get(c.blob)?.frames), which = h.part === "curve-in" ? "in" : "out";
      drag = { kind: "fade", clip: c.id, which, fades, moved: false, bend: { y0: y, b0: bendOf(fades[which === "in" ? 2 : 3]) } };
      canvasEl.setPointerCapture(ev.pointerId);
      dragStarted(cancelDrag);
      return;
    }
  }
  if (!inner && (h.part === "fade-in" || h.part === "fade-out") && canEdit()) {
    const c = model.clipById(clip.clipId);
    if (c?.blob) {
      drag = { kind: "fade", clip: c.id, which: h.part === "fade-in" ? "in" : "out", fades: fadesOf(c, media.get(c.blob)?.frames), moved: false };
      canvasEl.setPointerCapture(ev.pointerId);
      dragStarted(cancelDrag);
      return;
    }
  }
  if (row && (row.kind === "lane" || !clip.editable)) focusSection(row.trackId, h.tick);
  keepPrev([clip.key], null);
  if (!inner && (ev.shiftKey || ev.metaKey || (!isMac && ev.ctrlKey))) { // Cmd-click on a Mac, Ctrl-click elsewhere (F5)
    st.selection = st.selection.includes(clip.key) ? st.selection.filter((k) => k !== clip.key) : [...st.selection, clip.key];
  } else if (!st.selection.includes(clip.key)) {
    st.selection = [clip.key];
  }
  st.fx = false; // as in Live: a clip shows the Clip View
  st.range = null;
  mark = null;
  sync.setPresence({ sel: st.selection });
  invalidate();
  if (h.part === "select" && !inner) {
    // Below the title bar a clip selects time, as in Live; the title bar moves it.
    drag = { kind: "range", tick0: h.tick, row0: h.row!, x0: x, y0: y, moved: false, free: ev.shiftKey, onClip: true };
    canvasEl.setPointerCapture(ev.pointerId);
    dragStarted(cancelDrag);
    return;
  }
  if (!clip.editable || !canEdit()) return;
  if (h.part === "loop" && !inner) {
    // The loop corner repeats the clip end to end, as Logic's loop pointer. On a repeat it carries on the clip it repeats.
    const all = model.clips(), c = all.find((x) => x.id === clip.clipId);
    const root = c?.lg ? all.find((x) => x.id === c.lg) ?? c : c;
    if (root?.blob) {
      const group = all.filter((x) => x.lg === root.id);
      const min = root.span.s + model.lengthTicks(root);
      drag = { kind: "repeat", root: root.id, min, end: Math.max(min, ...group.map((x) => x.span.s + model.lengthTicks(x))), moved: false };
      canvasEl.setPointerCapture(ev.pointerId);
      dragStarted(cancelDrag);
      return;
    }
  }
  const all = model.clips();
  const orig = new Map<string, Span>();
  for (const k of st.selection) { const c = all.find((x) => x.id === k); if (c) orig.set(c.id, c.span); }
  if (!orig.size) return;
  const mode = inner ? (h.part === "left" ? "stretch-l" : h.part === "right" ? "stretch-r" : "slip")
    : h.part === "left" ? "left" : h.part === "right" ? "right" : "move";
  if (mode === "stretch-l" || mode === "stretch-r") { const sp = orig.get(clip.clipId); orig.clear(); if (sp) orig.set(clip.clipId, sp); } // one clip at a time
  if (inner && !model.clipById(clip.clipId)?.blob) return;
  // Option on an edge where two clips meet: both edges move together (Pro Tools' rolling edit, Leo 2026-10-29).
  let roll: string | undefined;
  const c = all.find((x) => x.id === clip.clipId);
  if ((mode === "left" || mode === "right") && ev.altKey && c) {
    const edge = mode === "left" ? c.span.s : c.span.s + model.lengthTicks(c);
    const n = all.find((x) => x.id !== c.id && x.span.t === c.span.t && (x.lane ?? null) === (c.lane ?? null)
      && Math.abs((mode === "left" ? x.span.s + model.lengthTicks(x) : x.span.s) - edge) <= 1);
    if (n && !n.lock) { roll = n.id; orig.clear(); orig.set(c.id, c.span); orig.set(n.id, n.span); }
  }
  // Locked clips stay put (an Option-copy of them is fine).
  const copy = ev.altKey && mode === "move";
  let locked = 0;
  if (!copy) for (const id of [...orig.keys()]) if (all.find((x) => x.id === id)?.lock) { orig.delete(id); locked++; }
  // A protected track's clips don't move either (Protect Track): the press says so.
  if (!copy) for (const [id, sp] of [...orig]) if (model.shut(sp.t)) orig.delete(id);
  if (!orig.has(clip.clipId) && model.refused) { sayRefused(); return; }
  if (!orig.has(clip.clipId)) { lockedPress = { x0: x, y0: y, n: locked }; return; }
  drag = { kind: "clips", mode, x0: x, y0: y, row0: h.row!, tick0: h.tick, copy, orig, preview: new Map(orig), moved: false, primary: clip.clipId, roll, locked };
  canvasEl.setPointerCapture(ev.pointerId);
  dragStarted(cancelDrag);
});
canvasEl.addEventListener("mousedown", (ev) => { if (ev.button === 1) ev.preventDefault(); }); // no autoscroll

/** Selects the take under `tick` on a lane, whole (Pro Tools: a double-click selects the clip). */
function selectTakeAt(trackId: string, lane: string, tick: number) {
  const c = model.lane(trackId, lane).touching(tick, tick).find((x) => x.lane === lane && tick >= x.span.s && tick < model.clipEnd(x));
  if (!c) return;
  select([]);
  st.laneSel = { track: trackId, lane, s: c.span.s, e: c.span.s + model.lengthTicks(c) };
  invalidate();
}
/**
 * Pro Tools' Copy Selection to Target Playlist (Option+Shift+Up): the
 * selection on a take lane plays on the main track from now on. With no
 * selection on that lane, the whole take is copied.
 */
function copyToMain(trackId?: string, lane?: string) {
  if (!canEdit()) return;
  const sel = st.laneSel && (!lane || (st.laneSel.track === trackId && st.laneSel.lane === lane)) ? st.laneSel : null;
  const tr = sel?.track ?? trackId, ln = sel?.lane ?? lane;
  const t = tr ? model.track(tr) : undefined, l = t?.lanes.find((x) => x.id === ln);
  if (!t || !l) { toast("Select a range on a take first"); return; }
  let s = sel?.s, e = sel?.e;
  if (s === undefined || e === undefined) {
    const mine = model.clips().filter((c) => c.span.t === t.id && c.lane === l.id);
    if (!mine.length) return;
    s = Math.min(...mine.map((c) => c.span.s));
    e = Math.max(...mine.map((c) => c.span.s + model.lengthTicks(c)));
  }
  model.copyToMain(t.id, s, e, l.id);
  toast(`${l.name} copied to ${t.name}`);
  invalidate();
}

function focusSection(trackId: string, tick: number) {
  const sec = model.sections().find((s) => tick >= s.start && tick < s.end);
  if (sec) st.takeFocus = { track: trackId, section: sec.key };
}

let hoverRepeat = false;
let hoverEdge = false, hoverHeight = false, hoverCurve = false, hoverLoop = false, hoverSelect = false;
/** An automation lane's cursor under the pointer (autoEdit.cursorAt): its selection's edge, inside it, or the line. */
let hoverAuto: string | null = null;
let hoverRuler: "zoom" | "play" | null = null;
/** The clip part under the pointer when it can be edited (trim edges, fades, the name bar), for its cursor. */
let hoverPart: string | null = null, hoverPill = false, altHeld = false;
/** The pointer is over an automation lane: Option changes its cursor at once. */
let overLane = false;
// Live's ruler cursors: a magnifier over the bar numbers, a speaker over the play strip.
const svgCursor = (body: string, x: number, y: number, fallback: string) =>
  `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>${body}</svg>`)}") ${x} ${y}, ${fallback}`;
const ZOOM_CURSOR = svgCursor("<g fill='none' stroke-linecap='round'><circle cx='8' cy='8' r='5.5' stroke='black' stroke-width='3.5'/><path d='M12 12l5 5' stroke='black' stroke-width='4'/><circle cx='8' cy='8' r='5.5' stroke='white' stroke-width='1.6'/><path d='M12 12l5 5' stroke='white' stroke-width='2'/></g>", 8, 8, "zoom-in");
const PLAY_CURSOR = svgCursor("<g stroke='black' stroke-width='1.2' stroke-linejoin='round'><path d='M3 8h3l5-4v12l-5-4H3z' fill='white'/><path d='M13.5 6.5a5 5 0 0 1 0 7' fill='none' stroke='white' stroke-width='1.6' stroke-linecap='round'/></g>", 4, 10, "pointer");
// Logic's loop pointer cursor: a circular arrow.
// Pro Tools' Trim cursors: a bracket facing into the clip; a fade's corner.
const TRIM_L = svgCursor("<g fill='none' stroke-linecap='square'><path d='M9 3H5v14h4M10 10h7' stroke='black' stroke-width='3.5'/><path d='M9 3H5v14h4M10 10h7' stroke='white' stroke-width='1.5'/><path d='M14 7l3 3-3 3' stroke='black' stroke-width='3.5'/><path d='M14 7l3 3-3 3' stroke='white' stroke-width='1.5'/></g>", 5, 10, "w-resize");
const TRIM_R = svgCursor("<g fill='none' stroke-linecap='square'><path d='M11 3h4v14h-4M10 10H3' stroke='black' stroke-width='3.5'/><path d='M11 3h4v14h-4M10 10H3' stroke='white' stroke-width='1.5'/><path d='M6 7l-3 3 3 3' stroke='black' stroke-width='3.5'/><path d='M6 7l-3 3 3 3' stroke='white' stroke-width='1.5'/></g>", 15, 10, "e-resize");
const FADE_CURSOR = svgCursor("<g fill='none' stroke-linejoin='round'><path d='M3 16L16 4v12z' stroke='black' stroke-width='3.5'/><path d='M3 16L16 4v12z' stroke='white' stroke-width='1.5'/></g>", 3, 16, "ew-resize");
const LOOP_CURSOR = svgCursor("<g fill='none' stroke-linecap='round'><path d='M14.5 6.5A6 6 0 1 0 15 12' stroke='black' stroke-width='3.5'/><path d='M14.5 6.5A6 6 0 1 0 15 12' stroke='white' stroke-width='1.6'/><path d='M15 2.5v4.5h-4.5' stroke='black' stroke-width='3.5'/><path d='M15 2.5v4.5h-4.5' stroke='white' stroke-width='1.6'/></g>", 10, 10, "e-resize");
/** The track whose bottom edge is under the pointer, as in Live the line between tracks resizes the one above. */
function heightEdge(y: number): Row | null {
  if (y < RULER_H) return null;
  const cy = contentY(view(), y);
  return rows.find((r) => r.kind === "track" && Math.abs(cy - (r.y + r.h)) <= 3) ?? null;
}
/** Which loop edge is under the pointer in the bar strip, if any. */
function loopEdge(x: number): "s" | "e" | null {
  const L = st.loop;
  if (L.e <= L.s) return null;
  const px = (t: number) => (t - st.scrollTick) * st.pxPerTick;
  return Math.abs(x - px(L.s)) <= 7 ? "s" : Math.abs(x - px(L.e)) <= 7 ? "e" : null;
}
function setCursor() {
  const d = drag;
  const clipDrag = d?.kind === "clips" ? (d.mode === "left" ? TRIM_L : d.mode === "right" ? TRIM_R : d.mode === "slip" ? "ew-resize" : d.mode !== "move" ? "col-resize" : d.copy ? "copy" : "grabbing") : null;
  const part = !d && hoverPart ? (hoverPart === "left" ? TRIM_L : hoverPart === "right" ? TRIM_R : hoverPart === "fade-in" || hoverPart === "fade-out" ? FADE_CURSOR
    : hoverPart === "body" ? (altHeld ? "copy" : "grab") : null) : null;
  canvasEl.style.cursor = drag?.kind === "pan" ? "grabbing" : space ? "grab" : collab?.commentMode ? "crosshair" : drag?.kind === "height" || hoverHeight ? "ns-resize"
    : (!d ? hoverAuto : null) ?? clipDrag ?? (d?.kind === "fade" && !d.bend ? FADE_CURSOR : d?.kind === "marker" && d.moved ? "grabbing" : null) ?? (!d && hoverPill ? "pointer" : null) ?? part ?? (hoverEdge ? "ew-resize" : drag?.kind === "repeat" || (!drag && hoverRepeat) ? LOOP_CURSOR : drag?.kind === "loop" && drag.move !== undefined ? "grabbing" : hoverLoop ? "grab" : drag?.kind === "zoom" || (!drag && hoverRuler === "zoom") ? ZOOM_CURSOR : !drag && hoverRuler === "play" ? PLAY_CURSOR : hoverCurve ? "pointer" : drag?.kind === "range" || (!drag && hoverSelect) ? "text" : "default");
}

/** The last pointer move over the canvas: an edge scroll replays it (edgeScroll). */
let lastMove: PointerEvent | null = null;
/** Where the last press was: an edge scroll waits until the pointer has moved from it. */
let pressAt: { x: number; y: number } | null = null;
/** Ardour's snapped cursor: a faint line where a click under the pointer lands on the grid (null: none). */
let snapHover: number | null = null;
canvasEl.addEventListener("pointerdown", (ev) => { pressAt = local(ev); snapHover = null; }, true);
canvasEl.addEventListener("pointermove", (ev) => { lastMove = ev; onMove(ev); });
function onMove(ev: PointerEvent) {
  const { x, y } = local(ev);
  if (lockedPress && (Math.abs(x - lockedPress.x0) > 3 || Math.abs(y - lockedPress.y0) > 3)) { lockedToast(lockedPress.n); lockedPress = null; }
  magnetHit = "";
  if (autoEdit.dragging()) {
    const text = autoEdit.move(canvas.hit(scene, view(), x, y).tick, x, y, ev.shiftKey);
    if (text) info.drag(text);
    return;
  }
  if (tempoEdit.dragging()) {
    const text = tempoEdit.move(canvas.hit(scene, view(), x, y).tick, x, y, ev.shiftKey);
    if (text) info.drag(text);
    return;
  }
  if (planEdit.dragging()) {
    const text = planEdit.move(canvas.hit(scene, view(), x, y).tick, x, y, ev.shiftKey);
    if (text) info.drag(text);
    return;
  }
  if (drag?.kind === "pan") {
    st.scrollTick = Math.max(0, drag.scrollTick - (x - drag.x0) / st.pxPerTick);
    scrollYTo(drag.scrollY - (y - drag.y0));
    if (engine.playing()) pauseFollow();
    return;
  }
  if (drag?.kind === "height") { drag.last = drag.h0 + y - drag.y0; setTrackHeight(drag.id, drag.last, false); return; }
  if (drag?.kind === "zoom") {
    if (!drag.moved && Math.abs(x - drag.x0) < 3 && Math.abs(y - drag.y0) < 3) return;
    if (!drag.moved) noteZoom(true);
    drag.moved = true;
    // The tick under the press stays under the pointer.
    st.pxPerTick = clampZoom(drag.px0 * Math.exp((y - drag.y0) * 0.012));
    st.scrollTick = Math.max(0, drag.tick - x / st.pxPerTick);
    if (engine.playing()) pauseFollow();
    invalidate(false);
    return;
  }
  const h = canvas.hit(scene, view(), x, y, !!drag); // a drag of clips or time goes by the tracks, not the automation on them
  hoverHeight = !drag && !space && !collab?.commentMode && !!heightEdge(y);
  const hc = h.area === "lane" && h.clip && !h.clip.dim ? h.clip.clipId : null;
  if (hc !== hoverClip && !drag) { const was = hoverClip; hoverClip = hc; showHandles([was, hc]); invalidate(false); }
  if (drag?.kind === "fade") { if (drag.bend) dragBend(drag, y, ev.shiftKey); else dragFade(drag, h.tick, ev.shiftKey); return; }
  if (h.area === "lane" && h.row !== null) sync.setPresence({ cursor: [Math.round(h.tick), rows[h.row].over ? rows[h.row].trackId : rows[h.row].key] });
  hoverEdge = (h.area === "lane" && !!h.clip?.editable && (h.part === "left" || h.part === "right" || h.part === "fade-in" || h.part === "fade-out")) || (h.area === "play" && !!loopEdge(x))
    || (h.area === "lane" && !!rangeEdge(x, h.row) && (!h.clip || h.part === "select" || h.part === "body")) || (h.area === "bars" && !!rangeFlag(x, y));
  hoverCurve = h.area === "lane" && (h.part === "curve-in" || h.part === "curve-out");
  hoverRepeat = h.area === "lane" && h.part === "loop";
  hoverSelect = h.area === "lane" && (h.part === "select" || (!h.clip && h.row !== null && rows[h.row]?.kind === "track"));
  hoverAuto = !drag && h.area === "lane" && h.row !== null && rows[h.row]?.kind === "auto" ? autoEdit.cursorAt(h.row, h.tick, x, y, altHeld) : null;
  overLane = h.area === "lane" && h.row !== null && rows[h.row]?.kind === "auto";
  if (!drag && !overLane) autoEdit.unhover();
  hoverLoop = h.area === "play" && st.loop.e > st.loop.s && h.tick > st.loop.s && h.tick < st.loop.e;
  hoverRuler = h.area === "bars" && !rangeFlag(x, y) ? "zoom" : h.area === "play" ? "play" : null;
  hoverPart = h.area === "lane" && h.clip?.editable && !h.clip.dim && canEdit() && !rangeEdge(x, h.row) ? h.part : null;
  hoverPill = h.area === "markers" && canvas.markerAt(scene, view(), x) >= 0;
  pointerText(h.area === "lane" || h.area === "bars" || h.area === "play" || h.area === "markers" ? h.tick : null);
  setCursor();
  // The snapped cursor (Ardour): over the tracks with Snap on, a faint line where a click lands. Shift (no snap) hides it.
  const kind = h.area === "lane" && h.row !== null ? rows[h.row]?.kind : null;
  const grid = st.snap !== "off" && snapTicks() * st.pxPerTick <= size.w;
  const sl = !drag && !space && grid && !ev.shiftKey && !hoverHeight && !collab?.commentMode && (kind === "track" || kind === "lane" || kind === "auto") ? snap(h.tick) : null;
  if (sl !== snapHover) { snapHover = sl; scene.snapLine = sl; invalidate(false); }
  if (!drag) return;
  if (drag.kind === "range") { rangeDrag(drag, x, y, h.tick); return; }
  if (drag.kind === "comp") { laneDrag(drag, h.tick); return; }
  if (drag.kind === "marker") {
    if ((!drag.moved && Math.abs(x - drag.x0) < 3) || !canEdit()) return;
    drag.moved = true;
    const id = drag.id;
    drag.at = snapTo(drag.tick0 + (x - drag.x0) / st.pxPerTick, ev.shiftKey, skipFor(drag, () => [id]));
    markerDraft = { id: drag.id, tick: drag.at };
    sceneLater();
    return;
  }
  if (drag.kind === "repeat") {
    const end = Math.max(drag.min, snap(h.tick, ev.shiftKey));
    if (end !== drag.end || !drag.moved) { drag.end = end; drag.moved = true; sceneLater(); }
    return;
  }
  if (drag.kind === "loop") {
    const t = snapTo(h.tick, false, LOOP_SKIP);
    if (drag.move !== undefined) {
      const L = drag.loop0, s = Math.max(0, snapTo(h.tick - drag.move, false, LOOP_SKIP));
      if (s !== L.s || drag.moved) { drag.moved = true; st.loop = { on: true, s, e: s + (L.e - L.s) }; applyLoop(); }
    } else if (Math.abs(t - drag.tick0) > 0 && (drag.moved || drag.held === undefined || performance.now() - drag.held >= loopHold)) {
      drag.moved = true;
      st.loop = { on: true, s: Math.min(t, drag.tick0), e: Math.max(t, drag.tick0) };
      applyLoop();
    }
    return;
  }
  const d = drag;
  const free = ev.shiftKey; // Shift+drag: no snap (PUX-64)
  const dt = h.tick - d.tick0;
  // A drag starts after 3 px either way (a move to another track can be straight down, F1); a copy
  // after 8 px, so a shaky Option-click doesn't leave a duplicate (Ardour).
  const pull = d.copy ? 8 : 3;
  if (!d.moved && Math.abs(x - d.x0) <= pull && Math.abs(y - d.y0) <= pull) return;
  if (!d.moved && d.locked) lockedToast(d.locked); // the selected clips that are locked stay behind
  d.moved = true;
  const skip = skipFor(d, () => [...d.orig.keys(), ...(d.roll ? [d.roll] : [])]);
  const tracksRows = trackRows();
  // Where each row is among the tracks' rows, once per move (not a search per dragged clip).
  const trackIdx = new Map(tracksRows.map((r, i) => [r, i])), rowIdx = new Map(rows.map((r, i) => [r.key, i]));
  const rowShift = h.area === "lane" && h.row !== null && trackIdx.has(h.row) && rows[d.row0].kind === "track"
    ? trackIdx.get(h.row)! - (trackIdx.get(d.row0) ?? -1) : 0;
  const lead = d.orig.get(d.primary)!;
  // Relative grid (Pro Tools): a clip off the grid moves by whole grid steps and stays as far off it;
  // one on the grid snaps to it. Dragged straight to another track, it keeps its time.
  const g = snapTicks() * st.pxPerTick > size.w ? 0 : snapTicks();
  const onGrid = Math.abs(snap(lead.s) - lead.s) < 1;
  // A hand moving down a few tracks drifts sideways a little: up to 16 px, and less than half the
  // way down, counts as straight down (the scenario tests' PO-05 drifted 9 px).
  const straight = rowShift && Math.abs(x - d.x0) <= Math.min(16, Math.abs(y - d.y0) / 2);
  let delta = straight ? 0
    : onGrid || free || !g || model.video() ? snap(lead.s + dt, free) - lead.s : Math.round(dt / g) * g;
  // Snap targets (Ardour): the clip's start or end within 8 px of another clip's edge, a section, the loop or the playhead.
  const leadClip = model.clipById(d.primary);
  const m = d.mode === "move" && !straight && !free && leadClip ? magnetFor([lead.s + dt, lead.s + dt + model.lengthTicks(leadClip)], skip) : null;
  if (m) { delta = Math.round(dt + m.delta); magnetHit = m.label; }
  for (const [id, o] of d.orig) {
    const c = model.clipById(id);
    if (!c || id === d.roll) continue;
    if (d.mode === "move") {
      const leadS = lead.s + delta;
      let t = o.t;
      // A take goes to the lane, or the track's own row, under the pointer on its own track (Live, Pro Tools).
      if (c.lane && h.area === "lane" && h.row !== null && rows[h.row]?.trackId === o.t && (rows[h.row].kind === "lane" || rows[h.row].kind === "track")) {
        (d.lanes ??= new Map()).set(id, rows[h.row].kind === "lane" ? rows[h.row].laneId ?? c.lane : null);
      }
      if (!c.lane && rowShift) {
        const i = trackIdx.get(rowIdx.get(o.t) ?? -1) ?? -1;
        const target = rows[tracksRows[Math.max(0, Math.min(tracksRows.length - 1, i + rowShift))]];
        // MIDI and audio stay apart: a clip over the other kind of track stays on its own.
        if (target && fitsTrack(c, model.track(target.trackId))) t = target.trackId;
      }
      d.preview.set(id, { ...o, t, s: Math.max(0, o.s + (leadS - lead.s)) });
    } else if (d.mode === "slip") {
      // The audio slides under the clip (Pro Tools' Control+Cmd+drag): edges, fades and place stay; never past the file's ends.
      const a = c.blob ? media.get(c.blob) : undefined;
      const max = a ? Math.max(0, a.frames - o.n) : Infinity;
      d.preview.set(id, { ...o, o: Math.max(0, Math.min(max, o.o - model.ticksToSrc(c, dt))) });
    } else if (d.mode === "stretch-l" || d.mode === "stretch-r") {
      const st1 = stretchTo(c, o, d.mode, dt, free, skip);
      d.preview.set(id, st1.span);
      d.stretch = st1.warp;
    } else if (d.mode === "left") {
      const end = o.s + model.srcToTicks(c, o.n);
      const minS = o.s - model.srcToTicks(c, o.o, 0); // no audio before sample 0 (PUX-65)
      const s = Math.min(end - PPQ / 8, Math.max(minS, snapTo(o.s + dt, free, skip)));
      const cut = model.ticksToSrc(c, s - o.s);
      d.preview.set(id, { ...o, s, o: o.o + cut, n: o.n - cut });
    } else {
      const a = c.blob ? media.get(c.blob) : undefined;
      const end = snapTo(o.s + model.srcToTicks(c, o.n) + dt, free, skip);
      let n = Math.max(model.ticksToSrc(c, PPQ / 8), model.ticksToSrc(c, end - o.s));
      if (a) n = Math.min(n, a.frames - o.o); // not past the end of the source (PUX-65)
      d.preview.set(id, { ...o, n });
    }
  }
  const pn = d.roll ? model.clipById(d.roll) : undefined, po = d.roll ? d.orig.get(d.roll) : undefined, p = d.preview.get(d.primary)!;
  const pc = model.clipById(d.primary);
  if (pn && po && pc) {
    if (d.mode === "left") { // the clip before ends where this one now starts
      const a = pn.blob ? media.get(pn.blob) : undefined;
      const n = Math.max(model.ticksToSrc(pn, PPQ / 8), model.ticksToSrc(pn, p.s - po.s));
      d.preview.set(pn.id, { ...po, n: a ? Math.min(n, a.frames - po.o) : n });
    } else { // the clip after starts where this one now ends
      const end = p.s + model.srcToTicks({ ...pc, span: p }, p.n), oEnd = po.s + model.srcToTicks(pn, po.n);
      const s = Math.min(oEnd - PPQ / 8, Math.max(po.s - model.srcToTicks(pn, po.o, 0), end));
      const cut = model.ticksToSrc(pn, s - po.s);
      d.preview.set(pn.id, { ...po, s, o: po.o + cut, n: po.n - cut });
    }
  }
  sync.setPresence({ drag: { target: d.primary, value: d.preview.get(d.primary)! } });
  scene = buildScene();
  invalidate(false);
}

/**
 * Pro Tools' TCE Trim (Bitwig's Alt+drag on an edge, Leo 2026-10-31): the
 * dragged edge goes to the pointer (snapped unless free), the other stays,
 * and the audio is warped to fit by a new Seg. BPM, its markers scaled with
 * it (Model.setWarp). An unwarped clip turns Warp on in Complex, which keeps
 * the pitch. The Seg. BPM's 20 to 999 limits how far it goes.
 */
function stretchTo(c: Clip, o: Span, mode: "stretch-l" | "stretch-r", dt: number, free: boolean, skip: Set<string>) {
  const L0 = model.srcToTicks(c, o.n), end0 = o.s + L0;
  const want = mode === "stretch-r"
    ? Math.max(PPQ / 8, snapTo(end0 + dt, free, skip) - o.s)
    : Math.max(PPQ / 8, end0 - Math.max(0, snapTo(o.s + dt, free, skip)));
  // Length grows in step with the Seg. BPM (markers scale with it), so one measure at a known tempo tells the tempo for any length.
  const old = c.wb, w0 = isWarped(c) ? c.wb! : (old ?? model.clipBpm(c));
  const scaled = (wb: number) => (old ? c.wm.map((m) => ({ f: m.f, b: (m.b * wb) / old })) : c.wm);
  const warp: Warp = { ...(c.warp ?? WARP_ON), on: true, mode: isWarped(c) ? c.warp!.mode : c.warp?.mode ?? "complex" };
  const base = model.srcToTicks({ ...c, warp, wb: w0, wm: scaled(w0) }, o.n);
  const wb = Math.min(999, Math.max(20, (w0 * want) / base));
  const L = model.srcToTicks({ ...c, warp, wb, wm: scaled(wb) }, o.n);
  const span = mode === "stretch-r" ? o : { ...o, s: Math.max(0, Math.round(end0 - L)) };
  return { span, warp: { wb, wm: scaled(wb), warp, pct: Math.round((L / L0) * 1000) / 10 } };
}

/** A fade handle follows the pointer: the fade ends where it is, snapped unless Shift, never past the other fade. */
function dragFade(d: Extract<NonNullable<typeof drag>, { kind: "fade" }>, tick: number, free: boolean) {
  const c = model.clipById(d.clip);
  if (!c) return;
  const len = c.span.n, s = c.span.s;
  const at = snapTo(tick, free, skipFor(d, () => [c.id]));
  const f: Fades = [...d.fades];
  if (d.which === "in") f[0] = Math.max(0, Math.min(len - f[1], model.ticksToSrc(c, at - s)));
  else f[1] = Math.max(0, Math.min(len - f[0], len - model.ticksToSrc(c, at - s)));
  d.moved = true;
  fadeDraft = { clip: d.clip, fades: f };
  scene = buildScene();
  invalidate(false);
}

/** A fade's diamond: up bends the curve towards a fast start, down a slow one (Shift: finer); near straight snaps straight. */
function dragBend(d: Extract<NonNullable<typeof drag>, { kind: "fade" }>, y: number, fine: boolean) {
  const b = d.bend!;
  if (!d.moved && Math.abs(y - b.y0) < 2) return;
  let v = Math.max(-1, Math.min(1, b.b0 - (y - b.y0) / (fine ? 240 : 60)));
  if (Math.abs(v) < 0.04) v = 0;
  const f: Fades = [...d.fades];
  f[d.which === "in" ? 2 : 3] = v === 0 ? "lin" : Math.round(v * 100) / 100;
  d.moved = true;
  fadeDraft = { clip: d.clip, fades: f };
  scene = buildScene();
  invalidate(false);
}

/** A range on one take lane, between the press and the pointer (Pro Tools' Selector in Playlists view). */
function laneDrag(d: Extract<NonNullable<typeof drag>, { kind: "comp" }>, tick: number) {
  if (!d.moved && Math.abs((tick - d.tick0) * st.pxPerTick) < 4) return;
  d.moved = true;
  const s = Math.max(0, snap(Math.min(d.tick0, tick), d.free)), e = snap(Math.max(d.tick0, tick), d.free);
  st.laneSel = e > s ? { track: d.track, lane: d.lane, s, e } : null;
  sceneLater(); // the scene's range is built from it
}

/** The tracks from one row to another, top to bottom; a take lane counts as its track. */
function tracksBetween(r0: number, r1: number): string[] {
  const out: string[] = [];
  for (let i = Math.min(r0, r1); i <= Math.max(r0, r1); i++) {
    const r = rows[i];
    if (r && (r.kind === "track" || r.kind === "lane") && !out.includes(r.trackId)) out.push(r.trackId);
  }
  return out;
}
/** My clips (not take lanes) that a range touches, in the order they were made (each track's lane asked by time). */
const rangeClips = (r: NonNullable<LocalState["range"]>) =>
  inMade([...new Set(r.tracks)].flatMap((t) => model.lane(t, null).touching(r.s, r.e).filter((c) => c.span.s < r.e && model.clipEnd(c) > r.s)));
/** Clips in the order clips() has them (CD-28: made first, then id), as a walk over every clip gave them. */
const inMade = (list: Clip[]) => list.sort((a, b) => a.ct - b.ct || (a.id < b.id ? -1 : 1));

/** The rows the range covers, first and last (its tracks' rows). */
function rangeRows(): [number, number] {
  const r = st.range, idx = r ? rows.flatMap((x, i) => (x.kind === "track" && r.tracks.includes(x.trackId) ? [i] : [])) : [];
  return idx.length ? [Math.min(...idx), Math.max(...idx)] : [-1, -1];
}
/** Which of the range's flags on the bar numbers is under the pointer (the flag and 3 px round its line). */
function rangeFlag(x: number, y: number): "s" | "e" | null {
  const r = st.range;
  if (!r || y < MARKERS_H || y > MARKERS_H + 10) return null;
  const px = (t: number) => (t - st.scrollTick) * st.pxPerTick;
  const a = px(r.s), b = px(r.e);
  if (x >= a - 3 && x <= a + 8 && !(b - a < 16 && x > (a + b) / 2)) return "s";
  if (x >= b - 8 && x <= b + 3) return "e";
  return null;
}
/** Which edge of the range is under the pointer on one of its rows (4 px either side). */
function rangeEdge(x: number, ri: number | null): "s" | "e" | null {
  const r = st.range, row = ri !== null ? rows[ri] : null;
  if (!r || !row || !r.tracks.includes(row.trackId) || (row.kind !== "track" && row.kind !== "lane")) return null;
  const px = (t: number) => (t - st.scrollTick) * st.pxPerTick;
  return Math.abs(x - px(r.s)) <= 4 ? "s" : Math.abs(x - px(r.e)) <= 4 ? "e" : null;
}
/** Shift+click: the range (or the insert line) grows to the click, keeping its far edge; dragging on moves the edge. */
function extendRange(tick: number, x: number, y: number): boolean {
  const r = st.range;
  const [a, b] = r ? rangeRows() : (() => { const i = rows.findIndex((x) => x.key === mark?.row); return [i, i] as [number, number]; })();
  if (a < 0) return false;
  const t = snap(tick);
  const anchor = r ? (Math.abs(t - r.s) > Math.abs(t - r.e) ? r.s : r.e) : mark!.tick;
  const d = { kind: "range" as const, tick0: anchor, row0: a, x0: x, y0: y, moved: true, free: false, onClip: false, keep: [a, b] as [number, number] };
  drag = d;
  rangeDrag(d, x, y, tick);
  return true;
}
/** Pro Tools' Selector: a range of time on the tracks between the press and the pointer; the clips it touches are selected too. */
function rangeDrag(d: Extract<NonNullable<typeof drag>, { kind: "range" }>, x: number, y: number, tick: number) {
  if (!d.moved && Math.abs(x - d.x0) < 4 && Math.abs(y - d.y0) < 4) return;
  d.moved = true;
  const cy = contentY(view(), y);
  let ri = rows.findIndex((r) => cy >= r.y && cy < r.y + r.h);
  if (ri < 0) ri = cy < 0 ? 0 : rows.length - 1;
  const tracks = d.flag && d.keep ? tracksBetween(d.keep[0], d.keep[1])
    : d.keep ? tracksBetween(Math.min(d.keep[0], ri), Math.max(d.keep[1], ri)) : tracksBetween(d.row0 < 0 ? ri : d.row0, ri);
  const s = Math.max(0, snapTo(Math.min(d.tick0, tick), d.free)), e = snapTo(Math.max(d.tick0, tick), d.free);
  st.range = e > s && tracks.length ? { s, e, tracks } : null;
  // What the other panels show (the selected clips and tracks) changes only now and then while
  // the range follows the pointer: the timeline and the info bar follow every move.
  const before = [st.trackSel, st.selectedTrack, st.selection, st.fxSel.length, mark, st.laneSel] as const;
  // A range over several tracks selects them too (Pro Tools' linked track and edit selection).
  const trackSel = st.range && tracks.length > 1 ? tracks : [];
  if (!sameList(trackSel, st.trackSel)) st.trackSel = trackSel;
  if (st.range && !tracks.includes(st.selectedTrack ?? "")) st.selectedTrack = tracks[0];
  mark = null;
  st.laneSel = null;
  const sel = st.range ? rangeClips(st.range).map((c) => c.id) : [];
  if (!sameList(sel, st.selection)) { st.selection = sel; sync.setPresence({ sel }); }
  if (st.selection.length) st.fxSel = [];
  const now = [st.trackSel, st.selectedTrack, st.selection, st.fxSel.length, mark, st.laneSel] as const;
  viewChanged({ panels: before.some((x, i) => x !== now[i]) });
}
const sameList = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Esc while dragging: everything as it was before the drag (F3). */
function cancelDrag() {
  const d = drag;
  drag = null;
  if (!d) return;
  if (d.kind === "pan") { st.scrollTick = d.scrollTick; scrollYTo(d.scrollY); }
  else if (d.kind === "zoom") { st.pxPerTick = d.px0; st.scrollTick = d.scroll0; invalidate(false); }
  else if (d.kind === "loop") { st.loop = d.loop0; applyLoop(); }
  else if (d.kind === "range") select([]);
  else if (d.kind === "comp") { st.laneSel = null; sceneLater(); }
  else if (d.kind === "height") setTrackHeight(d.id, d.h0, true);
  else if (d.kind === "fade") { fadeDraft = null; scene = buildScene(); }
  else if (d.kind === "repeat") scene = buildScene();
  else if (d.kind === "marker") { markerDraft = null; scene = buildScene(); }
  else { sync.setPresence({ drag: null }); scene = buildScene(); }
  setCursor();
  invalidate();
}

canvasEl.addEventListener("pointerup", () => {
  if (autoEdit.dragging()) { autoEdit.up(); dragEnded(); info.drag(""); return; }
  if (tempoEdit.dragging()) { tempoEdit.up(); dragEnded(); info.drag(""); return; }
  if (planEdit.dragging()) { planEdit.up(); dragEnded(); info.drag(""); return; }
  const d = drag;
  drag = null;
  dragEnded();
  if (!d) return;
  if (d.kind === "pan") { setCursor(); return; }
  if (d.kind === "height") { setTrackHeight(d.id, d.last, true); setCursor(); return; }
  if (d.kind === "fade") {
    const f = fadeDraft?.fades;
    if (d.moved && f) model.setClip(d.clip, { fades: f }); // one undo step
    fadeDraft = null;
    scene = buildScene();
    invalidate();
    return;
  }
  if (d.kind === "range") {
    // A click on the tracks leaves the playhead where it is (Leo 2026-10-28): only the bar numbers, the
    // play strip and the picture's filmstrip move it. It leaves Live's insert line there instead.
    const r = rows[d.row0];
    if (!d.moved && r && (r.kind === "track" || r.kind === "lane")) { mark = { tick: Math.max(0, snap(d.tick0, d.free)), row: r.key }; invalidate(false); }
    if (d.moved) viewChanged({ panels: true }); // the panels see where it ended
    return;
  }
  if (d.kind === "zoom") {
    if (!d.moved) locate(snap(d.tick));
    return;
  }
  if (d.kind === "marker") {
    markerDraft = null;
    if (!d.moved) locate(d.tick0); // a click on a section goes there (Pro Tools' memory locations)
    else if (d.at !== d.tick0) model.setMarker(d.id, { tick: d.at });
    scene = buildScene();
    invalidate();
    return;
  }
  if (d.kind === "loop") {
    if (!d.moved) { locate(d.at); if (!engine.playing()) play(); } // the play strip plays from there (Live)
    else ui.bump(); // the toolbar's loop fields
    return;
  }
  if (d.kind === "comp") {
    if (!d.moved) { st.laneSel = null; sceneLater(); } // a click on a take clears its selection
    return;
  }
  if (d.kind === "repeat") {
    if (d.moved) select([d.root, ...model.loopClip(d.root, d.end)]); // one undo step
    scene = buildScene();
    invalidate();
    return;
  }
  sync.setPresence({ drag: null });
  if (d.moved) {
    const moves = [...d.preview.entries()].map(([id, span]) => ({ id, span, ...(d.lanes?.has(id) ? { lane: d.lanes.get(id) } : {}) }));
    const takes = moves.filter((m) => model.clipById(m.id)?.lane);
    const name = takes.length && takes.length === moves.length ? (takes.length === 1 ? "Take" : "Takes") : moves.length === 1 ? "Clip" : "Clips";
    // One step: the comp kept as it sounds (takeEdits), then the edit.
    undo.step(d.mode === "move" ? `${d.copy ? "Copy" : "Move"} ${name}` : d.mode === "slip" ? `Slip ${name}` : d.stretch ? `Stretch ${name}` : `Trim ${name}`, () => {
      takeEdits(takes, d.mode === "move" && d.copy);
      if (d.mode === "move") {
        const placed = placeFollowing(moves, d.copy); // one undo step (CD-39)
        st.selection = placed;
        sync.setPresence({ sel: placed });
      } else if (d.mode === "slip") {
        for (const m of moves) model.setSpan(m.id, m.span, false);
        doc.commit();
      } else if (d.stretch) {
        const sw = d.stretch, m = moves.find((x) => x.id === d.primary);
        if (m) { model.setWarp(m.id, sw.warp, sw.wb); model.setSpan(m.id, m.span, false); doc.commit(); }
      } else {
        for (const m of moves) model.setSpan(m.id, m.span, false);
        doc.commit();
      }
    });
  }
  invalidate();
});
canvasEl.addEventListener("pointerleave", () => sync.setPresence({ cursor: null }));

// The info bar's words for the timeline (Live's Info View): the drag in progress, else what is under the pointer.
const shiftFree = " · Shift: no snap";
/** Slip inside a clip, stretch on its edge: Pro Tools' Control+Cmd (Control+Win elsewhere, which a page can't see). */
const SLIP_KEYS = isMac ? "Control+Cmd" : "Ctrl+Shift";
/** The snap target the drag went to, for the info bar (Ardour's snap targets). */
const atHit = () => (magnetHit ? ` · at the ${magnetHit}` : "");
function dragText(): string {
  const d = drag;
  if (!d) return "";
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  switch (d.kind) {
    case "clips": {
      const p = d.preview.get(d.primary);
      if (!p || !d.moved) return "";
      const at = magnetHit ? ` at the ${magnetHit}` : "";
      if (d.mode === "move") return `${d.copy ? "Copy" : "Move"} to ${fmtPos(p.s)}${at}${shiftFree}${d.copy ? "" : ` · ${ALT}: copy`}`;
      const pc = model.clipById(d.primary);
      if (d.mode === "slip") {
        const o = d.orig.get(d.primary), ms = o ? ((o.o - p.o) / model.rate()) * 1000 : 0;
        const a = pc?.blob ? media.get(pc.blob) : undefined, stop = p.o === 0 ? "the file starts here" : a && p.o + p.n >= a.frames ? "the file ends here" : "";
        return `Audio ${ms >= 0 ? "later" : "earlier"} by ${Math.abs(ms).toFixed(1)} ms inside the clip: its edges and fades stay${stop ? ` · ${stop}, so it can't go further` : ""}`;
      }
      if (d.stretch) {
        const len = fmtBars(model.srcToTicks({ ...pc!, span: p, warp: d.stretch.warp, wb: d.stretch.wb, wm: d.stretch.wm }, p.n), tpb, beat, true);
        const cap = d.stretch.wb >= 999 || d.stretch.wb <= 20 ? " · as far as it goes" : "";
        return `Stretch to ${d.stretch.pct}%, ${len} long (Seg. BPM ${Math.round(d.stretch.wb * 100) / 100})${cap}${shiftFree}`;
      }
      if (d.mode !== "left" && d.mode !== "right") return "";
      const edge = pc ? fileEdge(pc, p, d.mode) : "";
      if (edge) return `${d.mode === "left" ? "Clip starts" : "Clip ends"} at ${fmtPos(d.mode === "left" ? p.s : p.s + model.srcToTicks({ ...pc!, span: p }, p.n))}: ${edge}, so it can't go further out${shiftFree}`;
      const roll = d.roll ? " · rolling the edit: the clip next to it follows" : ` · ${ALT}: roll the edit with the clip next to it`;
      return d.mode === "left" ? `Clip starts at ${fmtPos(p.s)}${shiftFree}${roll}` : `Clip ends at ${fmtPos(p.s + (pc ? model.srcToTicks({ ...pc, span: p }, p.n) : model.framesToTicks(p.n)))}${shiftFree}${roll}`;
    }
    case "fade": {
      const f = fadeDraft?.clip === d.clip ? fadeDraft.fades : d.fades, which = d.which === "in" ? "Fade in" : "Fade out";
      if (d.bend) {
        const b = bendOf(f[d.which === "in" ? 2 : 3]);
        return `${which} curve: ${b === 0 ? "straight" : `${b > 0 ? "fast" : "slow"} start (${b > 0 ? "+" : ""}${b.toFixed(2)})`} · Shift: finer · double-click: straight`;
      }
      const fc = model.clipById(d.clip);
      return `${which}: ${(f[d.which === "in" ? 0 : 1] / model.rate() / (fc ? model.warpSpeed(fc) : 1)).toFixed(2)} s${atHit()}${shiftFree}`;
    }
    case "loop": return st.loop.e > st.loop.s ? `Loop from ${fmtPos(st.loop.s)}, ${fmtBars(st.loop.e - st.loop.s, tpb, beat, true)} long${atHit()}` : "";
    case "repeat": {
      const c = model.clipById(d.root), n = c ? model.repeatSpans(c, d.end).length : 0;
      return `Loop “${c?.name ?? "clip"}” to ${fmtPos(d.end)}: ${n === 0 ? "no repeats" : n === 1 ? "1 repeat" : `${n} repeats`}${shiftFree}`;
    }
    case "zoom": return "Zoom: drag up or down · scroll: drag sideways";
    case "marker": { const m = model.markers().find((x) => x.id === d.id); return d.moved ? `Section “${m?.name ?? ""}” to ${fmtPos(d.at)}${atHit()}${shiftFree}` : ""; }
    case "height": return `Track height: ${Math.round(d.last)} px · ${ALT}: every track · ${ALT}+Shift: the selected tracks`;
    case "range": return st.range ? `${fmtPos(st.range.s)} to ${fmtPos(st.range.e)} on ${st.range.tracks.length === 1 ? "1 track" : `${st.range.tracks.length} tracks`}${atHit()}${shiftFree}` : "";
    default: return "";
  }
}
/** A clip's fade in words: its length and shape. */
function fadeWords(id: string, which: "in" | "out"): string {
  const c = model.clipById(id);
  if (!c?.blob) return which === "in" ? "Fade in" : "Fade out";
  const f = fadesOf(c, media.get(c.blob)?.frames), ms = Math.round((f[which === "in" ? 0 : 1] / model.rate() / model.warpSpeed(c)) * 1000);
  const shape = f[which === "in" ? 2 : 3], b = bendOf(shape);
  const kind = shape === "eqp" ? "equal power" : b === 0 ? "straight" : b > 0 ? "fast start" : "slow start";
  return `Fade ${which} ${ms >= 1000 ? `${(ms / 1000).toFixed(2)} s` : `${ms} ms`}, ${kind}`;
}
function hoverText(h: Hit, x: number, y: number): string {
  const edit = canEdit();
  if (heightEdge(y)) return `Track edge: drag to resize · double-click: standard height · ${ALT}: every track · ${ALT}+Shift: the selected tracks`;
  if (h.area === "markers") {
    const i = canvas.markerAt(scene, view(), x), m = model.markers()[i];
    if (!m) return edit ? "Section strip: double-click to add a section here" : "Sections";
    const lock = m.time ? " · locked to its time: a tempo change doesn't move it" : "";
    return `Section ${i + 1} “${m.name}” at ${fmtPos(m.tick)}: click to go there${edit ? ` · drag to move it · double-click to rename · ${ALT}-click to delete · ${RIGHT_CLICK}: color and Lock to Time` : ""}${lock}`;
  }
  if (h.area === "bars" && rangeFlag(x, y)) return `Selection ${rangeFlag(x, y) === "s" ? "start" : "end"} at ${fmtPos(rangeFlag(x, y) === "s" ? st.range!.s : st.range!.e)}: drag to move it · Shift: off the grid`;
  if (h.area === "bars") return `Bar numbers at ${fmtPos(snap(h.tick))}: drag up or down to zoom, sideways to scroll · click: move the playhead · double-click: fit the project`;
  if (h.area === "play") {
    if (loopEdge(x)) return "Loop edge: drag to change the loop";
    if (st.loop.e > st.loop.s && h.tick > st.loop.s && h.tick < st.loop.e) return `Loop ${fmtPos(st.loop.s)}, ${fmtBars(st.loop.e - st.loop.s, model.ticksPerBar(), (PPQ * 4) / model.sig()[1], true)} long: drag to move it · double-click: loop ${st.loop.on ? "off" : "on"}`;
    return `Play strip at ${fmtPos(snap(h.tick))}: click to play from here · drag to draw a loop`;
  }
  if (h.area !== "lane") return "";
  const row = h.row !== null ? rows[h.row] : null;
  const qh = quantHover(row, h.tick);
  if (qh) return qh;
  if (row?.kind === "auto") return autoEdit.hoverText(h.row!, h.tick, x, y);
  if (row?.kind === "tempo") return tempoEdit.hoverText(h.row!, h.tick, x, y);
  if (row?.kind === "plan") return planEdit.hoverText(h.row!, h.tick, x, y);
  if (row?.kind === "picture") return model.video() ? `Picture ${pic.tc(picEdit.secOf(h.tick))}: click to see this frame · right-click for the picture track's menu` : "";
  const c = h.clip;
  if (!c) return row?.kind === "lane" ? "Take lane: double-click to use this take here" : row && edit ? "Drag to select time on these tracks · drop or paste audio files here · right-click for more" : "";
  const take = !!(row?.kind === "lane" && c.editable && edit);
  if (c.dim && (!take || h.part === "select")) return `Take “${c.name}”: drag to select time, then Copy to Main · double-click: the whole take${take ? " · the name bar moves it" : ""}`;
  // Quick-copy marker pick 1 (Leo 2026-11-10): the name bar's "Quick copy" in words.
  const where = `“${c.name}” ${fmtPos(c.s)} to ${fmtPos(c.e)}${c.quick ? " · plays a quick copy (smaller, a little lower quality) until the original is here" : ""}`;
  if (!c.editable || !edit) return where;
  switch (h.part) {
    case "left": case "right": {
      // At the file's start or end a trim only goes inward (Ardour's one-way trim cursor), in words.
      const mc = model.clipById(c.clipId), edge = mc ? fileEdge(mc, mc.span, h.part) : "";
      return `${where} · drag to trim the ${h.part === "left" ? "start" : "end"}${edge ? ` (${edge}: it can only get shorter)` : ""} · ${ALT}-drag: roll the edit · ${SLIP_KEYS}-drag: stretch`;
    }
    case "fade-in": case "fade-out": return `${fadeWords(c.clipId, h.part === "fade-in" ? "in" : "out")}: drag to change its length`;
    case "curve-in": case "curve-out": return "Fade curve: drag up or down to bend it · double-click: straight";
    case "loop": return `${where} · loop corner: drag right to repeat the clip, back to remove repeats`;
    case "select": return `${where} · drag to select time · the name bar moves the clip · ${SLIP_KEYS}-drag: slide the audio inside`;
    default: return take
      ? `Take ${where} · name bar: drag to move, onto another take lane or the track · ${ALT}-drag to copy · the comp keeps sounding the same`
      : `${where} · name bar: drag to move · ${ALT}-drag to copy · below it: select time · ${SLIP_KEYS}-drag: slide the audio inside · ${RIGHT_CLICK} for more`;
  }
}
canvasEl.addEventListener("pointermove", (ev) => {
  if (autoEdit.dragging() || tempoEdit.dragging() || planEdit.dragging()) return;
  info.drag(dragText());
  if (drag) return;
  const { x, y } = local(ev);
  info.canvas(hoverText(canvas.hit(scene, view(), x, y), x, y));
});
canvasEl.addEventListener("pointerleave", () => {
  info.canvas(""); pointerText(null);
  if (snapHover !== null && !drag) { snapHover = null; scene.snapLine = null; invalidate(false); }
  overLane = false;
  if (!drag && !autoEdit.dragging()) autoEdit.unhover();
});
// Option held: the name bar's cursor says a drag copies.
for (const t of ["keydown", "keyup"] as const) addEventListener(t, (ev) => {
  if (ev.altKey === altHeld) return;
  altHeld = ev.altKey;
  // Over a lane, Option turns the pointer into the pencil's crosshair at once.
  if (lastMove && !drag && !autoEdit.dragging() && overLane) onMove(lastMove); else setCursor();
});
/** The info bar's Pointer readout: where the pointer is on the timeline (Pro Tools' Cursor display), snapped as a click would be. */
let pointerShown = "";
function pointerText(tick: number | null) {
  const t = tick === null ? "" : `Pointer ${fmtPos(snap(tick))}`;
  if (t === pointerShown) return;
  pointerShown = t;
  const el = document.getElementById("info-pointer");
  if (el) el.textContent = t;
}
addEventListener("pointerup", () => queueMicrotask(() => info.drag(dragText())));
addEventListener("keyup", () => info.drag(dragText()));

canvasEl.addEventListener("dblclick", (ev) => {
  const { x, y } = local(ev);
  const edge = heightEdge(y);
  if (edge) { setTrackHeight(ev.altKey ? null : edge.trackId, TRACK_H, true); return; }
  const h = canvas.hit(scene, view(), x, y);
  if (h.area === "bars") { fitSong(); return; } // the bar numbers: the whole song
  // Double-click the loop brace: loop on or off, as in Live (the loop is this browser's own, so viewers too).
  if (h.area === "play" && st.loop.e > st.loop.s && h.tick >= st.loop.s && h.tick <= st.loop.e) { toggleLoop(); return; }
  if (h.area === "lane" && h.row !== null && rows[h.row]?.kind === "auto") { autoEdit.dblclick(h.row, x, y); return; }
  if (h.area === "lane" && h.row !== null && rows[h.row]?.kind === "tempo") { tempoEdit.dblclick(h.row, h.tick, x, y); return; }
  if (h.area === "lane" && h.row !== null && rows[h.row]?.kind === "plan") { planEdit.dblclick(h.row, h.tick, x, y, ev.shiftKey); return; }
  // A clip (not a take): its Clip View, even with Track View showing or the Detail View hidden.
  if (h.area === "lane" && h.clip && (h.part === "body" || h.part === "select") && !(h.row !== null && rows[h.row]?.kind === "lane")) {
    st.fx = false; st.process = false; st.detailHidden = false;
    invalidate();
    return;
  }
  if (!canEdit()) return;
  // A fade's diamond: straight again.
  if (h.area === "lane" && h.clip && (h.part === "curve-in" || h.part === "curve-out")) {
    const c = model.clipById(h.clip!.clipId);
    if (c?.blob) {
      const f: Fades = [...fadesOf(c, media.get(c.blob)?.frames)];
      f[h.part === "curve-in" ? 2 : 3] = "lin";
      model.setClip(c.id, { fades: f });
    }
    return;
  }
  // A take lane: select the take under the pointer, whole, ready for Copy Selection to Main.
  const row = h.area === "lane" && h.row !== null ? rows[h.row] : null;
  if (row?.kind === "lane" && row.laneId) { selectTakeAt(row.trackId, row.laneId, h.tick); return; }
  // An empty spot of a MIDI track: a one-bar MIDI clip on that bar (Live).
  if (h.area === "lane" && !h.clip && row?.kind === "track" && model.track(row.trackId)?.midi) { insertMidiClip({ track: row.trackId, tick: Math.max(0, model.tempoMap().tickOfBar(Math.floor(model.tempoMap().barAt(h.tick) + 1e-9))) }); return; }
  if (h.area !== "markers") return;
  const near = model.markers()[canvas.markerAt(scene, view(), x)];
  if (near) renameSection(near.id);
  else addSection(snap(h.tick));
});

canvasEl.addEventListener("contextmenu", (ev) => {
  ev.preventDefault();
  if (drag || (isMac && ev.ctrlKey && ev.metaKey)) return; // Control+Cmd+drag slips or stretches, it isn't a right-click
  const { x, y } = local(ev);
  const h = canvas.hit(scene, view(), x, y);
  if (REVIEW) { openMenu(ev.clientX, ev.clientY, reviewMenu(h.tick)); return; }
  openMenu(ev.clientX, ev.clientY, canvasMenu(h, x, y));
});
/** A reviewer's page: comment or play here, nothing of the project's (the mouse and Shift+F10 open the same menu). */
function reviewMenu(tick: number): MenuEntry[] {
  return [
    { id: "comment-here", label: "Add Comment Here", keys: "C", run: () => collab?.commentAt(Math.max(0, tick)) },
    { id: "review-play-here", label: "Play from Here", run: () => { locate(Math.max(0, tick)); if (!engine.playing()) play(); } },
  ];
}

canvasEl.addEventListener("wheel", (ev) => {
  ev.preventDefault();
  if (ev.altKey && ev.shiftKey) { // Option+Shift+wheel: the waveforms taller or shorter (Pro Tools)
    const d = (ev.deltaY || ev.deltaX) * (ev.deltaMode === 1 ? 33 : 1);
    waveZoomBy(Math.exp(-Math.max(-25, Math.min(25, d)) * 0.006));
    return;
  }
  if (ev.ctrlKey || ev.metaKey || ev.altKey) { // pinch, Cmd+wheel (PUX-75) or Option+wheel (Logic): zoom at the pointer
    const { x } = local(ev);
    // A mouse notch (about 100 px) zooms 1.28x; a pinch's small steps stay smooth.
    const d = (ev.deltaY || ev.deltaX) * (ev.deltaMode === 1 ? 33 : 1);
    zoomAt(x, Math.exp(-Math.max(-25, Math.min(25, d)) * 0.01));
    return;
  }
  const dx = ev.shiftKey ? ev.deltaY : ev.deltaX;
  const dy = ev.shiftKey ? 0 : ev.deltaY;
  st.scrollTick = Math.max(0, st.scrollTick + dx / st.pxPerTick);
  if (dx && engine.playing()) pauseFollow();
  scrollYBy(dy);
}, { passive: false });
// A control under the pointer that took the wheel (a pan knob, a value box) keeps it: the list doesn't scroll too.
$("#header-viewport").addEventListener("wheel", (ev) => { if (ev.defaultPrevented) return; ev.preventDefault(); scrollYBy(ev.deltaY); }, { passive: false });
// The clip launcher's cells scroll with the tracks; sideways the wheel moves its columns.
$("#arrangement").addEventListener("wheel", (ev) => {
  if (ev.defaultPrevented || !(ev.target as HTMLElement).closest?.("#launcher-viewport") || Math.abs(ev.deltaX) > Math.abs(ev.deltaY) || ev.shiftKey) return;
  ev.preventDefault(); scrollYBy(ev.deltaY);
}, { passive: false });

function scrollYBy(dy: number) { scrollYTo(st.scrollY + dy); }
function scrollYTo(v: number) {
  const last = rows.at(-1);
  const content = (last ? last.y + last.h : 0) + 80;
  st.scrollY = Math.max(0, Math.min(Math.max(0, content - (size.h - RULER_H)), v));
  invalidate(false);
}
function zoomAt(x: number, factor: number) {
  noteZoom();
  const tick = st.scrollTick + x / st.pxPerTick;
  st.pxPerTick = clampZoom(st.pxPerTick * factor);
  st.scrollTick = Math.max(0, tick - x / st.pxPerTick);
  invalidate(false);
}
/**
 * Where the zoom keys zoom: at the pointer when it's over the timeline, as the
 * wheel does (Leo 2026-10-29: after a delete the view jumped away from it),
 * else at the playhead when it shows, else the middle.
 */
function keyZoomX(): number {
  if (overTimeline && pointerX !== null) return pointerX;
  const px = (playheadTick() - st.scrollTick) * st.pxPerTick;
  return px >= 0 && px <= size.w ? px : size.w / 2;
}
function clampZoom(pxPerTick: number) {
  const bar = model.ticksPerBar();
  // In as far as 16 px a sample, as Ableton (the waveform then draws the samples).
  const deepest = Math.max(4000 / bar, (16 * model.rate() * 60) / (model.bpm() * PPQ));
  return Math.min(deepest, Math.max(4 / bar, pxPerTick));
}

// ---------- Panel actions (headers, bottom panel, mixer) ----------

// Several tracks selected (Cmd- or Shift-click on headers, Logic): Track View
// shows st.selectedTrack, and a change on any selected track's Audio To,
// mute, solo, volume or pan applies to all of them, as one undo step.
let trackAnchor: string | null = null; // where Shift-click selects from
const trackOrder = () => [...model.tracks(), ...model.returns()].map((t) => t.id);
/** The selected tracks in track order: the one Track View shows, and the others with it. */
function selectedTracks(): string[] {
  const id = st.selectedTrack;
  if (!id) return [];
  return id !== "master" && st.trackSel.length > 1 && st.trackSel.includes(id) ? st.trackSel : [id];
}
/**
 * The tracks a change on `id` goes to: every selected track when `id` is one
 * of them; `linked` (volume, mute, solo) adds the other tracks in their mix
 * groups that are on (Pro Tools).
 */
function editTargets(id: string, linked = false): string[] {
  const sel = selectedTracks();
  const base = sel.length > 1 && sel.includes(id) ? sel : [id];
  if (!linked) return base;
  const out = new Set(base);
  for (const x of base) {
    const g = model.mixGroup(model.track(x)?.mix);
    if (g?.on) for (const m of model.mixMembers(g.id)) out.add(m);
  }
  return [...out];
}
/** A track's mix group's tracks, while the group is on (else just the track). */
function linkedTo(id: string): string[] {
  const g = model.mixGroup(model.track(id)?.mix);
  return g?.on ? model.mixMembers(g.id) : [id];
}
/** A click on a track header: alone, Cmd to add or take out one, Shift for every track from the last click. */
function selectTrack(id: string, how?: "toggle" | "extend") {
  const order = trackOrder();
  // A track in a mix group that's on selects with its group (Pro Tools).
  const link = id === "master" ? [id] : linkedTo(id);
  if (id === "master" || !how || !order.includes(id)) { st.trackSel = link.length > 1 ? order.filter((x) => link.includes(x)) : []; trackAnchor = id; }
  else if (how === "toggle") {
    const cur = selectedTracks().filter((x) => x !== "master");
    const next = cur.includes(id) ? cur.filter((x) => !link.includes(x)) : [...cur, ...link];
    st.trackSel = order.filter((x) => next.includes(x));
    if (!next.includes(id)) id = next.at(-1) ?? id; // Track View shows another selected one
    trackAnchor = id;
  } else {
    const a = order.indexOf(trackAnchor ?? st.selectedTrack ?? id), b = order.indexOf(id);
    st.trackSel = a < 0 ? [id] : order.slice(Math.min(a, b), Math.max(a, b) + 1);
  }
  st.selectedTrack = id;
  st.fx = true;
  st.trackClick = st.selection; // the Clip View follows this track until other clips are selected
  invalidate();
}
function forTracks(id: string, fn: (x: string) => void, linked = false) {
  const ids = editTargets(id, linked);
  if (ids.length < 2) { fn(id); return; }
  undo.step(null, () => ids.forEach(fn));
}
/**
 * Volume or pan moved on a selected track: the others move by as much
 * (relative, as Logic and Pro Tools groups), held inside [lo, hi]; a fader
 * at -inf stays there.
 */
function relative(id: string, v: number, commit: boolean, value: (x: string) => number, lo: number, hi: number,
  set: (x: string, v: number, commit: boolean) => void, linked = false) {
  const ids = editTargets(id, linked);
  if (ids.length < 2) { set(id, v, commit); return; }
  const d = v - value(id); // the stored values: they change only when the move commits
  const to = new Map(ids.map((x) => [x, x === id ? v : lo === -60 && value(x) <= -60 ? value(x) : Math.min(hi, Math.max(lo, value(x) + d))]));
  const all = () => { for (const x of ids) set(x, to.get(x)!, commit); };
  if (commit) undo.step(null, all); else all();
}

function toggleSolo(id: string) { st.solo.has(id) ? st.solo.delete(id) : st.solo.add(id); invalidate(); }
/** Solo Safe (Pro Tools' Cmd-click on S): soloing other tracks never mutes it; shared with everyone in the project. */
function toggleSoloSafe(id: string) {
  if (!canEdit()) return;
  const ids = selectedTracks().includes(id) ? selectedTracks() : [id], on = !model.track(id)?.safe;
  undo.step("Solo Safe", () => model.setSoloSafe(ids, on));
  const name = ids.length === 1 ? model.track(id)?.name ?? "The track" : tracksText(ids.length);
  toast(on ? `${name} ${ids.length === 1 ? "is" : "are"} solo safe: soloing other tracks never mutes ${ids.length === 1 ? "it" : "them"}.` : `${name} ${ids.length === 1 ? "is" : "are"} no longer solo safe.`);
}
/** Pro Tools' Make Inactive / Make Active on the track (or the selected tracks with it): shared, one undo step. */
// Protect Track (Logic's, Leo 2026-10-29): locked for everyone until someone who can edit unprotects it.
let myName = "";
void displayName().then((n) => { myName = n; }).catch(() => {});
function protectTracks(id: string) {
  if (!canEdit()) return;
  const ids = id === "tempo" ? ["tempo"] : (selectedTracks().includes(id) ? selectedTracks() : [id]).filter((x) => model.track(x));
  const was = model.protectedBy(id), on = !was;
  undo.step(on ? "Protect Track" : "Unprotect Track", () => model.setProtected(ids, on, myName || sync.user));
  const name = id === "tempo" ? "The tempo track" : ids.length === 1 ? model.track(id)?.name ?? "The track" : tracksText(ids.length);
  const one = ids.length === 1;
  toast(on ? `${name} ${one ? "is" : "are"} protected: nobody can change ${one ? "it" : "them"} until someone unprotects ${one ? "it" : "them"}.`
    : `${name} ${one ? "is" : "are"} unprotected${was && was.by !== sync.user ? ` (${was.name} protected ${one ? "it" : "them"})` : ""}.`);
  invalidate();
  ui.bump();
}
function protectItem(ids: string[]): MenuEntry {
  const id = ids[0];
  return { id: "protect-track", label: "Protect Track", checked: !!model.protectedBy(id), edit: true, run: () => protectTracks(id) };
}
/** An edit a protected track turned away (Model.refused) says so; the same words once a second at most (a fader drag). */
let refused = { text: "", at: 0 };
/** Model.refused's words, and clears it (null when nothing was turned away). */
function refusedText(): string | null {
  const r = model.refused;
  if (!r) return null;
  model.refused = null;
  trace.event("refused", { track: r.id });
  return `${r.track} is protected by ${r.by}: no edits on it until it's unprotected.`;
}
function sayRefused() {
  const text = refusedText();
  if (!text) return;
  if (text === refused.text && Date.now() - refused.at < 1000) return;
  refused = { text, at: Date.now() };
  toast(text);
}
function toggleInactive(id: string) {
  if (!canEdit()) return;
  const ids = (selectedTracks().includes(id) ? selectedTracks() : [id]).filter((x) => model.track(x)?.kind === "audio" || model.track(x)?.kind === "return");
  const off = !model.track(id)?.off;
  undo.step(off ? "Make Inactive" : "Make Active", () => model.setInactive(ids, off));
  const name = ids.length === 1 ? model.track(id)?.name ?? "The track" : tracksText(ids.length);
  toast(off ? `${name} ${ids.length === 1 ? "is" : "are"} inactive: no playback and no plug-ins running, for everyone. Make Active brings ${ids.length === 1 ? "it" : "them"} back.`
    : `${name} ${ids.length === 1 ? "is" : "are"} active again.`);
}
function toggleAudition(key: string) {
  const [track, lane] = key.split("/");
  st.audition = st.audition?.track === track && st.audition.lane === lane ? null : { track, lane };
  invalidate();
  if (st.audition && !engine.playing()) play();
}
function toggleMute(id: string) {
  const tr = model.track(id);
  if (tr && canEdit()) model.setTrack(tr.id, { mute: !tr.mute });
}

/**
 * A control moved on a track whose lane is mine to record (Touch or Latch
 * while playing, AUT-53), or that its lane plays (an override heard only by
 * me until release, AUT-54). True when the move is automation's, so the
 * static value stays as it is.
 */
let overrideHint = false;
function autoMove(id: string, target: AutoTarget, v: number, commit: boolean): boolean {
  const node = autoNode(id);
  if (!node) return false;
  const lane = model.autoLane(node, target), mode = st.autoMode.get(id);
  const live = target === "vol" ? st.liveVol : st.livePan;
  if (mode && lane?.read !== false && engine.playing()) {
    if (!commit) autoRec.move(node, target, mode, heardTick(), v, staticAuto(id, target));
    else {
      if (!autoRec.recording(node, target)) autoRec.move(node, target, mode, heardTick(), v, staticAuto(id, target));
      autoRec.release(node, target, heardTick());
      if (mode === "touch") live.delete(id); // Latch holds the value until Stop
    }
    if (!commit) liveDrag(live, id, v, target);
    else dirtyEngine = true;
    invalidate(false);
    ui.bump();
    return true;
  }
  if (commit && model.autoPlays(node, target)) {
    live.delete(id);
    dirtyEngine = true;
    invalidate(false);
    ui.bump();
    if (!overrideHint) {
      overrideHint = true;
      toast(`${targetName(target)} is automated. Set the track to Touch or Latch to record, or to Off.`);
    }
    return true;
  }
  return false;
}
/**
 * A plug-in parameter moved (a Togeda knob or the plug-in's own window)
 * while its track is in Touch or Latch and playing, with a lane for it (shown
 * or with points), as Pro Tools records plug-in automation: the move goes
 * into the lane, and the lane lets go of the parameter while my hand has it.
 * True when the move was automation's, so the project's own value stays.
 */
function fxAutoMove(chain: string, key: string, id: string, v: number, end: boolean): boolean {
  const track = chain === model.masterId() ? "master" : chain, node = autoNode(track);
  if (!node || !canEdit()) return false;
  const target = fxTarget(key, id) as AutoTarget, lane = model.autoLane(node, target), mode = st.autoMode.get(track);
  const rec = autoRec.recording(node, target);
  if (!rec && (!mode || lane?.read === false || !engine.playing() || (!lane?.pts.length && !autoEdit.shown(track).includes(target)))) return false;
  if (!end) {
    bridge.holdFx(chain, key, id, true);
    autoRec.move(node, target, mode ?? "touch", heardTick(), v, staticAuto(track, target));
  } else {
    if (!rec) autoRec.move(node, target, mode ?? "touch", heardTick(), v, staticAuto(track, target));
    autoRec.release(node, target, heardTick());
    if (mode !== "latch") bridge.holdFx(chain, key, id, false); // Latch keeps it until Stop
  }
  invalidate(false);
  return true;
}
bridge.onAutoParam = (track, key, id, v) => fxPanel.saveParam(track, key, id, v, true);

/** Stop or a jump: recording passes end; Latch lets go of the values it held. */
function autoStop() {
  autoRec.stop();
  bridge.releaseFx();
  for (const [id, m] of st.autoMode) if (m === "latch") { st.liveVol.delete(id); st.livePan.delete(id); dirtyEngine = true; }
}

// Volume and pan drags: heard live, written once on release (CD-31, ENG-113).
// The first step of a drag republishes the project (a held control leaves
// its automation out); the rest go straight to the engine. A VCA's fader
// turns its tracks, so it always republishes.
function liveDrag(live: Map<string, number>, key: string, v: number, what: "vol" | "pan" | { track: string; ret: string }) {
  const first = !live.has(key);
  live.set(key, v);
  const vca = typeof what === "string" && key !== "master" && !!model.track(key)?.vca;
  const fast = !first && !vca && engine.ready
    && (typeof what === "string" ? engine.live(key, what, v) : engine.live(what.track, { ret: what.ret }, v));
  if (!fast) dirtyEngine = true;
}
function setVolume(id: string, db: number, commit: boolean) {
  if (!canEdit()) return;
  if (autoMove(id, "vol", db, commit)) return;
  if (commit) {
    st.liveVol.delete(id);
    if (id === "master") model.setMasterVolume(db);
    else model.setTrack(id, { volumeDb: Math.round(db * 10) / 10 });
  } else {
    liveDrag(st.liveVol, id, db, "vol");
    invalidate(false);
  }
  ui.bump();
}
function setSend(track: string, ret: string, db: number, commit: boolean) {
  if (!canEdit()) return;
  const key = sendKey(track, ret);
  if (commit) {
    st.liveVol.delete(key);
    model.setSend(track, ret, db, model.tracks().find((t) => t.id === track)?.sends[ret]?.[1] ?? false);
  } else {
    liveDrag(st.liveVol, key, db, { track, ret });
    invalidate(false);
  }
  ui.bump();
}
function addReturn() {
  if (!canEdit()) return;
  const id = model.addReturn();
  if (!id) { toast(`A project has at most ${MAX_RETURNS} return tracks.`); return; }
  invalidate();
}
function setPan(id: string, v: number, commit: boolean) {
  if (!canEdit()) return;
  if (autoMove(id, "pan", v, commit)) return;
  if (commit) {
    st.livePan.delete(id);
    model.setTrack(id, { pan: v });
  } else {
    liveDrag(st.livePan, id, v, "pan");
    invalidate(false);
  }
  ui.bump();
}

// ---------- Commands: keys, right-click menus, shortcut sheet (PUX section 14) ----------
// Keys follow Live where the browser allows it (PUX-5), with Logic's where
// Live has none: Return to start, comma and period by bar, Option+scroll zoom.

let clipboard: Clip[] = [];
/** Where Zoom Toggle goes back to. */
let zoomBack: { pxPerTick: number; scrollTick: number; scrollY: number } | null = null;
/** Zoom Back (X): the views before each zoom, newest last (Pro Tools' zoom history). */
let zoomHist: { pxPerTick: number; scrollTick: number }[] = [];
let zoomNoted = 0;
/** Before a zoom: the view as it was. A run of wheel or key zooms counts as one. */
function noteZoom(force = false) {
  const now = performance.now();
  if (force || now - zoomNoted > 700) { zoomHist.push({ pxPerTick: st.pxPerTick, scrollTick: st.scrollTick }); if (zoomHist.length > 40) zoomHist.shift(); }
  zoomNoted = now;
}
/** How tall the waveforms draw (Pro Tools' waveform zoom): only the picture, not the sound. */
let waveZoom = 1;
let waveToast = 0;
function waveZoomBy(f: number) {
  waveZoom = f === 0 ? 1 : Math.max(1, Math.min(64, waveZoom * f));
  clearTimeout(waveToast);
  waveToast = window.setTimeout(() => toast(waveZoom === 1 ? "Waveforms at their real height." : `Waveforms drawn ${waveZoom >= 10 ? Math.round(waveZoom) : waveZoom.toFixed(1)}× taller: what you hear doesn't change.`), 250);
  invalidate();
}
let lastSnap = "16";
const SNAPS = ["bar", "2", "4", "8", "16", "32"]; // wide to narrow
const SNAPS_T = ["2t", "4t", "8t", "16t", "32t"];
// Names for palette.ts TRACK, in its order (keep the two together).
const COLOR_NAMES = ["Orange", "Periwinkle", "Amber", "Indigo", "Vermilion", "Teal", "Pink", "Sky", "Sand", "Purple", "Lilac", "Gray"];
const SECTION_NAMES = ["Intro", "Verse", "Chorus", "Bridge", "Outro"];

const clipIds = () => st.selection.filter((s) => !s.includes("@"));
const selectedClips = () => { const ids = new Set(clipIds()); return model.clips().filter((c) => ids.has(c.id)); };
function select(keys: string[], range: LocalState["range"] = null) {
  keepPrev(keys, range);
  mark = null;
  if (st.view !== "session" && keys.length && st.sessionSel.length) st.sessionSel = []; // a clip launcher cell gives way to the timeline's
  st.laneSel = null;
  st.selection = keys;
  st.range = range;
  if (keys.length) st.fxSel = []; // one selection at a time: Delete acts on what was picked last
  sync.setPresence({ sel: keys });
  invalidate();
}
/** Tick range of the selected clips and comp pieces. */
function selectionRange(): [number, number] | null {
  if (st.range) return [st.range.s, st.range.e];
  const keys = new Set(st.selection);
  const sel = scene.clips.filter((c) => keys.has(c.key));
  return sel.length ? [Math.min(...sel.map((c) => c.s)), Math.max(...sel.map((c) => c.e))] : null;
}

// ---------- Follow a collaborator (Pro Tools' Satellite Link, Leo 2026-10-29, 17a: playhead and view) ----------
// Your playhead follows their play, stops and jumps; while they're stopped you see what they see. You hear
// the song on your own computer, with your own solo and plug-ins. Your own Space or Stop ends it.
function setFollowing(key: string | null) {
  if (!key) {
    if (following) toast(`Stopped following ${following.user}.`);
    following = null; ui.bump(); return;
  }
  const p = others().find(([k]) => k === key)?.[1];
  if (!p) return;
  following = { key, user: p.user }; leaderLast = null; leaderView = "";
  toast(`Following ${p.user}: their play, stops and jumps move your playhead and view. Space or Stop stops following.`);
  followStep();
  ui.bump();
}
function followStep() {
  if (!following) return;
  const p = others().find(([k]) => k === following!.key)?.[1];
  if (!p) { toast(`${following.user} left, so you're no longer following.`); following = null; ui.bump(); return; }
  followDriving = true;
  try {
    const here = engine.playing() || !!cueing;
    if (typeof p.play === "number") {
      if (!here) { locate(p.play); play(); }
      // Presence comes about every 200 ms: a gap past that is a jump on their side.
      else if (Math.abs(model.ticksToFrames(heardTick()) - model.ticksToFrames(p.play)) / RATE > 0.75) locate(p.play);
      leaderLast = p.play;
    } else {
      if (here) togglePlay();
      if (leaderLast !== null) { locate(leaderLast); leaderLast = null; }
      const v = p.view;
      if (v && v[1] > v[0] && `${v[0]}:${v[1]}` !== leaderView) { leaderView = `${v[0]}:${v[1]}`; zoomTo(v[0], v[1]); }
    }
  } finally { followDriving = false; }
}
/** Your own Play or Stop while following ends following first. */
function ownTransport() { if (following && !followDriving) setFollowing(null); }

function transport() { ownTransport(); if (rec.on) void stopRecording(); else togglePlay(); }
/** Option+, and Option+. : the playhead to the section before or after it. */
function jumpSection(dir: number) {
  const ph = playheadTick(), ms = model.markers();
  const m = dir > 0 ? ms.find((x) => x.tick > ph + 1) : [...ms].reverse().find((x) => x.tick < ph - 1);
  if (m) locate(m.tick); else toast(ms.length ? `No section ${dir > 0 ? "after" : "before"} the playhead.` : "No sections yet: double-click the section strip above the bar numbers to add one.");
}
/** Opens Position in the toolbar for typing a bar or a time (Toolbar.tsx listens). */
const typePosition = () => window.dispatchEvent(new Event("togeda:type-position"));
function jumpBars(dir: number) {
  const map = model.tempoMap(), at = map.barAt(playheadTick());
  locate(map.tickOfBar(dir < 0 ? Math.ceil(at - 1e-6) - 1 : Math.floor(at + 1e-6) + 1));
}
function copySelection() {
  const sel = st.range ? model.rangePieces(st.range.tracks, st.range.s, st.range.e) : selectedClips();
  if (sel.length) { clipboard = sel; markClipboard(); }
}
const tracksText = (n: number) => (n === 1 ? "1 track" : `${n} tracks`);
/** Delete on a range: the audio in it goes, clips are cut at its edges. */
function clearRange() {
  const r = st.range;
  if (!r || !canEdit()) return;
  model.clearRange(r.tracks, r.s, r.e);
  st.selection = [];
  invalidate();
  toast(`Deleted ${fmtPos(r.s)} to ${fmtPos(r.e)} on ${tracksText(r.tracks.length)}. ${keyLabel("Mod+Z")} brings it back.`);
}
/** Delete on a take lane's selection (a dragged range, or a take double-clicked whole): that take's audio in it goes. */
function clearTakeSel() {
  const r = st.laneSel;
  if (!r || !canEdit()) return;
  const t = model.track(r.track), lane = t?.lanes.find((l) => l.id === r.lane);
  if (!t || !lane) return;
  if (model.shut(t.id)) { sayRefused(); return; }
  const whole = model.lane(r.track, r.lane).touching(r.s, r.e).filter((c) => c.span.s >= r.s && model.clipEnd(c) <= r.e);
  const cut = model.lane(r.track, r.lane).touching(r.s, r.e).some((c) => c.span.s < r.e && model.clipEnd(c) > r.s && !whole.includes(c));
  const kept = model.clearTake(r.track, r.lane, r.s, r.e);
  invalidate();
  const what = whole.length === 1 && !cut ? `${whole[0].name} from ${lane.name}` : `${fmtPos(r.s)} to ${fmtPos(r.e)} on ${lane.name}`;
  const comp = kept.length ? ` The comp's ${kept.length === 1 ? `part from it (${fmtPos(kept[0].s)} to ${fmtPos(kept[0].e)}) stays` : "parts from it stay"} on ${t.name}.` : "";
  toast(`Deleted ${what}.${comp} ${keyLabel("Mod+Z")} brings it back.`);
}
/** Cmd+D on a range: a copy of its audio right after it, and the range moves onto the copy (Live). */
function duplicateRange() {
  const r = st.range!, len = r.e - r.s;
  const pieces = model.rangePieces(r.tracks, r.s, r.e);
  const copy = () => (pieces.length ? model.pasteClips(pieces.map((c) => ({ clip: c, span: { ...c.span, s: c.span.s + len }, lane: null }))) : []);
  // Automation Follows Edit on (placeFollowing): the range's volume and pan lines are copied with it (Pro Tools), one undo step.
  const ids = !st.autoFollows ? copy() : undo.step("Duplicate", () => {
    const out = copy();
    for (const t of r.tracks) for (const target of TARGETS) {
      const pts = lanePts(model, t, target);
      if (!pts.length || (target === "pan" && model.track(t)?.vca)) continue;
      const line = [{ tick: r.s, v: autoValueAt(pts, target, r.s) }, ...pts.filter((p) => p.tick > r.s && p.tick < r.e), { tick: r.e, v: autoValueAt(pts, target, r.e) }];
      replaceRange(model, t, target, r.e, r.e + len, line.map((p) => ({ tick: p.tick + len, v: p.v })), true, staticAuto(t, target));
    }
    return out;
  });
  select(ids, { ...r, s: r.e, e: r.e + len });
}
/**
 * Where an edit goes, as Pro Tools' insertion point: the insert line a click
 * on the tracks left, else the playhead; while playing, the playhead.
 * Space plays from it too (playFromCursor, Leo 2026-11-03).
 */
const editPoint = () => (mark && !engine.playing() ? mark.tick : playheadTick());
/** The insert line's row (a track or a take lane). */
const markRow = () => (mark ? rows.find((r) => r.key === mark!.row) ?? null : null);
/** The insert line's track, else the selected track. */
const editTrack = () => markRow()?.trackId ?? st.selectedTrack;
/** Clips under the edit point on the insert line's row (else the selected track). */
function clipsAtEdit(at: number): Clip[] {
  const r = markRow(), track = r?.trackId ?? st.selectedTrack, lane = r?.kind === "lane" ? r.laneId ?? null : null;
  return track ? model.lane(track, lane).touching(at, at).filter((c) => at > c.span.s && at < model.clipEnd(c)) : [];
}
/** Cmd+E or B: splits at the insert line (or the playhead), or with a range at both its edges (Pro Tools' Separate). */
function split() {
  const r = st.range;
  if (!r) {
    const at = editPoint();
    if (clipIds().length) { splitKeep(clipIds(), at); return; }
    // Nothing selected: the clip under the insert line, which stays where it is.
    const ids = clipsAtEdit(at).map((c) => c.id);
    if (ids.length) model.split(ids, at); else toast("Click inside a clip first: it splits there.");
    return;
  }
  undo.step("Separate Clip", () => {
    const ids = rangeClips(r).map((c) => c.id);
    model.split([...ids, ...model.split(ids, r.s)], r.e);
  });
  select(rangeClips(r).filter((c) => c.span.s >= r.s).map((c) => c.id), r);
}
/**
 * Tab and Option+Tab (also Option+→ and Option+←): the playhead to the next
 * or previous hit in the audio, or clip edge (Pro Tools' Tab to Transients), on the range's tracks
 * or the selected track. With Shift the range grows or shrinks to it.
 */
function toTransient(dir: 1 | -1, extend: boolean) {
  const r = st.range;
  const tracks = r ? r.tracks : st.selectedTrack && st.selectedTrack !== "master" ? [st.selectedTrack] : [];
  if (!tracks.length) { toast("Select a track first: the playhead goes to the next hit in its audio."); return; }
  const from = extend && r ? (dir > 0 ? r.e : r.s) : playheadTick();
  let best: number | null = null, waiting = "";
  for (const c of model.clips()) {
    if (c.lane || !tracks.includes(c.span.t)) continue;
    const s0 = c.span.s, s1 = s0 + model.lengthTicks(c);
    const ticks = [s0, s1];
    const on = c.blob ? engine.warps.onsets(media, c.blob) : null;
    if (c.blob && !on) waiting = c.name;
    if (on) for (const f of on) if (f > c.span.o && f < c.span.o + c.span.n) ticks.push(s0 + model.srcToTicks(c, f - c.span.o));
    for (const t of ticks) {
      const tt = Math.round(t);
      if (dir > 0 ? tt > from + 1 : tt < from - 1) if (best === null || (dir > 0 ? tt < best : tt > best)) best = tt;
    }
  }
  if (waiting) { toast(`Finding the hits in “${waiting}”. Try again in a moment.`); return; }
  if (best === null) { toast(`No more hits ${dir > 0 ? "after" : "before"} here.`); return; }
  if (extend) {
    const a = r ? (dir > 0 ? r.s : best) : Math.min(from, best), b = r ? (dir > 0 ? best : r.e) : Math.max(from, best);
    const next = { s: Math.min(a, b), e: Math.max(a, b), tracks };
    select(rangeClips(next).map((c) => c.id), next.e > next.s ? next : null);
  } else {
    if (r) select([]);
    locate(best);
  }
  reveal(tracks[0], best);
}
/** Live's Delete Time and Insert Silence: the range's time, on every track, everything after moving up or later. */
function shiftTime(del: boolean) {
  const r = st.range;
  if (!r) { toast(`Select a range first: ${del ? "Delete Time takes its time out" : "Insert Silence adds that much time"} on every track.`); return; }
  if (!canEdit()) return;
  const len = r.e - r.s, how = fmtBars(len, model.ticksPerBar(), (PPQ * 4) / model.sig()[1], true);
  if (del) model.deleteTime(r.s, r.e); else model.insertTime(r.s, len);
  // The loop follows the song (Live).
  const L = st.loop, moveT = (t: number) => (del ? (t >= r.e ? t - len : t > r.s ? r.s : t) : t >= r.s ? t + len : t);
  if (L.e > L.s) { st.loop = { ...L, s: moveT(L.s), e: moveT(L.e) }; if (st.loop.e <= st.loop.s) st.loop = { on: false, s: 0, e: 0 }; applyLoop(); }
  select([], r); // the range stays, as in Pro Tools: undo finds it where it was
  toast(`${del ? `Deleted ${how} of time` : `Inserted ${how} of silence`} at ${fmtPos(r.s)} on every track. ${keyLabel("Mod+Z")} undoes it.`);
}
/** Clips that sit end to end on the main lane of `tracks`: a before the edit, b after it. */
function edits(tracks: string[]): { a: Clip; b: Clip; t: number }[] {
  const cs = inMade([...new Set(tracks)].flatMap((t) => model.lane(t, null).items.filter((c) => c.blob)));
  const ends = new Map<string, Clip>();
  for (const c of cs) ends.set(`${c.span.t}:${Math.round(model.clipEnd(c))}`, c);
  const out: { a: Clip; b: Clip; t: number }[] = [];
  for (const b of cs) {
    const at = Math.round(b.span.s), a = [0, -1, 1].map((d) => ends.get(`${b.span.t}:${at + d}`)).find((x) => x && x !== b);
    if (a) out.push({ a, b, t: b.span.s });
  }
  return out;
}
/** The edits a crossfade command works on: inside the range, or next to the selected clips (between them when there are several). */
function editsHere() {
  const r = st.range, sel = new Set(clipIds());
  const tracks = r ? r.tracks : [...new Set([...sel].flatMap((id) => model.clipById(id)?.span.t ?? []))];
  return edits(tracks).filter(({ a, b, t }) => (r ? t >= r.s && t <= r.e : sel.size > 1 ? sel.has(a.id) && sel.has(b.id) : sel.has(a.id) || sel.has(b.id)));
}
const XFADE_MS = 10;
/**
 * Cmd+F: crossfades where clips meet (Pro Tools' Fades, and batch fades on
 * a selection). A range sets where it starts and ends; on selected clips it
 * lasts 10 ms and ends at the edit, so the hit right after plays in full.
 * Each part reaches only as far as there is audio.
 */
function crossfade() {
  if (!canEdit()) return;
  const r = st.range, def = model.framesToTicks((model.rate() * XFADE_MS) / 1000), out: Parameters<Model["setFades"]>[0] = [];
  for (const { a, b, t } of editsHere()) {
    const back = model.srcToTicks(b, b.span.o, 0), af = audioAfter(a);
    const fwd = Number.isFinite(af) ? model.srcToTicks(a, Math.max(0, af), a.span.o + a.span.n) : Infinity;
    let pre = r ? t - r.s : Math.min(def, back), post = r ? r.e - t : def - pre;
    pre = Math.min(pre, back, model.lengthTicks(a));
    post = Math.min(post, fwd, model.lengthTicks(b));
    if (pre + post < 1) continue;
    const f = fadesOf(b, media.get(b.blob!)?.frames);
    out.push({ id: b.id, fades: [Math.max(0, model.ticksToSrc(b, post)), f[1], "eqp", f[3]], xf: -model.ticksToSrc(b, -pre) });
  }
  if (!out.length && r && fadeRange(r)) return;
  if (!out.length) {
    toast(r ? "No clips meet in the selection: a crossfade goes where one clip ends and the next starts." : "Select clips that sit end to end, or a range across the edit, to crossfade them.");
    return;
  }
  model.setFades(out);
  toast(`Crossfaded ${out.length === 1 ? "1 edit" : `${out.length} edits`}${r ? "" : `, ${XFADE_MS} ms up to each`}. ${keyLabel("Mod+Z")} takes ${out.length === 1 ? "it" : "them"} off.`);
}
// ---------- The Fades dialog (Cmd+F, Pro Tools' Fades; ./fadePresets.ts, ui/FadesSheet.tsx; its state is above ctx) ----------

/**
 * The Fades dialog's settings on the selection, one undo step: crossfades
 * where selected clips meet (with a range, across it), then fades in and out
 * on the clips' other ends. An end that is a crossfade keeps it. Each part
 * reaches only as far as there is audio.
 */
function applyFades(v: FadeSettings): { ok: boolean; text: string } {
  if (!canEdit()) return { ok: false, text: "You can only view this project." };
  const { r, clips, edits: ed } = fadeTargets();
  type Edit = { fades: Fades; xf: number | null; xs?: "eqp" | "lin" | null };
  const next = new Map<string, Edit>();
  const all = model.clips();
  const get = (c: Clip): Edit => next.get(c.id) ?? { fades: [...fadesOf(c, media.get(c.blob!)?.frames)] as Fades, xf: c.xf };
  const before = new Set<string>(), after = new Set<string>(); // clips whose end, or start, is a crossfade
  for (const x of model.crossfades(all, audioAfter)) { before.add(x.a.id); after.add(x.b.id); }
  let crossed = 0;
  if (v.xf.on) {
    const len = model.framesToTicks((model.rate() * v.xf.ms) / 1000);
    for (const { a, b, t } of ed) {
      const back = model.srcToTicks(b, b.span.o, 0), af = audioAfter(a);
      const fwd = Number.isFinite(af) ? model.srcToTicks(a, Math.max(0, af), a.span.o + a.span.n) : Infinity;
      let pre = r ? t - r.s : v.xf.place === "before" ? len : v.xf.place === "center" ? len / 2 : 0;
      let post = r ? r.e - t : len - pre;
      pre = Math.min(pre, back, model.lengthTicks(a));
      post = Math.min(post, fwd, model.lengthTicks(b));
      if (pre + post < 1) continue;
      const e = get(b);
      e.fades = [Math.max(0, model.ticksToSrc(b, post)), e.fades[1], "eqp", e.fades[3]];
      e.xf = -model.ticksToSrc(b, -pre);
      e.xs = v.xf.link === "auto" ? null : v.xf.link;
      next.set(b.id, e);
      before.add(a.id); after.add(b.id);
      crossed++;
    }
  }
  let faded = 0;
  for (const c of clips) {
    const setIn = v.fin.on && !after.has(c.id), setOut = v.fout.on && !before.has(c.id);
    if (!setIn && !setOut) continue;
    const e = get(c), n = c.span.n, fr = (ms: number) => Math.round((ms / 1000) * model.rate() * model.warpSpeed(c));
    let fin = setIn ? fr(v.fin.ms) : e.fades[0], fout = setOut ? fr(v.fout.ms) : e.fades[1];
    // Too long for the clip: the fades being set share what's left.
    if (fin + fout > n) {
      const fixed = (setIn ? 0 : fin) + (setOut ? 0 : fout), room = Math.max(0, n - fixed), want = (setIn ? fin : 0) + (setOut ? fout : 0);
      if (setIn) fin = Math.floor((fin / want) * room);
      if (setOut) fout = Math.floor((fout / want) * room);
    }
    e.fades = [fin, fout, setIn ? v.fin.shape : e.fades[2], setOut ? v.fout.shape : e.fades[3]];
    next.set(c.id, e);
    faded++;
  }
  if (!next.size) {
    return { ok: false, text: v.xf.on && !v.fin.on && !v.fout.on
      ? "No clips meet here: a crossfade goes where one clip ends and the next starts."
      : "Nothing to change: turn on Fade In, Fade Out or Crossfades." };
  }
  model.setFades([...next].map(([id, e]) => ({ id, ...e })));
  const parts = [crossed ? `crossfaded ${plural(crossed, "edit")}` : "", faded ? `faded ${plural(faded, "clip")}` : ""].filter(Boolean).join(" and ");
  return { ok: true, text: `${parts[0].toUpperCase()}${parts.slice(1)}. ${keyLabel("Mod+Z")} takes it back.` };
}
function removeCrossfades() {
  if (!canEdit()) return;
  const out = editsHere().filter(({ b }) => b.xf !== null).map(({ b }) => {
    const f = fadesOf(b, media.get(b.blob!)?.frames), d = fadesOf({ ...b, fades: null }, undefined);
    return { id: b.id, fades: [d[0], f[1], "lin", f[3]] as Fades, xf: null };
  });
  if (!out.length) { toast("No crossfades here."); return; }
  model.setFades(out);
  toast(`Removed ${out.length === 1 ? "1 crossfade" : `${out.length} crossfades`}.`);
}
/** F on a range with no edit in it (Pro Tools' Crossfade With No Dialog): clips that start in it fade in to its end, clips that end in it fade out from its start. */
function fadeRange(r: NonNullable<LocalState["range"]>): boolean {
  const out: Parameters<Model["setFades"]>[0] = [];
  for (const c of model.clips()) {
    if (c.lane || !c.blob || !r.tracks.includes(c.span.t)) continue;
    const s = c.span.s, e = s + model.lengthTicks(c), f = fadesOf(c, media.get(c.blob)?.frames);
    let fin = f[0], fout = f[1];
    if (s >= r.s && s < r.e) fin = model.ticksToSrc(c, Math.min(r.e, e) - s);
    if (e > r.s && e <= r.e) fout = c.span.n - model.ticksToSrc(c, Math.max(r.s, s) - s);
    if (fin === f[0] && fout === f[1]) continue;
    if (fin + fout > c.span.n) { if (fin !== f[0]) fin = c.span.n - fout; else fout = c.span.n - fin; }
    out.push({ id: c.id, fades: [Math.max(0, fin), Math.max(0, fout), f[2], f[3]], xf: c.xf });
  }
  if (!out.length) return false;
  model.setFades(out);
  toast(`Faded ${out.length === 1 ? "1 clip" : `${out.length} clips`} in the range. ${keyLabel("Mod+Z")} takes ${out.length === 1 ? "it" : "them"} off.`);
  return true;
}
/**
 * D and G (Pro Tools' Fade from Start and Fade to End): a fade in from each
 * clip's start up to the playhead (with a range, its end), or a fade out from
 * the playhead (the range's start) to the clip's end. On the selected clips,
 * else the clips there on the range's or the selected track.
 */
function fadeTo(dir: "in" | "out") {
  if (!canEdit()) return;
  const r = st.range, at = r ? (dir === "in" ? r.e : r.s) : editPoint(), et = editTrack();
  const sel = new Set(clipIds()), tracks = r ? r.tracks : et ? [et] : [];
  const out: Parameters<Model["setFades"]>[0] = [];
  for (const c of model.clips()) {
    if (c.lane || !c.blob || !(sel.size && !r ? sel.has(c.id) : tracks.includes(c.span.t))) continue;
    if (at <= c.span.s || at >= c.span.s + model.lengthTicks(c)) continue;
    const f = fadesOf(c, media.get(c.blob)?.frames), into = model.ticksToSrc(c, at - c.span.s);
    const fades: Fades = dir === "in" ? [Math.min(into, c.span.n - f[1]), f[1], f[2], f[3]] : [f[0], Math.min(c.span.n - into, c.span.n - f[0]), f[2], f[3]];
    out.push({ id: c.id, fades, xf: c.xf });
  }
  if (!out.length) {
    toast(`Click inside a clip first: ${dir === "in" ? "D fades in from the clip's start to there" : "G fades out from there to the clip's end"}.`);
    return;
  }
  model.setFades(out);
  toast(`Faded ${out.length === 1 ? "1 clip" : `${out.length} clips`} ${dir}. ${keyLabel("Mod+Z")} takes ${out.length === 1 ? "it" : "them"} off.`);
}
/** Pro Tools' clip gain nudge (Control+Shift+↑ and ↓): the selected clips 1 dB up or down. */
function clipGainStep(db: number) {
  const range = st.range;
  const ids = new Set(range ? rangeClips(range).map((c) => c.id) : clipIds());
  if (!ids.size) { toast("Select clips first: the clip gain of each goes up or down 1 dB."); return; }
  if (!canEdit()) return;
  const cs = model.clips().filter((c) => ids.has(c.id));
  let partial = 0;
  undo.step("Clip Gain", () => {
    for (const c of cs) {
      if (range && rangeGain(c, range.s, range.e, db)) partial++;
      else model.setClip(c.id, { gainDb: Math.round(Math.max(-70, Math.min(24, c.gainDb + db)) * 10) / 10 });
    }
  });
  if (partial) { toast(`Clip gain ${db > 0 ? "+" : "−"}${Math.abs(db).toFixed(1)} dB on the range, with points at its edges.`); return; }
  const g = Math.max(-70, Math.min(24, cs[0].gainDb + db));
  toast(`Clip gain ${g > 0 ? "+" : g < 0 ? "−" : ""}${Math.abs(g).toFixed(1)} dB${cs.length > 1 ? ` on the first of ${cs.length} clips` : ""}.`);
}
/**
 * A range over part of a clip: its gain line steps by `db` inside the range, with a
 * point at each edge and one 1 ms outside it, as Pro Tools' clip gain on a
 * selection (scenario run 2026-10-28). False when the range covers the whole clip.
 */
function rangeGain(c: Clip, s: number, e: number, db: number): boolean {
  const end = c.span.s + model.lengthTicks(c), t0 = Math.max(s, c.span.s), t1 = Math.min(e, end);
  if (t0 <= c.span.s && t1 >= end) return false;
  const at = (t: number) => c.span.o + model.ticksToSrc(c, t - c.span.s), f0 = at(t0), f1 = at(t1), ms = RATE / 1000;
  const rel = (f: number) => gainLineDb(c, f) - c.gainDb;
  const pts: [number, number][] = c.gp.filter(([f]) => f < f0 - ms || f > f1 + ms);
  for (const [f, v] of c.gp) if (f > f0 && f < f1) pts.push([f, v + db]);
  if (t0 > c.span.s) pts.push([f0 - ms, rel(f0 - ms)]);
  pts.push([f0, rel(f0) + db], [f1, rel(f1) + db]);
  if (t1 < end) pts.push([f1 + ms, rel(f1 + ms)]);
  model.setClip(c.id, { gp: tidyGainPts(pts) });
  return true;
}
/** Cmd+J: Heal, joins pieces of one clip that sit end to end again (Pro Tools' Heal Separation). */
function heal() {
  const ids = st.range ? rangeClips(st.range).map((c) => c.id) : clipIds();
  const left = model.heal(ids);
  if (left.length) select(left);
  else toast("Nothing to heal: Heal joins pieces of one clip that sit end to end with the same gain.");
}
// Where the last click was: Delete acts on that part of the window only (stress X3).
let clickedDetail = false;
addEventListener("pointerdown", (e) => { clickedDetail = !!(e.target as Element | null)?.closest?.("#bottom"); }, { capture: true });
function deleteSelection() {
  if (tempoEdit.deleteSelected()) return;
  if (planEdit.clearSel()) return;
  if (autoEdit.deleteSelected()) return;
  const t = fxTrack();
  if (t && st.fxSel.length) { model.removeUnits(t.id, st.fxSel); st.fxSel = []; ui.bump(); return; } // Track View's devices
  // A click in Track View (on a knob, between devices) with no device picked:
  // nothing to delete there, and not the clip that may be off screen (Live).
  if (t && clickedDetail) return;
  if (st.range) { clearRange(); return; }
  if (st.laneSel) { clearTakeSel(); return; }
  const ids = clipIds();
  if (!ids.length) return;
  const names = new Map(ids.map((id) => [id, model.clipById(id)?.name]));
  const gone = model.softDelete(ids);
  const refused = refusedText();
  // Clips on a protected track stay, and stay selected; the toast says why (stress PO-07).
  select(ids.filter((id) => !gone.includes(id)));
  if (!gone.length) { if (refused) toast(refused); return; }
  const one = gone.length === 1 ? names.get(gone[0]) : null;
  toast(`Deleted ${one ?? `${gone.length} clips`}. ${keyLabel("Mod+Z")} brings ${gone.length === 1 ? "it" : "them"} back.${refused ? ` ${refused}` : ""}`);
}
/** Pastes at `at` (the insert line, else the playhead) on `track` (the mouse's, see pasteTarget), keeping the copied clips' track layout below it (Logic, Live). */
function paste(at = pasteTarget().tick, track = pasteTarget().track) {
  if (!clipboard.length || !canEdit()) return;
  const items = pasteItems(at, track);
  if (items.length) select(model.pasteClips(items));
  if (items.length < clipboard.length) toast(clipboard.some((c) => c.notes) ? "MIDI clips paste only onto MIDI tracks, audio clips only onto audio tracks." : "Audio clips paste only onto audio tracks.");
}
/**
 * Arrows: move the selected clips by the nudge amount (Pro Tools' Nudge; by
 * the grid, as Live, unless it's set), or the playhead when nothing is selected.
 */
function nudgeTicks(): { step: number; onGrid: boolean } {
  const n = st.nudge;
  if (n === "frame" && model.video()) return { step: model.ticksFor(playheadTick(), model.rate() / model.videoRate().fps), onGrid: false };
  if (n.endsWith("ms")) return { step: model.ticksFor(playheadTick(), (model.rate() * Number(n.slice(0, -2))) / 1000), onGrid: false };
  if (/^\d+$/.test(n)) return { step: (PPQ * 4) / Number(n), onGrid: false };
  return { step: snapTicks() || PPQ / 4, onGrid: true };
}
function nudge(dir: number) {
  const { step, onGrid } = nudgeTicks();
  const sel = selectedClips();
  if (!sel.length) { const t = playheadTick(); locate(Math.max(0, onGrid ? Math.round(t / step + dir) * step : t + dir * step)); return; }
  if (!canEdit()) return;
  const free = movable(sel);
  if (!free.length) return;
  const d = Math.max(-Math.min(...free.map((c) => c.span.s)), dir * step);
  if (d) select([...placeFollowing(free.map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + d } }))), ...sel.filter((c) => c.lock).map((c) => c.id)]);
}
function selectTrackBy(dir: number) {
  const order = model.tracks().map((t) => t.id);
  if (!order.length) return;
  const i = st.selectedTrack ? order.indexOf(st.selectedTrack) : -1;
  st.selectedTrack = order[Math.max(0, Math.min(order.length - 1, i < 0 ? 0 : i + dir))];
  reveal(st.selectedTrack, null);
}
/**
 * Logic's ← / →: the clip before or after the selected one in its row, or,
 * with none selected, the next or previous one from the playhead on the
 * selected track.
 */
function selectClipBy(dir: number) {
  scene = buildScene();
  const cur = scene.clips.find((c) => c.key === st.selection[0]);
  const row = cur ? cur.row : rows.findIndex((r) => r.kind === "track" && r.trackId === st.selectedTrack);
  if (row < 0) return;
  const list = scene.clips.filter((c) => c.editable && c.row === row).sort((a, b) => a.s - b.s);
  const ph = playheadTick();
  const i = cur ? list.findIndex((c) => c.key === cur.key) : -1;
  const to = i >= 0 ? list[i + dir] : dir > 0 ? list.find((c) => c.e > ph) : [...list].reverse().find((c) => c.s < ph);
  if (!to) return;
  st.selectedTrack = rows[row].trackId;
  select([to.key]);
  reveal(rows[row].trackId, to.s);
}
/** Splits and keeps both halves selected, as in Live (C6). */
function splitKeep(ids: string[], tick: number) {
  const right = model.split(ids, tick);
  if (right.length) select([...st.selection, ...right]);
}

// ---------- Pro Tools' small edits (Leo 2026-10-29): trims, Repeat, Spot, Shuffle, typed positions ----------

/** A clip's span cut to ticks [s, e) of where it plays now; null when nothing would change. */
function trimmed(c: Clip, s: number, e: number): Span | null {
  const c0 = c.span.s, c1 = c0 + model.lengthTicks(c), a = Math.max(s, c0), b = Math.min(e, c1);
  if (b - a < 1 || (a === c0 && b === c1)) return null;
  const off = a > c0 ? model.ticksToSrc(c, a - c0) : 0, end = b < c1 ? model.ticksToSrc(c, b - c0) : c.span.n;
  return end - off > 0 ? { ...c.span, s: a, o: c.span.o + off, n: end - off } : null;
}
/**
 * Lock Clips (Pro Tools' Time Lock, Leo 2026-10-29): a locked clip can't be
 * moved, nudged or trimmed. The rest of the list goes on; a toast says why
 * the locked ones stayed.
 */
function movable<T extends { lock?: boolean }>(list: T[]): T[] {
  const ok = list.filter((c) => !c.lock);
  if (ok.length < list.length) {
    const n = list.length - ok.length;
    lockedToast(n);
  }
  return ok;
}
/** New spans for several clips, one undo step. */
function setSpans(list: { id: string; span: Span }[]) {
  for (const m of list) model.setSpan(m.id, m.span, false);
  doc.commit();
}
/** Pro Tools' Trim to Selection (Option+Shift+T): the clips the range touches lose what lies outside it. */
function trimToRange() {
  const r = st.range;
  if (!r) { toast("Select a range first: Trim to Selection cuts the clips to it."); return; }
  if (!canEdit()) return;
  const list = movable(rangeClips(r)).flatMap((c) => { const span = trimmed(c, r.s, r.e); return span ? [{ id: c.id, span }] : []; });
  if (!list.length) { toast("The clips already end at the range's edges."); return; }
  setSpans(list);
  toast(`Trimmed ${plural(list.length, "clip")} to the range. ${keyLabel("Mod+Z")} brings the rest back.`);
}
/** Trim Start or End to Insert Line (Option+Shift+[ and ]): the selected clips, or the clip under the insert line, start or end there. */
function trimToEdit(which: "start" | "end") {
  if (!canEdit()) return;
  const at = editPoint();
  const sel = selectedClips().filter((c) => !c.lane);
  const list = movable(sel.length ? sel : clipsAtEdit(at)).flatMap((c) => {
    const span = which === "start" ? trimmed(c, at, Infinity) : trimmed(c, -Infinity, at);
    return span ? [{ id: c.id, span }] : [];
  });
  if (!list.length) { toast(`Click inside a clip first: its ${which} moves to the insert line.`); return; }
  setSpans(list);
}
/** Pro Tools' Repeat (Option+R): the selection N more times, end to end, one undo step. */
async function repeatSel() {
  if (!canEdit()) return;
  if (!hasSel()) { toast("Select clips or a range first: Repeat places copies of it end to end."); return; }
  const v = await askText({ title: "Repeat", label: "Number of repeats", value: "2", ok: "Repeat" });
  const n = Math.min(99, Math.floor(Number(v)));
  if (!v || !(n >= 1) || !hasSel()) return;
  undo.step("Repeat", () => {
    for (let i = 0; i < n; i++) { if (st.range) duplicateRange(); else select(model.duplicate(clipIds())); }
  });
  toast(`Repeated ${n === 1 ? "once" : `${n} times`}. ${keyLabel("Mod+Z")} takes the copies away.`);
}
/** Where pasted clips go: at `at` on `track`, keeping the copied clips' track layout below it (Logic, Live). */
function pasteItems(at: number, track: string | null) {
  const order = model.tracks().filter(holdsClips).map((t) => t.id); // groups and VCAs hold no clips
  const src = clipboard.map((c) => order.indexOf(c.span.t));
  const first = Math.min(...src.map((i) => (i < 0 ? Infinity : i)));
  const base = Number.isFinite(first) ? first : 0;
  const target = track && order.includes(track) ? order.indexOf(track) : base;
  const s0 = Math.min(...clipboard.map((c) => c.span.s));
  return clipboard.flatMap((c, i) => {
    const t = order[target + (src[i] < 0 ? 0 : src[i] - base)];
    return t && fitsTrack(c, model.track(t)) ? [{ clip: c, span: { ...c.span, t, s: Math.max(0, Math.round(at + c.span.s - s0)) }, lane: t === c.span.t ? c.lane : null }] : [];
  });
}
/** Pro Tools' Repeat to Fill Selection (Cmd+Option+V): the copied clips over and over across the range, the last copy cut at its end. */
function pasteFill() {
  const r = st.range;
  if (!r || !clipboard.length) { toast("Copy clips, then select a range: Paste to Fill repeats them across it."); return; }
  if (!canEdit()) return;
  const s0 = Math.min(...clipboard.map((c) => c.span.s)), len = Math.max(...clipboard.map((c) => c.span.s + model.lengthTicks(c))) - s0;
  if (len < 1) return;
  const all: ReturnType<typeof pasteItems> = [];
  for (let at = r.s, k = 0; at < r.e && k < 1000; at += len, k++) {
    for (const it of pasteItems(at, r.tracks[0])) {
      if (it.span.s >= r.e) continue;
      const c = { ...it.clip, span: it.span }, end = it.span.s + model.lengthTicks(c);
      all.push(end > r.e ? { ...it, span: { ...it.span, n: model.ticksToSrc(c, r.e - it.span.s) } } : it);
    }
  }
  if (all.length) select(model.pasteClips(all), r);
}
/** A typed position: bars ("17.2.3", "17.2", "17") or a time ("1:23.45", "1:23:450", "83.5s"); null when it can't be read. */
function parsePos(text: string): number | null {
  const v = text.trim().replace(/,/g, ".");
  if (!v) return null;
  const secs = (x: number) => (Number.isFinite(x) && x >= 0 ? Math.max(0, Math.round(model.framesToTicks(x * model.rate()))) : null);
  if (v.includes(":")) {
    const p = v.split(":");
    if (p.length > 3 || p.some((x) => !/^\d*(\.\d*)?$/.test(x))) return null;
    // m:ss.ss, or Live's m:ss:mmm
    if (p.length === 3) return secs(Number(p[0]) * 60 + Number(p[1]) + Number(p[2]) / 10 ** Math.max(1, p[2].length));
    return secs(Number(p[0]) * 60 + Number(p[1]));
  }
  if (/^\d+(\.\d+)?\s*s$/i.test(v)) return secs(parseFloat(v));
  if (st.clock === "time" && /^\d+(\.\d+)?$/.test(v)) return secs(Number(v));
  const m = v.match(/^(\d+)(?:\.(\d+))?(?:\.(\d+))?$/);
  if (!m) return null;
  const map = model.tempoMap(), bar = Math.max(1, Number(m[1])), bt = map.tickOfBar(bar - 1);
  const beat = model.beatTicksAt(bt);
  return Math.max(0, Math.round(bt + (Math.max(1, Number(m[2] ?? 1)) - 1) * beat + (Math.max(1, Number(m[3] ?? 1)) - 1) * (beat / 4)));
}
const posHint = () => (st.clock === "time" ? "minutes:seconds, such as 1:23.5" : "bar.beat.sixteenth, such as 17.2.3");
/** Moves clips by `d` ticks, none before the start. */
function moveClipsBy(sel: Clip[], d: number) {
  sel = movable(sel);
  if (!sel.length) return;
  d = Math.max(d, -Math.min(...sel.map((c) => c.span.s)));
  if (d && canEdit()) select(placeFollowing(sel.map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + d } }))));
}
/**
 * Pro Tools' Automation Follows Edit (Leo 2026-10-31, rec 2 of the Bitwig
 * page): with it on, moving clips takes the volume and pan automation under
 * them along, to the new time and track; a copy copies it. The line where
 * they were joins its neighbours, and the line around where they land is
 * kept (edge points). Off by default: automation stays on the timeline
 * (Leo 2026-10-26). Mine only, as Snap.
 */
/**
 * Takes about to change (Leo 2026-11-08, takes like Live's and Pro Tools'):
 * the comp keeps sounding as it does. Where it plays a take from where it
 * was, and from where it lands (another lane's audio there, or under it on
 * the track itself), that audio becomes the track's own clips first
 * (Model.keepComp). A copy leaves the take where it was. No commit.
 */
function takeEdits(moves: { id: string; span: Span; lane?: string | null }[], copy = false) {
  for (const m of moves) {
    const c = model.clipById(m.id);
    if (!c?.lane) continue;
    if (!copy) model.keepComp(c.span.t, c.lane, c.span.s, model.clipEnd(c)); // where it was (the model does this too; once is enough)
    const to = m.lane !== undefined ? m.lane : c.lane, e = m.span.s + model.srcToTicks({ ...c, span: m.span }, m.span.n);
    if (to) model.keepComp(c.span.t, to, m.span.s, e);
    else model.silenceTakes(c.span.t, m.span.s, e); // onto the track: it plays there, no take under it
  }
}

function placeFollowing(moves: { id: string; span: Span; lane?: string | null }[], copy = false): string[] {
  if (!st.autoFollows) return model.placeClips(moves, copy);
  const name = copy ? (moves.length > 1 ? "Copy Clips" : "Copy Clip") : moves.length > 1 ? "Move Clips" : "Move Clip";
  return undo.step(name, () => {
    // What each lane had before anything moved, so clips moved together don't pick up each other's automation.
    type Part = { node: string; target: AutoTarget; to: string; s: number; e: number; dt: number; pts: { tick: number; v: number }[] };
    const parts: Part[] = [];
    for (const m of moves) {
      const c = model.clipById(m.id);
      if (!c || c.lane) continue;
      const s = c.span.s, e = s + model.lengthTicks(c), dt = m.span.s - s;
      if (!dt && m.span.t === c.span.t) continue;
      for (const target of TARGETS) {
        const pts = lanePts(model, c.span.t, target);
        if (!pts.length || (target === "pan" && model.track(m.span.t)?.vca)) continue;
        parts.push({ node: c.span.t, target, to: m.span.t, s, e, dt, pts: [{ tick: s, v: autoValueAt(pts, target, s) },
          ...pts.filter((p) => p.tick > s && p.tick < e).map((p) => ({ tick: p.tick, v: p.v })), { tick: e, v: autoValueAt(pts, target, e) }] });
      }
    }
    const placed = model.placeClips(moves, copy);
    if (!copy) for (const p of parts) replaceRange(model, p.node, p.target, p.s, p.e, [], true, staticAuto(p.node, p.target));
    for (const p of parts) {
      const s = Math.max(0, p.s + p.dt);
      replaceRange(model, p.to, p.target, s, s + (p.e - p.s), p.pts.map((q) => ({ tick: Math.max(0, q.tick + p.dt), v: q.v })), true, staticAuto(p.to, p.target));
    }
    return placed;
  });
}
// A literal, not a const: freshState() reads it before this part of the module runs.
function savedFollows(): boolean {
  try { return localStorage.getItem("togeda.autoFollows") === "1"; } catch { return false; }
}
function toggleFollows() {
  st.autoFollows = !st.autoFollows;
  try { localStorage.setItem("togeda.autoFollows", st.autoFollows ? "1" : "0"); } catch { /* private window: lasts until reload */ }
  toast(st.autoFollows ? "Automation Follows Edit is on: moving clips takes their volume and pan automation along."
    : "Automation Follows Edit is off: automation stays on the timeline when clips move.");
  ui.bump();
}
/** Pro Tools' Spot (Option+P): the selected clips move to a typed start; with a picture, to a timecode. */
async function spot() {
  if (model.video()) { picEdit.openSpot(); return; }
  const sel = selectedClips().filter((c) => !c.lane);
  if (!sel.length) { toast("Select a clip first: Spot moves it to a time you type."); return; }
  if (!canEdit()) return;
  const s0 = Math.min(...sel.map((c) => c.span.s));
  const v = await askText({ title: sel.length === 1 ? "Spot Clip" : `Spot ${sel.length} Clips`, label: `Start (${posHint()})`, value: fmtPos(s0), ok: "Spot" });
  if (v === null) return;
  const t = parsePos(v);
  if (t === null) { toast(`Couldn't read “${v}”: type ${posHint()}.`); return; }
  moveClipsBy(sel, t - s0);
}
// ---------- Ardour's edit details (Leo 2026-10-29, "do recs"): lock, normalize, grid, gaps, trims to the neighbors ----------

/** Lock or Unlock Clips (Pro Tools' Time Lock): shared, shown as "Locked ·" on the name bar. */
const midiSel = () => selectedClips().filter((c) => !!c.notes);
function linkAliases() {
  const sel = midiSel();
  if (sel.length < 2 || !canEdit()) return;
  model.linkAliases(sel.map((c) => c.id));
  toast(`Linked ${plural(sel.length, "MIDI clip")}: an edit to one is an edit to all.`);
}
function duplicateAlias() {
  const sel = midiSel();
  if (!sel.length || !canEdit()) return;
  const made = model.duplicate(sel.map((c) => c.id));
  // duplicate() keeps the order it was given: each copy links to its clip.
  sel.forEach((c, i) => { if (made[i]) model.linkAliases([c.id, made[i]]); });
  select(made);
}
function unlinkAlias() {
  const sel = midiSel().filter((c) => c.alias);
  if (!sel.length || !canEdit()) return;
  model.unlinkAliases(sel.map((c) => c.id));
  toast(`Unlinked ${plural(sel.length, "clip")}: each keeps its notes.`);
}
function lockClips() {
  const sel = clipsHere(false);
  if (!sel.length) { toast("Select clips first: a locked clip can't be moved, nudged or trimmed."); return; }
  if (!canEdit()) return;
  const lock = !sel.every((c) => c.lock);
  model.setClipLook(sel.map((c) => c.id), { lock });
  toast(lock ? `Locked ${plural(sel.length, "clip")}: ${sel.length === 1 ? "it stays" : "they stay"} where ${sel.length === 1 ? "it is" : "they are"} until unlocked.` : `Unlocked ${plural(sel.length, "clip")}.`);
}
const clipEnd = (c: Clip) => model.clipEnd(c);
/** A clip's span to play ticks [a, b), reaching past its edges as far as its file has audio; null when nothing changes. */
function spanTo(c: Clip, a: number, b: number): Span | null {
  const c0 = c.span.s, frames = (c.blob && media.get(c.blob)?.frames) || c.span.o + c.span.n;
  let o = c.span.o, s0 = c0;
  if (a < c0) { const back = Math.min(o, -model.ticksToSrc(c, a - c0)); o -= back; s0 = c0 - model.srcToTicks(c, back, o); }
  else if (a > c0) { o += model.ticksToSrc(c, a - c0); s0 = a; }
  const n = Math.min(frames - o, model.ticksToSrc(c, b - s0, o));
  if (n < 1) return null;
  const span = { ...c.span, s: Math.round(s0), o, n };
  return span.s === c.span.s && span.o === c.span.o && span.n === c.span.n ? null : span;
}
/** Ardour's Trim End to Next / Trim Start to Previous: each selected clip meets its neighbor in the lane. */
function trimToNeighbor(which: "next" | "prev") {
  if (!canEdit()) return;
  const sel = movable(clipsHere(false));
  if (!sel.length) { toast(`Select clips first: each one's ${which === "next" ? "end meets the next clip" : "start meets the clip before it"}.`); return; }
  let short = 0;
  const list = sel.flatMap((c) => {
    const mates = model.lane(c.span.t, c.lane); // the clip's own lane (the track's main lane or its take lane), by time
    if (which === "next") {
      const to = mates.nextStart(c.span.s);
      if (!Number.isFinite(to)) return [];
      const span = spanTo(c, c.span.s, to);
      if (span && span.s + model.lengthTicks({ ...c, span }) < to - 1) short++;
      return span ? [{ id: c.id, span }] : [];
    }
    const to = mates.endBefore(c.span.s);
    if (!Number.isFinite(to)) return [];
    const span = spanTo(c, to, clipEnd(c));
    if (span && span.s > to + 1) short++;
    return span ? [{ id: c.id, span }] : [];
  });
  if (!list.length) { toast(`No ${which === "next" ? "next" : "earlier"} clip to meet, or the clips already touch it.`); return; }
  setSpans(list);
  toast(`Trimmed ${plural(list.length, "clip")} to ${which === "next" ? "the next clip" : "the clip before"}${short ? `; ${short === 1 ? "1 ran" : `${short} ran`} out of audio first` : ""}.`);
}
/** Ardour's Close Gaps: each selected clip reaches the next selected one in its lane, then a crossfade where they meet. */
function closeGaps() {
  if (!canEdit()) return;
  const sel = movable(clipsHere(false));
  const lanes = new Map<string, Clip[]>();
  for (const c of sel) { const k = `${c.span.t}/${c.lane ?? ""}`; lanes.set(k, [...(lanes.get(k) ?? []), c]); }
  const list: { id: string; span: Span }[] = [];
  for (const cs of lanes.values()) {
    cs.sort((a, b) => a.span.s - b.span.s);
    for (let i = 0; i + 1 < cs.length; i++) {
      const a = cs[i], b = cs[i + 1], gap = b.span.s - clipEnd(a);
      if (Math.abs(gap) < 1) continue;
      let span = spanTo(a, a.span.s, b.span.s);
      // The first clip's file ends too soon: the next one reaches back instead.
      if (!span || Math.abs(span.s + model.lengthTicks({ ...a, span }) - b.span.s) > 1) {
        const back = spanTo(b, clipEnd(a), clipEnd(b));
        if (back && Math.abs(back.s - clipEnd(a)) <= 1) { list.push({ id: b.id, span: back }); span = null; }
      }
      if (span) list.push({ id: a.id, span });
    }
  }
  if (!list.length) { toast("Select two or more clips on a track with gaps between them: Close Gaps makes each meet the next."); return; }
  undo.step("Close Gaps", () => { setSpans(list); crossfade(); });
  toast(`Closed ${plural(list.length, "gap")} with ${XFADE_MS} ms crossfades. ${keyLabel("Mod+Z")} opens them again.`);
}
/** Ardour's Snap Regions to Grid: the selected clips' starts move to the nearest grid line (the beat with Snap off). */
function quantizeStarts() {
  if (!canEdit()) return;
  const sel = movable(clipsHere(false));
  if (!sel.length) { toast("Select clips first: their starts move to the nearest grid line."); return; }
  const grid = (t: number) => (snapTicks() ? snap(t) : Math.max(0, Math.round(t / model.beatTicksAt(t)) * model.beatTicksAt(t)));
  const moves = sel.flatMap((c) => { const s = grid(c.span.s); return s !== c.span.s ? [{ id: c.id, span: { ...c.span, s } }] : []; });
  if (!moves.length) { toast("The clips already start on the grid."); return; }
  select([...placeFollowing(moves), ...sel.filter((c) => !moves.some((m) => m.id === c.id)).map((c) => c.id)]);
  toast(`Moved ${plural(moves.length, "clip start")} to the ${snapTicks() ? "grid" : "nearest beat"}.`);
}
/** Ardour's Normalize: clip gain so each clip (or the loudest of them) peaks at a target. One undo step. */
async function normalize() {
  if (!canEdit()) return;
  const sel = clipsHere(false).filter((c) => !!c.blob);
  if (!sel.length) { toast("Select clips first: Normalize sets their clip gain so they peak at a level you type."); return; }
  const a = await askForm({
    title: sel.length === 1 ? "Normalize Clip" : `Normalize ${sel.length} Clips`,
    message: "Sets clip gain; the audio file stays as it is.",
    fields: [{ id: "peak", label: "Peak level (dBFS)", value: normTarget }],
    choice: sel.length > 1 ? { label: "Level", value: normEach ? "each" : "all", options: [
      { id: "each", label: "Each clip to this peak" }, { id: "all", label: "Loudest clip to this peak, the others keep their balance" }] } : undefined,
    ok: "Normalize",
  });
  if (!a) return;
  const target = Number(a.fields.peak.replace(",", ".").replace(/db(fs)?$/i, "").trim());
  if (!Number.isFinite(target) || target > 0 || target < -60) { toast("Type a peak level from -60 to 0 dBFS, such as -1."); return; }
  normTarget = a.fields.peak; normEach = a.choice !== "all";
  let peaks: number[];
  try { peaks = await clipPeaks(toolDeps, sel); } catch (e) { toast((e as Error).message); return; }
  if (!peaks.some(Number.isFinite)) { toast("Those clips are silent: there's nothing to normalize."); return; }
  const gains = normalGains(sel, peaks, target, normEach);
  undo.step("Normalize", () => sel.forEach((c, i) => { if (gains[i] !== c.gainDb) model.setClip(c.id, { gainDb: gains[i] }); }));
  toast(sel.length === 1 ? `Clip gain ${fmtDb(gains[0])}: the clip peaks at ${target} dBFS.` : `Normalized ${sel.length} clips to ${target} dBFS${normEach ? " each" : " at the loudest"}.`);
}
let normTarget = "-1", normEach = true;
const fmtDb = (db: number) => `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
/**
 * Ardour's Loudness Analysis: the mix of the range (the selected clips, the loop, or the whole song)
 * rendered offline, as an export makes it, and its loudness shown. Nothing changes: Main has no default processing.
 */
let measuring = false;
async function measureLoudness() {
  if (measuring) return;
  const sel = model.clips().filter((c) => st.selection.includes(c.id));
  const r: [number, number] | null = st.range ? [st.range.s, st.range.e]
    : sel.length ? [Math.min(...sel.map((c) => c.span.s)), Math.max(...sel.map((c) => c.span.s + model.lengthTicks(c)))]
    : st.loop.e > st.loop.s ? [st.loop.s, st.loop.e] : null;
  if (!model.clips().length) { toast("There's nothing to measure yet: add audio first."); return; }
  const printing = chains(model).length > 0 && bridge.state === "ready";
  measuring = true;
  try {
    toast("Measuring the loudness…");
    const res = await renderExport({ model, media, engine, bridge, user: sync.user, project: projectName(), projectId: project },
      { kind: "mix", mode: "mixing", format: "float32", tracks: [], range: r ? "bars" : "song", bars: r ?? undefined,
        plugins: printing ? "printed" : "off", tail: "none", notes: "", gainDb: new Map(), measure: true },
      (d) => toast(`Measuring the loudness… ${Math.round(d * 100)}%`), new AbortController().signal);
    const l = res.loudness, where = r ? `${fmtPos(r[0])} to ${fmtPos(r[1])}` : "The whole project";
    lastLoudness = l;
    toast(`Measured the loudness: ${fmtLoud(l.lufs, "LUFS")} integrated.`); // replaces the progress toast
    const skipped = chains(model).length > 0 && !printing ? `\nTracks use plug-ins and ${BRIDGE} isn't connected, so this is without them.` : "";
    await askConfirm({ title: "Loudness", ok: "Done", cancel: null, message:
      `${where}, as an export of the mix makes it.\nIntegrated: ${fmtLoud(l.lufs, "LUFS")}\nTrue peak: ${fmtLoud(l.truePeak, "dBTP")}\nLoudness range: ${l.lra.toFixed(1)} LU\nSample peak: ${fmtLoud(l.samplePeak, "dBFS")}${skipped}` });
  } catch (e) {
    toast(`Couldn't measure the loudness: ${e instanceof Error ? e.message : String(e)}.`);
  } finally { measuring = false; }
}
/** The last Measure Loudness result (tests). */
let lastLoudness: { lufs: number; truePeak: number; lra: number; samplePeak: number } | null = null;
/**
 * Ardour's Remove Gaps: where nothing plays on the tracks for longer than a
 * threshold, the time comes out down to a gap you choose. A range limits it
 * to its tracks and time; else the selected tracks, or every track. On every
 * track the sections and automation move too (Delete Time), else only those
 * tracks' clips (Delete and Close Gap). One undo step.
 */
async function removeGaps() {
  if (!canEdit()) return;
  const r = st.range, all = model.tracks().filter(holdsClips).map((t) => t.id);
  const eligible = new Set(all);
  const picked = (r ? r.tracks : selectedTracks().filter((t) => t !== "master")).filter((t) => eligible.has(t));
  const tracks = r || selectedTracks().filter((t) => t !== "master").length ? picked : all;
  if (!tracks.length) { toast("Pick tracks with clips to remove gaps from."); return; }
  const a = await askForm({
    title: "Remove Gaps",
    message: `${r ? "In the selection" : "Across the project"} on ${all.every((t) => tracks.includes(t)) ? "every track" : tracksText(tracks.length)}: where nothing plays for longer than the first time, the gap shrinks to the second. ${all.every((t) => tracks.includes(t)) ? "Sections and automation move with it." : "Only these tracks move."}`,
    fields: [{ id: "over", label: "Gaps longer than (seconds)", value: gapOver }, { id: "leave", label: "Shrink them to (seconds)", value: gapLeave }],
    ok: "Remove Gaps",
  });
  if (!a) return;
  const over = Number(a.fields.over.replace(",", ".")), leave = Number(a.fields.leave.replace(",", "."));
  if (!(over > 0) || !(leave >= 0) || leave >= over) { toast("Type two times in seconds, the second smaller, such as 1 and 0.3."); return; }
  gapOver = a.fields.over; gapLeave = a.fields.leave;
  const on = new Set(tracks), lo = r?.s ?? 0, hi = r?.e ?? Infinity;
  const spans = model.clips().filter((c) => on.has(c.span.t) && !c.mute).map((c) => [c.span.s, clipEnd(c)] as const)
    .filter(([s, e]) => e > lo && s < hi).sort((x, y) => x[0] - y[0]);
  const gaps: [number, number][] = [];
  let end = r ? lo : spans[0]?.[0] ?? 0;
  for (const [s, e] of spans) {
    if (s > end) gaps.push([end, Math.min(s, hi)]);
    end = Math.max(end, e);
  }
  if (r && end < hi) gaps.push([end, hi]);
  const secs = (t: number, sec: number) => model.ticksFor(t, model.rate() * sec);
  const cut = gaps.filter(([s, e]) => e - s > secs(s, over)).map(([s, e]) => [s + secs(s, leave), e] as const).filter(([s, e]) => e - s >= 1);
  if (!cut.length) { toast(`No gaps longer than ${over} s ${r ? "in the selection" : "on those tracks"}.`); return; }
  const whole = all.length > 0 && all.every((t) => on.has(t)); // the same tracks as the whole song, not just as many
  undo.step("Remove Gaps", () => {
    for (const [s, e] of [...cut].reverse()) { if (whole) model.deleteTime(s, e); else model.deleteTimeOn(tracks, s, e); }
  });
  const gone = cut.reduce((n, [s, e]) => n + e - s, 0);
  if (r) select([], { ...r, e: Math.max(r.s + 1, r.e - gone) }); else select([]);
  toast(`Removed ${plural(cut.length, "gap")}, ${(model.ticksToFrames(gone) / model.rate()).toFixed(1)} s in all. ${keyLabel("Mod+Z")} puts ${cut.length === 1 ? "it" : "them"} back.`);
}
let gapOver = "1", gapLeave = "0.3";
/** Ardour's Select All After Edit Point: the clips that start at or after the insert line, on the selected tracks or every track. */
function selectAfter() {
  const at = editPoint(), tracks = selectedTracks().filter((t) => t !== "master");
  scene = buildScene();
  const keys = scene.clips.filter((c) => c.editable && c.s >= at - 0.5 && (!tracks.length || tracks.includes(rows[c.row]?.trackId ?? ""))).map((c) => c.key);
  select(keys);
  toast(keys.length ? `Selected ${plural(keys.length, "clip")} from ${fmtPos(at)} on ${tracks.length ? tracksText(tracks.length) : "every track"}.` : `No clips start after ${fmtPos(at)}.`);
}
/** Ardour's Move Selected Tracks Up/Down (Option+Cmd+Up/Down): the selected tracks swap with the one above or below. */
function moveTracksBy(dir: -1 | 1) {
  if (!canEdit()) return;
  const sel = selectedTracks().filter((t) => t !== "master" && model.track(t)?.kind === "audio");
  if (!sel.length) { toast("Select a track first: Option+Cmd+Up and Down move it."); return; }
  const parent = model.track(sel[0])?.parent ?? null;
  const sibs = model.tracks().filter((t) => (t.parent ?? null) === parent && (t.kind === "audio")).map((t) => t.id);
  const idx = sel.filter((t) => (model.track(t)?.parent ?? null) === parent).map((t) => sibs.indexOf(t)).filter((i) => i >= 0).sort((a, b) => a - b);
  if (!idx.length || (dir < 0 ? idx[0] === 0 : idx[idx.length - 1] === sibs.length - 1)) return;
  // Each selected track swaps with its unselected neighbor, inside its group.
  const order = dir < 0 ? idx : [...idx].reverse(), picked = new Set(idx);
  undo.step(sel.length > 1 ? "Move Tracks" : "Move Track", () => {
    for (const i of order) {
      const j = i + dir;
      if (j < 0 || j >= sibs.length || picked.has(j)) continue;
      const me = sibs[i], other = sibs[j];
      if (dir < 0) model.moveTrack(me, other); else model.moveTrack(other, me);
      sibs[i] = other; sibs[j] = me;
      picked.delete(i); picked.add(j);
    }
  });
  reveal(sel[0], null);
  invalidate();
}
/** Pro Tools' Shuffle (Shift+Delete): the range's time comes out of its tracks only, their later clips moving up. */
function shuffleDelete() {
  const r = st.range;
  if (!r) { toast("Select a range first: Delete and Close Gap takes its time out of those tracks."); return; }
  if (!canEdit()) return;
  model.deleteTimeOn(r.tracks, r.s, r.e);
  select([]);
  toast(`Deleted ${fmtPos(r.s)} to ${fmtPos(r.e)} on ${tracksText(r.tracks.length)} and closed the gap. ${keyLabel("Mod+Z")} brings it back.`);
}
function insertSilenceHere() {
  const r = st.range;
  if (!r || !canEdit()) return;
  model.insertTimeOn(r.tracks, r.s, r.e - r.s);
  select([], r);
  toast(`Inserted ${fmtBars(r.e - r.s, model.ticksPerBar(), (PPQ * 4) / model.sig()[1], true)} of silence on ${tracksText(r.tracks.length)}.`);
}
/** Control+P and Control+; (Pro Tools): the range, or the insert line, moves to the track above or below; with Shift the range takes it in. */
function rangeTrack(dir: -1 | 1, extend: boolean) {
  const order = trackRows(), r = st.range;
  if (r) {
    const idx = r.tracks.map((t) => order.findIndex((i) => rows[i].trackId === t)).filter((i) => i >= 0);
    if (!idx.length) return;
    let a = Math.min(...idx), b = Math.max(...idx);
    if (extend) { if (dir < 0) a = Math.max(0, a - 1); else b = Math.min(order.length - 1, b + 1); }
    else if (a + dir < 0 || b + dir >= order.length) return;
    else { a += dir; b += dir; }
    const tracks = order.slice(a, b + 1).map((i) => rows[i].trackId), next = { ...r, tracks };
    st.selectedTrack = dir < 0 || !extend ? tracks[0] : st.selectedTrack;
    st.trackSel = tracks.length > 1 ? tracks : [];
    select(rangeClips(next).map((c) => c.id), next);
    reveal(dir < 0 ? tracks[0] : tracks[tracks.length - 1], null);
    return;
  }
  const row = markRow(), i = row ? order.findIndex((j) => rows[j].trackId === row.trackId) : -1;
  if (!mark || i < 0 || i + dir < 0 || i + dir >= order.length) return;
  const to = rows[order[i + dir]];
  mark = { tick: mark.tick, row: to.key };
  st.selectedTrack = to.trackId;
  reveal(to.trackId, null);
}
/**
 * Selection history (Pro Tools' Restore Last Selection, Ardour's selection
 * undo): Cmd+Option+Z steps back through earlier clip or range selections,
 * with Shift forward again. Mine only, 32 steps.
 */
type PastSel = { selection: string[]; range: LocalState["range"] };
const selBack: PastSel[] = [], selFwd: PastSel[] = [];
let selStepping = false;
function keepPrev(keys: string[], range: LocalState["range"]) {
  if (selStepping) return;
  const same = keys.join() === st.selection.join() && JSON.stringify(range) === JSON.stringify(st.range);
  if (same || (!st.selection.length && !st.range)) return;
  selBack.push({ selection: st.selection, range: st.range });
  if (selBack.length > 32) selBack.shift();
  selFwd.length = 0;
}
/** Puts a kept selection back, without clips that are gone; Restore Last Selection can go back to the one it replaces. */
function showSelection(p: PastSel) {
  const ids = new Set(model.clips().map((c) => c.id));
  const keys = p.selection.filter((k) => ids.has(k.split("@")[0]));
  if (keys.join() === st.selection.join() && JSON.stringify(p.range) === JSON.stringify(st.range)) return;
  select(keys, p.range);
  st.trackSel = p.range && p.range.tracks.length > 1 ? p.range.tracks : [];
}
function restoreSelection(dir: -1 | 1 = -1) {
  const from = dir < 0 ? selBack : selFwd, to = dir < 0 ? selFwd : selBack;
  const ids = new Set(model.clips().map((c) => c.id));
  const live = (p: PastSel) => ({ selection: p.selection.filter((k) => ids.has(k.split("@")[0])), range: p.range });
  let p: PastSel | undefined;
  while ((p = from.pop()) && !live(p).selection.length && !p.range); // skip selections whose clips are gone
  if (!p) { toast(dir < 0 ? "There is no earlier selection to go back to." : "There is no later selection to go forward to."); return; }
  if (st.selection.length || st.range) to.push({ selection: st.selection, range: st.range });
  const q = live(p);
  selStepping = true;
  try { select(q.selection, q.range); } finally { selStepping = false; }
  if (q.range) { st.trackSel = q.range.tracks.length > 1 ? q.range.tracks : []; reveal(q.range.tracks[0], q.range.s); }
  toast(`${dir < 0 ? "Earlier" : "Later"} selection (${dir < 0 ? selBack.length : selFwd.length} more ${dir < 0 ? "back" : "ahead"}).`);
}
/** Scrolls a track's row, and a tick if given, into view (C6). */
function reveal(trackId: string, tick: number | null) {
  scene = buildScene(); // rows for tracks that just came in
  const r = rows.find((x) => x.key === trackId);
  const b = mainBlock(), over = b && b.y + b.h > size.h - RULER_H;
  const h = size.h - RULER_H - (over && r?.kind !== "master" ? b.h : 0); // not behind Main
  if (r && r.y < st.scrollY) scrollYTo(r.y);
  else if (r && r.y + r.h > st.scrollY + h) scrollYTo(r.y + r.h - h);
  const w = size.w / st.pxPerTick;
  if (tick !== null && (tick < st.scrollTick || tick > st.scrollTick + w * 0.9)) st.scrollTick = Math.max(0, tick - w * 0.1);
  invalidate();
}
/** Ardour's Center Playhead: the playhead (the insert line while stopped) to the middle of the view, zoom kept. */
function centerPlayhead() {
  st.scrollTick = Math.max(0, playheadTick() - size.w / 2 / st.pxPerTick);
  invalidate(false);
}
function zoomTo(t0: number, t1: number) {
  noteZoom(true);
  zoomBack = { pxPerTick: st.pxPerTick, scrollTick: st.scrollTick, scrollY: st.scrollY };
  st.pxPerTick = clampZoom((size.w * 0.9) / Math.max(PPQ, t1 - t0));
  st.scrollTick = Math.max(0, t0 - (size.w * 0.05) / st.pxPerTick);
  invalidate(false);
}
function zoomToSelection() {
  const r = selectionRange() ?? (st.loop.e > st.loop.s ? [st.loop.s, st.loop.e] : null);
  if (r) zoomTo(r[0], r[1]);
}
function zoomOut() {
  const z = zoomHist.pop();
  if (!z) { toast("No earlier zoom to go back to."); return; }
  st.pxPerTick = z.pxPerTick; st.scrollTick = z.scrollTick; zoomNoted = 0; zoomBack = null;
  invalidate(false);
}
function fitSong() { zoomTo(0, Math.max(model.songEndTick(), 4 * model.ticksPerBar())); }
/** Pro Tools' Zoom Toggle (Control+E on a Mac): to the selection, and back. */
function zoomToggle() {
  if (!zoomBack) { zoomToSelection(); return; }
  noteZoom(true);
  Object.assign(st, zoomBack); zoomBack = null; invalidate(false);
}
/** H (Live's Optimize Arrangement Height): the tracks share the window's height. */
function fitTracks() {
  scene = buildScene();
  const tracks = rows.filter((r) => r.kind === "track"), used = tracks.reduce((a, r) => a + r.h, 0);
  const other = (rows.length ? rows[rows.length - 1].y + rows[rows.length - 1].h : 0) - used;
  if (used > 0) zoomTracks((size.h - RULER_H - other) / used);
  scrollYTo(0);
}
function stepSnap(dir: number) {
  const cur = st.snap === "off" ? lastSnap : st.snap, t = cur.endsWith("t");
  const list = t ? SNAPS_T : SNAPS, i = list.indexOf(cur);
  st.snap = list[Math.max(0, Math.min(list.length - 1, (i < 0 ? (t ? 3 : 4) : i) + dir))];
  ui.bump();
}
/** Alt+3: the grid in triplets, or straight again (Live's Cmd+3, which the browser takes for tabs). */
function toggleTriplet() {
  const cur = st.snap === "off" || st.snap === "frame" ? lastSnap : st.snap;
  st.snap = cur.endsWith("t") ? cur.slice(0, -1) : cur === "bar" ? "2t" : `${cur}t`;
  ui.bump();
}
function toggleSnap() {
  if (st.snap === "off") st.snap = lastSnap; else { lastSnap = st.snap; st.snap = "off"; }
  ui.bump();
}
/** L: loop the selection (Live's Cmd+L, which the browser takes); without one, loop on/off. */
/** Set Loop Start / Set Loop End at the insert line (the playhead while playing). */
function setLoopEdge(which: "start" | "end") {
  const L = st.loop, has = L.e > L.s, len = has ? L.e - L.s : 4 * model.ticksPerBar();
  const at = Math.max(0, Math.round(editPoint()));
  if (which === "start") st.loop = { ...L, s: at, e: has && L.e > at ? L.e : at + len };
  else if (at <= 0) return;
  else st.loop = { ...L, s: has && L.s < at ? L.s : Math.max(0, at - len), e: at };
  applyLoop();
  ui.bump();
}
function loopSelection() {
  const r = selectionRange();
  if (!r) { toggleLoop(); return; }
  st.loop = st.loop.on && st.loop.s === r[0] && st.loop.e === r[1] ? { ...st.loop, on: false } : { on: true, s: r[0], e: r[1] };
  applyLoop();
  ui.bump();
}
function newTrack() {
  if (!canEdit()) return;
  // Under the selected track (the last of several), as in Pro Tools; at the end with none.
  const sel = selectedTracks().filter((x) => { const t = model.track(x); return !!t && t.kind === "audio" && !t.vca; });
  st.selectedTrack = model.addTrack(`Audio ${model.tracks().length + 1}`, undefined, sel.at(-1) ?? null);
  st.trackSel = [];
  // Its name opens for typing, as the name field in Pro Tools' New Tracks; Enter keeps "Audio N".
  st.renaming = st.selectedTrack;
  const id = st.selectedTrack;
  reveal(id, null); // not behind a pinned Main
  ui.bump();
  requestAnimationFrame(() => reveal(id, null)); // again once heights that follow the headers have settled
}
/** Agents' edits of the last day nobody kept or reverted here (agentEdits.ts openAgentEdits). */
const recentAgentEdits = () => openAgentEdits(model.doc, project);
/** New MIDI Track (Leo 2026-11-28, piano roll stage 1): as New Audio Track, named "MIDI N". */
function newMidiTrack() {
  if (!canEdit()) return;
  const sel = selectedTracks().filter((x) => { const t = model.track(x); return !!t && t.kind === "audio" && !t.vca; });
  let id = "";
  undo.step("New MIDI Track", () => { id = model.addMidiTrack(`MIDI ${model.tracks().filter((t) => t.midi).length + 1}`, undefined, sel.at(-1) ?? null); });
  if (!id) return;
  st.selectedTrack = id;
  st.trackSel = [];
  st.renaming = id;
  reveal(id, null);
  ui.bump();
  requestAnimationFrame(() => reveal(id, null));
}
/**
 * Insert MIDI Clip (Live's, Cmd+Shift+M): an empty MIDI clip over the selected
 * time on each selected MIDI track, else one bar at the insert line on its
 * track, else at the playhead on the selected track. Double-clicking an empty
 * spot of a MIDI track does the same there.
 */
function insertMidiClip(at?: { track: string; tick: number }) {
  if (!canEdit()) return;
  const bar = model.ticksPerBar();
  const want: { track: string; s: number; e: number }[] = [];
  if (at) want.push({ track: at.track, s: at.tick, e: at.tick + bar });
  else if (st.range) for (const t of st.range.tracks) want.push({ track: t, s: st.range.s, e: st.range.e });
  else if (mark) { const r = rows.find((x) => x.key === mark!.row); if (r) want.push({ track: r.trackId, s: mark.tick, e: mark.tick + bar }); }
  else if (st.selectedTrack) { const s0 = snap(playheadTick()); want.push({ track: st.selectedTrack, s: s0, e: s0 + bar }); }
  const ok = want.filter((w) => model.track(w.track)?.midi && w.e > w.s);
  if (!ok.length) { toast("Insert MIDI Clip works on a MIDI track: Track › New MIDI Track makes one."); return; }
  const made: string[] = [];
  undo.step(ok.length > 1 ? "Insert MIDI Clips" : "Insert MIDI Clip", () => {
    for (const w of ok) { const id = model.addMidiClip({ track: w.track, tick: w.s, ticks: w.e - w.s }, false); if (id) made.push(id); }
    model.doc.commit();
  });
  if (!made.length) return;
  st.selection = made;
  st.range = null;
  st.fx = false; st.process = false; st.detailHidden = false;
  sync.setPresence({ sel: st.selection });
  invalidate();
}
/** Deletes the selected tracks (Logic's Cmd+Delete), one undo step. */
function deleteTracks(ids = selectedTracks()) {
  const list = ids.filter((x) => x !== "master" && model.track(x));
  if (!list.length || !canEdit()) return;
  const first = model.track(list[0])!;
  undo.step(list.length > 1 ? "Delete Tracks" : "Delete Track", () => { for (const id of list) if (model.track(id)) model.deleteTrack(id); });
  st.selectedTrack = null;
  st.trackSel = [];
  toast(`Deleted ${list.length === 1 ? `${first.name}${first.group ? " and its tracks" : ""}` : `${list.length} tracks`}. ${keyLabel("Mod+Z")} brings ${list.length === 1 && !first.group ? "it" : "them"} back.`);
  invalidate();
}
/** Pro Tools' Duplicate Track (Track menu, Option+Shift+D): a copy under it, selected (Model.duplicateTrack). */
function duplicateTrack(id = st.selectedTrack) {
  const t = id ? model.tracks().find((x) => x.id === id) : undefined;
  if (!t || !canEdit()) return;
  const nid = model.duplicateTrack(t.id);
  if (!nid) return;
  st.selectedTrack = nid;
  st.trackSel = [];
  invalidate();
  ui.bump();
  toast(`Duplicated ${t.name}. ${keyLabel("Mod+Z")} takes the copy away.`);
}

// ---------- Tracks from another song (./trackCopy.ts) ----------
// Bring Back Tracks… (a version of this project), Import Tracks… (another
// project) and Save as New Project…: one picker, one copier.
const pickSet = (patch: Partial<PickState>) => { if (pick) { pick = { ...pick, ...patch }; ui.bump(); } };
/** Bring Back Tracks… on a version card (History) or the Preview banner: the version's tracks, the ones deleted since ticked. */
async function bringBack(versionId: string) {
  if (!canEdit()) { toast("Only people who can edit can bring tracks back."); return; }
  const list = collab?.versions.length ? collab.versions
    : await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply }).then((r) => r.versions).catch(() => []);
  const v = list.find((x) => x.id === versionId);
  const vname = v?.name ?? (v ? whenAt(v.at) : "that version");
  const who = v?.authors.length ? `, saved by ${v.authors.join(", ")}` : "";
  pick = { kind: "version", title: `Bring Back Tracks from “${vname}”`, sub: `${v ? whenAt(v.at) : ""}${who}. The rest of the project stays as it is now.`.replace(/^\. /, ""),
    rows: null, on: [], place: "time", busy: false, error: "" };
  pickSrc = null;
  ui.bump();
  try {
    const src = await versionSong(project, versionId, sync.user);
    if (!pick || pick.kind !== "version") return;
    const rows = pickRows(src, model);
    pickSrc = { model: src, project, name: vname };
    pickSet({ rows, on: rows.filter((r) => r.since === "deleted").map((r) => r.id) });
  } catch { pickSet({ error: "Couldn't load that version. Try again in a moment." }); }
}
/** Import Tracks… from a project's menu: its tracks, none ticked. */
async function importFrom(from: string, name: string) {
  if (!canEdit()) { toast("Only people who can edit can import tracks."); return; }
  if (from === project) { toast("That's this project. Duplicate Track copies a track here."); return; }
  // Lock to This Mac (cloud upload pick 8): its audio never goes into a project that's online.
  if (isLocked(from) && !isLocalProject(project)) { toast(`“${name}” is locked to this Mac, so its tracks can't go into a shared project.`); return; }
  pick = { kind: "project", title: `Import Tracks from “${name}”`, sub: "", rows: null, on: [], place: "time", busy: false, error: "" };
  pickSrc = null;
  ui.bump();
  try {
    const src = await projectSong(from, sync.user);
    if (!pick || pick.kind !== "project") return;
    pickSrc = { model: src, project: from, name };
    pickSet({ rows: pickRows(src) });
  } catch { pickSet({ error: `Couldn't load “${name}”. Try again in a moment.` }); }
}
/** Import Tracks (Option+Shift+I) with no project picked: the list of mine and shared ones first. */
async function importTracksKey() {
  if (!canEdit()) return;
  pick = { kind: "project", title: "Import Tracks", sub: "From which project?", rows: null, on: [], place: "time", busy: false, error: "", projects: null };
  pickSrc = null;
  ui.bump();
  try {
    const get = async (f: string) => (await api(`/v1/projects?filter=${f}`, { schema: projectsReply })).projects;
    const all = [...await get("mine"), ...await get("shared")].filter((p) => p.id !== project);
    pickSet({ projects: all.map((p) => ({ id: p.id, name: p.name })) });
  } catch { pickSet({ projects: [], error: "Couldn't load your projects." }); }
}
async function pickGo() {
  const p = pick, s = pickSrc;
  if (!p || !s || p.busy || !p.on.length || !canEdit()) return;
  pickSet({ busy: true, error: "" });
  const release = holdReload("Import Tracks");
  const dest = model; // the project the media is made ready for
  try {
    const missing = await readyHere(s.model, p.on, s.project, project);
    if (model !== dest) { pickSet({ busy: false, error: "Another project opened meanwhile. Nothing was imported." }); return; }
    const ids = s.model.tracks().filter((t) => p.on.includes(t.id)).map((t) => t.id);
    // At the Insert Line: the first clip of the lot starts there.
    let shift = 0;
    if (p.kind === "project" && p.place === "insert") {
      const first = Math.min(...s.model.clips().filter((c) => ids.includes(c.span.t) && !c.lane).map((c) => c.span.s));
      if (Number.isFinite(first)) shift = st.stopTick - first;
    }
    let made: string[] = [], lost = 0;
    const name = p.kind === "version" ? "Bring Back Tracks" : "Import Tracks";
    undo.step(name, () => {
      const r = model.copyTracksFrom(s.model, { ids, shift, after: st.selectedTrack && st.selectedTrack !== "master" ? st.selectedTrack : null,
        suffix: p.kind === "version" ? ` (${s.name})` : "" });
      made = r.tracks; lost = r.lostSends;
    });
    pick = null; pickSrc = null;
    if (made.length) { st.selectedTrack = made[0]; st.trackSel = made.length > 1 ? made : []; }
    const what = `${made.length === 1 ? "1 track" : `${made.length} tracks`}`;
    toast(`${p.kind === "version" ? `Brought back ${what} from “${s.name}”` : `Imported ${what} from “${s.name}”`}.`
      + (lost ? ` ${lost === 1 ? "A send had" : `${lost} sends had`} no return to go to (4 at most).` : "")
      + (missing ? ` ${missing === 1 ? "1 audio file isn't" : `${missing} audio files aren't`} ready in that project yet.` : "")
      + ` ${keyLabel("Mod+Z")} takes ${made.length === 1 ? "it" : "them"} away.`);
    invalidate();
    ui.bump();
    if (made[0]) requestAnimationFrame(() => reveal(made[0], null));
  } catch {
    pickSet({ busy: false, error: "That didn't work. Check your connection and try again." });
  } finally { release(); }
}
/** Save as New Project… in the track headers' menu: the selected tracks, or the one right-clicked. */
function saveAsProject(id: string) {
  if (!canEdit()) return;
  const sel = selectedTracks().includes(id) ? selectedTracks() : [id];
  const tracks = model.tracks().filter((t) => sel.includes(t.id) && holdsClips(t));
  if (!tracks.length) { toast("Pick audio tracks to make a project from."); return; }
  const names = tracks.map((t) => t.name);
  const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}` : names[0];
  const rets = model.returns().map((r, i) => ({ r, i })).filter(({ r }) => tracks.some((t) => t.sends[r.id] || t.out === r.id));
  const retText = rets.length ? `, with ${rets.map(({ i }) => `Return ${returnLetter(i)}`).join(" and ")} ${tracks.length === 1 ? "it sends" : "they send"} to` : "";
  const r = st.range && st.range.e > st.range.s ? st.range : null;
  const map = model.tempoMap(), a = Math.floor(map.barAt(r?.s ?? 0) + 1e-9) + 1, b = Math.max(a, Math.ceil(map.barAt(r?.e ?? 0) - 1e-9));
  saveAs = { name: `${projectName()} ${tracks.length === 1 ? tracks[0].name : "tracks"}`.slice(0, 80), tracks: tracks.map((t) => t.id),
    summary: `${list}${retText}.`, range: r ? [r.s, r.e] : null, rangeText: a === b ? `bar ${a}` : `bars ${a} to ${b}`,
    onlyRange: !!r, comments: false, busy: false, error: "" };
  ui.bump();
}
async function createFromTracks() {
  const s = saveAs;
  if (!s || s.busy || !s.name.trim()) return;
  saveAs = { ...s, busy: true, error: "" };
  ui.bump();
  try {
    await Promise.all([sync.flush(), collab?.flushComments()]); // the new project reads this song and its comments from the api
    const made = await api("/v1/projects", { method: "POST", body: { name: s.name.trim() }, schema: createdReply });
    location.assign(projectUrl(made.id, { from: project, tracks: s.tracks.join(","),
      ...(s.range && s.onlyRange ? { range: `${Math.round(s.range[0])},${Math.round(s.range[1])}` } : {}), ...(s.comments ? { comments: "1" } : {}) }));
  } catch (e) {
    const waitlist = e instanceof ApiError && e.status === 403;
    saveAs = { ...s, busy: false, error: waitlist ? "You're on the waitlist, so you can't make projects yet." : "Couldn't make the project. Try again." };
    ui.bump();
  }
}
/** A project made with Save as New Project (?from=…): its tracks come in once, when it first opens. */
async function startFromTracks() {
  const from = params.get("from"), ids = (params.get("tracks") ?? "").split(",").filter(Boolean);
  if (!from || !ids.length || version || REVIEW) return;
  const rp = (params.get("range") ?? "").split(",").map(Number);
  const range: [number, number] | null = rp.length === 2 && rp.every(Number.isFinite) && rp[1] > rp[0] ? [rp[0], rp[1]] : null;
  const clean = () => { const u = new URL(location.href); for (const k of ["from", "tracks", "range", "comments"]) u.searchParams.delete(k); history.replaceState(history.state, "", u); };
  // Once: the song says where it came from; a reload of this address does nothing more.
  if (doc.getMap("meta").get("madeFrom") || !canEdit()) { clean(); return; }
  toast("Bringing in the tracks…");
  const release = holdReload("Save as New Project");
  const dest = model;
  try {
    const src = await projectSong(from, sync.user);
    const comments = params.get("comments") === "1" ? await projectComments(from).catch(() => null) : null;
    const missing = await readyHere(src, ids, from, project, comments ? voiceHashes(comments) : []);
    if (model !== dest) return; // another project opened while the media was made ready: it isn't this one's to fill
    let res: ReturnType<Model["copyTracksFrom"]> | null = null;
    undo.step("Save as New Project", () => {
      model.startFrom(src, range);
      res = model.copyTracksFrom(src, { ids, range, groups: true });
      doc.getMap("meta").set("madeFrom", { project: from, at: Date.now() });
      doc.commit();
    });
    const r = res as ReturnType<Model["copyTracksFrom"]> | null;
    for (let i = 0; comments && !collab && i < 50; i++) await new Promise((ok) => setTimeout(ok, 200)); // the comments doc opens after the song
    const brought = comments && r && collab ? collab.bringComments(comments, r.trackMap, r.clipMap, range) : 0;
    clean();
    const n = r?.tracks.length ?? 0;
    toast(`Made from the other project: ${n === 1 ? "1 track" : `${n} tracks`}${brought ? ` and ${brought === 1 ? "1 comment" : `${brought} comments`}` : ""}.`
      + (missing ? ` ${missing === 1 ? "1 audio file isn't" : `${missing} audio files aren't`} ready there yet.` : ""));
    invalidate();
    ui.bump();
  } catch {
    toast("Couldn't bring the tracks in. Reload this page to try again.");
  } finally { release(); }
}
/** Adds a section and opens its name for typing, as Logic does with a new marker. */
function addSection(tick: number) {
  if (!canEdit()) return;
  const id = model.addMarker(tick, SECTION_NAMES[model.markers().length % SECTION_NAMES.length]);
  // While playing, as Pro Tools' auto-named markers: no name field to catch the next key (Space to stop).
  if (engine.playing()) invalidate(); else renameSection(id);
}
// ---------- Ardour's section edits (Leo 2026-10-29): a section is its marker up to the next one, on every track ----------

/** A section's time: the last one ends at the song's end, on a whole bar. */
function sectionTime(key: string): { s: number; e: number; m: Marker } | null {
  const sec = model.sections().find((x) => x.key === key), m = model.markers().find((x) => x.id === key);
  if (!sec || !m) return null;
  const e = Number.isFinite(sec.end) ? sec.end : model.tempoMap().tickOfBar(Math.ceil(model.tempoMap().barAt(Math.max(model.songEndTick(), sec.start + 1)) - 1e-9));
  return e > sec.start ? { s: sec.start, e, m } : null;
}
/** Duplicate Section: a copy of the section right after it, everything later moves on. One undo step. */
function duplicateSection(key: string) {
  const x = sectionTime(key);
  if (!x || !canEdit()) return;
  undo.step("Duplicate Section", () => model.copySongRange(x.s, x.e, x.e, x.m));
  toast(`Duplicated “${x.m.name}”: the copy follows it and the rest of the project moved later. ${keyLabel("Mod+Z")} takes it out.`);
}
/** Moves a section's time to `to` (a section start or the song's end), on every track. One undo step. */
function moveSectionTo(key: string, to: number) {
  const x = sectionTime(key);
  if (!x || !canEdit() || (to >= x.s && to <= x.e)) return;
  const len = x.e - x.s;
  undo.step("Move Section", () => {
    model.copySongRange(x.s, x.e, to, x.m);
    const s = x.s >= to ? x.s + len : x.s;
    model.deleteSongRange(key, s, s + len);
  });
  toast(`Moved “${x.m.name}” with every track's clips and automation. ${keyLabel("Mod+Z")} puts it back.`);
}
/** Option-drag in the Sections list (Ardour's copy): a copy of the section at `to`, everything from there moves later. */
function copySectionTo(key: string, to: number) {
  const x = sectionTime(key);
  if (!x || !canEdit() || (to > x.s && to < x.e)) return;
  undo.step("Copy Section", () => model.copySongRange(x.s, x.e, to, x.m));
  toast(`Copied “${x.m.name}” with every track's clips and automation; the rest of the project moved later. ${keyLabel("Mod+Z")} takes it out.`);
}
/** Move Section Earlier or Later: it swaps places with the section before or after it. */
function moveSection(key: string, dir: -1 | 1) {
  const list = model.sections().filter((x) => x.key !== "all");
  const i = list.findIndex((x) => x.key === key);
  if (i < 0) return;
  if (dir < 0) { if (i > 0) moveSectionTo(key, list[i - 1].start); return; }
  const next = list[i + 1] && sectionTime(list[i + 1].key);
  if (next) moveSectionTo(key, next.e);
}
/** Delete Section and Its Time: the section's time comes out of the whole song and the rest moves up. */
function deleteSectionTime(key: string) {
  const x = sectionTime(key);
  if (!x || !canEdit()) return;
  undo.step("Delete Section and Its Time", () => model.deleteSongRange(key, x.s, x.e));
  toast(`Deleted “${x.m.name}” and its time: the rest of the project moved up. ${keyLabel("Mod+Z")} brings it back.`);
}
// Names are edited in place on the timeline, never in a browser dialog.
function renameSection(id: string) {
  const m = model.markers().find((x) => x.id === id);
  if (!m || !canEdit()) return;
  const x = (m.tick - st.scrollTick) * st.pxPerTick;
  editInPlace({ key: `section:${id}`, x: Math.max(0, x), y: 1, w: 140, h: 16, value: m.name, commit: (name) => model.setMarker(id, { name }) });
}
function renameClip(id: string) {
  const c = scene.clips.find((x) => x.clipId === id && x.editable);
  const r = c && rows[c.row];
  if (!c || !r || !canEdit()) return;
  const x0 = Math.max(0, (c.s - st.scrollTick) * st.pxPerTick), x1 = Math.min(size.w, (c.e - st.scrollTick) * st.pxPerTick);
  editInPlace({ key: `clip:${id}`, x: x0, y: rowTop(view(), r), w: Math.max(140, Math.min(260, x1 - x0)), h: 16, value: c.name,
    commit: (name) => model.setClip(id, { name }) });
}
function editInPlace(e: NonNullable<LocalState["inlineEdit"]>) { closeMenu(); st.inlineEdit = e; ui.bump(); }
// A return too: the track menu's Mute and Solo run these commands on a return.
const selected = () => model.track(st.selectedTrack);

// ---------- Racks (Track View's device groups, model.ts FxRack) ----------

/** The track whose devices Track View shows, when it is open. */
const fxTrack = () => (st.fx && !st.detailHidden
  ? (st.selectedTrack === "master" ? model.masterTrack() ?? undefined : model.track(st.selectedTrack)) : undefined);
/** The slots a selection (or one unit) stands for, in chain order: a rack stands for its slots. */
function fxUnits(t: Track, units: string[]) {
  return t.fx.filter((s) => units.includes(s.key) || (!!s.rack && units.includes(`rack:${s.rack}`)));
}
function groupFx(only?: string) {
  const t = fxTrack();
  if (!t || !canEdit()) return;
  const slots = fxUnits(t, only && !st.fxSel.includes(only) ? [only] : st.fxSel);
  const id = slots.length ? model.groupFx(t.id, slots.map((s) => s.key)) : null;
  if (id) { st.fxSel = [`rack:${id}`]; ui.bump(); }
}
function ungroupFx(only?: string) {
  const t = fxTrack();
  if (!t || !canEdit()) return;
  const slots = fxUnits(t, only && !st.fxSel.includes(only) ? [only] : st.fxSel);
  const racks = new Set(slots.map((s) => s.rack).filter((r): r is string => !!r));
  for (const r of racks) model.ungroupFx(t.id, r);
  if (racks.size) { st.fxSel = t.fx.filter((s) => s.rack && racks.has(s.rack)).map((s) => s.key); ui.bump(); }
}
const fxGrouping = () => !!fxTrack() && st.fxSel.length > 0;
const fxUngrouping = () => { const t = fxTrack(); return !!t && fxUnits(t, st.fxSel).some((s) => s.rack); };
/** Cmd+G on tracks: a group track (Logic's summing stack) with the selected tracks in it. */
/** The selected MIDI tracks that could become pads (Combine into Kit). */
function kitPicks(): string[] {
  return selectedTracks().filter((x) => { const t = model.track(x); return !!t?.midi && !t.group && !t.vca && !model.kitSources(x).length; });
}
function groupSelectedTracks() {
  const ids = selectedTracks().filter((x) => model.track(x)?.kind === "audio" && !model.track(x)?.vca);
  if (!ids.length || !canEdit()) return;
  const id = model.groupTracks(ids, `Group ${model.tracks().filter((t) => t.group).length + 1}`);
  if (!id) return;
  st.trackSel = [];
  st.selectedTrack = id;
  st.closedGroups.delete(id);
  toast(`Grouped ${ids.length} track${ids.length === 1 ? "" : "s"}. ${keyLabel("Mod+Shift+G")} ungroups them.`);
  invalidate();
}
function ungroupSelected() {
  const g = model.track(st.selectedTrack);
  if (!g?.group || !canEdit()) return;
  const first = g.id === st.selectedTrack ? model.members(g.id)[0] : null;
  model.ungroup(g.id);
  st.selectedTrack = first;
  invalidate();
}
/** A mix group (Pro Tools) of the selected tracks, or the clicked one. */
function newMixGroup(id = st.selectedTrack) {
  if (!id || !canEdit()) return;
  const ids = (selectedTracks().includes(id) ? selectedTracks() : [id]).filter((x) => model.track(x)?.kind === "audio" && !model.track(x)?.vca);
  const n = model.mixGroups().length + 1;
  if (model.addMixGroup(ids, `Mix ${n}`)) {
    st.trackSel = ids.length > 1 ? ids : [];
    toast(`Mix ${n}: volume, mute, solo and selection of ${ids.length === 1 ? "its track" : `its ${ids.length} tracks`} move together.`);
    invalidate();
  }
}
/** A VCA (Pro Tools' VCA Master) for the selected tracks, or the clicked one. */
function newVca(id = st.selectedTrack) {
  if (!id || !canEdit()) return;
  const ids = (selectedTracks().includes(id) ? selectedTracks() : [id]).filter((x) => model.track(x)?.kind === "audio" && !model.track(x)?.vca);
  const v = model.addVca(ids, `VCA ${model.tracks().filter((t) => t.vca).length + 1}`);
  if (!v) return;
  st.trackSel = [];
  st.selectedTrack = v;
  toast(`${model.track(v)?.name} moves the volume, mute and solo of ${ids.length === 1 ? "its track" : `its ${ids.length} tracks`}.`);
  invalidate();
}
const hasClips = () => clipIds().length > 0;
const hasSel = () => hasClips() || !!st.range;
const audioTrackSelected = () => !!st.selectedTrack && model.tracks().some((t) => t.id === st.selectedTrack && !t.group && !t.vca);

// ---------- Clip Mute, color, Reverse, Consolidate (./clipTools.ts) ----------

const toolDeps = { get model() { return model; }, get media() { return media; }, engine, get undo() { return undo; }, bridge };
/** The clips Reverse and Mute act on: the selected ones, or with a range, the pieces in it (split off first). */
function clipsHere(splitRange: boolean): Clip[] {
  const r = st.range;
  if (!r) return selectedClips().filter((c) => !c.lane);
  if (splitRange && canEdit()) split();
  return rangeClips(r).filter((c) => c.span.s >= r.s && c.span.s + model.lengthTicks(c) <= r.e + 1);
}
/** Pro Tools' Clip Mute (Live's 0): the selected clips go quiet and grey; with none selected, the selected track. */
function muteClips() {
  const sel = clipsHere(false);
  if (!sel.length) { const t = selected(); if (t) toggleMute(t.id); return; }
  if (!canEdit()) return;
  model.setClipLook(sel.map((c) => c.id), { mute: !sel.every((c) => c.mute) });
}
function colorClips(color: number | null) {
  const sel = clipsHere(false);
  if (sel.length && canEdit()) model.setClipLook(sel.map((c) => c.id), { color });
}
async function reverse() {
  if (!canEdit()) return;
  const sel = clipsHere(true);
  if (!sel.length) { toast("Select a clip, or a range of time, to reverse."); return; }
  try {
    const n = await reverseClips(toolDeps, sel);
    toast(`Reversed ${plural(n, "clip")}. ${keyLabel("Mod+Z")} plays ${n === 1 ? "it" : "them"} forwards again.`);
  } catch (e) { toast((e as Error).message); }
}
/** Live's Consolidate: the selection on each track becomes one new clip. */
async function consolidateSel() {
  if (!canEdit()) return;
  const r = st.range ?? (() => {
    const sel = selectedClips().filter((c) => !c.lane);
    return sel.length ? { s: Math.min(...sel.map((c) => c.span.s)), e: Math.max(...sel.map((c) => c.span.s + model.lengthTicks(c))),
      tracks: [...new Set(sel.map((c) => c.span.t))] } : null;
  })();
  if (!r) { toast("Select clips, or a range of time, to consolidate."); return; }
  const takes = r.tracks.filter((t) => model.track(t)?.lanes.length);
  const tracks = r.tracks.filter((t) => !takes.includes(t));
  if (!tracks.length) { toast("Consolidate works on tracks without takes: use the takes you want, then Commit the track."); return; }
  const under = model.clips().filter((c) => !c.lane && tracks.includes(c.span.t) && c.span.s < r.e && model.clipEnd(c) > r.s);
  if (!await originalsFirst(media, under.map((c) => c.blob), "Consolidate", "Consolidate")) return;
  toast("Consolidating…");
  try {
    const ids = await consolidate(toolDeps, tracks, r.s, r.e);
    select(ids);
    toast(`Consolidated into ${plural(ids.length, "clip")}${takes.length ? ` (left out ${tracksText(takes.length)} with takes)` : ""}. ${keyLabel("Mod+Z")} brings the clips back.`);
  } catch (e) { toast((e as Error).message); }
}

/** The selected track passes `f` (the track commands' enabled and check marks). */
const trackIs = (f: (t: Track) => boolean) => { const t = st.selectedTrack ? model.track(st.selectedTrack) : undefined; return !!t && f(t); };
/** The tracks a track command changes: the selected ones (Pro Tools), Main left out. */
const selTracks = () => (selectedTracks().length ? selectedTracks() : st.selectedTrack ? [st.selectedTrack] : []).filter((x) => x !== "master");
const timebased = (t: Track) => t.kind !== "return" && !t.vca;
commands.push(
  // Pro Tools first (Leo 2026-10-28), Live where Pro Tools has no key or the
  // browser keeps it. The keypad is Pro Tools' Transport mode.
  { id: "play", label: "Play / Stop", group: "Transport", keys: ["Space", "Num0"], run: transport, viewer: true },
  // Pro Tools' Play Edit Selection: the selection once, then back to its start (Leo 2026-10-29).
  { id: "play-sel", label: "Play Selection", group: "Transport", keys: ["Alt+["], run: playSelection, viewer: true },
  // Pro Tools' Insertion Follows Playback, the other way round: on, Stop goes back to where play started.
  { id: "stop-return", label: "Stop Returns to Play Start On or Off", group: "Transport", keys: isMac ? ["Ctl+N"] : [], run: toggleStopReturn, viewer: true },
  { id: "follow", label: "Follow Playback On or Off", group: "View", keys: ["Mod+Shift+F"], run: () => setFollow(follow === "off" ? followLast : "off"), viewer: true },
  { id: "start", label: "Go to Start", group: "Transport", keys: ["Return", "Home"], run: () => locate(0), viewer: true },
  { id: "end", label: "Go to End", group: "Transport", keys: [isMac ? "Alt+Return" : "Mod+Return", "End"], run: () => locate(model.songEndTick()), viewer: true },
  { id: "back", label: "Back One Bar", group: "Transport", keys: [",", "Num1"], run: () => jumpBars(-1), viewer: true },
  { id: "forward", label: "Forward One Bar", group: "Transport", keys: [".", "Num2"], run: () => jumpBars(1), viewer: true },
  ...(RECORDING ? [{ id: "record", label: "Record", group: "Transport", keys: ["R", "F9"], run: () => ctx.act.record() } as Command] : []),
  { id: "loop", label: "Loop Selection / Loop On or Off", group: "Transport", keys: ["Mod+Shift+L", "L", "Num4"], run: loopSelection, viewer: true },
  // In and out, as in picture editors (Leo 2026-11-30, "start loop end loop should have shortcut there like in live"):
  // the loop's start or end at the insert line, else the playhead; the loop keeps its length when it would turn round.
  { id: "loop-start", label: "Set Loop Start", group: "Transport", keys: ["I"], run: () => setLoopEdge("start"), viewer: true },
  { id: "loop-end", label: "Set Loop End", group: "Transport", keys: ["O"], run: () => setLoopEdge("end"), viewer: true },
  { id: "add-section", label: "Add Section at Playhead", group: "Transport", keys: ["NumEnter"], run: () => addSection(playheadTick()) },
  { id: "section-prev", label: "Go to Previous Section", group: "Transport", keys: ["Alt+,"], run: () => jumpSection(-1), viewer: true },
  { id: "section-next", label: "Go to Next Section", group: "Transport", keys: ["Alt+."], run: () => jumpSection(1), viewer: true },
  // Pro Tools' memory locations: the number keys jump to the sections, numbered on the ruler.
  { id: "go-section", label: "Go to Section 1 to 9", group: "Transport", keys: ["1", "2", "3", "4", "5", "6", "7", "8", "9"], keyText: "1 to 9",
    run: () => { const m = model.markers()[Number(lastKey.slice(-1)) - 1]; if (m) locate(m.tick); }, viewer: true },
  { id: "automation", label: "Show or Hide Automation", group: "View", keys: ["A"], run: () => ctx.act.toggleAuto(), viewer: true },
  { id: "auto-follows", label: "Automation Follows Edit", group: "Edit", keys: [], run: () => toggleFollows() },
  { id: "tempo-track", label: "Show or Hide Tempo Track", group: "View", keys: [], run: () => tempoEdit.toggle(), viewer: true },
  { id: "plan-row", label: "Show or Hide Plan", group: "View", keys: [], run: () => planEdit.toggle(), viewer: true },
  { id: "write-sel", label: "Write Current Value to Selection", group: "Edit", keys: [], run: () => { autoEdit.writeToSelection(); },
    enabled: () => !!st.autoSel && st.autoSel.e > st.autoSel.s },
  { id: "mono", label: "Mono (only you hear it)", group: "Transport", keys: [], run: () => ctx.act.toggleMono(), viewer: true },
  { id: "bypass-all", label: "Bypass All Plug-ins (only you hear it)", group: "Transport", keys: [], run: () => ctx.act.toggleBypass(), viewer: true },

  { id: "undo", label: "Undo", group: "Edit", keys: ["Mod+Z"], run: () => undoRedo("Undo") },
  { id: "redo", label: "Redo", group: "Edit", keys: isMac ? ["Mod+Shift+Z"] : ["Mod+Shift+Z", "Mod+Y"], run: () => undoRedo("Redo") },
  // No key: Logic's Cmd+Option+Z is Pro Tools' Restore Last Selection (restore-sel). Option+H opens the same panel.
  { id: "undo-history", label: "Undo History", group: "Edit", keys: [], run: () => collab?.showUndoHistory() },
  { id: "cut", label: "Cut", group: "Edit", keys: ["Mod+X"], run: () => { copySelection(); deleteSelection(); }, enabled: hasSel },
  { id: "copy", label: "Copy", group: "Edit", keys: ["Mod+C"], run: copySelection, enabled: hasSel, viewer: true },
  { id: "paste", label: "Paste at Insert Line", step: "Paste", group: "Edit", keys: ["Mod+V"], run: () => paste(), enabled: () => clipboard.length > 0 },
  { id: "paste-fill", label: "Paste to Fill Selection", step: "Paste", group: "Edit", keys: ["Mod+Alt+V"], run: pasteFill, enabled: () => clipboard.length > 0 && !!st.range },
  // Pro Tools' Repeat (Option+R; Render with Plug-in moved to Option+Shift+P, Leo 2026-10-29).
  { id: "repeat", label: "Repeat…", group: "Edit", keys: ["Alt+R"], run: () => void repeatSel(), enabled: hasSel },
  // With no clips or time selected, the selected track (Live's Cmd+D on a track).
  { id: "duplicate", label: "Duplicate", group: "Edit", keys: ["Mod+D"], run: () => (st.range ? duplicateRange() : hasSel() ? select(model.duplicate(clipIds())) : duplicateTrack()),
    enabled: () => hasSel() || audioTrackSelected() },
  { id: "split", label: "Split at Insert Line or Selection Edges", group: "Edit", keys: ["Mod+E", "B"], run: split, enabled: () => hasSel() || !!mark },
  { id: "trim-sel", label: "Trim to Selection", group: "Edit", keys: ["Alt+Shift+T"], run: trimToRange, enabled: () => !!st.range },
  { id: "trim-start", label: "Trim Start to Insert Line", group: "Edit", keys: ["Alt+Shift+["], run: () => trimToEdit("start"), enabled: () => hasClips() || !!mark },
  { id: "trim-end", label: "Trim End to Insert Line", group: "Edit", keys: ["Alt+Shift+]"], run: () => trimToEdit("end"), enabled: () => hasClips() || !!mark },
  // Pro Tools' Cmd+H hides the browser on a Mac.
  { id: "find-loop", label: "Find Loop…", group: "Edit", keys: [], run: () => void openFindLoop(), enabled: hasSel },
  { id: "kit-hits", label: "Slice to MIDI Track at Transients", group: "Edit", keys: [], run: () => void makeKit("transients"), enabled: hasSel },
  { id: "kit-grid", label: "Slice to MIDI Track on Grid", group: "Edit", keys: [], run: () => void makeKit("grid"), enabled: hasSel },
  { id: "kit-clips", label: "New Drum Kit from Clips", group: "Edit", keys: [], run: () => void makeKit("clips"), enabled: hasClips },
  { id: "separate-hits", label: "Separate Clip at Transients", group: "Edit", keys: [], run: () => separateAt("transients"), enabled: hasSel },
  { id: "separate-grid", label: "Separate Clip on Grid", group: "Edit", keys: [], run: () => separateAt("grid"), enabled: hasSel },
  { id: "heal", label: "Heal", group: "Edit", keys: isMac ? ["Mod+J"] : ["Mod+H", "Mod+J"], run: heal, enabled: hasSel },
  // Cmd+Option+F is Pro Tools' Scroll to Track (Leo 2026-10-29); the Mac's Control+Cmd+F is full screen, so Crossfade stays on F.
  { id: "crossfade", label: "Crossfade", group: "Edit", keys: ["F"], run: crossfade, enabled: hasSel },
  // Pro Tools' Fades dialog (Leo's pick 5, 2026-10-28): length, shape and link for the selection's fades and crossfades.
  { id: "fades", label: "Fades…", group: "Edit", keys: ["Mod+F"], run: () => openFades(), enabled: hasSel },
  { id: "strip-silence", label: "Strip Silence…", group: "Edit", keys: ["Mod+U"], run: () => openStrip(), enabled: hasSel },
  { id: "quantize-audio", label: "Quantize Audio…", group: "Edit", keys: [], run: () => openQuantize(), enabled: hasSel },
  { id: "fade-in", label: "Fade In to Insert Line", group: "Edit", keys: ["D"], run: () => fadeTo("in") },
  { id: "fade-out", label: "Fade Out from Insert Line", group: "Edit", keys: ["G"], run: () => fadeTo("out") },
  // Pro Tools' Delete Fades: the fades and crossfades in the selection go.
  { id: "remove-crossfade", label: "Delete Fades", group: "Edit", keys: ["Mod+Alt+Delete"], run: removeCrossfades, enabled: hasSel },
  // Pro Tools' Clip Mute is Cmd+M, which the Mac's browsers keep for minimizing.
  { id: "clip-mute", label: "Mute or Unmute Clips", step: "Clip Mute", group: "Edit", keys: [isMac ? "Ctl+M" : "Mod+M"], run: muteClips },
  { id: "clip-lock", label: "Lock or Unlock Clips", step: "Clip Lock", group: "Edit", keys: [], run: lockClips, enabled: hasSel },
  // Clip Aliases (pick 69, Bitwig 6's): linked MIDI clips, an edit to one is an edit to all.
  { id: "link-aliases", label: "Link as Aliases", group: "Edit", keys: [], run: () => linkAliases(), enabled: () => midiSel().length > 1 },
  { id: "duplicate-alias", label: "Duplicate as Alias", group: "Edit", keys: [], run: () => duplicateAlias(), enabled: () => midiSel().length > 0 },
  { id: "unlink-alias", label: "Unlink Alias", group: "Edit", keys: [], run: () => unlinkAlias(), enabled: () => midiSel().some((c) => !!c.alias) },
  { id: "normalize", label: "Normalize…", group: "Edit", keys: [], run: () => void normalize(), enabled: hasSel },
  { id: "quantize-starts", label: "Quantize Clip Starts to Grid", step: "Quantize Clip Starts", group: "Edit", keys: [], run: quantizeStarts, enabled: hasSel },
  { id: "trim-next", label: "Trim End to Next Clip", step: "Trim to Next Clip", group: "Edit", keys: [], run: () => trimToNeighbor("next"), enabled: hasSel },
  { id: "trim-prev", label: "Trim Start to Previous Clip", step: "Trim to Previous Clip", group: "Edit", keys: [], run: () => trimToNeighbor("prev"), enabled: hasSel },
  { id: "close-gaps", label: "Close Gaps", group: "Edit", keys: [], run: closeGaps, enabled: hasSel },
  { id: "remove-gaps", label: "Remove Gaps…", group: "Edit", keys: [], run: () => void removeGaps() },
  { id: "measure-loudness", label: "Measure Loudness…", group: "Edit", keys: [], run: () => void measureLoudness(), viewer: true },
  { id: "select-after", label: "Select All After Insert Line", group: "Edit", keys: [], run: selectAfter, viewer: true },
  { id: "copy-to-main", label: "Copy Selection to Main", group: "Edit", keys: ["Shift+Alt+ArrowUp"], run: () => copyToMain(), enabled: () => !!st.laneSel },
  { id: "reverse", label: "Reverse Clips", group: "Edit", keys: ["Alt+Shift+R"], run: () => void reverse(), enabled: hasSel },
  { id: "consolidate", label: "Consolidate", group: "Edit", keys: ["Alt+Shift+3"], run: () => void consolidateSel(), enabled: hasSel },
  { id: "gain-up", label: "Clip Gain Up 1 dB", group: "Edit", keys: [isMac ? "Ctl+Shift+ArrowUp" : "Mod+Shift+ArrowUp"], run: () => clipGainStep(1) },
  { id: "gain-down", label: "Clip Gain Down 1 dB", group: "Edit", keys: [isMac ? "Ctl+Shift+ArrowDown" : "Mod+Shift+ArrowDown"], run: () => clipGainStep(-1) },
  { id: "delete-time", label: "Delete Time", group: "Edit", keys: ["Mod+Shift+Delete"], run: () => shiftTime(true), enabled: () => !!st.range },
  { id: "shuffle-delete", label: "Delete and Close Gap", group: "Edit", keys: ["Shift+Delete"], run: shuffleDelete, enabled: () => !!st.range },
  { id: "insert-time-here", label: "Insert Silence on These Tracks", group: "Edit", keys: [], run: insertSilenceHere, enabled: () => !!st.range },
  { id: "insert-time", label: "Insert Silence", group: "Edit", keys: ["Mod+Shift+E", "Mod+I"], run: () => shiftTime(false), enabled: () => !!st.range },
  { id: "delete", label: "Delete", group: "Edit", keys: ["Delete", "Mod+B"], run: deleteSelection, enabled: () => !!st.tempoSel || autoEdit.hasSelection() || hasSel() || !!st.laneSel || (!!fxTrack() && st.fxSel.length > 0) },
  { id: "select-all", label: "Select All Clips", group: "Edit", keys: ["Mod+A"], run: () => { scene = buildScene(); select(scene.clips.filter((c) => c.editable).map((c) => c.key)); }, viewer: true }, // fresh: a split just before has new clips
  { id: "deselect", label: "Deselect", group: "Edit", keys: ["Escape"], run: () => { autoEdit.clearSel(); select([]); }, viewer: true },
  { id: "restore-sel", label: "Restore Last Selection", group: "Edit", keys: ["Mod+Alt+Z"], run: () => restoreSelection(-1), viewer: true },
  { id: "restore-sel-fwd", label: "Restore Next Selection", group: "Edit", keys: ["Mod+Alt+Shift+Z"], run: () => restoreSelection(1), viewer: true },
  // Pro Tools' Control+P and Control+; (the Mac's Control key: on Windows Ctrl+P prints).
  { id: "range-up", label: "Move Selection to Track Above", group: "Edit", keys: isMac ? ["Ctl+P"] : [], run: () => rangeTrack(-1, false), viewer: true },
  { id: "range-down", label: "Move Selection to Track Below", group: "Edit", keys: isMac ? ["Ctl+;"] : [], run: () => rangeTrack(1, false), viewer: true },
  { id: "range-grow-up", label: "Extend Selection to Track Above", group: "Edit", keys: isMac ? ["Ctl+Shift+P"] : [], run: () => rangeTrack(-1, true), viewer: true },
  { id: "range-grow-down", label: "Extend Selection to Track Below", group: "Edit", keys: isMac ? ["Ctl+Shift+;"] : [], run: () => rangeTrack(1, true), viewer: true },
  // Pro Tools' Tab to Transient. Its previous-hit key on Windows (Ctrl+Tab) is the browser's.
  { id: "hit-next", label: "Go to Next Hit", group: "Edit", keys: ["Alt+ArrowRight"], run: () => toTransient(1, false), viewer: true },
  { id: "hit-prev", label: "Go to Previous Hit", group: "Edit", keys: isMac ? ["Alt+Tab", "Alt+ArrowLeft"] : ["Alt+ArrowLeft"], run: () => toTransient(-1, false), viewer: true },
  { id: "hit-extend", label: "Select to Next Hit", group: "Edit", keys: ["Shift+Tab", "Shift+Alt+ArrowRight"], run: () => toTransient(1, true), viewer: true },
  { id: "hit-extend-back", label: "Select to Previous Hit", group: "Edit", keys: isMac ? ["Shift+Alt+Tab", "Shift+Alt+ArrowLeft"] : ["Shift+Alt+ArrowLeft"], run: () => toTransient(-1, true), viewer: true },
  { id: "nudge-left", label: "Nudge Left", group: "Edit", keys: ["ArrowLeft", "NumSub"], run: () => nudge(-1), viewer: true },
  { id: "nudge-right", label: "Nudge Right", group: "Edit", keys: ["ArrowRight", "NumAdd"], run: () => nudge(1), viewer: true },
  // Logic's ← / → in the Logic set; Pro Tools' Control+Cmd+L and ' on a Mac (Leo 2026-10-29).
  { id: "clip-prev", label: "Select Previous Clip", group: "Edit", keys: isMac ? ["Ctl+Mod+L"] : [], run: () => selectClipBy(-1), viewer: true },
  { id: "clip-next", label: "Select Next Clip", group: "Edit", keys: isMac ? ["Ctl+Mod+'"] : [], run: () => selectClipBy(1), viewer: true },
  { id: "nudge-frame-left", label: "Move Left One Frame", group: "Edit", keys: ["Shift+,"], run: () => picEdit.nudgeFrame(-1), enabled: () => !!model.video(), viewer: true },
  { id: "nudge-frame-right", label: "Move Right One Frame", group: "Edit", keys: ["Shift+."], run: () => picEdit.nudgeFrame(1), enabled: () => !!model.video(), viewer: true },
  // Pro Tools' Tab to the next cut on a video track; Option+Shift so section and frame keys stay.
  { id: "cut-prev", label: "Go to Previous Cut Mark", group: "Transport", keys: ["Alt+Shift+,"], run: () => picEdit.goToCut(-1), enabled: () => !!model.video(), viewer: true },
  { id: "cut-next", label: "Go to Next Cut Mark", group: "Transport", keys: ["Alt+Shift+."], run: () => picEdit.goToCut(1), enabled: () => !!model.video(), viewer: true },
  // Pro Tools' Memory Location recall for comments (Leo 2026-10-29): goes there, selects its bars, opens it.
  { id: "comment-prev", label: "Go to Previous Comment", group: "Transport", keys: [COMMENT_PREV], run: () => collab?.stepThread(-1), viewer: true },
  { id: "comment-next", label: "Go to Next Comment", group: "Transport", keys: [COMMENT_NEXT], run: () => collab?.stepThread(1), viewer: true },
  { id: "spot", label: "Spot Clip…", group: "Edit", keys: ["Alt+P"], run: () => void spot(), enabled: hasClips },
  { id: "rename-clip", label: "Rename Clip…", group: "Edit", keys: ["Alt+Shift+N"], run: () => { const id = clipIds()[0]; if (id) renameClip(id); }, enabled: hasClips },
  { id: "spot-stamp", label: "Spot to Original Time Stamp", group: "Edit", keys: [], run: () => spotToStamp(), enabled: () => selectedClips().some((c) => stampOf(c) !== null) },

  // Cmd+G groups the plug-ins selected in Track View, else the selected tracks (Leo 2026-10-28).
  { id: "group-fx", label: "Group Tracks or Plug-ins", step: "Group", group: "Tracks", keys: ["Mod+G"], run: () => (fxGrouping() ? groupFx() : groupSelectedTracks()),
    enabled: () => fxGrouping() || selectedTracks().some((x) => model.track(x)?.kind === "audio") },
  { id: "ungroup-fx", label: "Ungroup Tracks or Plug-ins", step: "Ungroup", group: "Tracks", keys: ["Mod+Shift+G"], run: () => (fxUngrouping() ? ungroupFx() : ungroupSelected()),
    enabled: () => fxUngrouping() || !!model.track(st.selectedTrack)?.group },
  { id: "group-tracks", label: "Group Tracks", group: "Tracks", keys: [], run: () => groupSelectedTracks(),
    enabled: () => selectedTracks().some((x) => model.track(x)?.kind === "audio") },
  { id: "new-mix-group", label: "New Mix Group", group: "Tracks", keys: [], run: () => newMixGroup(), enabled: () => holdsClips(model.track(st.selectedTrack)) || !!model.track(st.selectedTrack)?.group },
  { id: "new-vca", label: "New VCA", group: "Tracks", keys: [], run: () => newVca(), enabled: () => model.track(st.selectedTrack)?.kind === "audio" && !model.track(st.selectedTrack)?.vca },
  { id: "new-track", label: "New Audio Track", group: "Tracks", keys: ["Mod+Alt+T"], run: newTrack },
  // Live's Cmd+Shift+T is the browser's Reopen Tab: Cmd+Option+Shift+T, beside New Audio Track's Cmd+Option+T.
  { id: "new-midi-track", label: "New MIDI Track", group: "Tracks", keys: ["Mod+Alt+Shift+T"], run: newMidiTrack },
  // Pick 1: what you just played on a controller, kept without Record (Live's Capture MIDI, Cmd+Shift+C).
  { id: "capture-midi", label: "Capture MIDI", group: "Transport", keys: ["Mod+Shift+C"], run: captureMidi },
  // Smart undo (Leo 2026-11-28): an agent's last edit taken back, as the agent bar's Revert (ui/AgentBar.tsx).
  { id: "revert-agent", label: "Revert Last Agent Edit", group: "Edit", keys: [], run: () => {
    const e = recentAgentEdits()[0];
    if (e) toast(revertAgentEdits(ctx as never, [e])); else toast("No agent edits in the last day.");
  }, enabled: () => canEdit() && recentAgentEdits().length > 0 },
  { id: "insert-midi-clip", label: "Insert MIDI Clip", group: "Edit", keys: ["Mod+Shift+M"], run: () => insertMidiClip(),
    enabled: () => model.tracks().some((t) => t.midi) },
  { id: "delete-track", label: "Delete Selected Tracks", group: "Tracks", keys: ["Mod+Delete"], run: () => deleteTracks(), enabled: () => !!model.track(st.selectedTrack) },
  // Pro Tools' Scroll to Track (Cmd+Option+F): type part of a name.
  { id: "find-track", label: "Find Track…", group: "Tracks", keys: ["Mod+Alt+F"], run: () => { st.findTrack = true; ui.bump(); }, viewer: true },
  { id: "hide-track", label: "Hide Selected Tracks", group: "Tracks", keys: [], run: () => hideTracks(selectedTracks(), true), enabled: () => !!model.track(st.selectedTrack), viewer: true },
  { id: "show-all-tracks", label: "Show All Tracks", group: "Tracks", keys: [], run: () => hideTracks([...st.hidden], false), enabled: () => st.hidden.size > 0, viewer: true },
  { id: "duplicate-track", label: "Duplicate Track", group: "Tracks", keys: ["Alt+Shift+D"], run: () => duplicateTrack(), enabled: audioTrackSelected },
  { id: "import-tracks", label: "Import Tracks…", group: "Tracks", keys: [IMPORT_TRACKS], run: () => void importTracksKey(), enabled: () => canEdit() },
  { id: "new-return", label: "New Return Track", group: "Tracks", keys: ["Mod+Alt+R"], run: addReturn, enabled: () => model.returns().length < MAX_RETURNS },
  { id: "taller", label: "Taller Tracks", group: "View", keys: ["Alt+="], run: () => zoomTracks(1.25), viewer: true },
  { id: "shorter", label: "Shorter Tracks", group: "View", keys: ["Alt+-"], run: () => zoomTracks(0.8), viewer: true },
  { id: "taller-sel", label: "Taller Selected Tracks", group: "View", keys: ["Mod+Alt+="], run: () => heightSelected(1.25), enabled: () => selectedTracks().length > 0, viewer: true },
  { id: "shorter-sel", label: "Shorter Selected Tracks", group: "View", keys: ["Mod+Alt+-"], run: () => heightSelected(0.8), enabled: () => selectedTracks().length > 0, viewer: true },
  // The track menu's Height ▸ as commands, so the menu bar has them too.
  { id: "height-standard", label: "Standard", group: "View", keys: [], run: () => heightSelected(0), enabled: () => selectedTracks().length > 0, viewer: true },
  { id: "height-fit", label: "Fit Track in Window", group: "View", keys: [], run: () => fitSelected(selectedTracks()), enabled: () => selectedTracks().length > 0, viewer: true },
  { id: "track-clips", label: "Select All Clips on Track", group: "Tracks", keys: [], run: () => selectTrackClips(st.selectedTrack),
    enabled: () => !!st.selectedTrack && !model.track(st.selectedTrack)?.group, viewer: true },
  // The track menu's settings for the selected tracks, as commands: the Mac's menu bar and the right-click menus share them.
  { id: "rename-track", label: "Rename Track…", group: "Tracks", keys: [], run: () => { if (st.selectedTrack) { st.renaming = st.selectedTrack; ui.bump(); } },
    enabled: () => trackIs(() => true) },
  ...COLOR_NAMES.map((name, i): Command => ({ id: `track-color-${i}`, label: name, step: "Track Color", group: "Tracks", keys: [],
    run: () => { for (const x of selTracks()) model.setTrack(x, { color: i }); },
    checked: () => trackIs((t) => ((t.color % 12) + 12) % 12 === i), enabled: () => trackIs((t) => t.kind !== "return") })),
  { id: "timebase-bars", label: "Bars: Follows the Tempo", step: "Timebase", group: "Tracks", keys: [], run: () => model.setTimebase(selTracks(), "bars"),
    checked: () => trackIs((t) => t.timebase === "bars"), enabled: () => trackIs(timebased) },
  { id: "timebase-time", label: "Time: Stays at Its Time", step: "Timebase", group: "Tracks", keys: [], run: () => model.setTimebase(selTracks(), "time"),
    checked: () => trackIs((t) => t.timebase === "time"), enabled: () => trackIs(timebased) },
  // Track roles (Leo 2026-11-28, pick 60): what the part does, for agents, the harmony check and drum names.
  ...([null, ...TRACK_ROLES] as (TrackRole | null)[]).map((r) => ({ id: `role-${r ?? "none"}`, label: r ? r[0].toUpperCase() + r.slice(1) : "None", step: "Role", group: "Tracks" as const, keys: [],
    run: () => { for (const x of selTracks()) model.setTrackRole(x, r); }, checked: () => trackIs((t) => (t.role ?? null) === r), enabled: () => trackIs((t) => t.kind === "audio" && !t.vca && !t.group) })),
  { id: "timebase-all-bars", label: "Set All Tracks to Bars", group: "Tracks", keys: [], run: () => model.setTimebase(model.tracks().map((x) => x.id), "bars") },
  { id: "timebase-all-time", label: "Set All Tracks to Time", group: "Tracks", keys: [], run: () => model.setTimebase(model.tracks().map((x) => x.id), "time") },
  { id: "solo-safe", label: "Solo Safe", group: "Tracks", keys: [], run: () => { if (st.selectedTrack) toggleSoloSafe(st.selectedTrack); },
    checked: () => trackIs((t) => !!t.safe), enabled: () => trackIs((t) => !t.vca) },
  { id: "make-inactive", label: "Make Active or Inactive", group: "Tracks", keys: [], run: () => { if (st.selectedTrack) toggleInactive(st.selectedTrack); },
    menuLabel: () => (trackIs((t) => !!t.off) ? "Make Active" : "Make Inactive"), enabled: () => trackIs((t) => !t.vca) },
  { id: "protect-track", label: "Protect Track", group: "Tracks", keys: [], run: () => { if (st.selectedTrack) protectTracks(st.selectedTrack); },
    checked: () => !!st.selectedTrack && !!model.protectedBy(st.selectedTrack), enabled: () => trackIs((t) => !t.group && !t.vca) },
  // Several selected tracks commit together (Leo 2026-11-30, rec 3): the selected ones with plug-ins on.
  { id: "commit-track", label: "Commit Track", group: "Tracks", keys: [], run: () => void commit(commitPicks()),
    menuLabel: () => (commitPicks().length > 1 ? `Commit ${commitPicks().length} Tracks` : "Commit Track"),
    enabled: () => commitPicks().length > 0 && !commitPicks().some((id) => committing.has(id)) },
  { id: "combine-kit", label: "Combine into Kit", group: "Tracks", keys: [], run: () => void combineKit(kitPicks()),
    menuLabel: () => (kitPicks().length > 1 ? `Combine ${kitPicks().length} Tracks into Kit` : "Combine into Kit"),
    enabled: () => inApp && isMac && kitPicks().length > 1 && !kitPicks().some((id) => kitBusy.has(id)) },
  { id: "update-kit", label: "Update Kit", group: "Tracks", keys: [], run: () => { if (st.selectedTrack) void updateKit(st.selectedTrack); },
    enabled: () => inApp && isMac && trackIs((t) => model.kitSources(t.id).length > 0 && !kitBusy.has(t.id)) },
  { id: "save-as-project", label: "Save as New Project…", group: "Tracks", keys: [], run: () => { if (st.selectedTrack) saveAsProject(st.selectedTrack); },
    enabled: () => trackIs((t) => holdsClips(t) && !t.group && !t.vca) },
  { id: "start-to-playhead", label: "Move Clip Start to Playhead", group: "Edit", keys: [], enabled: hasClips,
    run: () => { const sel = selectedClips().filter((x) => !x.lane); if (sel.length) moveClipsBy(sel, playheadTick() - Math.min(...sel.map((x) => x.span.s))); } },
  { id: "end-to-playhead", label: "Move Clip End to Playhead", group: "Edit", keys: [], enabled: hasClips,
    run: () => { const sel = selectedClips().filter((x) => !x.lane); if (sel.length) moveClipsBy(sel, playheadTick() - Math.max(...sel.map((x) => x.span.s + model.lengthTicks(x)))); } },
  { id: "detail-view", label: "Show or Hide Detail View", group: "View", keys: ["Alt+D"], run: () => showDetail(st.detailHidden), viewer: true },
  { id: "overview", label: "Show or Hide Overview", group: "View", keys: ["Mod+Alt+O"], run: toggleOverview, viewer: true },
  { id: "clip-launcher", label: "Show or Hide Clip Launcher", group: "View", keys: [], run: toggleLauncher, viewer: true },
  { id: "midi-map", label: "MIDI Map Mode", group: "View", keys: ["Alt+M"], run: () => midi.setMapping(!midi.mapping), viewer: true },
  { id: "track-up", label: "Select Track Above", group: "Tracks", keys: ["ArrowUp"], run: () => selectTrackBy(-1), viewer: true },
  { id: "track-down", label: "Select Track Below", group: "Tracks", keys: ["ArrowDown"], run: () => selectTrackBy(1), viewer: true },
  { id: "track-move-up", label: "Move Selected Tracks Up", group: "Tracks", keys: ["Mod+Alt+ArrowUp"], run: () => moveTracksBy(-1) },
  { id: "track-move-down", label: "Move Selected Tracks Down", group: "Tracks", keys: ["Mod+Alt+ArrowDown"], run: () => moveTracksBy(1) },
  { id: "solo", label: "Solo Selected Tracks", group: "Tracks", keys: ["Shift+S", "S"], run: () => { const t = selected(); if (t) ctx.act.solo(t.id); }, viewer: true },
  { id: "mute", label: "Mute Selected Tracks", step: "Mute", group: "Tracks", keys: ["Shift+M", "M", "0"], run: () => { const t = selected(); if (t) ctx.act.mute(t.id); } },
  { id: "fold", label: "Show or Hide Takes", group: "Tracks", keys: ["U"], run: () => { const t = selected(); if (t) ctx.act.fold(t.id); }, viewer: true },
  // Pro Tools' Mix / Edit window key: the Session View is Togeda's mixer.
  { id: "view", label: "Arrangement or Session View", group: "View", keys: ["Tab", "Mod+="], run: () => setView(st.view === "session" ? "arrange" : "session"), viewer: true },
  // Pro Tools keys: Option+Shift+D is Duplicate Track there, so this one is clicked (Clip | Track) or Shift+Tab in Live keys.
  { id: "detail", label: "Clip View or Track View", group: "View", keys: [], run: () => ctx.act.setDetail(st.fx ? "clip" : "track"), viewer: true },
  // Expand (Leo 2026-11-29, pick 72, Bitwig's Edit view): the Clip View takes the tracks' room, its piano roll most of the window.
  { id: "detail-expand", label: "Expand Clip View", group: "View", keys: ["Alt+Shift+E"], run: () => {
    // Hidden or showing Track View: opens it expanded, never just flips the setting out of sight.
    st.rollExpanded = !(st.rollExpanded && !st.detailHidden && !st.fx);
    if (st.rollExpanded) { showDetail(true); ctx.act.setDetail("clip"); }
    keepRollPrefs(st); ui.bump(); invalidate();
    // The strip left above shows the open clip's track (it was often scrolled out of the short strip).
    // A track header clicked after the clips: Clip View follows that track (Bottom.tsx), so the strip shows it.
    const follow = st.trackClick === st.selection && !!st.selectedTrack && holdsClips(model.track(st.selectedTrack));
    const c = !follow && st.selection.length ? model.clipById(st.selection[0].split("@")[0]) : undefined, t = c?.span.t ?? st.selectedTrack;
    if (st.rollExpanded && t) requestAnimationFrame(() => requestAnimationFrame(() => {
      reveal(t, c ? c.span.s : null);
      // The strip is short: the track's top (its name) goes to the strip's top, not its bottom edge.
      const r = rows.find((x) => x.key === t);
      if (r) { scrollYTo(r.y); invalidate(); }
    }));
  }, viewer: true },
  // Pro Tools' AudioSuite: a plug-in rendered onto the clip (ui/ProcessView.tsx).
  { id: "process", label: "Render with Plug-in…", group: "Edit", keys: ["Alt+Shift+P"], run: () => ctx.act.setDetail("process"), enabled: hasClips },

  { id: "zoom-in", label: "Zoom In", group: "View", keys: ["Mod+]", "="], run: () => zoomAt(keyZoomX(), 1.5), viewer: true },
  { id: "zoom-out", label: "Zoom Out", group: "View", keys: ["Mod+[", "-", "Mod+-"], run: () => zoomAt(keyZoomX(), 1 / 1.5), viewer: true },
  { id: "zoom-sel", label: "Zoom to Selection", group: "View", keys: isMac ? ["Ctl+Mod+]", "Z", "Alt+F"] : ["Z", "Alt+F"], run: zoomToSelection, viewer: true },
  { id: "zoom-back", label: "Zoom Back", group: "View", keys: ["X", "Mod+Alt+E"], run: zoomOut, viewer: true },
  // Pro Tools' waveform zoom (Cmd+Option+] and [): taller waves to see quiet audio; heard the same.
  { id: "wave-up", label: "Waveform Zoom In", group: "View", keys: ["Mod+Alt+]"], run: () => waveZoomBy(1.5), viewer: true },
  { id: "wave-down", label: "Waveform Zoom Out", group: "View", keys: ["Mod+Alt+["], run: () => waveZoomBy(1 / 1.5), viewer: true },
  { id: "wave-reset", label: "Reset Waveform Zoom", group: "View", keys: [], run: () => waveZoomBy(0), enabled: () => waveZoom !== 1, viewer: true },
  { id: "zoom-toggle", label: "Zoom Toggle", group: "View", keys: isMac ? ["Ctl+E"] : [], run: zoomToggle, viewer: true },
  { id: "fit", label: "Fit Project in Window", group: "View", keys: isMac ? ["Ctl+Mod+[", "W"] : ["W"], run: fitSong, viewer: true },
  { id: "fit-tracks", label: "Fit Tracks in Window", group: "View", keys: ["H"], run: fitTracks, viewer: true },
  { id: "center-playhead", label: "Center Playhead", group: "View", keys: ["Alt+C"], run: centerPlayhead, viewer: true },
  { id: "picture-window", label: "Show or Hide Picture Window", group: "View", keys: ["Mod+9", "Alt+V"], run: () => picEdit.toggleWindow(), enabled: () => !!model.video(), viewer: true },
  // Without a picture: type a bar or a time into Position (Pro Tools' Keypad * or Main Counter).
  { id: "go-tc", label: "Go to Position…", group: "Transport", keys: ["Alt+G", "/", "NumMul"], run: () => (model.video() ? void picEdit.goTo() : typePosition()), viewer: true },
  { id: "clock", label: "Bars or Time in Position", group: "Transport", keys: ["NumEq"], run: () => ctx.act.toggleClock(), viewer: true },
  { id: "grid-narrow", label: "Narrow Grid", group: "View", keys: ["Alt+1"], run: () => stepSnap(1), viewer: true },
  { id: "grid-wide", label: "Widen Grid", group: "View", keys: ["Alt+2"], run: () => stepSnap(-1), viewer: true },
  { id: "grid-triplet", label: "Triplet Grid On or Off", group: "View", keys: ["Alt+3"], run: toggleTriplet, viewer: true },
  { id: "snap", label: "Snap On or Off", group: "View", keys: ["Alt+4"], run: toggleSnap, viewer: true },
  { id: "export", label: "Export…", group: "View", keys: ["Mod+Alt+B"], run: exportDialog, viewer: true },
  { id: "project-settings", label: "Project Settings…", group: "View", keys: [], run: () => ctx.act.projectSettings(true), viewer: true },
  { id: "info-help", label: "Show or Hide Info Bar Help", group: "View", keys: ["?"], run: info.toggleHelp, viewer: true },
  { id: "shortcuts", label: "Keyboard Shortcuts", group: "View", keys: ["Mod+/"], run: () => ctx.act.setShortcuts(!st.shortcuts), viewer: true },
);
// Menu words (Leo 2026-11-08, the menu bar reorganized): commands whose label
// names a choice ("Snap On or Off") get a menuLabel for menus and a checked
// state. A check mark goes on property words, whose label stays (Mute Clip,
// Lock Clip, Snap to Grid, Automation Follows Edit), and on one-of-N picks;
// verb pairs flip their label instead (Show/Hide, as Apple's View › Show
// Sidebar, and Play/Stop). c.label stays:
// Undo names steps by it, and the shortcut sheet lists it.
const panelOn = (p: "comments" | "history", tab: string) => collab?.panel === p && (p === "comments" ? collab.commentsTab : collab.historyTab) === tab;
const allSelected = (f: (c: Clip) => boolean) => { const s = selectedClips(); return s.length > 0 && s.every(f); };
const MENU_WORDS: Record<string, Pick<Command, "menuLabel" | "checked">> = {
  "play": { menuLabel: () => (engine.playing() ? "Stop" : "Play") },
  "stop-return": { menuLabel: "Stop Returns to Play Start", checked: stopReturns },
  "follow": { menuLabel: "Follow Playback", checked: () => follow !== "off" },
  "loop": { menuLabel: "Loop Playback", checked: () => st.loop.on },
  "automation": { menuLabel: () => (st.autoShow ? "Hide Automation" : "Show Automation") },
  "auto-follows": { checked: () => st.autoFollows },
  "tempo-track": { menuLabel: () => (tempoEdit.shown() ? "Hide Tempo Track" : "Show Tempo Track") },
  "plan-row": { menuLabel: () => (planEdit.shown() ? "Hide Plan" : "Show Plan") },
  "detail-view": { menuLabel: () => (st.detailHidden ? "Show Detail View" : "Hide Detail View") },
  "overview": { menuLabel: () => (overviewOn ? "Hide Overview" : "Show Overview") },
  "clip-launcher": { menuLabel: () => (launcherShown({ ...st, view: "arrange" }) ? "Hide Clip Launcher" : "Show Clip Launcher") },
  "detail": { menuLabel: () => (st.fx ? "Show Clip View" : "Show Track View") },
  "detail-expand": { menuLabel: () => (st.rollExpanded ? "Collapse Clip View" : "Expand Clip View") },
  "view": { menuLabel: () => (st.view === "session" ? "Show Arrangement View" : "Show Session View") },
  "snap": { menuLabel: "Snap to Grid", checked: () => st.snap !== "off" },
  "grid-triplet": { menuLabel: "Triplet Grid", checked: () => st.snap !== "off" && st.snap.endsWith("t") },
  "mono": { checked: () => st.mono },
  "bypass-all": { checked: () => st.bypass },
  "midi-map": { checked: () => midi.mapping },
  "picture-window": { menuLabel: () => (pic.mode !== "hidden" && !!model.video() ? "Hide Picture Window" : "Show Picture Window") },
  "info-help": { menuLabel: () => (info.help() ? "Hide Info Bar Help" : "Show Info Bar Help") },
  "undo-history": { menuLabel: () => (panelOn("history", "undo") ? "Hide Undo History" : "Show Undo History") },
  "split": { menuLabel: () => (st.range ? "Split at Selection" : "Split at Insert Line") },
  "clip-mute": { menuLabel: "Mute Clip", checked: () => allSelected((c) => !!c.mute) },
  "clip-lock": { menuLabel: "Lock Clip", checked: () => allSelected((c) => !!c.lock) },
  "fold": { menuLabel: () => (st.selectedTrack && st.takesShown.has(st.selectedTrack) ? "Hide Takes" : "Show Takes") },
  // The selected track's state (the clicked one in a right-click menu); running it sets the selected tracks so.
  "mute": { menuLabel: "Mute", checked: () => trackIs((t) => !!t.mute) },
  "solo": { menuLabel: "Solo", checked: () => !!st.selectedTrack && st.solo.has(st.selectedTrack) },
  "rename-track": { menuLabel: () => (trackIs((t) => t.kind === "return") ? "Rename Return Track…" : trackIs((t) => !!t.vca) ? "Rename VCA…" : "Rename Track…") },
  "group-fx": { menuLabel: () => (fxGrouping() ? "Group Plug-ins" : "Group Tracks") },
  "ungroup-fx": { menuLabel: () => (fxUngrouping() ? "Ungroup Plug-ins" : "Ungroup Tracks") },
};
for (const c of commands) Object.assign(c, MENU_WORDS[c.id]);
// What a command writes is one undo step named after it ("Undo: Duplicate"),
// whether it ran from a key, a menu or a panel (./undo.ts). A label that
// names a choice ("Mute or Unmute Clips") leaves it to a step inside, or to
// what Undo finds changed.
for (const c of commands) {
  if (c.id === "undo" || c.id === "redo" || c.id === "undo-history") continue;
  const run = c.run, name = c.step ?? (/ or |\/|…$/.test(c.label) ? null : c.label);
  c.run = () => undo.step(name, run);
}
// Every command run goes in the feedback trace (../traced.ts): which, from
// where, and how many parts of the project its step wrote (0: nothing).
for (const c of commands) {
  const run = c.run;
  c.run = () => {
    const from = cmdFrom, at = Date.now(), outer = cmdRun, mine = { w: -1 };
    cmdFrom = "menu";
    cmdRun = mine;
    let r: unknown;
    try { r = (run as () => unknown)(); } finally {
      cmdRun = outer;
      trace.event("cmd", { id: c.id, from, w: mine.w < 0 ? undefined : mine.w, view: !!c.viewer, async: r instanceof Promise }, at);
    }
  };
}

// The Live key set (Leo 2026-10-28, chosen in the shortcut sheet): Live's
// keys where they differ from Pro Tools'; every other command keeps its keys.
// Live's Export (Cmd+Shift+R) is the browser's reload, so Live users keep
// the key Togeda had before. Checked for clashes by scripts/keys-test.mjs.
const LIVE_KEYS: Record<string, string[]> = {
  "process": ["Alt+R"], // Option+R stays Render with Plug-in outside the Pro Tools set
  "repeat": [],
  "strip-silence": [], // Cmd+U is Live's Quantize
  "split": ["Mod+E"],
  "find-track": [], // Cmd+Option+F stays Crossfade here
  "view": ["Tab"],
  "detail": ["Shift+Tab"],
  "hit-next": ["Alt+ArrowRight"],
  "hit-prev": ["Alt+ArrowLeft"],
  "hit-extend": ["Shift+Alt+ArrowRight"],
  "hit-extend-back": ["Shift+Alt+ArrowLeft"],
  "loop": ["Mod+L", "L", "Num4"],
  "crossfade": ["Mod+Alt+F", "F"],
  "insert-time": ["Mod+I"],
  "solo": ["S", "Shift+S"],
  // Live's 0 mutes the selected clips (the track with none selected); its Cmd+J consolidates.
  "mute": ["M", "Shift+M"],
  "clip-mute": ["0"],
  "consolidate": ["Mod+J"],
  "heal": isMac ? [] : ["Mod+H"],
  "zoom-in": ["Mod+=", "="],
  "zoom-out": ["Mod+-", "-"],
  "zoom-sel": ["Z"],
  "zoom-toggle": [],
  "fit": ["W"],
  "export": ["Mod+Shift+E"],
};
// The Logic key set (Leo 2026-10-28, checked against Apple's Logic Pro key
// command tables). Logic's Cmd+T (Split) is the browser's new tab and Cmd+R
// (Repeat) its reload, so Split and Duplicate keep their keys. C is Cycle, so
// Add Comment is Shift+C in this set (commentKey in keySet.ts).
const LOGIC_KEYS: Record<string, string[]> = {
  "process": ["Alt+R"], // Option+R stays Render with Plug-in outside the Pro Tools set
  "repeat": [],
  "detail": ["Alt+Shift+D"],
  "split": ["Mod+E"],
  "find-track": [], // Cmd+Option+F stays Crossfade here
  "duplicate-track": [],
  "play": ["Space", "NumEnter", "Num0"],
  "back": [","],
  "forward": ["."],
  "go-section": ["1", "2", "3", "4", "5", "6", "7", "8", "9", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6", "Num7", "Num8", "Num9"],
  "add-section": ["Alt+'"],
  "loop": ["C", "U", "Mod+U"],
  "strip-silence": isMac ? ["Ctl+X"] : [], // Logic's Strip Silence; Ctrl+X is Cut on Windows
  "fold": ["Alt+F"],
  "crossfade": isMac ? ["Ctl+Alt+X", "Mod+Alt+F"] : ["Mod+Alt+X", "Mod+Alt+F"],
  "fade-in": [],
  "fade-out": [],
  "insert-time": isMac ? ["Ctl+Mod+I", "Mod+I"] : ["Mod+I"],
  "delete-time": isMac ? ["Ctl+Mod+X", "Mod+Shift+Delete"] : ["Mod+Shift+Delete"],
  "delete": ["Delete"],
  "nudge-left": ["Alt+ArrowLeft"],
  "nudge-right": ["Alt+ArrowRight"],
  "clip-prev": ["ArrowLeft"],
  "clip-next": ["ArrowRight"],
  "hit-next": isMac ? ["Ctl+."] : ["Mod+."],
  "hit-prev": isMac ? ["Ctl+,"] : ["Mod+,"],
  "hit-extend": ["Shift+Alt+ArrowRight"],
  "hit-extend-back": ["Shift+Alt+ArrowLeft"],
  "solo": ["S"],
  "mute": ["M"],
  "new-track": ["Mod+Alt+A"],
  "taller": ["Mod+ArrowDown", "Alt+="],
  "shorter": ["Mod+ArrowUp", "Alt+-"],
  "view": ["Alt+V", "X", "Tab"],
  "detail-view": ["E", "Alt+D"],
  "picture-window": ["Mod+9"],
  "zoom-in": ["Mod+ArrowRight", "="],
  "zoom-out": ["Mod+ArrowLeft", "-"],
  "zoom-sel": [],
  "zoom-back": [],
  "zoom-toggle": ["Z"],
  "export": ["Mod+B"],
  "shortcuts": ["Mod+/", "Alt+K"],
};
const SET_KEYS: Record<KeySet, Record<string, string[]>> = { pt: {}, live: LIVE_KEYS, logic: LOGIC_KEYS };
/** Keys set in System Settings › Keyboard › App Shortcuts for Togeda's menu items, in the Togeda app on a Mac (./appKeys.ts): they win. */
let userKeys: Record<string, string> = {};
const SET_TEXT: Record<KeySet, Record<string, string>> = {
  pt: {}, live: {}, logic: { "go-section": "1 to 9 or Keypad 1 to 9" },
};
const PT_KEYS = new Map(commands.map((c) => [c.id, c.keys]));
const PT_TEXT = new Map(commands.map((c) => [c.id, c.keyText]));
/** Points every command at the set's keys: the keyboard, sheet and menus all read c.keys. */
function setKeySet(set: KeySet, bump = true) {
  keySet = set;
  for (const c of commands) {
    c.keys = withUserKeys(SET_KEYS[set][c.id] ?? PT_KEYS.get(c.id) ?? [], c.id, userKeys);
    c.keyText = SET_TEXT[set][c.id] ?? PT_TEXT.get(c.id);
  }
  if (bump) ui.bump();
}
setKeySet(keySet, false); // before the first paint, which ui.bump() can't start yet
void accountKeySet().then((set) => { if (set && set !== keySet) { setKeySet(set); saveKeySet(set); } }).catch(() => {});
void loadAccountCollections().catch(() => {});
void loadPresets().catch((e) => console.warn("presets:", e));
// What waited for the network and then was turned away says so once (../outbox.ts).
onOutboxRefused(toast);

// ---------- Keyboard ----------

let lastKey = ""; // the key that ran the command (go-section reads its digit)

/**
 * Typing in a field, or a dialog or menu that has the keyboard. A slider or
 * tab row keeps only the keys it moves with: after a fader drag, Space and
 * the shortcuts still work (B7).
 */
const keysTaken = (t: HTMLElement, ev: KeyboardEvent) => {
  // The browser list keeps only the keys it moves and adds with: Space plays and Cmd+Z, Delete and the rest still work.
  if (t.closest("#browser-list") && !t.closest("[role=dialog], [role=menu]")) {
    return /^(Arrow|Page)|^(Home|End|Enter|ContextMenu)$/.test(ev.key) && !ev.metaKey && !ev.ctrlKey && !ev.altKey
      || (ev.key === "F10" && ev.shiftKey)
      // On a project, Delete (and Cmd+Delete) moves it to Trash (ui/Browser.tsx)
      || (/^(Delete|Backspace)$/.test(ev.key) && !ev.altKey && !ev.shiftKey && !!t.closest("#browser-list[data-project-row]"))
      // On a plug-in, 1-5 and 0 put it in a collection (ui/Collections.tsx)
      || (/^[0-5]$/.test(ev.key) && !ev.metaKey && !ev.ctrlKey && !ev.altKey && !!t.closest("#browser-list[data-plugin-row]"));
  }
  if (t.closest("[role=dialog], [role=menu], [role=listbox]")) return true;
  // The piano roll keeps the keys that edit its notes (ui/PianoRoll.tsx); Space, Cmd+Z and the rest still work.
  if (t.closest("#piano-roll")) return /^(Arrow|Delete$|Backspace$)/.test(ev.key) || ((ev.metaKey || ev.ctrlKey) && ev.code === "KeyA")
    || (ev.code === "KeyB" && !ev.metaKey && !ev.ctrlKey && !ev.altKey) // B: Draw mode in the piano roll (Live), not Split
    || ((ev.metaKey || ev.ctrlKey) && ev.code === "KeyD" && !ev.shiftKey && !ev.altKey) // Cmd+D: duplicate the selected notes (pick 37)
    || ((ev.key === "0" || ev.code === "Digit0") && !ev.metaKey && !ev.ctrlKey && !ev.altKey) // 0: deactivate notes (pick 40)
    || ((ev.code === "KeyZ" || ev.code === "KeyX") && !ev.metaKey && !ev.ctrlKey && !ev.altKey && !ev.shiftKey); // Z / X: zoom the roll (pick 39)
  // A number field (tempo, bars) has no use for Space: it plays, as everywhere else.
  if (ev.code === "Space" && t.matches("input[inputmode=decimal]")) return false;
  if ((t.tagName === "INPUT" && (t as HTMLInputElement).type === "range") || t.closest("[role=slider], [role=tablist]")) {
    return /^(Arrow|Page)|^(Home|End)$/.test(ev.key) && !ev.metaKey && !ev.ctrlKey && !ev.altKey;
  }
  return t.tagName === "INPUT" || t.tagName === "SELECT" || t.tagName === "TEXTAREA" || t.isContentEditable;
};

// Space: a tap plays or stops; holding it turns the pointer into a hand that
// drags the timeline (as in Figma). Caught before a focused button can take
// it as a press, on the way down and up.
// A mouse click doesn't leave the keyboard on a button or slider (F2): Enter,
// Space and the arrows stay with the arrangement, as in a desktop DAW. Tab
// still moves focus for keyboard use; dialogs and menus keep theirs.
addEventListener("pointerup", (ev) => {
  if (ev.pointerType !== "mouse") return;
  setTimeout(() => {
    const a = document.activeElement as HTMLElement | null;
    if (!a || a === document.body || a.closest("[role=dialog], [role=menu], [role=listbox]")) return;
    if (a.matches("button, a, [role=button], [role=slider], [role=tab], [role=switch], input[type=range], input[type=checkbox]")) a.blur();
  });
}, { capture: true });

// The hand only works over the timeline: elsewhere Space plays on the way
// down, without waiting for the key to come up (S7).
let space: { used: boolean } | null = null;
canvasEl.addEventListener("pointerenter", () => { overTimeline = true; });
canvasEl.addEventListener("pointerleave", () => { overTimeline = false; pointerX = null; });
canvasEl.addEventListener("pointermove", (ev) => { pointerX = local(ev).x; });
addEventListener("keydown", (ev) => {
  if (ev.code !== "Space" || keysTaken(ev.target as HTMLElement, ev)) return;
  ev.preventDefault();
  ev.stopPropagation();
  if (ev.repeat || space) return;
  space = { used: !overTimeline };
  if (!overTimeline) { transport(); return; }
  setCursor();
}, { capture: true });
addEventListener("keyup", (ev) => {
  if (ev.code !== "Space" || !space) return;
  ev.preventDefault();
  ev.stopPropagation();
  const used = space.used;
  space = null;
  setCursor();
  if (!used) transport();
}, { capture: true });
addEventListener("blur", () => { space = null; setCursor(); });

// A reviewer's keys: play, move, zoom and the picture; nothing that opens the project's tools.
const REVIEW_KEYS = new Set(["start", "back", "forward", "loop", "select-all", "deselect", "nudge-frame-left", "nudge-frame-right", "taller", "shorter",
  "zoom-in", "zoom-out", "zoom-sel", "zoom-back", "fit", "picture-window", "go-tc", "clock", "info-help", "shortcuts", "play-sel", "section-prev", "section-next", "cut-prev", "cut-next", "comment-next", "comment-prev", "follow", "wave-up", "wave-down"]);
// The listen view's keys: Space plays (transport), the rest moves between comments; nothing edits.
const LISTEN_KEYS = new Set(["comment-next", "comment-prev", "shortcuts", "info-help"]);
// What only means something on the timeline; the Session View has its own keys (sessionKey).
const ARRANGE_ONLY = new Set(["center-playhead", "cut", "copy", "paste", "duplicate", "split", "heal", "crossfade", "fade-in", "fade-out", "remove-crossfade", "gain-up", "gain-down", "delete-time", "insert-time", "delete", "select-all", "deselect",
  "nudge-left", "nudge-right", "clip-prev", "clip-next", "nudge-frame-left", "nudge-frame-right", "spot", "hit-next", "hit-prev", "hit-extend", "hit-extend-back", "track-up", "track-down", "taller", "shorter", "fold",
  "zoom-in", "zoom-out", "zoom-sel", "zoom-back", "zoom-toggle", "fit", "fit-tracks", "grid-narrow", "grid-wide", "snap",
  "play-sel", "paste-fill", "repeat", "trim-sel", "trim-start", "trim-end", "shuffle-delete", "restore-sel", "range-up", "range-down", "range-grow-up", "range-grow-down",
  "rename-clip", "spot", "wave-up", "wave-down", "taller-sel", "shorter-sel", "restore-sel-fwd", "track-move-up", "track-move-down"]);
const FOCUSABLE = "button, a, input, [tabindex], [role=button], [role=slider]";
// Browser keys that leave the project or cover it (Back and Forward, bookmark,
// Downloads, Find, History, Clear Data): taken in both views whatever the key
// set binds, so a key set without them can't send you out (test 2026-10-28 A5).
// In the Togeda window on a Mac, Cmd+H is the Mac's Hide Togeda (the app menu), not a browser key.
const BROWSER_KEYS = ["Alt+ArrowLeft", "Alt+ArrowRight", "Mod+[", "Mod+]", "Mod+D", "Mod+J", "Mod+F", "Mod+I", "Mod+Y", ...(inApp && isMac ? [] : ["Mod+H"]), "Mod+Shift+Backspace", "Mod+Shift+Delete"];
/** Whether a command may run now, from a key or the Mac's menu bar: the same checks for both. */
function canRun(c: Command): boolean {
  if (dragging()) return false; // no undo or edits in the middle of a drag (N4)
  if (st.view === "session" && ARRANGE_ONLY.has(c.id)) return false;
  if ((!c.viewer && !canEdit()) || (c.enabled && !c.enabled())) return false;
  if (LISTEN) return LISTEN_KEYS.has(c.id);
  return !REVIEW || REVIEW_KEYS.has(c.id);
}
addEventListener("keydown", (ev) => {
  const t = ev.target as HTMLElement;
  if (keysTaken(t, ev) || (ev.key === "Enter" && t.closest("button, a, [role=button]"))) return;
  // PUX-2: no save, always saved; Cmd+S says so, so the habit isn't met with silence.
  if ((ev.metaKey || ev.ctrlKey) && ev.code === "KeyS") {
    ev.preventDefault();
    if (!ev.repeat) toast(sync.statusState() === "saved" ? "Saved: Togeda saves every change by itself." : "Togeda saves every change by itself: yours are kept in this browser until they reach the server.");
    return;
  }
  // Esc leaves comment mode, and only that: the selection stays.
  if (ev.code === "Escape" && collab?.commentMode) { ev.preventDefault(); collab.setCommentMode(false); return; }
  // Esc stops a long Undo History jump where it is, and only that.
  if (ev.code === "Escape" && jumping) { ev.preventDefault(); jumping(); return; }
  if (st.view === "session" && !t.closest("[role=slider], [role=separator]") && !dragging()
    && sessionKey(ev, ctx.session, st, model.tracks().map((x) => x.id))) { ev.preventDefault(); return; }
  const c = commands.find((x) => (x.id !== "play" || ev.code !== "Space") && x.keys.some((k) => matches(ev, k)));
  // Cmd+V: the browser's paste event comes first, with any files copied in Finder (pasteFiles); else Togeda's clips.
  if (c?.id === "paste") {
    lastKey = ev.code;
    if (ev.repeat) ev.preventDefault(); else startPaste();
    return;
  }
  const plain = !ev.metaKey && !ev.ctrlKey && !ev.altKey;
  if (!c) {
    if ((plain && (ev.code === "Quote" || ev.code === "Slash")) || BROWSER_KEYS.some((k) => matches(ev, k))) ev.preventDefault(); // Firefox's Quick Find
    return;
  }
  lastKey = ev.code;
  // Tab switches Arrangement and Session View (Leo 2026-11-28, every key set) from anywhere but a
  // control someone tabbed to: there it moves the focus on. A click's focus (a list, the piano roll) isn't :focus-visible.
  const tab = ev.code === "Tab";
  if (tab && t !== document.body && t.matches(FOCUSABLE) && t.matches(":focus-visible")) return;
  if ((c.id === "copy" || c.id === "cut") && getSelection()?.toString()) return; // copying text from a panel
  // Every key that is Togeda's stays Togeda's, even where it does nothing right
  // now: otherwise the browser bookmarks (Cmd+D), opens Downloads (Cmd+J) or, on
  // Windows, goes Back and leaves the project (Alt+←). Tab is left to move focus.
  if (st.view === "session" && ARRANGE_ONLY.has(c.id)) { if (!tab) ev.preventDefault(); return; }
  ev.preventDefault();
  if (!canRun(c)) { if (!dragging()) trace.event("cmd", { id: c.id, from: "key", off: true }); return; }
  cmdFrom = "key";
  c.run();
});

// ---------- Keys in the Togeda app (Leo 2026-11-30, "make shortcuts desktop native as well"; ./appKeys.ts) ----------

// What the app may do itself now: Play and Stop in Native, with the keys this page doesn't need for itself
// (a field, list, roll or the Space hand has them), from where Play would start (as playFromCursor).
let cueSent: { from: number; tick: number } | null = null;
function appKeyState() {
  const play = commands.find((c) => c.id === "play");
  const t = (document.activeElement as HTMLElement | null) ?? document.body;
  const take = !!play && engine.ready && engine.nativeOn && !LISTEN && !rec.on && !cueing && !dragging() && clipPreviewAt() === null && canRun(play);
  const free = !take || !play ? [] : play.keys.filter((k) => {
    const ev = fakeKey(k) as KeyboardEvent;
    if (keysTaken(t, ev) || (ev.key === "Enter" && t.closest("button, a, [role=button]"))) return false;
    if (k === "Space" && overTimeline) return false; // held, Space is the hand there
    return !(st.view === "session" && /^(Enter|Escape|Backspace|Arrow)/.test(ev.key)); // the Session View's own (sessionKey)
  }).flatMap(appCombos);
  let cue = null;
  cueSent = null;
  if (take && !engine.playing() && !launcher.playing()) {
    const at = st.range ? Math.min(st.range.s, st.range.e) : mark?.tick;
    const moved = playheadWins && playheadWins.mark === mark && playheadWins.range === st.range;
    const tick = Math.max(0, at !== undefined && !moved ? at : st.stopTick);
    const [num, den] = model.sigAt(tick);
    cue = { from: model.ticksToFrames(tick), bpm: model.bpmAt(tick), num, den };
    cueSent = { from: cue.from, tick };
  }
  setKeyState({ take, free, cue });
}
/** Where the playhead was heard when the engine had played to frame `raw` (heardTick, for one frame). */
function heardAt(raw: number): number {
  const lag = heardLagMs() / 1000 * model.rate();
  if (raw >= engine.from && raw - engine.from < lag) return model.framesToTicks(engine.from);
  const L = st.loop;
  let t = model.framesToTicks(raw - lag);
  if (L.on && L.e > L.s && !launcher.playing() && t < L.s && model.framesToTicks(raw) >= L.s) t = L.e - (L.s - t);
  return Math.max(0, t);
}
/** The app played or stopped Native on a key, at once: the rest of Play and Stop here (togglePlay's, without the engine). */
function appTransport(did: "play" | "stop", at: number) {
  if (LISTEN) return;
  ownTransport();
  cmdFrom = "key";
  trace.event("cmd", { id: "play", from: "app" });
  cueing = null;
  locating = null;
  if (did === "stop") {
    autoStop();
    st.stopTick = stopReturns() && playStart !== null ? playStart : heardAt(at); // where it was heard (Leo 2026-11-30, "exact moment")
    endStopAt(); launcher.stopped(); dirtyEngine = true;
    engine.appDid(false, at);
    sync.setPresence({ play: null });
    showTick(st.stopTick);
  } else {
    stopClipPreview();
    if (!engine.started) engine.start();
    st.stopTick = cueSent?.from === at ? cueSent.tick : model.framesToTicks(at);
    playheadWins = null;
    endStopAt();
    engine.appDid(true, at);
    playStart = st.stopTick;
    followPaused = false;
    dirtyEngine = true;
  }
  invalidate(false);
  ui.bump();
  appKeyState();
}
if (inApp && !inWinApp) {
  onAppEvent((e) => {
    if (e.t === "transport") appTransport(e.did, e.at);
    if (e.t === "userKeys") { userKeys = e.keys; setKeySet(keySet); }
  });
  // Said again when it may have changed: focus, the pointer over the timeline, a click or key, and 4 times a second.
  const soon = () => setTimeout(appKeyState, 0);
  for (const t of ["focusin", "focusout", "pointerup", "keyup"] as const) addEventListener(t, soon, true);
  canvasEl.addEventListener("pointerenter", soon);
  canvasEl.addEventListener("pointerleave", soon);
  setInterval(appKeyState, 250);
}

// ---------- Right-click menus ----------

let keyMenuAt = -1e9; // a menu opened from the keyboard: the browser's contextmenu event follows it
function openMenu(x: number, y: number, items: MenuEntry[], keyboard = false, label?: string) {
  if (keyboard) keyMenuAt = performance.now();
  st.menu = { x, y, items: forRole(items), keyboard, label }; ui.bump();
  // A dev build checks each menu as it opens (./menuRules.ts): keys from the key set, no choice-naming labels.
  if (import.meta.env.DEV) { const p = menuProblems(items, menuRuleDeps()); if (p.length) console.warn(`Menu rules:\n${p.join("\n")}`); }
}
const menuRuleDeps = () => ({ keyOf: keyOfId, isCommand: (id: string) => commands.some((c) => c.id === id), commandLabel: (id: string) => commands.find((c) => c.id === id)?.label });
/** Tests (menus-e2e): every right-click menu as it would open now, and what breaks the rules across them (one label per id). */
/** True while menuReport() builds menus to look at them: building a menu must not select anything then. */
let menuProbe = false;
function menuReport() {
  menuProbe = true;
  try { return menuReportOf(); } finally { menuProbe = false; }
}
function menuReportOf() {
  const clip = scene.clips.find((c) => c.editable);
  const track = st.selectedTrack ?? model.tracks()[0]?.id ?? null;
  const menus: Record<string, MenuEntry[]> = {
    ...(track ? { track: trackMenu(track) } : {}),
    ...(model.returns()[0] ? { return: trackMenu(model.returns()[0].id) } : {}),
    ruler: rulerMenu(playheadTick()),
    lane: canvasMenu({ area: "lane", tick: playheadTick(), row: null, clip: null, part: null }),
    ...(clip ? { clip: canvasMenu({ area: "lane", tick: clip.s, row: clip.row, clip, part: "body" }) } : {}),
    ...(model.video() ? { picture: picEdit.menu(), "picture-window": picEdit.windowItems() } : {}),
  };
  const labels = new Map<string, string>(), deps = { ...menuRuleDeps(), labels };
  const problems = Object.entries(menus).flatMap(([k, m]) => menuProblems(m, deps).map((p) => `${k}: ${p}`));
  const count = (m: MenuEntry[]) => tidy(m).filter((e) => e !== "-").length;
  return { counts: Object.fromEntries(Object.entries(menus).map(([k, m]) => [k, count(forRole(m))])), problems };
}
/** Someone who can never edit here: a viewer, a commenter, a reviewer, an old version open. */
const viewOnly = () => !!REVIEW || !!version || sync.role() >= 2;
/**
 * A menu for who is looking: edits are left out for someone who can only view (Mac menus hide what never applies)
 * and greyed out while editing is paused for a moment (a project opening, an Undo History jump), so the menu doesn't change shape.
 */
function forRole(items: MenuEntry[]): MenuEntry[] {
  const never = viewOnly(), off = !canEdit();
  return items.flatMap((e): MenuEntry[] => {
    if (e === "-") return [e];
    if ("items" in e) { const sub = forRole(e.items); return sub.some((x) => x !== "-") ? [{ ...e, items: sub }] : []; }
    if (!e.edit) return [e];
    return never ? [] : [{ ...e, disabled: e.disabled || off }];
  });
}
function closeMenu() { if (st.menu) { st.menu = null; ui.bump(); } }
/** A command's first key as menus write it, "" without one. */
const keyOfId = (id: string) => { const k = commands.find((x) => x.id === id)?.keys[0]; return k ? keyLabel(k) : undefined; };
/** A menu entry for a command, with its shortcut. */
function cmd(id: string, over: { label?: string; run?: () => void; disabled?: boolean; keys?: string; swatch?: string; hint?: string } = {}): MenuEntry {
  const c = commands.find((x) => x.id === id)!;
  const checked = c.checked?.();
  return {
    id, label: over.label ?? menuLabel(c), keys: over.keys ?? (c.keys[0] ? keyLabel(c.keys[0]) : undefined), run: over.run ?? c.run,
    ...(over.swatch ? { swatch: over.swatch } : {}), ...(over.hint ? { hint: over.hint } : {}),
    disabled: over.disabled ?? (c.enabled ? !c.enabled() : false), edit: !c.viewer,
    ...(checked !== undefined ? { checked } : {}),
  };
}

/**
 * Ask Agent… under Add Comment… (Leo 2026-11-29, rec 1 of the comment menu page): the New Comment box on exactly
 * this piece, with Ask Agent its main button (in a browser, a comment to @Claude). `comment` adds Add Comment… too,
 * for menus that had none.
 */
function askItems(anchor: Anchor | null, o: { comment?: boolean } = {}): MenuEntry[] {
  const off = !collab?.canComment() || !anchor;
  const on = (ask: boolean) => () => { if (anchor) collab?.commentOn(anchor, { ask }); };
  return [
    ...(o.comment ? [{ id: "comment-piece", label: "Add Comment…", disabled: off, run: on(false) }] : []),
    { id: "ask-agent", label: "Ask Agent…", disabled: off, run: on(true) },
  ];
}

function canvasMenu(h: Hit, x = -1, y = -1): MenuEntry[] {
  if (h.area !== "lane") return rulerMenu(h.tick);
  const row = h.row !== null ? rows[h.row] : null;
  if (row?.kind === "tempo") return tempoEdit.menu(h.tick, x, y);
  if (row?.kind === "plan") return planEdit.menu(h.tick, x, y);
  if (row?.kind === "auto" && row.laneId) return laneMenu(row.trackId, row.laneId as AutoTarget, h.tick);
  if (row?.kind === "picture") return picEdit.menu();
  if (row && row.kind !== "master" && !menuProbe) st.selectedTrack = row.trackId;
  const takeItems: MenuEntry[] = [];
  if (row?.kind === "lane" && row.laneId) {
    const t = model.tracks().find((x) => x.id === row.trackId);
    const lane = t?.lanes.find((l) => l.id === row.laneId);
    if (t && lane) {
      const sel = st.laneSel?.track === t.id && st.laneSel.lane === lane.id;
      takeItems.push(
        cmd("copy-to-main", { label: sel ? "Copy Selection to Main" : `Copy ${lane.name} to Main`, disabled: false, run: () => copyToMain(t.id, lane.id) }), "-");
      // Inside the take's selection its menu, and the selection stays: Delete takes that part of the take out.
      if (sel && h.tick >= st.laneSel!.s && h.tick < st.laneSel!.e) return [...takeItems, cmd("delete")];
    }
  }
  const tick = snap(h.tick);
  const track = row?.kind === "track" ? row.trackId : null;
  const inRange = st.range && h.tick >= st.range.s && h.tick < st.range.e && !!track && st.range.tracks.includes(track);
  const commenting = !!collab?.canComment();
  const process = (more: MenuEntry[] = []): MenuEntry => ({ id: "process-menu", label: "Process", items: [
    cmd("normalize"), cmd("reverse"), cmd("consolidate"), cmd("strip-silence"), cmd("quantize-audio"), cmd("process"), ...more,
  ] });
  const fades: MenuEntry = { id: "fades-menu", label: "Fades", items: [cmd("fades"), cmd("crossfade"), "-", cmd("remove-crossfade")] };
  if (h.clip && !inRange) { // inside a range the range's menu, and the range stays
    if (!menuProbe && !st.selection.includes(h.clip.key)) select([h.clip.key]);
    const one = h.clip.editable ? h.clip.clipId : null;
    const c = one ? model.clipById(one) : undefined;
    const at = snap(h.tick);
    // Pro Tools' clip menu: split and trim, the clipboard, gain, spot and processing, then the clip's name and look.
    return [
      ...takeItems,
      { id: "split-here", label: "Split Here", edit: true, disabled: !one, run: () => { if (one) splitKeep([one], at); } },
      { id: "separate-menu", label: "Separate Clip", items: [cmd("separate-hits"), cmd("separate-grid")] },
      cmd("find-loop"),
      ...(inApp && isMac ? [{ id: "kit-menu", label: "Slice to MIDI Track", items: [cmd("kit-hits"), cmd("kit-grid"), cmd("kit-clips")] }] : []),
      { id: "trim", label: "Trim", items: [
        { id: "trim-start-here", label: "Trim Start to Here", edit: true, disabled: !one, run: () => { const x = c && movable([c]).length && trimmed(c, at, Infinity); if (one && x) setSpans([{ id: one, span: x }]); } },
        { id: "trim-end-here", label: "Trim End to Here", edit: true, disabled: !one, run: () => { const x = c && movable([c]).length && trimmed(c, -Infinity, at); if (one && x) setSpans([{ id: one, span: x }]); } },
        "-",
        cmd("trim-prev"), cmd("trim-next"),
      ] },
      fades,
      "-",
      cmd("cut"), cmd("copy"), cmd("paste"), cmd("duplicate"), cmd("repeat"), cmd("delete"),
      "-",
      { id: "clip-gain", label: "Clip Gain", items: [
        cmd("gain-up"), cmd("gain-down"),
        "-",
        { id: "reset-gain", label: "Reset Clip Gain", edit: true, disabled: !c?.gainDb, run: () => { if (one) model.setClip(one, { gainDb: 0 }); } },
      ] },
      cmd("spot"),
      process(),
      "-",
      cmd("rename-clip", { run: () => { if (one) renameClip(one); }, disabled: !one }),
      clipColorMenu(c),
      cmd("clip-mute"), cmd("clip-lock"),
      ...(c?.notes ? ["-" as const, cmd("duplicate-alias"), cmd("link-aliases"), cmd("unlink-alias")] : []),
      "-",
      { id: "comment-clip", label: "Add Comment to Clip", disabled: !commenting, run: () => collab?.openNewComment() },
      ...askItems(c ? { k: "clip", clip: c.id, dt: 0, dl: model.clipEnd(c) - c.span.s } : null),
    ];
  }
  if (inRange) return [
    ...takeItems,
    { id: "comment-selection", label: "Add Comment to Selection", disabled: !commenting, run: () => collab?.openNewComment() },
    ...askItems(st.range ? { k: "time", s: st.range.s, e: st.range.e, track: st.range.tracks.length === 1 ? st.range.tracks[0] : null } : null),
    { id: "loop-selection", label: "Loop Selection", run: loopSelection },
    { id: "playhead-here", label: "Move Playhead Here", run: () => locate(tick) },
    "-",
    cmd("split"), { id: "separate-menu", label: "Separate Clip", items: [cmd("separate-hits"), cmd("separate-grid")] }, cmd("heal"), cmd("trim-sel"), fades, process([cmd("measure-loudness")]),
    "-",
    cmd("cut"), cmd("copy"), cmd("paste-fill"), cmd("duplicate"), cmd("repeat"), cmd("delete"),
    "-",
    cmd("insert-time"), cmd("delete-time"),
    { id: "time-menu", label: "Time", items: [cmd("insert-time-here"), cmd("shuffle-delete"), "-", cmd("remove-gaps")] },
  ];
  return [
    ...takeItems,
    // Here, not at the insert line: no ⌘V beside it (that key pastes at the insert line).
    { id: "paste-here", label: "Paste Here", edit: true, disabled: clipboard.length === 0, run: () => paste(tick, track ?? st.selectedTrack) },
    { id: "import-here", label: "Import Audio…", edit: true, gesture: true, run: () => document.getElementById("import")?.click() },
    "-",
    ...(track ? [cmd("track-clips", { run: () => selectTrackClips(track) })] : []),
    cmd("select-all"),
    "-",
    { id: "playhead-here", label: "Move Playhead Here", run: () => locate(tick) },
    { id: "section-here", label: "Add Section Here", edit: true, run: () => addSection(tick) },
    { id: "comment-here", label: "Add Comment Here", disabled: !commenting, run: () => collab?.commentAt(tick) },
    ...askItems({ k: "time", s: Math.max(0, Math.round(tick)), e: null, track }),
    "-",
    cmd("new-track"), cmd("new-midi-track"),
    ...(track && model.track(track)?.midi ? [cmd("insert-midi-clip", { run: () => insertMidiClip({ track, tick: snap(tick) }) })] : []),
  ];
}

/** Color for the selected clips: a track color, or back to the track's. */
function clipColorMenu(c: Clip | undefined): MenuEntry {
  return { id: "clip-color", label: "Clip Color", items: colorItems("clip-color", c?.color, (i) => colorClips(i), "Track Color") };
}
/**
 * The 12 colors as menu entries (clips, sections): each with its swatch, the one in use checked; `none` first
 * names going back to no color of its own ("Track Color", "Gray").
 */
function colorItems(at: string, current: number | undefined, apply: (i: number | null) => void, none: string): MenuEntry[] {
  return [
    { id: `${at}-none`, label: none, checked: current === undefined, edit: true, run: () => apply(null) },
    "-",
    ...TRACK.map((hex, i) => ({ id: `${at}-${i}`, label: COLOR_NAMES[i], swatch: hex, checked: current === i, edit: true, run: () => apply(i) })),
  ];
}

/**
 * The ruler's menu (section strip, bar numbers, play strip): what to do at this time, then the section under it.
 * Loop, the tempo track, Follow Playback and Stop Returns are settings: the menu bar's View and Transport.
 */
function rulerMenu(tick: number): MenuEntry[] {
  const t = snap(tick);
  const sec = model.sections().find((s) => tick >= s.start && tick < s.end && s.key !== "all" && s.key !== "start");
  const items: MenuEntry[] = [
    { id: "playhead-here", label: "Move Playhead Here", run: () => locate(t) },
    { id: "section-here", label: "Add Section Here", edit: true, run: () => addSection(t) },
    { id: "comment-here", label: "Add Comment Here", disabled: !collab?.canComment(), run: () => collab?.commentAt(t) },
    ...askItems({ k: "time", s: Math.max(0, Math.round(t)), e: null, track: null }),
    tempoEdit.addItem(tick),
  ];
  if (sec) {
    const end = Number.isFinite(sec.end) ? sec.end : Math.max(model.songEndTick(), sec.start + 4 * model.ticksPerBar());
    const mk = model.markers().find((m) => m.id === sec.key);
    items.push("-",
      { id: "play-section", label: `Play from “${sec.name}”`, run: () => { locate(sec.start); if (!engine.playing()) play(); } },
      { id: "loop-section", label: `Loop “${sec.name}”`, run: () => { st.loop = { on: true, s: sec.start, e: end }; applyLoop(); ui.bump(); } },
      "-",
      { id: "rename-section", label: "Rename Section…", edit: true, run: () => renameSection(sec.key) },
      { id: "section-color", label: "Section Color", items: colorItems("section-color", mk?.color, (i) => model.setMarker(sec.key, { color: i }), "Gray") },
      // Logic's Lock SMPTE Position: the section keeps its time when the tempo changes.
      { id: "lock-section", label: "Lock to Time", checked: !!mk?.time, edit: true, run: () => model.setMarkerLock([sec.key], !mk?.time) },
      { id: "duplicate-section", label: "Duplicate Section", edit: true, run: () => duplicateSection(sec.key) },
      { id: "section-earlier", label: "Move Section Earlier", edit: true, disabled: model.sections()[0]?.key === sec.key, run: () => moveSection(sec.key, -1) },
      { id: "section-later", label: "Move Section Later", edit: true, disabled: !Number.isFinite(sec.end), run: () => moveSection(sec.key, 1) },
      "-",
      { id: "delete-section", label: "Delete Section Marker", danger: true, edit: true, run: () => model.deleteMarker(sec.key) },
      { id: "delete-section-time", label: "Delete Section and Its Time", danger: true, edit: true, run: () => deleteSectionTime(sec.key) });
  }
  return items;
}

// Output and Input (Pro Tools' words, Leo 2026-11-08 "output input"): Main or the mic first, then
// the other tracks; a route that would make a loop is greyed out.
function ioMenu(id: string): MenuEntry[] {
  const t = model.track(id);
  if (!t) return [];
  const routes = model.routes();
  const to = routes.get(id)?.to ?? null;
  const others = model.allTracks().filter((x) => x.id !== id);
  return [
    { id: "audio-to", label: "Output", items: [
      { id: "to-master", label: "Main", checked: to === null, edit: true, run: () => ctx.act.audioTo(id, null) },
      "-" as const,
      ...others.map((x) => ({ id: `to-${x.id}`, label: x.name, checked: to === x.id, edit: true,
        disabled: !model.canRoute(id, x.id, routes), run: () => ctx.act.audioTo(id, x.id) })),
    ] },
    ...(RECORDING && t.kind === "audio" && !t.midi ? [{ id: "audio-from", label: "Input", items: [
      { id: "from-none", label: "None", checked: !t.input, edit: true, disabled: rec.on, run: () => ctx.act.audioFrom(id, null) },
      { id: "from-mic", label: "Microphone", checked: t.input === MIC, edit: true, disabled: rec.on, run: () => ctx.act.audioFrom(id, MIC) },
      "-" as const,
      ...others.map((x) => ({ id: `from-${x.id}`, label: x.name, checked: t.input === x.id, edit: true,
        disabled: rec.on, run: () => ctx.act.audioFrom(id, x.id) })),
      // The interface's inputs, in the Togeda app with one (they record in Native).
      ...(interfacePairs(bridge.hardware).length ? ["-" as const] : []),
      ...interfacePairs(bridge.hardware).map((p) => ({ id: `from-hw-${p}`, label: pairName(p), checked: t.input === pairInput(p), edit: true,
        disabled: rec.on, run: () => ctx.act.audioFrom(id, pairInput(p)) })),
    ] }] : []),
  ];
}
/**
 * A plug-in's or rack's menu: its card's ··· in Track View and its insert line in a track header show the same
 * items in the same words (one list). `o` brings what only that place has: the card's Configure and Swap, the rack's
 * name field and fold; the header adds Show in Track View.
 */
function fxMenu(sel: string, track: string, unit: string, o: { configure?: (() => void) | null; swap?: () => void; rename?: () => void; fold?: () => void } = {}): MenuEntry[] {
  const t = track === model.masterId() ? model.masterTrack() : model.track(track);
  if (!t) return [];
  const ro = !canEdit();
  const rack = unit.startsWith("rack:") ? t.racks.find((r) => r.id === unit.slice(5)) : undefined;
  const s = rack ? undefined : t.fx.find((x) => x.key === unit);
  if (!rack && !s) return [];
  const name = rack ? rack.name : s!.name;
  const off = rack ? rack.bypass : s!.bypass;
  const folded = rack ? rack.folded : !!s!.folded;
  const ok = !!s && bridge.state === "ready" && bridge.chains.get(t.id)?.slots.find((x) => x.key === s.key)?.status === "ok";
  // One place left or right: a plug-in among the chain (past a rack's edge it leaves it), a rack among the units.
  const list = units(t), at = rack ? list.findIndex((u) => u.rack?.id === rack.id) : -1;
  const i = s ? t.fx.indexOf(s) : -1;
  const move = (d: -1 | 1) => (rack ? model.moveRack(t.id, rack.id, d) : model.placeUnit(t.id, s!.key, i + d));
  const first = rack ? at <= 0 : i <= 0, last = rack ? at === list.length - 1 : i === t.fx.length - 1;
  const several = st.fxSel.includes(unit) && st.fxSel.length > 1;
  const header = o.configure === undefined && !o.rename;
  return [
    ...(s ? [{ id: "fx-window", label: "Show Plug-in Window", disabled: !ok, run: () => bridge.openEditor(t.id, s.key) }] : []),
    { id: "fx-bypass", label: off ? "Turn On" : "Turn Off", disabled: ro,
      run: () => rack ? model.setRack(t.id, rack.id, { bypass: !off }) : model.setFxBypass(t.id, s!.key, !off) },
    ...(s ? [{ id: "fx-swap", label: "Swap…", disabled: ro, run: o.swap ?? (() => {
      if (bridge.state !== "ready") toast(`Swapping needs ${BRIDGE}: it lists your plug-ins. Connect to it at the top of Track View.`);
      else { st.insertEdit = { track: t.id, unit }; ui.bump(); }
    }) }] : []),
    // The card's Configure (which parameters it shows); null: none to show yet.
    ...(o.configure !== undefined ? [{ id: "fx-configure", label: "Configure…", disabled: ro || !o.configure, run: o.configure ?? (() => {}) }] : []),
    ...(o.rename ? [{ id: "fx-rename", label: "Rename Rack…", disabled: ro, run: o.rename }] : []),
    ...(header ? [{ id: "fx-show", label: "Show in Track View", run: () => { st.selectedTrack = sel; st.fx = true; st.fxSel = [unit]; invalidate(); } }] : []),
    "-",
    // The rack's own presets are on its title bar's preset line (Design A); a plug-in's are here.
    ...(rack && !header ? [] : presetEntries(t, unit, sel, ro)),
    "-",
    { id: "fx-fold", label: folded ? "Unfold" : "Fold", disabled: ro,
      run: o.fold ?? (() => rack ? model.setRack(t.id, rack.id, { folded: !folded }) : model.setFxFolded(t.id, s!.key, !folded)) },
    { id: "fx-left", label: "Move Left", disabled: ro || first, run: () => move(-1) },
    { id: "fx-right", label: "Move Right", disabled: ro || last, run: () => move(1) },
    "-",
    ...(rack ? [] : [{ id: "fx-group", label: several ? "Group Selected Plug-ins" : "Group Plug-ins", keys: keyOfId("group-fx"), disabled: ro,
      run: () => { st.selectedTrack = sel; st.fx = true; if (!st.fxSel.includes(unit)) st.fxSel = [unit]; groupFx(unit); } }]),
    ...(rack || s!.rack ? [{ id: "fx-ungroup", label: "Ungroup Plug-ins", keys: keyOfId("ungroup-fx"), disabled: ro,
      run: () => { st.selectedTrack = sel; st.fx = true; ungroupFx(unit); } }] : []),
    "-",
    // On the plug-in, at what you hear now (rec 2): the agent reads its settings (`togeda fx … show`).
    ...(s ? [...askItems({ k: "time", s: Math.max(0, Math.round(heardTick())), e: null, track: t.id, piece: { k: "fx", slot: s.key, name: s.name } }, { comment: true }), "-" as const] : []),
    { id: "fx-delete", label: rack ? `Delete ${name} and Its Plug-ins` : `Delete ${name}`, keys: rack ? undefined : keyOfId("delete"), danger: true, disabled: ro,
      run: () => { model.removeUnits(t.id, [unit]); st.fxSel = []; ui.bump(); } },
  ];
}
/** A plug-in's presets (./presets.ts): Load Preset › (yours, the one in use checked) and Save Preset…. */
function presetEntries(t: Track, unit: string, sel: string, ro: boolean): MenuEntry[] {
  const s = unit.startsWith("rack:") ? undefined : t.fx.find((x) => x.key === unit);
  const mine = s ? presetsFor(s).here : rackPresets();
  const h = { ...presetHost, canEdit, toast };
  const done = (p: Promise<string | null>) => void p.then((u) => { if (u) { st.selectedTrack = sel; st.fxSel = [u]; invalidate(); } },
    (e: unknown) => toast(e instanceof Error ? e.message : String(e)));
  const at = unitIndex(t, unit);
  return [
    mine.length && !ro
      ? { id: "insert-presets", label: "Load Preset", items: mine.map((e): MenuEntry => ({ id: `insert-preset-${e.id}`, label: e.name, data: { "card-preset": e.name },
          checked: presetState(t, unit).ref?.id === e.id, run: () => done(loadPreset(h, e, t.id, at, unit)) })) }
      : { id: "insert-presets", label: "Load Preset", disabled: true, run: () => {} },
    { id: "insert-save-preset", label: "Save Preset…", data: { "card-save-preset": "" }, disabled: ro || !presetsLoaded(), run: () => done(askAndSave(h, t, unit, presetState(t, unit).ref?.name ?? (s ? s.name : t.racks.find((r) => `rack:${r.id}` === unit)?.name ?? ""))) },
  ];
}
/** Every clip on a track selected (the track menu's and the menu bar's Select All Clips on Track). */
function selectTrackClips(id: string | null) {
  if (id) select(scene.clips.filter((c) => c.editable && rows[c.row]?.trackId === id).map((c) => c.key));
}
/**
 * A track header's menu (Pro Tools' track name menu). It acts on the clicked track, or on every selected track
 * when the clicked one is among them (the menu selects it as it opens); check marks show the clicked track.
 * Order: name and color, state, routing and views, grouping, then the big ones last. Height, moving tracks and
 * New Track are in the menu bar's Track and View menus (the toolbar's More in a browser).
 */
/** An automation lane's menu, with Add Comment… and Ask Agent… on the lane (its selected range, else here). */
function laneMenu(track: string, target: AutoTarget, tick: number | null): MenuEntry[] {
  const node = autoEdit.nodeOf(track), sel = node && st.autoSel?.node === node && st.autoSel.target === target && st.autoSel.e > st.autoSel.s ? st.autoSel : null;
  const at = sel ? { s: sel.s, e: sel.e } : { s: Math.max(0, Math.round(tick ?? heardTick())), e: null };
  return [...autoEdit.menu(track, target, tick), "-",
    ...askItems({ k: "time", ...at, track, piece: { k: "lane", target, name: targetName(target, node) } }, { comment: true })];
}
/** A comment on a whole track (rec 2): pinned at the project's start on its row. */
const wholeTrack = (id: string): Anchor => ({ k: "time", s: 0, e: null, track: id, piece: { k: "track" } });

function trackMenu(id: string): MenuEntry[] {
  const t = model.track(id);
  if (!t) return [];
  const showFx: MenuEntry = { id: "plugins", label: "Show in Track View", run: () => ctx.act.openFx(id) };
  const state: MenuEntry[] = [
    cmd("mute"), cmd("solo"),
    // Solo Safe's click on S is a mouse gesture, not a key: it's a hint beside the name, not in the key column.
    ...(t.vca ? [] : [cmd("solo-safe", { hint: `${isMac ? "⌘" : "Ctrl+"}click S` }), cmd("make-inactive")]),
    ...(t.group || t.vca || t.kind === "return" ? [] : [cmd("protect-track")]),
    ...(RECORDING && t.kind === "audio" && !t.group && !t.vca ? [{ id: "arm", label: "Record Enable", checked: st.armed === id, edit: true, disabled: rec.on, run: () => ctx.act.arm(id) }] : []),
  ];
  const deleteOne: MenuEntry = { id: "delete-here", label: "", keys: keyOfId("delete-track"), danger: true, edit: true, run: () => deleteTracks([id]) };
  if (t.kind === "return") return [
    cmd("rename-track"),
    "-",
    ...state,
    "-",
    ...ioMenu(id),
    showFx,
    "-",
    ...askItems(wholeTrack(id), { comment: true }),
    "-",
    { ...deleteOne, id: "delete-return", label: "Delete Return Track", run: () => {
      model.deleteTrack(id);
      if (st.selectedTrack === id) st.selectedTrack = null;
      toast(`Deleted ${t.name}. ${keyLabel("Mod+Z")} brings it back.`);
    } },
  ];
  if (t.vca) return [
    cmd("rename-track"), trackColors(),
    "-",
    ...state,
    "-",
    { id: "vca-select", label: "Select Its Tracks", run: () => { const m = model.vcaMembers(id); if (m.length) { st.trackSel = m.length > 1 ? m : []; st.selectedTrack = m[0]; invalidate(); } } },
    "-",
    { ...deleteOne, id: "delete-vca", label: "Delete VCA", run: () => {
      model.deleteTrack(id);
      if (st.selectedTrack === id) st.selectedTrack = null;
      toast(`Deleted ${t.name}; its tracks keep their own volume. ${keyLabel("Mod+Z")} brings it back.`);
    } },
  ];
  // Mix groups and VCAs this track can join; with several tracks selected, all of them do.
  const picked = () => (selectedTracks().includes(id) ? selectedTracks() : [id]).filter((x) => !model.track(x)?.vca);
  const n = selectedTracks().includes(id) ? picked().length : 1;
  const forPicked = (fn: (x: string) => void) => undo.step("Mix Group", () => picked().forEach(fn));
  const mg = model.mixGroup(t.mix);
  const vcas = model.tracks().filter((x) => x.vca);
  const mixMenu: MenuEntry = { id: "mix-group", label: "Mix Group", items: [
    { id: "mix-new", label: n > 1 ? `New Mix Group from ${n} Tracks` : "New Mix Group", edit: true, run: () => newMixGroup(id) },
    "-" as const,
    ...model.mixGroups().map((g) => ({ id: `mix-${g.id}`, label: g.name, swatch: TRACK[((g.color % 12) + 12) % 12], checked: t.mix === g.id, edit: true,
      run: () => forPicked((x) => model.setMix(x, t.mix === g.id ? null : g.id)) })),
    ...(mg ? ["-" as const,
      { id: "mix-on", label: mg.on ? `Turn Off ${mg.name}` : `Turn On ${mg.name}`, edit: true, run: () => model.setMixGroup(mg.id, { on: !mg.on }) },
      { id: "mix-delete", label: `Delete ${mg.name}`, danger: true, edit: true, run: () => model.deleteMixGroup(mg.id) }] : []),
  ] };
  const vcaMenu: MenuEntry = { id: "vca", label: "VCA", items: [
    { id: "vca-new", label: n > 1 ? `New VCA for ${n} Tracks` : "New VCA for This Track", edit: true, run: () => newVca(id) },
    "-" as const,
    ...vcas.map((v) => ({ id: `vca-${v.id}`, label: v.name, checked: t.vcaOf === v.id, edit: true,
      run: () => forPicked((x) => model.setVca(x, t.vcaOf === v.id ? null : v.id)) })),
  ] };
  // Several selected tracks: color, hide and delete go to all of them (Pro Tools).
  const sel = selectedTracks().includes(id) ? selectedTracks().filter((x) => x !== "master") : [id];
  const many = sel.length > 1 ? ` ${sel.length} Tracks` : " Track";
  return [
    cmd("rename-track"), trackColors(sel.length),
    "-",
    ...state,
    "-",
    ...ioMenu(id),
    // Pro Tools' timebase: Bars (ticks) or Time (samples), Leo 2026-10-28.
    { id: "timebase", label: "Timebase", items: [cmd("timebase-bars"), cmd("timebase-time"), "-", cmd("timebase-all-bars"), cmd("timebase-all-time")] },
    ...(t.kind === "audio" && !t.vca && !t.group ? [{ id: "role", label: "Role", items: ["none", ...TRACK_ROLES].map((r) => cmd(`role-${r}`)) }] : []),
    showFx,
    // Takes are the arrangement's: not on a Session View column head.
    ...(t.lanes.length && st.view !== "session" ? [cmd("fold")] : []),
    "-",
    ...(t.group ? [
      { id: "fold-group", label: st.closedGroups.has(id) ? "Open Group" : "Close Group", run: () => ctx.act.foldGroup(id) },
      { id: "ungroup", label: "Ungroup Tracks", keys: keyOfId("ungroup-fx"), edit: true, run: () => { st.selectedTrack = id; ungroupSelected(); } },
    ] : [
      { id: "group-fx", label: selectedTracks().length > 1 && selectedTracks().includes(id) ? `Group ${selectedTracks().length} Tracks` : "Group Tracks",
        keys: keyOfId("group-fx"), edit: true, run: () => { if (!selectedTracks().includes(id)) selectTrack(id); groupSelectedTracks(); } },
      ...(t.parent ? [{ id: "out-of-group", label: "Move Out of Group", edit: true, run: () => model.moveIntoGroup(id, null) }] : []),
    ]),
    mixMenu,
    vcaMenu,
    "-",
    ...askItems(wholeTrack(id), { comment: true }),
    "-",
    ...(t.group ? [] : [cmd("duplicate-track", { run: () => duplicateTrack(id) })]),
    ...(!t.group && chains(model).some((x) => x.id === id) ? [cmd("commit-track")] : []),
    // Sound groups rec 2: two or more selected MIDI tracks, or a kit made from tracks (Togeda for Mac).
    ...(inApp && isMac && t.midi && !t.group && selectedTracks().includes(id) && kitPicks().length > 1 ? [cmd("combine-kit")] : []),
    ...(inApp && isMac && model.kitSources(id).length ? [cmd("update-kit")] : []),
    // Tracks between projects (CLAUDE.md, package 2): from the track headers.
    ...(t.group ? [] : [cmd("save-as-project")]),
    { id: "hide-here", label: `Hide${many}`, run: () => hideTracks(sel, true) },
    { ...deleteOne, label: sel.length > 1 ? `Delete ${sel.length} Tracks` : t.group ? "Delete Group and Its Tracks" : "Delete Track", run: () => deleteTracks(sel) },
  ];
}
/** Track Color ▸ for the selected tracks (the commands the menu bar's Track › Track Color has). */
function trackColors(n = 1): MenuEntry {
  return { id: "color", label: n > 1 ? `Color of ${n} Tracks` : "Track Color",
    items: TRACK.map((hex, i) => cmd(`track-color-${i}`, { swatch: hex })) };
}
// Commit Track (./commit.ts): prints the track through its plug-ins to a new track under it; several selected
// tracks print together (rec 3), one Undo step.
const committing = new Set<string>();
/** The selected tracks Commit Track takes: audio tracks with plug-ins on (the selected one alone when only it is). */
function commitPicks(): string[] {
  const withFx = new Set(chains(model).map((x) => x.id));
  return selTracks().filter((id) => { const t = model.track(id); return !!t && !t.group && withFx.has(id); });
}
async function commit(ids: string[]) {
  ids = ids.filter((id) => !committing.has(id));
  const tracks = ids.map((id) => model.track(id)).filter((t): t is NonNullable<typeof t> => !!t);
  if (!tracks.length || !canEdit()) return;
  for (const t of tracks) {
    const problem = commitProblem(model, t, bridge);
    if (problem) { toast(problem); return; }
  }
  const what = tracks.length > 1 ? `${tracks.length} tracks` : tracks[0].name;
  for (const t of tracks) committing.add(t.id);
  const done = () => { for (const t of tracks) committing.delete(t.id); };
  if (!await originalsFirst(media, model.clips().filter((c) => ids.includes(c.span.t)).map((c) => c.blob), "Commit Track", "Commit")) { done(); return; }
  const release = holdReload("Commit Track"); // Reload (the update bar) asks first
  let shown = -1;
  toast(`Committing ${what}…`);
  try {
    const nids = await commitTracks({ model, media, engine, bridge, undo, progress: (d) => {
      const pct = Math.floor(d * 10) * 10;
      if (pct !== shown) { shown = pct; toast(`Committing ${what}… ${pct}%`); }
    } }, tracks.map((t) => t.id));
    st.selectedTrack = nids[0];
    reveal(nids[0], null);
    toast(tracks.length > 1
      ? `Committed ${tracks.length} tracks to new tracks. The originals are muted with their plug-ins off; ${keyLabel("Mod+Z")} undoes it.`
      : `Committed ${what} to a new track. The original is muted with its plug-ins off; ${keyLabel("Mod+Z")} undoes it.`);
  } catch (e) {
    toast(`Couldn't commit ${what}: ${(e as Error).message}`);
  } finally { done(); release(); }
}
// Right-clicking anywhere else while a menu is open just closes it.
addEventListener("contextmenu", (ev) => {
  if (performance.now() - keyMenuAt < 500) { ev.preventDefault(); return; } // the browser's own event for Shift+F10
  if (st.menu && !(ev.target as HTMLElement).closest("[role=menu]")) { ev.preventDefault(); closeMenu(); }
}, { capture: true });
blockNativeMenu();

// Shift+F10 or the Menu key opens the menu of what has the keyboard (C4):
// a focused track header or strip, else the selected clips, else the
// selected track, else the timeline at the playhead.
addEventListener("keydown", (ev) => {
  if (!(ev.key === "ContextMenu" || (ev.key === "F10" && ev.shiftKey))) return;
  const t = ev.target as HTMLElement;
  if (t.closest("[role=dialog], [role=menu], [role=listbox]") || t.matches("input:not([type=range]), textarea, select")) return;
  ev.preventDefault();
  const at = (el: Element | null) => { const r = el?.getBoundingClientRect(); return r ? { x: r.left + 16, y: r.top + Math.min(r.height, 24) } : null; };
  const own = t.closest<HTMLElement>("[data-strip], #headers [data-track]");
  const trackId = own?.dataset.strip ?? own?.dataset.track;
  if (trackId) { const p = at(own)!; st.selectedTrack = trackId; openMenu(p.x, p.y, trackMenu(trackId), true); return; }
  if (st.view === "session") { // the focused slot's or scene's menu
    const s = st.slot;
    const el = s && document.querySelector(s.track === "main" ? `[data-scene="${CSS.escape(s.scene)}"]` : `[data-slot="${CSS.escape(`${s.track}/${s.scene}`)}"]`);
    const p = at(el ?? null);
    if (s && p) { if (s.track === "main") ctx.session.sceneMenu(s.scene, p.x, p.y); else ctx.session.slotMenu(s.track, s.scene, p.x, p.y); keyMenuAt = performance.now(); }
    return;
  }
  const cv = canvasEl.getBoundingClientRect();
  const clip = scene.clips.find((c) => st.selection.includes(c.key));
  if (REVIEW) {
    const tick = clip ? clip.s : playheadTick();
    const v = view(), x = Math.max(0, Math.min(cv.width - 40, (tick - v.scrollTick) * v.pxPerTick + 12));
    const y = clip ? Math.max(RULER_H, Math.min(cv.height - 20, rowTop(v, rows[clip.row]) + 18)) : RULER_H + 12;
    openMenu(cv.left + x, cv.top + y, reviewMenu(tick), true);
    return;
  }
  if (clip) {
    const r = rows[clip.row], v = view();
    const x = Math.max(0, Math.min(cv.width - 40, (clip.s - v.scrollTick) * v.pxPerTick + 12));
    const y = Math.max(RULER_H, Math.min(cv.height - 20, rowTop(v, r) + 18));
    openMenu(cv.left + x, cv.top + y, canvasMenu({ area: "lane", tick: clip.s, row: clip.row, clip, part: "body" }), true);
    return;
  }
  if (st.selectedTrack) {
    const p = at(document.querySelector(`#headers [data-track="${CSS.escape(st.selectedTrack)}"]`));
    if (p) { openMenu(p.x, p.y, trackMenu(st.selectedTrack), true); return; }
  }
  const v = view(), tick = playheadTick();
  const x = Math.max(0, Math.min(cv.width - 40, (tick - v.scrollTick) * v.pxPerTick + 8));
  openMenu(cv.left + x, cv.top + RULER_H + 12, canvasMenu({ area: "lane", tick, row: null, clip: null, part: null }), true);
});

// ---------- Audio in: import button, file drop, sidebar drag ----------

/**
 * A big file takes seconds to read and decode: the toast says how far it is
 * (P3), every 5%, so nothing looks stuck. Small files come in too fast to need it.
 */
function importProgress(of = "") {
  let last = -1;
  return (f: File, done: number) => {
    const pct = Math.floor(done * 20) * 5;
    if (f.size < 8 << 20 || pct === last) return;
    last = pct;
    toast(`${of}${pct >= 100 ? `Adding ${f.name}…` : `Importing ${f.name}… ${pct}%`}`);
  };
}

/**
 * Files onto `trackId` (else new tracks) at `tick`. A paste (Paste Audio,
 * Leo 2026-11-02) names its own undo step, clears the audio under what it
 * puts down as Paste does, and says where it went.
 */
async function importAt(files: File[], trackId: string | null, tick: number, how: { paste?: boolean } = {}) {
  if (!canEdit() || !files.length) return;
  const before = new Set(model.tracks().map((t) => t.id));
  const projects = files.filter((f) => PROJECT_FILE.test(f.name));
  for (const f of projects) await importProjectFile(f);
  files = files.filter((f) => !projects.includes(f));
  // .mid files (pick 52): onto the MIDI track under them, else a new MIDI track per part, from the bar.
  const mids = files.filter((f) => MIDI_FILE.test(f.name));
  files = files.filter((f) => !mids.includes(f));
  for (const f of mids) {
    const bytes = new Uint8Array(await f.arrayBuffer());
    const onto = trackId && model.track(trackId)?.midi ? trackId : null;
    const map = model.tempoMap(), at = map.tickOfBar(Math.floor(map.barAt(Math.max(0, tick)) + 1e-9));
    try {
      let made: { clip: string; track: string; notes: number }[] = [];
      undo.step("Import MIDI", () => { made = importMid(model, bytes, { tick: at, track: onto, name: f.name.replace(/\.midi?$/i, ""), by: null }); });
      st.selection = made.map((x) => x.clip);
      toast(`Imported ${f.name}: ${made.map((x) => `${model.track(x.track)?.name} (${x.notes} notes)`).join(", ")}.`);
    } catch (e) { toast(`Couldn't import ${f.name}: ${e instanceof Error ? e.message : String(e)}`); }
  }
  if (!files.length) { invalidate(); return; }
  const added: string[] = [];
  const place = await stampedPlaces(files, tick, how.paste ? "pasted" : "dropped");
  // The toast counts "3 of 30" while the files are read (stress X4: a batch
  // showed nothing for up to 45 s). The whole drop is one undo step
  // (scenario run: 13 stems took 13 undos), written once every file is in:
  // a step left open across the waits took in whatever else was edited
  // meanwhile, and split in pieces when a collaborator edited (2026-10-29
  // undo audit). Warp on the loops in it is the step after, so the first
  // Cmd+Z turns Warp off.
  const acid = new Map<string, number | null>();
  const got: { i: number; info: { hash: string; frames: number; name: string } }[] = [];
  for (const [i, f] of files.entries()) {
    const of = files.length > 1 ? `${i + 1} of ${files.length}: ` : "";
    if (of && f.size < 8 << 20) toast(`Importing ${of}${f.name}…`);
    if (/\.wave?$/i.test(f.name)) acid.set(f.name.replace(/\.[^.]+$/, ""), await bpmFromAcidFile(f));
    const [info] = await media.importFiles([f], importProgress(of));
    if (info) got.push({ i, info });
    if (!canEdit()) break;
  }
  const verb = how.paste ? "Paste" : "Import";
  // The other files' new tracks go right under the target, in order (Logic); with no target, at the end.
  let after = trackId && model.track(trackId) ? trackId : null;
  if (got.length && canEdit()) undo.step(got.length === 1 ? `${verb} Audio` : `${verb} ${got.length} Files`, () => {
    for (const { i, info } of got) {
      const name = info.name.slice(0, 64);
      // Audio never lands on a MIDI track: it gets an audio track of its own, as placeAudio does.
      const t = added.length === 0 && trackId && model.track(trackId) && !model.track(trackId)?.midi ? trackId : model.addTrack(name, undefined, after);
      after = t;
      // An empty track nobody named takes the file's name, as a new track would.
      const into = model.track(t);
      if (t === trackId && into && /^Audio \d+$/.test(into.name) && !model.clips().some((c) => c.span.t === t)) model.setTrack(t, { name });
      added.push(model.addClip({ track: t, tick: place.at[i], blob: info.hash, frames: info.frames, name }, false));
      const stamp = place.stamps[i];
      if (stamp !== null) model.setFileStamp(info.hash, stamp, false);
    }
    if (how.paste && added.length) model.clearUnderClips(added, false);
  });
  autoWarp(added, acid);
  if (place.note && added.length) toast(place.note);
  else if (how.paste && added.length) toast(pastedText(added));
  else if (files.length > 1 && added.length) toast(`Imported ${added.length} file${added.length === 1 ? "" : "s"}.`);
  // What came in is selected and on screen (C6).
  const fresh = model.tracks().find((t) => !before.has(t.id));
  if (added.length) select(added);
  if (fresh) st.selectedTrack = fresh.id;
  const first = added.length ? model.clipById(added[0])?.span.t : fresh?.id;
  if (first) reveal(first, added.length ? tick : null);
}
/**
 * Where each dropped file lands (ENG-55, PUX-80): a WAV with a BWF time stamp
 * at its recorded time, counted from the song's start timecode (Project
 * Settings, or the picture's). Stamps before the song's start, or an hour or
 * more after it (a Pro Tools session at 01:00:00:00 dropped on a song at
 * 00:00:00:00), keep their spacing from the drop position instead, and the
 * note says how to place them at their time. Files without a stamp land at
 * the drop position.
 */
async function stampedPlaces(files: File[], tick: number, verb = "dropped"): Promise<{ at: number[]; stamps: (number | null)[]; note: string }> {
  const stamps = await Promise.all(files.map((f) => (/\.(wav|wave|bwf)$/i.test(f.name) ? stampFromFile(f) : Promise.resolve(null))));
  const known = stamps.filter((x): x is number => x !== null);
  if (!known.length) return { at: files.map(() => tick), stamps, note: "" };
  const start = model.startSeconds(), first = Math.min(...known), r = model.startTc().rate;
  const tickOf = (sec: number) => Math.max(0, Math.round(model.framesToTicks(sec * model.rate())));
  const tc = (sec: number) => framesToTc(Math.round(sec * r.fps), r);
  const inSong = first >= start - 1e-6 && first - start < 3600;
  const at = stamps.map((x) => (x === null ? tick : inSong ? tickOf(x - start) : tick + tickOf(x - first)));
  const n = known.length, them = n === 1 ? "It" : "They", files_ = n === 1 ? "The file is" : `${n} files are`;
  const note = inSong
    ? `${n === 1 ? "Placed the file" : `Placed ${n} files`} at ${n === 1 ? "its time stamp" : "their time stamps"}, from ${tc(first)}.`
    : `${files_} stamped from ${tc(first)}, ${first < start ? "before" : "an hour or more after"} the project's start (${tc(start)}). ${them} keep${n === 1 ? "s its" : " their"} spacing from where you ${verb} ${n === 1 ? "it" : "them"}. To place ${n === 1 ? "it" : "them"} at ${n === 1 ? "its" : "their"} time, set Start Timecode in Project Settings to ${tc(Math.floor(first / 3600) * 3600)}, then choose Spot to Original Time Stamp.`;
  return { at, stamps, note };
}
/** The picture's guide track (pictureEdit addGuide): first in the song, unwarped, its clip on the picture's first frame. */
async function importGuide(f: File, tick: number): Promise<string | null> {
  if (!canEdit()) return null;
  const [info] = await media.importFiles([f], importProgress(""));
  if (!info || !canEdit()) return null;
  let t = "", id = "";
  undo.step("Import Audio", () => {
    t = model.addTrack(info.name.slice(0, 64));
    model.moveTrack(t, model.tracks().find((x) => x.id !== t)?.id ?? null);
    id = model.addClip({ track: t, tick, blob: info.hash, frames: info.frames, name: info.name.slice(0, 64) });
  });
  select([id]);
  st.selectedTrack = t;
  reveal(t, tick);
  return t;
}
/** Head and tail pops (pictureEdit addPops): a track under the guide (else first), one spotted clip per pop, FFOA/LFOA sections. One undo. */
async function importPops(f: File, ticks: number[], name: string, markers: { tick: number; name: string }[]): Promise<string | null> {
  if (!canEdit()) return null;
  const [info] = await media.importFiles([f], importProgress(""));
  if (!info || !canEdit()) return null;
  let t = "", ids: string[] = [];
  undo.step("Add Head and Tail Pops", () => {
    t = model.addTrack(name);
    const order = model.tracks().filter((x) => x.id !== t), g = order.findIndex((x) => x.id === model.videoGuide());
    model.moveTrack(t, order[g + 1]?.id ?? null);
    ids = ticks.map((tick) => model.addClip({ track: t, tick, blob: info.hash, frames: info.frames, name: tick === ticks[0] ? "2-Pop" : "Tail Pop" }));
    model.setSpotted(ids);
    for (const m of markers) model.addMarker(m.tick, m.name);
  });
  select(ids);
  st.selectedTrack = t;
  reveal(t, ticks[0] ?? 0);
  return t;
}
// ---------- Warp (./warp.ts, ./tempo.ts) ----------

/** A clip's audio tempo: its name, the file's ACID chunk, else a loop's length. */
function clipGuess(c: Clip, acid: number | null = null): TempoGuess | null {
  const a = c.blob ? media.get(c.blob) : undefined;
  return guessTempo(c.name, a && a.frames / RATE <= LOOP_SECONDS ? a.channels : null, a?.frames ?? 0, RATE, acid);
}
/** The Seg. BPM a clip warps at with no beats found: a stated tempo as stated, a found one whole, else the song's. */
function clipTempo(c: Clip): number {
  const g = clipGuess(c);
  return g ? (g.from === "length" ? Math.round(g.bpm) : g.bpm) : Math.round(model.bpmAt(c.span.s));
}
/**
 * Warp on for a loop at its guessed tempo. A tempo found from the loop's
 * length is whole, as found tempos are (Leo 2026-10-28, "bpm rounded number
 * unless typed different"); when the loop is made at another one (8 bars at
 * 87.5), a marker at each end keeps it exactly its beats long. A loop a few
 * ms longer than its beats (MP3 padding) is trimmed to them.
 */
function warpLoop(c: Clip, g: TempoGuess, warp: Warp) {
  const exact = g.bpm, bpm = g.from === "length" ? Math.round(exact) : exact;
  model.setWarp(c.id, warp, bpm);
  const beats = (c.span.n / RATE) * (exact / 60), whole = Math.round(beats);
  if (whole <= 0 || Math.abs(beats - whole) >= 0.05) return;
  const n = Math.min(c.span.n, Math.round((whole * 60 * RATE) / exact));
  if (n !== c.span.n) model.setSpan(c.id, { ...c.span, n });
  if (bpm !== exact) model.setWarpMarkers(c.id, [{ f: c.span.o, b: 0 }, { f: c.span.o + n, b: whole }], c.span.o + n);
}
const WARP_ON = { on: true, mode: "complex" as WarpMode, transpose: 0, formants: false };
/**
 * New loops up to 30 s with a tempo come in warped, as in Live (Leo
 * 2026-10-27): their own undo step after the import, so one Cmd+Z turns Warp
 * off. A loop a few ms longer than its beats (MP3 padding) is trimmed to them.
 */
function autoWarp(ids: string[], acid = new Map<string, number | null>()) {
  const found: { c: Clip; g: TempoGuess }[] = [];
  for (const c of model.clips()) {
    if (!ids.includes(c.id) || !c.blob || c.warp) continue;
    const a = media.get(c.blob);
    if (!a || a.frames / RATE > LOOP_SECONDS) continue;
    const g = clipGuess(c, acid.get(c.name) ?? null);
    if (g) found.push({ c, g });
  }
  const songs = model.clips().filter((c) => ids.includes(c.id) && c.blob && !c.warp && (media.get(c.blob)?.frames ?? 0) / RATE > LOOP_SECONDS);
  // Songs stay as they are until asked (ENG-84): the Clip View offers Warp.
  const note = !songs.length ? "" : `${songs.length === 1 ? songs[0].name : `${songs.length} songs`} came in at ${songs.length === 1 ? "its" : "their"} own speed. Press Warp in the Clip View to find the beats and follow the tempo.`;
  if (!found.length) { if (note) toast(note); return; }
  undo.step("Warp", () => { for (const { c, g } of found) warpLoop(c, g, WARP_ON); });
  const what = found.length === 1 ? `${found[0].c.name} (${fmtBpm(found[0].g.from === "length" ? Math.round(found[0].g.bpm) : found[0].g.bpm)} BPM)` : `${found.length} loops`;
  toast(`Warped ${what} to the project tempo. ${keyLabel("Mod+Z")} turns Warp off.${note ? ` ${note}` : ""}`);
}
function setWarpOn(id: string, on: boolean) {
  const c = model.clipById(id);
  if (!c || !canEdit()) return;
  // A song warped for the first time: its beats decide (Auto-Warp).
  const a = c.blob ? media.get(c.blob) : undefined;
  if (on && !c.wb && !c.wm.length && a && a.frames / RATE > LOOP_SECONDS) { void autoWarpSong(id, true); return; }
  const g = on && !c.wb ? clipGuess(c) : null;
  if (g) {
    undo.step("Warp", () => warpLoop(c, g, { ...(c.warp ?? WARP_ON), on }));
    return;
  }
  // No tempo of its own: the song's where it sits, whole.
  model.setWarp(id, { ...(c.warp ?? WARP_ON), on }, on && !c.wb ? clipTempo(c) : null);
}
/** Under this the beats are too unclear to trust (on-beat onsets against the average; drums score 10 and more). */
const MIN_BEAT_CONFIDENCE = 1.6;
/**
 * Auto-Warp (Live's Auto-Warp Long Samples, warping step 4): finds a clip's
 * tempo and beats in its whole file, turns Warp on at that tempo with a
 * marker on every bar, so a band that drifts stays on the grid. The tempo
 * moves by octaves toward the song's when the tracker found double or half
 * time, and a near-whole tempo is whole (tempo.ts settleBeats). Audio
 * already in time (its first downbeat within a 32nd of a beat line) stays
 * where it is heard, nudged onto that beat; otherwise the clip moves so its
 * first downbeat sits on the nearest bar line. One undo step. Only on request (the Warp button on a song, the Auto-Warp button or
 * menu item), never at import (ENG-84). `turningOn`: when the beat is
 * unclear, Warp still comes on at the file's guessed tempo.
 */
async function autoWarpSong(id: string, turningOn = false) {
  const c0 = model.clipById(id);
  if (!c0?.blob || !canEdit()) return;
  toast(`Finding the beats of ${c0.name}…`);
  const grid = await engine.warps.beats(media, c0.blob).catch(() => null);
  const c = model.clipById(id);
  if (!c || c.blob !== c0.blob || !canEdit()) return;
  if (!grid || grid.confidence < MIN_BEAT_CONFIDENCE || grid.beats.length < 8) {
    if (turningOn) model.setWarp(id, { ...(c.warp ?? WARP_ON), on: true }, c.wb ?? clipTempo(c));
    toast(`Couldn't find a steady beat in ${c.name}. Set its Seg. BPM, or double-click the waveform to add markers.`);
    return;
  }
  const g = settleBeats(grid, model.bpmAt(c.span.s));
  const bpm = g.bpm, fpb = (RATE * 60) / bpm;
  // A clip that starts on a bar with a beat at its first sample: that beat is the
  // downbeat, so warping doesn't move Start (it moved an in-time loop to 1.4.3).
  let down = g.downbeat;
  const near = Array.from(g.beats).findIndex((f) => Math.abs(f - c.span.o) < RATE * 0.03);
  if (near >= 0 && Math.abs(model.tempoMap().barStart(c.span.s) - c.span.s) < 1e-6) down = near % 4;
  const bars: number[] = [];
  for (let i = down; i < g.beats.length; i += 4) bars.push(g.beats[i]);
  const b0 = 4 * Math.ceil(bars[0] / fpb / 4);
  const markers = bars.slice(0, MAX_MARKERS).map((f, j) => ({ f, b: b0 + 4 * j }));
  // Where the first downbeat lands once warped. In time already: onto that beat line, so a
  // downbeat read a beat off doesn't move an in-time loop (it went from 1.1.1 to 1.4.3);
  // else onto the nearest bar line.
  const map = new WarpMap(markers, bpm, RATE), o = c.span.o, tm = model.tempoMap();
  const at = c.span.s + (map.beat(bars[0]) - map.beat(o)) * PPQ, beat = model.beatTicksAt(at), bs = tm.barStart(at);
  const beats = (at - bs) / beat, inTime = Math.abs(beats - Math.round(beats)) < 1 / 8;
  const to = inTime ? bs + Math.round(beats) * beat : tm.tickOfBar(Math.max(0, Math.round(tm.barAt(at))));
  let s = Math.round(c.span.s + to - at);
  if (s < 0 && s > -PPQ / 32) s = 0; // a few ms early at the very start: start at 0 instead of a beat later
  while (s < 0) s += inTime ? beat : tm.ticksPerBarAt(0);
  undo.step("Auto-Warp", () => {
    model.setWarp(id, { ...(c.warp ?? WARP_ON), on: true }, bpm);
    model.setWarpMarkers(id, markers);
    model.setSpan(id, { ...c.span, s });
  });
  toast(`Warped ${c.name} at ${bpm} BPM with a marker on each of its ${markers.length} bars. ${keyLabel("Mod+Z")} undoes it.`);
}
function setWarpMode(id: string, mode: WarpMode) {
  const c = model.clipById(id);
  if (c && canEdit()) model.setWarp(id, { ...(c.warp ?? WARP_ON), mode }, null);
}
function setSegBpm(id: string, bpm: number) {
  const c = model.clipById(id);
  if (c && canEdit() && bpm >= 20 && bpm <= 999) model.setWarp(id, c.warp ?? WARP_ON, bpm);
}
function setWarpParts(id: string, patch: Partial<Pick<Warp, "transpose" | "formants">>) {
  const c = model.clipById(id);
  if (!c || !canEdit()) return;
  const w = { ...(c.warp ?? WARP_ON), ...patch };
  model.setWarp(id, { ...w, transpose: Math.max(-48, Math.min(48, Math.round(w.transpose))) }, null);
}

/** Whole projects that come in as tracks: a .dawproject from a DAW, an .aaf from a video editor. */
const PROJECT_FILE = /\.(dawproject|aaf)$/i;
/** Standard MIDI Files (pick 52, ./smf.ts). */
const MIDI_FILE = /\.midi?$/i;

/**
 * A .dawproject (./dawproject/) or an editor's .aaf (./aaf/): its tracks join
 * this project as one undo step; a report sheet follows.
 */
async function importProjectFile(file: File) {
  if (importing) { toast("Another import is still running. Try again when it finishes."); return; }
  importing = true;
  const release = holdReload("An import");
  const aaf = /\.aaf$/i.test(file.name);
  const group = (write: () => void) => undo.step(aaf ? "Import AAF" : "Import DAWproject", write);
  try {
    importReport = aaf
      ? await importAaf(file, { model, media, user: sync.user, progress: toast, group, picture: model.video() ? { ...pic.place(), offset: 0 } : null,
        ...(inApp ? { linked: (url: string) => bridge.linkedRead(url) } : {}) })
      : await importDawproject(file, { model, media, user: sync.user, progress: toast, storeState: (b64) => storeFxState(project, b64), group });
    toast(`Imported ${file.name}`);
  } catch (e) {
    // ZIP, XML and compound file details mean nothing to a musician: they go to the console.
    const why = e instanceof Error ? e.message : String(e);
    console.warn(aaf ? "aaf import" : "dawproject import", why);
    toast(`Couldn't import ${file.name}: ${aaf
      ? /compound|sector|stream|cut short|root|not an AAF/i.test(why) ? "the file is damaged or isn't an AAF file. Export it again from your editor." : why
      : /zip|xml|archive|offset|unclosed|</i.test(why) ? "the file is damaged or isn't a DAWproject file. Export it again from your DAW." : why}`);
  } finally {
    importing = false;
    release();
    invalidate();
  }
}

// ---------- Export (PUX-150, ./export.ts) ----------

// ---------- Send for Review (Share window, Can review; ../review/) ----------

/**
 * People with "Can review": a new version (the mix as it plays now, encoded
 * small and uploaded, with the picture's shared copy) or more people on a
 * version already sent. The api saves the project as a named version too.
 */
// ---------- Preview cards (../shareCard.ts) ----------

/** What the last card showed: Copy Link draws again only after a change. */
let cardOf = "";
/** The project link's card: the arrangement as it is now, under the song's name. */
async function sendCard() {
  const name = projectName(), pid = project; // this project's card, even if another opens meanwhile
  if (REVIEW || !canEdit()) return;
  const sig = [pid, name, model.bpm(), scene.rows.map((r) => r.kind === "track" ? r.color : "").join(),
    scene.clips.map((c) => (c.dim ? "" : `${c.row}:${c.s}:${c.e}:${c.wave ? 1 : 0}`)).join(), model.sections().map((x) => `${x.start}:${x.name}`).join()].join("|");
  if (sig === cardOf) return;
  cardOf = sig;
  const songEnd = model.songEndTick(), total = Math.max(songEnd, 4 * model.ticksPerBar());
  const byRow = new Map<number, CardTrack["clips"]>();
  for (const c of scene.clips) {
    if (c.dim) continue;
    const w = c.wave, len = c.e - c.s;
    // The clip's peak a fraction of the way through it, as the timeline reads it.
    const level = w ? (x: number) => {
      const f = w.warped ? w.warped.at(x * len) : w.frameAtS + x * len * w.framesPerTick;
      return (w.peaks[Math.floor(f / w.perPeak)] ?? 0) * w.gain;
    } : undefined;
    (byRow.get(c.row) ?? byRow.set(c.row, []).get(c.row)!).push({ s: c.s, e: c.e, level });
  }
  const tracks = scene.rows.flatMap((r, i) => r.kind === "track" && byRow.has(i) ? [{ color: r.color, clips: byRow.get(i)! }] : []);
  const map = model.tempoMap(), secs = map.frameAt(songEnd) / map.rate, bpm = Math.round(model.bpm());
  const count = scene.rows.filter((r) => r.kind === "track").length;
  const facts = [clock(secs), `${count} track${count === 1 ? "" : "s"}`, `${bpm} BPM`];
  const sections = model.sections().filter((x) => x.key !== "all").map((x) => ({ s: x.start, name: x.name }));
  try {
    const png = await songCard({ name, by: await displayName(), tracks, total, facts, sections });
    if (project !== pid) return; // another project opened while the card was made: it isn't this one's card
    await api(`/v1/projects/${pid}/card?secs=${secs.toFixed(2)}&tracks=${count}&bpm=${bpm}`,
      { method: "PUT", project: pid, bytes: new Uint8Array(await png.arrayBuffer()) });
  } catch (e) {
    if (project === pid) cardOf = ""; // try again at the next Copy Link
    console.warn("preview card", e);
  }
}

/** A sent review's cover picture, or null when it has none. */
async function reviewCover(id: string): Promise<Blob | null> {
  try { return new Blob([await api(`/v1/projects/${project}/reviews/${id}/cover`, { project, raw: true })]); } catch { return null; }
}

/**
 * The mix as it plays now, made in the Togeda app when it can (./nativeExport.ts), encoded small (AAC) and
 * uploaded to this project: a review's mix and a named version's (B4). `step` shows how far it is (0..1).
 */
async function makeMix(step: (text: string, done: number) => void, signal: AbortSignal): Promise<ReviewMix> {
  const stop = () => { if (signal.aborted) throw new Error("canceled"); };
  const printing = chains(model).length > 0;
  step("Making the mix… 0%", 0);
  const r = await renderExport({ model, media, engine, bridge, user: sync.user, project: projectName(), projectId: project },
    { kind: "mix", mode: "mixing", format: "float32", tracks: [], range: "song", plugins: printing ? "printed" : "off", tail: "silent", notes: "", gainDb: new Map() },
    (d) => step(`Making the mix… ${Math.round(d * 50)}%`, d * 0.5), signal);
  stop();
  // Made in the app, the mix is a file in Bounced Files: read back, then gone (a review's mix isn't an export).
  const inAppMix = r.inApp ? r.files[0]?.token : undefined;
  let mixWav = r.files[0].data;
  if (inAppMix && bridge) {
    try { mixWav = new Blob([await bridge.openRead(inAppMix) as BlobPart], { type: "audio/wav" }); } finally { bridge.send({ t: "exportDiscard", tokens: [inAppMix] }); }
    stop();
  }
  const mix = await new Promise<ReviewMix>((ok, err) => {
    const w = new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });
    const cancel = () => { w.terminate(); err(new Error("canceled")); };
    signal.addEventListener("abort", cancel, { once: true });
    const end = () => { w.terminate(); signal.removeEventListener("abort", cancel); };
    w.onmessage = (e: MessageEvent<FromWorker>) => {
      const m = e.data;
      if (m.kind === "progress") { step(`Making the mix… ${Math.round(50 + m.done * 40)}%`, 0.5 + m.done * 0.4); return; }
      end();
      if (m.kind === "mix") ok(m.mix); else err(new Error(m.kind === "error" ? m.error : "unexpected answer"));
    };
    w.onerror = (e) => { end(); err(new Error(e.message || "the mix stopped")); };
    w.postMessage({ kind: "mix", wav: mixWav });
  });
  const mb = (n: number) => (n / 1e6).toFixed(n < 1e7 ? 1 : 0);
  await pipe.uploadFile(mix.blob, mix.hash, "video", (p) => { stop(); step(p >= 1 ? "Checking the upload…" : `Uploading the mix… ${mb(mix.blob.size * p)} of ${mb(mix.blob.size)} MB`, 0.9 + p * 0.08); });
  stop();
  return mix;
}

// ---------- A mix with every named version (Leo 2026-11-30, B4) ----------
// In the Togeda app, a named version saved of an online project (Save Version, and Put Online, which saves one)
// gets its mix: made, encoded and uploaded as a review's is, then kept on the version (PUT …/versions/<id>/mix),
// so browsers' listen view plays the newest and Versions › Listen each one. Send for Review's mix goes on its
// version on the server. A browser's editor makes none: it plays tracks without their plug-ins.

/**
 * One mix at a time, for a review or a version: the export render takes one job (withExportEngine) and the toolbar
 * shows one. Resolves with the release.
 */
let mixSlot: Promise<void> = Promise.resolve();
function takeMixSlot(): Promise<() => void> {
  let release!: () => void;
  const mine = new Promise<void>((ok) => { release = ok; });
  const before = mixSlot;
  mixSlot = before.then(() => mine);
  return before.then(() => release);
}

function versionMix(pid: string, id: string, name: string): void {
  // The project it was saved in, still open: another one opened meanwhile renders something else.
  if (pid !== project || !inApp || REVIEW || LISTEN || version || !canEdit() || isLocalProject(project) || !model.clips().length) return;
  void takeMixSlot().then(async (release) => {
    const c = collab;
    if (!c || project !== pid) { release(); return; }
    const ctl = new AbortController();
    const step = (text: string, done: number) => c.setReviewJob({ text: `${name}: ${text}`, done, cancel: () => ctl.abort() });
    sendingReviews++;
    try {
      // Plug-ins print only through the app's own chains: wait a little for them, else the mix would lack them.
      for (let i = 0; i < 30 && chains(model).length && bridge.state !== "ready"; i++) await new Promise((ok) => setTimeout(ok, 1000));
      if (chains(model).length && bridge.state !== "ready") throw new Error("the plug-ins aren't ready");
      const mix = await makeMix(step, ctl.signal);
      step("Saving…", 0.99);
      await api(`/v1/projects/${pid}/versions/${id}/mix`, { method: "PUT", project: pid, body: {
        mix: mix.hash, duration: mix.dur, peaks: mix.peaks, info: { ...reviewInfo(model), sync: mix.sync } } });
      if (project === pid) void collab?.reloadVersions();
    } catch (e) {
      const why = ctl.signal.aborted ? "canceled" : e instanceof Error ? e.message : String(e);
      console.warn("version mix", e);
      if (why !== "canceled" && project === pid) toast(`“${name}” was saved without its mix for listening: ${why}.`);
    } finally {
      sendingReviews--;
      c.setReviewJob(null);
      release();
    }
  });
}

// Put Online (Share): the project's first mix comes with a named version, so its link plays something in a browser.
// A clean copy opens as another project, maybe by loading the page: this tab remembers which one wants it.
const ONLINE_MIX = "togeda.onlineMix";
function onlineMixWanted(id: string): void {
  if (!inApp) return;
  try { sessionStorage.setItem(ONLINE_MIX, id); } catch { /* this page only */ }
}
if (inApp && !REVIEW && !LISTEN && !version) {
  addEventListener("togeda:online", (e) => onlineMixWanted(String((e as CustomEvent).detail)));
  setInterval(() => {
    let want: string | null = null;
    try { want = sessionStorage.getItem(ONLINE_MIX); } catch { return; }
    if (!want || want !== project || isLocalProject(project) || !collab || !canEdit() || switching) return;
    try { sessionStorage.removeItem(ONLINE_MIX); } catch { /* once */ }
    void collab.saveNamedVersion("Put Online", true);
  }, 3000);
}

/** Reviews being sent: the mix, its uploads and the review all belong to this project, so another can't open in place meanwhile. */
let sendingReviews = 0;
async function sendReview(o: Parameters<ReviewSender["send"]>[0]) {
  sendingReviews++;
  const release = await takeMixSlot(); // after a version's mix being made
  try { await sendReviewIn(o); } finally { sendingReviews--; release(); }
}
async function sendReviewIn(o: Parameters<ReviewSender["send"]>[0]) {
  if (!collab) throw new Error("sharing isn't ready yet");
  const c = collab;
  // A song that stays on this computer (Leo 2026-11-09, cloud upload pick 2): only the mix, its
  // cover and the section names go up, under a review-only project with the song's id.
  const here = isLocalProject(project);
  if (here) {
    if (!(await signedIn())) {
      const err = await signInWithGoogle(true);
      if (err || !(await signedIn())) throw new Error("sign-in didn't finish");
    }
    try { await reviewOnly(project); } catch (e) {
      throw new Error(e instanceof ApiError && e.message === "waitlist" ? "you're on the waitlist, so mixes can't go out for review yet"
        : e instanceof ApiError ? e.message : "Togeda can't be reached. Check your connection and try again");
    }
  }
  if (o.to) {
    const added = await api(`/v1/projects/${project}/reviews/${o.to}/reviewers`, { method: "POST", body: { reviewers: o.reviewers }, project, schema: reviewersAddedReply });
    await c.reloadReviews();
    c.setReviewSent({ id: o.to, ids: added.reviewers.map((p) => p.id) });
    return;
  }
  if (!canEdit()) throw new Error("only people who can edit can send a new version");
  if (!model.clips().length) throw new Error("there's nothing to play yet. Add audio first");
  const printing = chains(model).length > 0;
  if (printing && bridge.state !== "ready") throw new Error(`tracks use plug-ins, and the mix is made with them. Connect ${BRIDGE} first`);
  // Cancel stops at the next step; Keep Working closes Share and the toolbar shows the step (ReviewChip).
  const ctl = new AbortController();
  const step = (text: string, done: number) => c.setReviewJob({ text, done, cancel: () => ctl.abort() });
  const stop = () => { if (ctl.signal.aborted) throw new Error("canceled"); };
  const name = `v${(c.reviews[0]?.n ?? 0) + 1}${o.label ? ` · ${o.label}` : ""}`;
  try {
    const mix = await makeMix(step, ctl.signal);
    stop();
    step("Making the links…", 0.98);
    const copy = model.videoCopy();
    const made = await api(`/v1/projects/${project}/reviews`, { method: "POST", project, schema: reviewCreatedReply, body: {
      // From a song on this computer only the mix goes (cloud upload pick 2), not the picture's copy.
      label: o.label, mix: mix.hash, picture: here ? null : copy?.hash ?? null, info: { ...reviewInfo(model), sync: mix.sync }, start: 0, duration: mix.dur,
      peaks: mix.peaks, times: o.times, days: o.days, reviewers: o.reviewers,
    } });
    // The cover (Leo 2026-11-08, song reviews): the one picked, or the last version's kept. A cover that
    // doesn't go up doesn't stop the review: it's sent without one, and the toast says so.
    let cover: Blob | null = null;
    try {
      if (o.cover) {
        await api(`/v1/projects/${project}/reviews/${made.id}/cover`, { method: "PUT", project, bytes: new Uint8Array(await o.cover.arrayBuffer()) });
        cover = o.cover;
      } else if (o.coverFrom) {
        await api(`/v1/projects/${project}/reviews/${made.id}/cover?from=${o.coverFrom}`, { method: "PUT", project, bytes: new Uint8Array() });
        cover = await reviewCover(made.id);
      }
    } catch (e) {
      console.warn("review cover", e);
      toast(`${name} was sent without its cover: the picture didn't upload.`);
    }
    // The review link's preview card: the cover and the mix's waveform under the song and version.
    const v = model.video();
    void reviewCard({ name: projectName(), version: name, peaks: mix.peaks, cover,
      facts: [clock(mix.dur), ...(v ? [`starts ${framesToTc(v.tc, model.videoRate())}`] : [])] })
      .then(async (png) => api(`/v1/projects/${project}/reviews/${made.id}/card`, { method: "PUT", project, bytes: new Uint8Array(await png.arrayBuffer()) }))
      .catch((e) => console.warn("review card", e));
    // Its version is kept here, with the song's history (the server has none of it).
    if (here) await c.saveNamedVersion(`Review ${name}`, true).catch(() => {});
    await c.reloadReviews();
    c.setReviewSent({ id: made.id, ids: made.reviewers.map((p) => p.id) });
    if (!c.shareOpen) toast(`${name} is ready for review. Open Share to copy the links.`);
  } catch (e) {
    const why = ctl.signal.aborted ? "canceled" : e instanceof Error ? e.message : String(e);
    if (!c.shareOpen && why !== "canceled") toast(`Couldn't send ${name}: ${why}`);
    throw new Error(why);
  } finally {
    c.setReviewJob(null);
  }
}

/** The picture for Export Video: what the project has, and the original if it's linked here. */
function exportPicture(): ExportPicture | undefined {
  const v = model.video();
  if (!v) return undefined;
  const r = model.videoRate(), copy = model.videoCopy();
  const original = pic.state === "linked" && pic.source === "original" ? pic.file : null;
  return {
    name: v.name, at: model.videoAt(), dur: v.dur, tc: framesToTc(v.tc, r), endTc: framesToTc(v.tc + Math.round(v.dur * r.fps), r),
    rate: rateLabel(r), size: `${v.w}×${v.h}`, file: original, r, tcFrames: v.tc, burn: { top: pic.overlay.top, size: pic.overlay.size },
    shareFile: pic.state === "linked" ? pic.file : null, shareFrom: pic.state === "linked" && pic.source !== "code" ? pic.source : null,
    instead: pic.state === "linked" && pic.source === "copy" && copy ? `the shared ${copy.h}p copy` : "nothing",
  };
}

function exportDialog() {
  if (exporting) return;
  // The loop and the selected clips' span, for a mix or stems of just that part (rough list).
  const sel = model.clips().filter((c) => st.selection.includes(c.id));
  const selection: [number, number] | null = st.range ? [st.range.s, st.range.e] : sel.length
    ? [Math.min(...sel.map((c) => c.span.s)), Math.max(...sel.map((c) => c.span.s + model.lengthTicks(c)))] : null;
  const selectedTracks = [...new Set([...(st.selectedTrack ? [st.selectedTrack] : []), ...sel.map((c) => c.span.t)])];
  exporting = { model, media, engine, bridge, user: sync.user, project: (model.meta.get("name") as string) || projectName(), projectId: project,
    loop: st.loop.e > st.loop.s ? [st.loop.s, st.loop.e] : null, selection, selectedTracks,
    addToProject: canEdit() ? (file) => importOnly([file]) : undefined,
    picture: exportPicture(),
    // Open comments go into Session info.txt.
    comments: (collab?.threads() ?? []).filter((t) => !t.resolved).map((t) => ({
      tick: collab!.tickOf(t.anchor), author: collab!.nameOf(t.author),
      text: `${t.anchor.k === "song" ? "(whole song) " : collab!.endOf(t.anchor) !== null ? `(to ${fmtPos(collab!.endOf(t.anchor)!)}) ` : ""}${spoken(t.body, t.voice)}`,
    })) };
  ui.bump();
}

function dropTarget(ev: DragEvent): { row: number | null; trackId: string | null; tick: number } {
  const { x, y } = local(ev);
  const h = canvas.hit(scene, view(), x, Math.max(RULER_H, y), true); // onto the track, not the automation drawn on it
  const row = h.area === "lane" ? h.row : null;
  const r = row !== null ? rows[row] : null;
  const trackId = r && r.kind !== "master" && r.kind !== "picture" && holdsClips(model.track(r.trackId)) ? r.trackId : null;
  return { row: trackId ? row : rows.length, trackId, tick: snap(h.tick) };
}
timeline.addEventListener("dragover", (ev) => {
  ev.preventDefault();
  const d = dropTarget(ev);
  // A Project Audio file shows where its clip will land and how long it is (C3).
  const a = fileDrag.blob ? media.get(fileDrag.blob) : undefined;
  const g = a && d.row !== null ? { row: d.row, s: d.tick, e: d.tick + model.ticksFor(d.tick, a.frames) } : null;
  if (sessionDrag.clip || sessionDrag.scene) {
    const lg = launchGhostsAt(d.trackId, d.tick), k = JSON.stringify(lg);
    if (k !== JSON.stringify(launchGhosts)) { launchGhosts = lg; st.dropRow = null; invalidate(); }
    return;
  }
  if (st.dropRow !== d.row || g?.s !== fileGhost?.s || g?.row !== fileGhost?.row) { st.dropRow = d.row; fileGhost = g; invalidate(); }
});
/** The clips a launcher drag would make, as ghosts on their rows: a clip on the track under the pointer when it fits, a scene's on their own. */
function launchGhostsAt(track: string | null, tick: number): { row: number; s: number; e: number }[] {
  const all = sessionData.clips();
  const list = sessionDrag.clip ? all.filter((c) => c.id === sessionDrag.clip).map((c) => ({ c, t: track && sessionData.fits(c, track) ? track : c.track }))
    : sessionDrag.scene ? sessionData.sceneClips(sessionDrag.scene).map((c) => ({ c, t: c.track })) : [];
  return list.flatMap(({ c, t }) => {
    const row = rows.findIndex((r) => r.kind === "track" && r.trackId === t);
    return row < 0 ? [] : [{ row, s: tick, e: tick + Math.max(1, c.len) }];
  });
}
timeline.addEventListener("dragleave", () => { st.dropRow = null; fileGhost = null; launchGhosts = []; invalidate(); });
timeline.addEventListener("drop", (ev) => {
  ev.preventDefault();
  st.dropRow = null;
  fileGhost = null;
  launchGhosts = [];
  invalidate();
  const d = dropTarget(ev);
  // A Session clip or scene from the clip launcher (ui/Launcher.tsx): onto the timeline at the drop's bar.
  if (ev.dataTransfer && ctx.session.dropOnTimeline(ev.dataTransfer, d.trackId, d.tick)) return;
  if (ev.dataTransfer) dropItem(ev.dataTransfer, d.trackId, d.tick);
});

// ---------- Browser panel (./browser.ts, ui/Browser.tsx) ----------

/** Seconds to the next beat while the song plays, so a preview lands on it (at the file's own speed). */
function previewDelay(): number {
  if (!engine.playing()) return 0;
  // To the next beat of the song, through the tempo map.
  const map = model.tempoMap(), pos = engine.position(), t = map.tickAt(pos), bt = map.beatTicksAt(t), bs = map.barStart(t);
  const next = bs + Math.ceil((t - bs) / bt - 1e-9) * bt;
  return Math.max(0, map.frameAt(next) - pos) / RATE;
}
function audioContext(): AudioContext | null {
  if (!engine.started) engine.start(); // inside the click
  return engine.context();
}
function startPreview(key: string, hash: string, title = media.name(hash) ?? "Audio") {
  const a = media.get(hash), ctx = audioContext();
  if (!a || !ctx) return;
  if (a.channels) { preview.play(key, title, ctx, a.channels, RATE, previewDelay()); return; }
  // A file on disk: read in for the preview only.
  void media.pcm(hash).then((pcm) => { if (pcm) preview.play(key, title, ctx, pcm, RATE, previewDelay()); });
}

async function playItem(key: string, type: string, data: string, name?: string) {
  if (preview.key === key || pendingPreview?.key === key) { pendingPreview = null; preview.stop(); return; }
  pendingPreview = null;
  if (type === DRAG.place) {
    const ctx = audioContext(), h = placeFiles.get(data);
    if (!ctx || !h) return;
    try {
      const f = await h.getFile(), d = await decodeFile(ctx, f);
      preview.play(key, f.name, ctx, d.channels, d.rate, previewDelay());
    } catch { toast("This browser can't play that file"); }
    return;
  }
  let hash = data, title = name || media.name(data) || "Audio";
  if (type === DRAG.library) {
    const f = JSON.parse(data) as LibraryFile;
    hash = f.hash;
    title = f.name;
    if (!media.get(hash)) {
      if (!canEdit()) { toast("Only editors can use files from their library here"); return; }
      if (!(await media.adopt(f.hash, f.size, f.name).catch(() => false))) { toast(`Couldn't load ${f.name}`); return; }
      previewWanted.add(hash);
    }
  } else if (type === DRAG.jam) {
    const j = (JSON.parse(data) as JamDrag)[0];
    hash = j?.hash ?? "";
    title = j?.name ?? "";
  }
  if (!hash) return;
  if (media.get(hash)) { startPreview(key, hash, title); return; }
  pendingPreview = { key, hash, title }; // plays when the audio arrives (media.onReady)
  void media.ensure(hash);
  invalidate();
}

/** Where a double-click (or Return) puts an item: the selected track at the playhead, else a new track. */
function defaultTarget(): { track: string | null; tick: number } {
  const t = model.track(st.selectedTrack);
  return { track: holdsClips(t) ? t!.id : null, tick: snap(playheadTick()) };
}

/** Audio onto `track` (or new tracks) at `tick`, as one undo step. Several files always get a track each. Returns the clips and the tracks it made. */
function placeAudio(items: { hash: string; frames: number; name: string; offset?: number }[], track: string | null, tick: number) {
  const added: string[] = [], made: string[] = [];
  if (!canEdit() || !items.length) return { clips: added, tracks: made };
  undo.step("Add Audio", () => {
    for (const it of items) {
      // Audio never lands on a MIDI track: it gets an audio track of its own, as in Live.
      const t = items.length === 1 && track && !model.track(track)?.midi ? track : model.addTrack(it.name.slice(0, 64));
      if (t !== track) made.push(t);
      added.push(model.addClip({ track: t, tick: Math.max(0, tick + (it.offset ?? 0)), blob: it.hash, frames: media.get(it.hash)?.frames ?? it.frames, name: it.name.slice(0, 64) }));
    }
  });
  autoWarp(added);
  select(added); // dropped clips are selected, ready to nudge or trim (N7)
  return { clips: added, tracks: made };
}

async function addItem(type: string, data: string, track: string | null, tick: number | null, title?: string) {
  if (!canEdit()) return;
  if (tick === null) ({ track, tick } = { ...defaultTarget(), ...(track ? { track } : {}) });
  const at = tick;
  if (type === DRAG.blob) {
    const a = media.get(data);
    if (!a) { void media.ensure(data); toast("That audio is still loading. Try again in a moment."); return; }
    // After a reload media has no name for it: the panel's title, else a clip's (C6).
    const name = media.name(data) || title || model.clips().find((c) => c.blob === data)?.name || "Audio";
    placeAudio([{ hash: data, frames: a.frames, name }], track, at);
  } else if (type === DRAG.jam) {
    placeAudio(JSON.parse(data) as JamDrag, track, at);
  } else if (type === DRAG.library) {
    const f = JSON.parse(data) as LibraryFile;
    const frames = f.seconds ? Math.round(f.seconds * RATE) : 0;
    if (!frames) { toast(`${f.name} is still being processed`); return; }
    // The clip goes in at once, loading, and the server's yes comes behind it (Leo 2026-10-29): no empty lane while it answers.
    const placed = placeAudio([{ hash: f.hash, frames, name: f.name.replace(/\.[^.]+$/, "") }], track, at);
    if (!(await media.adopt(f.hash, f.size, f.name).catch(() => false))) {
      model.takeBack(placed.clips, placed.tracks);
      toast(`Couldn't add ${f.name}`);
    }
  } else if (type === DRAG.place) {
    const h = placeFiles.get(data);
    if (h) await importAt([await h.getFile()], track, at);
  } else if (type === DRAG.preset) {
    const e = presets().find((x) => x.id === data);
    if (!e) return;
    const t = track ?? model.addTrack(e.name.slice(0, 64));
    const at = model.fxTracks().find((x) => x.id === t)?.fx.length ?? 0;
    await loadPreset(presetHost, e, t, at, null).catch((err: unknown) => toast(err instanceof Error ? err.message : String(err)));
    st.selectedTrack = t; st.fx = true;
    invalidate();
  } else if (type === DRAG.plugin) {
    const p = bridge.plugins.find((x) => x.id === data);
    if (!p) return;
    const t = track ?? model.addTrack(p.name.slice(0, 64));
    fxPanel.insert(p, t);
    st.selectedTrack = t; st.fx = true;
    invalidate();
  }
}

function dropItem(dt: DataTransfer, track: string | null, tick: number | null): boolean {
  for (const type of [DRAG.blob, DRAG.jam, DRAG.library, DRAG.place, DRAG.plugin, DRAG.preset]) {
    const data = dt.getData(type);
    if (data) { void addItem(type, data, track, tick, dt.getData("text/plain") || undefined); return true; }
  }
  const files = Array.from(dt.files ?? []);
  if (!files.length) return false;
  if (tick === null) ({ track, tick } = { ...defaultTarget(), ...(track ? { track } : {}) });
  void importAt(files, track, tick);
  return true;
}

// ---------- Paste (Cmd+V): Togeda's clips or files from the system clipboard (Leo 2026-11-02) ----------
// One rule for both (Leo 2026-11-02, "one rule for both"): the track under
// the mouse, else the insert line's track, else the selected track; the time
// is the insert line, else the playhead (Pro Tools' edit point). With a range:
// its start, on its first track. Files go through importAt as a drop does
// (time stamps, warp, progress), named "Paste Audio", and clear the audio
// under them as Paste does. Whichever was copied last wins: copying clips
// writes a private marker to the system clipboard, so a file copied in Finder
// before it no longer pastes.

/** Where the pointer is over the page; null once it left the window, or the window lost or got the focus (back with Cmd+Tab, the last place is stale). */
let pointerAt: { x: number; y: number } | null = null;
for (const t of ["pointermove", "pointerdown"] as const) addEventListener(t, (ev) => { pointerAt = { x: ev.clientX, y: ev.clientY }; }, { capture: true, passive: true });
addEventListener("pointerout", (ev) => { if (!ev.relatedTarget) pointerAt = null; });
for (const t of ["blur", "focus"] as const) addEventListener(t, (ev) => { if (ev.target === window) pointerAt = null; });

/** The clip track under a point on the page: a lane on the timeline or a header beside it (a take lane or automation counts as its track). */
function trackAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y);
  if (!el || el.closest("[role=dialog], [role=menu], [role=listbox]") || !el.closest("#timeline, #header-viewport")) return null;
  const r = canvasEl.getBoundingClientRect();
  if (y < r.top + RULER_H || y >= r.bottom) return null;
  const lx = el.closest("#timeline") ? x - r.left : 1;
  const h = canvas.hit(scene, view(), Math.max(0, lx), y - r.top, true);
  const row = h.area === "lane" && h.row !== null ? rows[h.row] : null;
  const t = row && row.kind !== "master" && row.kind !== "picture" && row.kind !== "tempo" ? model.track(row.trackId) : undefined;
  return holdsClips(t) ? t!.id : null;
}
/** Where Cmd+V puts things: see above. */
function pasteTarget(): { track: string | null; tick: number } {
  if (st.range) return { track: st.range.tracks[0] ?? null, tick: st.range.s };
  const t = (pointerAt && st.view !== "session" ? trackAt(pointerAt.x, pointerAt.y) : null) ?? editTrack();
  return { track: holdsClips(model.track(t)) ? t : null, tick: editPoint() };
}
/** The toast after files are pasted: where they went. */
function pastedText(ids: string[]): string {
  const cs = ids.map((id) => model.clipById(id)).filter((c): c is Clip => !!c);
  if (!cs.length) return "";
  const first = cs[0], on = model.track(first.span.t)?.name ?? "a track";
  const back = `${keyLabel("Mod+Z")} takes ${cs.length === 1 ? "it" : "them"} back.`;
  return cs.length === 1 ? `Pasted ${first.name} on ${on} at ${fmtPos(first.span.s)}. ${back}`
    : `Pasted ${cs.length} files at ${fmtPos(first.span.s)}: ${first.name} on ${on}, the others on new tracks under it. ${back}`;
}

/**
 * A hidden field that has the keyboard for a moment around Cmd+V and Copy:
 * Safari hands a paste (and a copy) only to something editable, and the
 * browser reads the clipboard's files only inside a real paste event.
 */
const clipField = document.createElement("div");
clipField.contentEditable = "true";
clipField.tabIndex = -1;
clipField.setAttribute("aria-hidden", "true");
clipField.id = "clip-field";
clipField.style.cssText = "position:fixed;left:-9999px;top:0;width:1px;height:1px;overflow:hidden;opacity:0;pointer-events:none";
document.body.append(clipField);
/** The marker type Togeda's copies write, with this tab's id: a paste that finds it pastes the clips. */
const CLIP_MARK = "application/x-togeda-clips";
const clipTab = crypto.randomUUID();
let marking = false;
/** The element that had the keyboard before the hidden field took it. */
let fieldFrom: HTMLElement | null = null;
function takeKeys() {
  const a = document.activeElement as HTMLElement | null;
  fieldFrom = a && a !== clipField && a !== document.body ? a : null;
  clipField.focus({ preventScroll: true });
}
function giveKeysBack() {
  getSelection()?.removeAllRanges();
  clipField.textContent = "";
  if (document.activeElement === clipField) { if (fieldFrom?.isConnected) fieldFrom.focus({ preventScroll: true }); else clipField.blur(); }
  fieldFrom = null;
}
/** After a copy of clips: the system clipboard holds only our marker (no text), so a file copied before it won't paste instead. */
function markClipboard() {
  try {
    takeKeys();
    clipField.textContent = "Togeda clips";
    getSelection()?.selectAllChildren(clipField);
    marking = true;
    document.execCommand("copy");
  } catch { /* the clips are still copied in this tab */ }
  marking = false;
  giveKeysBack();
}
clipField.addEventListener("copy", (ev) => {
  if (!marking || !ev.clipboardData) return;
  ev.preventDefault();
  ev.clipboardData.setData(CLIP_MARK, clipTab);
});

/** A Cmd+V waiting for the browser's paste event; the timer pastes clips if none comes. Exactly one of the two runs. */
let pending: { timer: ReturnType<typeof setTimeout> } | null = null;
function startPaste() {
  if (pending) return;
  takeKeys();
  pending = { timer: setTimeout(() => { if (!pending) return; pending = null; giveKeysBack(); pasteClips(); }, 300) };
}
/** Cmd+V for clips copied in this tab, as the command (one "Paste" step, the trace). */
function pasteClips() {
  const c = commands.find((x) => x.id === "paste");
  if (!c || dragging() || REVIEW || st.view === "session" || !canEdit() || !clipboard.length) return;
  cmdFrom = "key";
  c.run();
}
clipField.addEventListener("paste", (ev) => {
  ev.preventDefault();
  const p = pending;
  if (!p) return; // not a Cmd+V Togeda asked for
  pending = null;
  clearTimeout(p.timer);
  const dt = ev.clipboardData;
  const files = Array.from(dt?.files ?? []), mark = dt?.getData(CLIP_MARK) ?? "", text = dt?.getData("text/plain") ?? "";
  giveKeysBack();
  if (!files.length) {
    if (mark && mark !== clipTab) { toast(`Clips copied in another tab can't be pasted here. To bring tracks over, use Import Tracks… (${keyLabel(IMPORT_TRACKS)}).`); return; }
    pasteClips();
    return;
  }
  void pasteFiles(files, text);
});
async function pasteFiles(files: File[], text: string) {
  if (REVIEW || !canEdit()) { toast("Only editors can add audio."); return; }
  if (st.view === "session") { const v = keyOfId("view"); toast(`Paste audio files in the Arrangement: ${v ? `press ${v}, then ` : "go back to it, then "}${keyLabel("Mod+V")} over a track.`); return; }
  if (dragging()) return;
  const usable = files.filter((f) => AUDIO_FILE.test(f.name) || PROJECT_FILE.test(f.name) || MIDI_FILE.test(f.name) || f.type.startsWith("audio/"));
  if (!usable.length) {
    // Chrome on a Mac used to paste a Finder file as its icon (image.png), the name as text.
    toast(files.every((f) => f.type.startsWith("image/")) && AUDIO_NAME.test(text)
      ? "This browser pasted the file's icon, not the file. Drag the file onto a track instead."
      : `Togeda pastes audio files (WAV, AIFF, FLAC, MP3, OGG, M4A). The clipboard has ${files.map((f) => f.name).join(", ")}.`);
    return;
  }
  const { track, tick } = pasteTarget();
  if (track && model.shut(track)) { sayRefused(); return; }
  await importAt(usable, track, tick, { paste: true });
}
/** An audio file's name in pasted text (the name Chrome gives with a file's icon). */
const AUDIO_NAME = /\.(wav|wave|aif|aiff|mp3|flac|ogg|opus|m4a)\s*$/im;

// Every file this browser imports or records is listed in Project Audio for
// everyone in the project (Leo 2026-10-27). Not committed here: the clip that
// uses it, or importOnly, commits it in the same undo step.
/** The listener for one project's media: its files go into that project's model (wireProject), with the folder the import named. */
function listFile(mine: Model) {
  return (m: { hash: string; name: string; frames: number }, folder?: unknown) => {
    if (model === mine && canEdit() && !m.hash.startsWith("gen:")) mine.addFile(m.hash, m.name, m.frames, typeof folder === "string" ? folder : null, false);
  };
}

async function importOnly(files: File[], folder: string | null = null) {
  if (!canEdit()) return;
  const audio = files.filter((f) => !PROJECT_FILE.test(f.name));
  if (!audio.length) return;
  const added = await media.importFiles(audio, importProgress(), folder);
  undo.step(added.length === 1 ? "Add File" : `Add ${added.length} Files`, () => {}); // the listings written as they came in
  const where = folder ? model.folders().find((f) => f.id === folder)?.name ?? "Project Audio" : "Project Audio";
  toast(added.length === 1 ? `Added ${added[0].name} to ${where}` : `Added ${added.length} files to ${where}`);
  invalidate();
}

async function refreshLibrary() {
  if (library.loading) return;
  library = { ...library, loading: true, error: "" };
  ui.bump();
  try {
    library = { files: await loadLibrary(), error: "", loading: false };
  } catch (e) {
    const signedOut = e instanceof Error && /401|sign in/i.test(e.message);
    library = { files: library.files, error: signedOut ? "Sign in to see your library." : "Couldn't load your library.", loading: false };
  }
  ui.bump();
}

async function saveFile(hash: string) {
  // In the window the app copies it from the project's folder into Bounced Files and shows it in the Finder (rec 14).
  const named = model.files().find((f) => f.hash === hash)?.name;
  const copied = inApp ? await bridge.exportCopy(hash, named ?? "") : null;
  if (copied) { toast(`Saved ${copied} in Bounced Files.`); return; }
  const o = await media.original(hash).catch(() => null);
  if (!o) { toast("That file hasn't finished uploading from its owner's computer yet."); return; }
  if (await savedInApp(o.blob, o.name)) return;
  saveBlob(o.blob, o.name);
}
/** In the window: a file the page made goes into Bounced Files and shows in the Finder (rec 14), not a download. */
async function savedInApp(blob: Blob, name: string): Promise<boolean> {
  if (!appSaves(bridge)) return false;
  const r = await saveToBounced(bridge, [{ name, data: blob }]).catch(() => null);
  const f = r?.saved[0];
  if (!f) return false;
  if (f.token) bridge.send({ t: "exportReveal", token: f.token });
  toast(`Saved ${f.name} in Bounced Files.`);
  return true;
}
/** Where a clip's first sample was recorded, seconds since midnight: its file's BWF time stamp plus where in the file it starts. */
function stampOf(c: Clip): number | null {
  const f = c.blob ? model.files().find((x) => x.hash === c.blob) : undefined;
  return f?.stamp === undefined ? null : f.stamp + c.span.o / RATE;
}
/** Pro Tools' Spot to Original Time Stamp: the selected clips back at their recorded time, from the song's start timecode. One undo step. */
function spotToStamp() {
  if (!canEdit()) return;
  const start = model.startSeconds(), r = model.startTc().rate;
  const moves: { id: string; span: Span }[] = [];
  let before = 0, none = 0;
  for (const c of selectedClips()) {
    const at = stampOf(c);
    if (at === null) { none++; continue; }
    if (at < start - 1e-6) { before++; continue; }
    moves.push({ id: c.id, span: { ...c.span, s: Math.round(model.framesToTicks((at - start) * model.rate())) } });
  }
  if (moves.length) select(model.placeClips(moves));
  const tc = framesToTc(Math.round(start * r.fps), r);
  const why = [before && `${before === 1 ? "1 clip was" : `${before} clips were`} recorded before the project's start (${tc}): set an earlier Start Timecode in Project Settings`,
    none && `${none === 1 ? "1 clip has" : `${none} clips have`} no time stamp`].filter(Boolean).join("; ");
  const done = moves.length ? `Spotted ${moves.length === 1 ? "1 clip" : `${moves.length} clips`} to the time ${moves.length === 1 ? "it was" : "they were"} recorded.` : "";
  toast([done, why && `${why[0].toUpperCase()}${why.slice(1)}.`].filter(Boolean).join(" "));
}
async function saveClip(c: Clip) {
  if (!media.get(c.blob ?? "") || !await originalsFirst(media, [c.blob], "Save to Computer", "Save")) return;
  const a = c.blob ? media.get(c.blob) : undefined;
  if (!a) return;
  // A file on disk: just the part the clip plays, read in (its gain line counts from the file's start).
  const chans = a.channels ?? await media.pcm(c.blob!, c.span.o, c.span.n);
  if (!chans) return;
  const o = a.channels ? c.span.o : 0, shift = c.span.o - o;
  const f = c.fades ?? [0, 0];
  const line = c.gp.length ? (fr: number) => dbToGain(gainLineDb(c, fr + shift) - c.gainDb) : undefined;
  const at = model.startSeconds() + model.ticksToFrames(c.span.s) / RATE;
  const wav = clipWav(chans, o, c.span.n, c.gainDb, f[0], f[1], f[2], f[3], line, { at, name: c.name || "Clip" });
  const name = `${(c.name || "Clip").replace(/[\\/:*?"<>|]/g, "_")}.wav`;
  if (await savedInApp(wav, name)) return;
  saveBlob(wav, name);
}

const MIME: Record<string, string> = { wav: "audio/wav", wave: "audio/wav", aif: "audio/aiff", aiff: "audio/aiff", mp3: "audio/mpeg", flac: "audio/flac", ogg: "audio/ogg", opus: "audio/ogg", m4a: "audio/mp4" };
/** Readies a file for dragging to the desktop: Chrome and Edge take a DownloadURL, set synchronously at dragstart. */
function prepareOut(hash: string) {
  if (outFiles.has(hash) || hash.startsWith("gen:")) return;
  outFiles.set(hash, null);
  void media.original(hash).then((o) => {
    if (!o) { outFiles.delete(hash); return; }
    const ext = o.name.split(".").pop()?.toLowerCase() ?? "";
    outFiles.set(hash, `${MIME[ext] ?? "application/octet-stream"}:${o.name.replace(/:/g, "_")}:${URL.createObjectURL(o.blob)}`);
  }).catch(() => outFiles.delete(hash));
}

// ---------- Demo song: synthesized stems every client can rebuild ----------

/**
 * One undo step. Not before the server's first state (masterId): the demo's
 * tracks would sit next to the new project's own Audio 1. Not when the project already has audio (a double click). B9.
 */
function loadDemo() {
  // Pressed while the project is still opening: load it once it's in.
  if (!model.masterId() || (!sync.joined() && !isLocalProject(project))) { demoQueued = true; return; }
  demoQueued = false;
  if (!canEdit() || model.clips().length) return;
  undo.step("Load Demo Song", writeDemo);
}
function writeDemo() {
  const bpm = model.bpm();
  const bar = model.ticksPerBar();
  const frames = (bars: number) => model.ticksToFrames(bars * bar);
  // A new project's empty "Audio 1" becomes the Drums.
  const [only] = model.tracks();
  if (model.tracks().length === 1 && only.name === "Audio 1") model.setTrack(only.id, { name: "Drums", color: 0 });
  const ensureTrack = (name: string, color: number) =>
    model.tracks().find((t) => t.name === name)?.id ?? model.addTrack(name, color);
  const drums = ensureTrack("Drums", 0), bass = ensureTrack("Bass", 1), keys = ensureTrack("Keys", 2);
  const vocals = ensureTrack("Vocals", 3), guitar = ensureTrack("Guitar", 4);
  const ids: Record<string, string> = {};
  for (const [name, at] of [["Intro", 0], ["Verse", 4], ["Chorus", 12], ["Verse 2", 20], ["Outro", 28]] as const) {
    const id = Math.random().toString(36).slice(2, 10);
    model.putMarker(id, at * bar, name);
    ids[name] = id;
  }
  const clip = (track: string, at: number, bars: number, kind: string, seed: number, name: string, lane?: string) =>
    model.addClip({ track, tick: at * bar, blob: `gen:${kind}:${bpm}:${bars}:${seed}`, frames: frames(bars), name, lane }, false);
  clip(drums, 0, 32, "drums", 1, "Drums");
  clip(bass, 4, 24, "bass", 2, "Bass");
  clip(keys, 0, 32, "keys", 3, "Keys");
  clip(guitar, 12, 16, "gtr", 7, "Guitar");
  const lanes = [1, 2, 3].map((n) => model.addLane(vocals, { name: `Take ${n}`, by: sync.user, src: "Demo take" }, false));
  lanes.forEach((l, i) => clip(vocals, 4, 24, "vox", 10 + i, `Vocals take ${i + 1}`, l));
  const node = model.node(vocals)!;
  node.data.set(`comp:${ids["Verse"]}`, lanes[1]);
  node.data.set(`comp:${ids["Chorus"]}`, lanes[0]);
  node.data.set(`comp:${ids["Verse 2"]}`, lanes[2]);
  doc.commit();
}

// ---------- Plug-ins (Togeda Bridge) ----------

bridge.onState = (track, key, plugin, data, params) => fxPanel.saveState(track, key, plugin, data, params);
const presetHost: PresetHost = { model, bridge, project: () => project, user: () => model.user };
bridge.onParam = (track, key, id, v) => {
  fxPanel.saveParam(track, key, id, v);
  // Map mode (Track View racks): a control moved in a Plug-in Window maps to the chosen macro, as in Live.
  // Only then is the track list read: after an unsaved write it is rebuilt.
  if (!st.macroMap || !canEdit()) return;
  const rack = model.fxTracks().find((t) => t.id === track)?.fx.find((s) => s.key === key)?.rack;
  if (rack === st.macroMap.rack) model.mapMacro(track, rack, st.macroMap.n, key, id, v, false);
};
let lastBridge = "";
/** Togeda Bridge's state and each plug-in's, as last put in the feedback trace. */
let tracedBridge = "";
const tracedSlots = new Map<string, string>();
function traceBridge() {
  if (bridge.state !== tracedBridge) { tracedBridge = bridge.state; trace.event("bridge", { state: bridge.state, version: bridge.version || undefined }); }
  for (const [track, c] of bridge.chains) {
    for (const x of c.slots) {
      const k = `${track}|${x.key}`, was = tracedSlots.get(k);
      if (was === x.status) continue;
      if (was !== undefined || x.status !== "ok") trace.event("plugin", { track, key: x.key, status: x.status });
      tracedSlots.set(k, x.status);
    }
  }
}
bridge.onChange = () => {
  // Chains switching on or off change what the engine plays; the rest is panel and header text.
  const now = `${bridge.state}|${[...bridge.chains.values()].map((c) => c.slots.map((s) => s.status).join()).join()}`;
  if (now !== lastBridge) { lastBridge = now; dirtyEngine = true; bridge.sync(heardModel(), project, projectName()); traceBridge(); }
  ui.bump();
  invalidate(false);
};

/**
 * In the Mac app, opening a project waits for its plug-ins under the loader, with a count (./openWait.ts):
 * #boot on a page load, ui/ProjectLoader.tsx (st.opening) on a switch. `gone`: another switch took over.
 */
function untilPluginsLoaded(gone?: () => boolean): Promise<void> {
  if (!inApp || REVIEW) return Promise.resolve();
  const show = (p: OpenProgress | null) => {
    st.opening = p?.total ? p : null;
    const boot = document.getElementById("boot");
    if (boot) showBootProgress(boot, st.opening);
    ui.bump();
  };
  return waitForPlugins({ progress: () => pluginProgress(bridge, model), bridgeState: () => bridge.state, show, gone })
    .then(() => { st.opening = null; });
}
/** The count under arrange.html's loader: the same line and bar as ui/ProjectLoader.tsx. */
function showBootProgress(boot: HTMLElement, p: OpenProgress | null) {
  const line = boot.querySelector<HTMLElement>("[data-progress]"), bar = boot.querySelector<HTMLElement>("[data-bar]");
  if (!line || !bar) return; // a page from before the count (an old app's own copy)
  line.textContent = progressText(p);
  bar.style.visibility = p ? "visible" : "hidden";
  (bar.firstElementChild as HTMLElement).style.width = `${p ? (100 * p.done) / p.total : 0}%`;
}

// ---------- Canvas, engine, layout ----------

// The listen view has no engine (it plays the mix in an <audio>): nothing loads, and no plug-in host attaches.
if (LISTEN) engine.noLoad();
else if (appOnly) { engine.noModule(); engine.warps.appOnly = true; bridge.attachNone(); }
[canvas] = await Promise.all([
  ArrangeCanvas.create(canvasEl),
  LISTEN || appOnly ? null : engine.load().catch((e) => console.warn("engine", e)),
]);
if (engine.module()) bridge.attach(engine.module()!);
// The service worker keeps the app and its engine for offline use: registered once the project shows and the page is idle.
registerServiceWorkerLater();
// A browser paired before reconnects by itself on every load (it needs the
// engine, so after attach); the first time is the user's click.
if (!REVIEW && !LISTEN && PLUGINS_HERE && localStorage.getItem("daw.bridge")) void bridge.connect(true);
canvas.onSettled = () => invalidate(false); // sharp waveforms once a zoom stops
// The page's own loader (arrange.html, ./boot.ts) stays until the project's plug-ins have loaded (in the Mac app,
// ./openWait.ts), then the whole arrangement shows at once.
void untilPluginsLoaded().then(() => {
  st.loading = false;
  document.getElementById("boot")?.remove();
  ui.bump();
});
if (params.has("empty")) { // ./boot.ts opened this empty project because the last one couldn't open
  setTimeout(() => toast("Couldn't open the last project, so this is a new empty one. Your projects are in Projects."), 500);
  history.replaceState(history.state, "", location.pathname + location.search.replace(/([?&])empty=1&?/, "$1").replace(/[?&]$/, ""));
}
if (st.loop.e > st.loop.s) applyLoop(); // a loop kept from before the reload

function resize() {
  const r = timeline.getBoundingClientRect();
  const next = { w: Math.max(100, Math.floor(r.width)), h: Math.max(100, Math.floor(r.height)) };
  if (next.w === size.w && next.h === size.h && canvasSized) return;
  size = next;
  canvasSized = true;
  canvas.resize(size.w, size.h);
  // Resizing clears the canvas: draw again before this frame is painted, or
  // opening a side panel flashes an empty timeline for one frame.
  frame();
}
let canvasSized = false;
new ResizeObserver(resize).observe(timeline);
resize();
// PUX-7: unsaved edits, or audio still on its way up (it resumes after a reload, but not if the tab closes for good).
const uploading = () => audioLoad(media, model.files().filter((f) => !f.deleted).map((f) => f.hash), []).up > 0;
addEventListener("beforeunload", (e) => { if (sync.unacked() > 0 || uploading()) e.preventDefault(); });

// Test and debugging hook.
// ---------- The Mac's menu bar (the Togeda window, ../app.ts setMenus) ----------
// Ten menus after three UX reviews and two critics (Leo 2026-11-08): File,
// Edit, Clip, Track, View, Transport, Audio, Window, Help beside the app
// menu, Pro Tools' places first. Each item runs as its key or right-click
// menu would (canRun), shows whether it can run now, and a check mark where
// it's a setting.
if (inApp) setBusy(() => [...reloadWouldStop(), ...(engine.playing() ? ["Playback"] : [])]);
// The app's uploads (cloud upload pick 6) wait while an export or another long job runs here.
if (appUploads) {
  let paused = false;
  setInterval(() => {
    const now = reloadWouldStop().length > 0;
    if (now !== paused && bridge.state === "ready") { paused = now; bridge.songUploadsPause(now); }
  }, 1000);
}
// The window's page process ended and Togeda opened the song again (bridge/src/mac/Studio.mm): say so once.
try {
  if (sessionStorage.getItem("togeda.recovered")) {
    sessionStorage.removeItem("togeda.recovered");
    setTimeout(() => toast("Togeda's page stopped and opened again. Your edits are saved."), 1500);
  }
} catch { /* storage blocked */ }
// One builder for the Mac's menu bar and, in a browser (no menu bar), the
// toolbar's More menu (Leo 2026-11-08): the same menus, the same words.
const menuBar = (() => {
  // Each item runs through `runs`, made again with the menus; a command
  // checks canRun() first, as its key does.
  let runs = new Map<string, () => void>();
  const byId = (id: string) => commands.find((c) => c.id === id);
  // Cmd chords the Mac keeps for itself (app, File, Edit and Window menus): those commands' keys are written in grey.
  const MAC_KEYS = new Set(["Mod+H", "Mod+Alt+H", "Mod+Q", "Mod+W", "Mod+M", "Mod+,", "Mod+O", "Mod+0", "Mod+N", "Mod+Z", "Mod+Shift+Z", "Mod+X", "Mod+C", "Mod+V", "Mod+A", "Ctl+Mod+F"]);
  const KEY_CHARS: Record<string, string> = {
    ArrowUp: "", ArrowDown: "", ArrowLeft: "", ArrowRight: "", Home: "", End: "", PageUp: "", PageDown: "",
    Delete: "\b", Return: "\r", Tab: "\t", Escape: "\u001b",
  };
  /** A Cmd chord as the Mac's menus write it (the shortcut column); anything else (plain letters, Control alone, the keypad) isn't one. */
  const macKey = (combo: string, own = false): { k: string; m: ("cmd" | "shift" | "alt" | "ctrl")[] } | undefined => {
    const parts = combo.split("+");
    const key = parts.pop() || "+";
    if (!parts.includes("Mod") || (MAC_KEYS.has(combo) && !own)) return undefined;
    const k = KEY_CHARS[key] ?? (/^[A-Z0-9]$/.test(key) ? key.toLowerCase() : /^[,./'=\-[\];`\\]$/.test(key) ? key : null);
    if (!k) return undefined;
    return { k, m: [...(["Mod", "Shift", "Alt", "Ctl"] as const).filter((p) => parts.includes(p)).map((p) => ({ Mod: "cmd", Shift: "shift", Alt: "alt", Ctl: "ctrl" } as const)[p])] };
  };
  const shortcut = (combo: string | undefined) => {
    if (!combo) return {};
    const k = macKey(combo);
    return { keys: keyLabel(combo), ...(k ? { key: k } : {}) };
  };
  // Edit's Undo, Cut, Copy, Paste and Select All are the Mac's items (editProxy:): they run the command of that id.
  const runCommand = (id: string) => { const c = byId(id); if (c && canRun(c)) { cmdFrom = "menu"; c.run(); } };
  type Opts = { enabled?: boolean; checked?: boolean; keys?: string; own?: string };
  /** An item that isn't a command: its own run, label and state. `own`: a Cmd chord the menu runs (the page doesn't take it). */
  const act = (id: string, label: string, run: () => void, o: Opts = {}): AppMenuItem => {
    runs.set(id, run);
    const k = o.own ? macKey(o.own, true) : undefined;
    return { id, label, ...(o.keys ? { keys: o.keys } : {}), ...(k ? { key: k, own: true } : {}), enabled: o.enabled ?? true, ...(o.checked !== undefined ? { checked: o.checked } : {}) };
  };
  /** A command, with its menu words (MENU_WORDS): label and check mark. */
  const cmdItem = (id: string, over: { label?: string; enabled?: boolean } = {}): AppMenuItem | null => {
    const c = byId(id);
    if (!c) return null;
    runs.set(id, () => runCommand(id));
    const checked = c.checked?.();
    return { id, label: over.label ?? menuLabel(c), ...shortcut(c.keys[0]),
      enabled: (over.enabled ?? true) && canRun(c), ...(checked !== undefined ? { checked } : {}) };
  };
  const sub = (id: string, label: string, items: (AppMenuItem | null)[]): AppMenuItem => ({ id, label, items: items.filter((x): x is AppMenuItem => !!x) });
  /** A right-click menu's entries in the menu bar (the picture's, a track's colors): ids under `at`, so they stay apart. */
  const entries = (at: string, list: MenuEntry[]): AppMenuItem[] => list.map((e): AppMenuItem => {
    if (e === "-") return "-";
    if ("items" in e) return sub(`${at}:${e.id}`, e.label, entries(`${at}:${e.id}`, e.items));
    return act(`${at}:${e.id}`, e.label, e.run, { enabled: !e.disabled && (!e.edit || ed()), checked: e.checked, keys: e.keys });
  });
  const ed = () => canEdit() && !REVIEW;
  /** The Audio menu in the info bar, at one of its sections. */
  const audioAt = (section: string) => {
    if (!document.getElementById("audio-menu")) document.getElementById("audio-toggle")?.click();
    setTimeout(() => document.getElementById(section)?.scrollIntoView({ block: "nearest" }), 100);
  };
  const panel = panelOn;
  const showPanel = (p: "comments" | "history", tab: "chat" | "notes" | "undo" | "versions") => {
    if (!collab) return;
    if (panel(p, tab)) { collab.closePanel(); return; }
    if (collab.panel !== p) collab.togglePanel(p);
    if (p === "comments") collab.setCommentsTab(tab as "chat" | "notes"); else collab.setHistoryTab(tab as "undo" | "versions");
  };
  const fileActions = {
    newProject: () => {
      const names = new Set(localProjects().map((p) => p.name));
      let name = "Untitled project";
      for (let n = 2; names.has(name); n++) name = `Untitled project ${n}`;
      openProjectTab(addLocalProject(name).id);
    },
  };
  const build = (): AppMenu[] => {
    runs = new Map();
    const one = selectedClips().filter((c) => !c.lane);
    const c0 = one[0];
    const hasVideo = !!model.video();
    const picItems = picEdit.setupItems();
    const sections = model.sections().filter((s) => s.key !== "all" && s.key !== "start");
    const pe = ctx.act.playbackEngine(), audio = ctx.audio(), nout = ctx.act.nativeOut();
    const missing = missingPlugins(model, bridge) ?? [];
    return [
      { title: "File", items: [
        ...(inApp ? [act("file:new", "New Project", fileActions.newProject, { own: "Mod+N" })] : []), { native: "open" }, { native: "openRecent" }, "-",
        ...(inTabs ? [{ native: "closeTab" }] as AppMenuItem[] : []), { native: "close" }, ...(inTabs ? [{ native: "reopenTab" }] as AppMenuItem[] : []), "-",
        act("file:save-version", "Save Version…", () => { if (ed()) collab?.saveVersion(); }, { enabled: ed() && !!collab }),
        ...(altsHere() ? [sub("file:alternatives", "Alternatives", entries("file:alternatives", altItems().filter((e) => e === "-" || !("header" in e && e.header))))] : []), "-",
        sub("file:import", "Import", [
          act("file:import-audio", "Audio, DAWproject or AAF…", () => { if (ed()) document.getElementById("import")?.click(); }, { enabled: ed() }),
          cmdItem("import-tracks"),
          act("file:add-video", "Video…", () => { if (ed()) void picEdit.add(); }, { enabled: ed() && !hasVideo }),
          act("file:add-video-link", "Video from Link…", () => { if (ed()) void picEdit.addFromLink(); }, { enabled: ed() && !hasVideo }),
          ...(pic.makeCopy ? [act("file:playable-copy", "Playable Copy of Video…", () => { if (ed()) void picEdit.makePlayable(); }, { enabled: ed() })] : []),
        ]),
        sub("file:picture", "Picture", picItems.length ? entries("file:picture", picItems) : [act("file:picture:none", "No Picture in This Project", () => {}, { enabled: false })]),
        "-",
        cmdItem("export"),
        act("file:share", "Share…", () => collab?.openShare(), { enabled: !!collab && !REVIEW }),
        act("file:copy-agent-link", "Copy Link for Agent", () => copyAgentLink(project, projectName()), { enabled: !REVIEW }),
        act("file:send-review", "Send for Review…", () => collab?.openShare("review"), { enabled: !!collab && !REVIEW }),
        act("file:new-album", "New Album…", () => void lifted.newAlbum?.(), { enabled: !!lifted.newAlbum && !REVIEW }),
        "-",
        cmdItem("project-settings"),
        ...(inApp ? [act("file:show-in-finder", inWinApp ? "Show in File Explorer" : "Show in Finder", () => showSongInFinder(project), { enabled: songFolderShown(project) })] : []),
        ...(inWinApp ? ["-" as const, act("file:exit", "Exit", win.quit)] : []),
      ] },
      { title: "Edit", items: [
        { native: "undo", label: undo.next() ? `Undo ${undo.next()}` : "Undo", enabled: undo.canUndo() },
        { native: "redo", label: undo.next(true) ? `Redo ${undo.next(true)}` : "Redo", enabled: undo.canRedo() }, cmdItem("revert-agent"), "-",
        { native: "cut", enabled: hasSel() }, { native: "copy", enabled: hasSel() }, { native: "paste" }, cmdItem("paste-fill"), cmdItem("delete"), "-",
        cmdItem("duplicate"), cmdItem("repeat"), "-",
        cmdItem("split"), sub("edit:separate", "Separate Clip", [cmdItem("separate-hits"), cmdItem("separate-grid")]), cmdItem("heal"), cmdItem("consolidate"), cmdItem("strip-silence"),
        sub("edit:trim", "Trim Clip", [cmdItem("trim-sel"), cmdItem("trim-start"), cmdItem("trim-end"), "-", cmdItem("trim-prev"), cmdItem("trim-next")]),
        sub("edit:fades", "Fades", [cmdItem("fades"), cmdItem("fade-in"), cmdItem("fade-out"), cmdItem("crossfade"), "-", cmdItem("remove-crossfade")]),
        "-",
        cmdItem("insert-time"), cmdItem("delete-time"),
        sub("edit:time", "Time", [cmdItem("insert-time-here"), cmdItem("shuffle-delete"), "-", cmdItem("close-gaps"), cmdItem("remove-gaps")]),
        "-",
        { native: "selectAll", label: "Select All", enabled: !REVIEW || REVIEW_KEYS.has("select-all") }, cmdItem("deselect"),
        sub("edit:select", "Select", [cmdItem("select-after"), cmdItem("clip-prev"), cmdItem("clip-next"), "-",
          cmdItem("hit-prev"), cmdItem("hit-next"), cmdItem("hit-extend-back"), cmdItem("hit-extend"), "-",
          cmdItem("range-up"), cmdItem("range-down"), cmdItem("range-grow-up"), cmdItem("range-grow-down"), "-",
          cmdItem("restore-sel"), cmdItem("restore-sel-fwd")]),
        "-",
        sub("edit:automation", "Automation", [cmdItem("write-sel"), cmdItem("auto-follows")]),
      ] },
      { title: "Clip", items: [
        cmdItem("rename-clip"),
        sub("clip:color", "Clip Color", entries("clip:color", (clipColorMenu(c0) as { items: MenuEntry[] }).items
          .map((e) => (e === "-" || "items" in e ? e : { ...e, disabled: !c0 })))), "-",
        cmdItem("clip-mute"), cmdItem("clip-lock"), "-",
        cmdItem("duplicate-alias"), cmdItem("link-aliases"), cmdItem("unlink-alias"), "-",
        sub("clip:gain", "Clip Gain", [cmdItem("gain-up"), cmdItem("gain-down"),
          act("clip:reset-gain", "Reset Clip Gain", () => { if (ed()) undo.step("Reset Clip Gain", () => { for (const c of selectedClips()) if (c.gainDb) model.setClip(c.id, { gainDb: 0 }); }); },
            { enabled: ed() && selectedClips().some((c) => !!c.gainDb) })]),
        cmdItem("normalize"), "-",
        cmdItem("spot"), cmdItem("spot-stamp"), cmdItem("start-to-playhead"), cmdItem("end-to-playhead"), cmdItem("quantize-starts"), cmdItem("quantize-audio"),
        sub("clip:nudge", "Nudge", [cmdItem("nudge-left"), cmdItem("nudge-right"), cmdItem("nudge-frame-left"), cmdItem("nudge-frame-right")]), "-",
        cmdItem("reverse"), cmdItem("process"), cmdItem("measure-loudness"), cmdItem("find-loop"), sub("clip:kit", "Slice to MIDI Track", [cmdItem("kit-hits"), cmdItem("kit-grid"), cmdItem("kit-clips")]), "-",
        act("clip:save", "Save to Computer…", () => { if (c0) void saveClip(c0); }, { enabled: one.length === 1 && !!c0?.blob && !!media.get(c0.blob) }),
        // Pick 52: MIDI clips as a .mid (a part per track).
        act("clip:save-mid", "Save as MIDI File…", () => {
          const ids = selectedClips().filter((c) => c.notes).map((c) => c.id);
          if (ids.length) saveBlob(new Blob([exportMid(model, ids) as BlobPart], { type: "audio/midi" }), `${(c0?.name || "MIDI").replace(/[\\/:*?"<>|]/g, "_")}.mid`);
        }, { enabled: selectedClips().some((c) => !!c.notes) }),
      ] },
      { title: "Track", items: [
        cmdItem("new-track"), cmdItem("new-midi-track"), cmdItem("new-return"), cmdItem("new-vca"), cmdItem("new-mix-group"), "-",
        cmdItem("duplicate-track"), cmdItem("delete-track"), "-",
        cmdItem("group-fx"), cmdItem("ungroup-fx"), "-",
        cmdItem("rename-track"),
        sub("track:color", "Track Color", COLOR_NAMES.map((_, i) => cmdItem(`track-color-${i}`))),
        sub("track:timebase", "Timebase", [cmdItem("timebase-bars"), cmdItem("timebase-time"), "-", cmdItem("timebase-all-bars"), cmdItem("timebase-all-time")]),
        sub("track:role", "Role", ["none", ...TRACK_ROLES].map((r) => cmdItem(`role-${r}`))),
        "-",
        cmdItem("solo"), cmdItem("mute"), cmdItem("solo-safe"), cmdItem("make-inactive"), cmdItem("protect-track"), "-",
        cmdItem("fold"), cmdItem("copy-to-main"), cmdItem("track-clips"), "-",
        cmdItem("find-track"), cmdItem("hide-track"), cmdItem("show-all-tracks"), cmdItem("track-move-up"), cmdItem("track-move-down"), "-",
        cmdItem("commit-track"), cmdItem("combine-kit"), cmdItem("update-kit"), cmdItem("save-as-project"),
      ] },
      { title: "View", items: [
        cmdItem("view"), cmdItem("clip-launcher"), cmdItem("detail-view"), cmdItem("detail"), cmdItem("detail-expand"), cmdItem("overview"),
        act("view:browser", st.sidebar ? "Hide Browser" : "Show Browser", () => ctx.act.toggleSidebar()), "-",
        act("view:comments", collab?.panel === "comments" && collab.commentsTab !== "notes" ? "Hide Comments" : "Show Comments",
          () => showPanel("comments", "chat"), { enabled: !!collab }),
        act("view:notes", panel("comments", "notes") ? "Hide Notes" : "Show Notes", () => showPanel("comments", "notes"), { enabled: !!collab && !REVIEW }),
        act("view:versions", panel("history", "versions") ? "Hide Version History" : "Show Version History", () => showPanel("history", "versions"), { enabled: !!collab && !REVIEW }),
        cmdItem("undo-history", { enabled: !!collab && !REVIEW }), "-",
        cmdItem("automation"), cmdItem("tempo-track"), "-",
        cmdItem("zoom-in"), cmdItem("zoom-out"), cmdItem("zoom-sel"), cmdItem("fit"),
        sub("view:zoom", "More Zoom", [cmdItem("zoom-back"), cmdItem("zoom-toggle"), cmdItem("fit-tracks"), cmdItem("center-playhead"), "-",
          cmdItem("wave-up"), cmdItem("wave-down"), cmdItem("wave-reset")]),
        sub("view:height", "Track Height", [cmdItem("taller"), cmdItem("shorter"), cmdItem("taller-sel"), cmdItem("shorter-sel"), "-", cmdItem("height-standard"), cmdItem("height-fit")]),
        sub("view:grid", "Grid", [cmdItem("snap"), cmdItem("grid-triplet"), "-", cmdItem("grid-narrow"), cmdItem("grid-wide")]), "-",
        cmdItem("follow"),
        sub("view:position", "Position", [
          act("view:position:bars", "Bars and Beats", () => { if (st.clock !== "bars") ctx.act.toggleClock(); }, { checked: st.clock === "bars", keys: keyOfId("clock") }),
          act("view:position:time", "Minutes and Seconds", () => { if (st.clock !== "time") ctx.act.toggleClock(); }, { checked: st.clock === "time" }),
        ]), "-",
        { native: "fullScreen" },
      ] },
      { title: "Transport", items: [
        cmdItem("play"), cmdItem("play-sel"), cmdItem("record"), "-",
        cmdItem("start"), cmdItem("end"), cmdItem("back"), cmdItem("forward"), cmdItem("go-tc"), "-",
        cmdItem("add-section"), cmdItem("section-prev"), cmdItem("section-next"),
        sub("transport:sections", "Go to Section", sections.length
          ? sections.map((s, i) => act(`transport:section:${i}`, s.name, () => locate(s.start), { keys: i < 9 && byId("go-section")?.keys.includes(String(i + 1)) ? String(i + 1) : undefined }))
          : [act("transport:section:none", "No Sections", () => {}, { enabled: false })]),
        "-",
        act("transport:add-comment", "Add Comment", () => collab?.setCommentMode(!collab.commentMode),
          { enabled: !!collab?.canComment(), keys: keyLabel(commentKey(keySet)) }),
        cmdItem("comment-prev"), cmdItem("comment-next"), "-",
        cmdItem("cut-prev"), cmdItem("cut-next"), "-",
        cmdItem("loop"), cmdItem("loop-start"), cmdItem("loop-end"), cmdItem("stop-return"),
      ] },
      { title: "Audio", items: [
        ...(pe === "browser" && nativeWhy !== null && !handBack ? [act("audio:native", "Try Native", () => void startNative()), "-" as const] : []),
        ...(nout ? [sub("audio:buffer", "Buffer Size", BUFFER_SIZES.map((n) =>
          act(`audio:buffer:${n}`, `${n} Samples`, () => setNativeBuffer(n), { checked: nout.buffer === n, enabled: n >= nout.min && n <= nout.max }))),
          ...(nout.canExclusive ? [act("audio:exclusive", "Low Latency (Exclusive)", () => setNativeExclusive(!nativeExclusive()), { checked: nativeExclusive() })] : [])]
        : [sub("audio:latency", "Latency", [
          act("audio:latency:low", "Low", () => ctx.act.setLatency("low"), { checked: audio.mode === "low", enabled: !audio.recording }),
          act("audio:latency:safe", "Safe", () => ctx.act.setLatency("safe"), { checked: audio.mode === "safe", enabled: !audio.recording }),
        ])]),
        act("audio:settings", "Audio Settings…", () => audioAt("audio-status")), "-",
        cmdItem("mono"), cmdItem("bypass-all"), "-",
        act("audio:rescan", "Rescan Plug-ins", () => bridge.rescan(), { enabled: bridge.state === "ready" }),
        act("audio:missing", "Missing Plug-ins…", () => audioAt("audio-missing"), { enabled: missing.length > 0 }), "-",
        act("audio:midi", "MIDI Controllers…", () => audioAt("midi-ports")),
        cmdItem("midi-map"),
      ] },
      { title: "Window", items: [
        { native: "minimize" }, { native: "zoom" }, "-",
        ...(inTabs ? [{ native: "nextTab" }, { native: "prevTab" }, { native: "tabNumbers" }, "-"] as AppMenuItem[] : []),
        { native: "togeda" }, cmdItem("picture-window"), "-",
        { native: "inFront" }, "-",
        { native: "bringAll" },
      ] },
      { title: "Help", items: [
        { native: "guide" }, "-",
        cmdItem("shortcuts"), cmdItem("info-help"), "-",
        act("help:feedback", "Send Feedback…", () => document.getElementById("send-feedback")?.click(), { enabled: !!document.getElementById("send-feedback") }),
        ...(inWinApp ? ["-" as const, act("help:updates", "Check for Updates…", checkForUpdates)] : []),
      ] },
    ].map((m) => ({ title: m.title, items: m.items.filter((x): x is AppMenuItem => !!x) }));
  };
  return { build, runs: () => runs, runCommand };
})();
if (inApp) {
  // A tab behind doesn't own the menu bar (setMenus ignores it): not built either; it sends them on coming to the front.
  const send = () => {
    if (!tabs.front()) return;
    setMenus(menuBar.build(), (id) => (menuBar.runs().get(id) ?? (() => menuBar.runCommand(id)))());
    setKeyMap(keyMapOf(commands)); // the app's copy, for Play and Stop and plug-in windows (./appKeys.ts)
  };
  // Sent again when what they show may have changed: at most 4 times a second, and once a second
  // for what changes without a signal (the playhead's Play/Stop, the Undo name after a peer's edit).
  let queued = false;
  const later = () => { if (!queued) { queued = true; setTimeout(() => { queued = false; send(); }, 250); } };
  ui.subscribe(later);
  info.sig.subscribe(later);
  setInterval(later, 1000);
  send();
}
// Project tabs in the Togeda window on a Mac (Leo 2026-11-30, "tabs like in figma for projects"; ../tabBar.ts,
// bridge/src/mac/Studio.mm). Each tab is this page for one project. Only the tab in front plays: one going behind
// stops, gives up Native output and pauses its sound card clock; the one coming to the front takes them back, with
// MIDI controllers and its project's folder. What the tab shows (name, playing, a dot when someone else edited the
// project while it was behind) comes from here.
let tabChanged = ""; // the color of whoever edited this project while its tab was behind
let tabSent = "";
const tabName = () => collab?.info?.name ?? localProjects().find((p) => p.id === project)?.name ?? "";
function reportTab() {
  if (!inTabs) return;
  const i = { project, name: tabName(), playing: engine.playing(), ...(tabChanged ? { changed: tabChanged } : {}) };
  const k = JSON.stringify(i);
  if (k === tabSent) return;
  tabSent = k;
  tabs.info(i);
}
if (inTabs) {
  let nativeBack = false;
  tabs.onFront((front) => {
    if (!front) {
      if (engine.playing()) stop();
      preview.stop();
      nativeBack = engine.nativeOn;
      if (nativeBack) { engine.setNative(null); bridge.nativeOff(); }
      // Without Native the page's own engine answers, and it may still be playing (it ran under Native, or Native
      // was off): stop it too before its clock is suspended, or it plays on when the tab is in front again.
      if (engine.playing()) stop();
      engine.pause(true);
      saveView();
    } else {
      tabChanged = "";
      engine.pause(false);
      if (nativeBack) { nativeBack = false; void startNative(); }
      bridge.midiFocus();
      bridge.songFront();
      dirtyModel = dirtyEngine = true;
      invalidate();
      ui.bump();
    }
    reportTab();
  });
  ui.subscribe(reportTab);
  // what changes without a signal; a tab behind every 5 s (its name, a peer's dot)
  let reports = 0;
  setInterval(() => { if (tabs.front() || ++reports % 5 === 0) reportTab(); }, 1000);
  addEventListener("togeda:renamed", reportTab);
  mountTabBar({
    open: (x, y, items) => openMenu(x, y, items, false, "Tab"),
    newProject: () => menuBar.runs().get("file:new")?.(),
    extra: (t) => t.project ? [
      { id: "tab-finder", label: "Show in Finder", disabled: !songFolderShown(t.project), run: () => showSongInFinder(t.project) },
      { id: "tab-agent-link", label: "Copy Link for Agent", run: () => copyAgentLink(t.project, t.name) },
    ] : [],
  });
}
// Windows: the menus are the window's own row (../winBar.ts), built as each one opens.
if (inWinApp) {
  mountWinBar({
    menus: () => browserMenus(true),
    open: (x, y, items, keyboard) => openMenu(x, y, items, keyboard, "Menu"),
    isOpen: () => !!st.menu,
    close: closeMenu,
    newProject: () => menuBar.runs().get("file:new")?.(),
  });
}
/** The Windows window's own items (./winBar.ts): Open, Open Recent, Close, Full Screen and the Window menu. */
function winNative(i: Extract<AppMenuItem, { native: string }>): MenuEntry[] | null {
  const ws = windowState();
  switch (i.native) {
    case "open": return [{ id: "win:open", label: "Open…", keys: "Ctrl+O", run: win.openDialog }];
    case "openRecent": {
      const list = recentProjects();
      return [{ id: "win:recent", label: "Open Recent", items: list.length
        ? list.map((p, n) => ({ id: `win:recent:${n}`, label: p.split(/[\\/]/).pop()!.replace(/\.(togeda|dawproject)$/i, ""), hint: p.split(/[\\/]/).slice(-2, -1)[0], run: () => win.openRecent(p) }))
        : [{ id: "win:recent:none", label: "No Recent Projects", run: () => {}, disabled: true }] }];
    }
    case "close": return [{ id: "win:close", label: "Close Window", keys: "Alt+F4", run: win.close }];
    case "fullScreen": return [{ id: "win:full", label: ws.fullScreen ? "Exit Full Screen" : "Full Screen", keys: "F11", run: win.fullScreen }];
    case "minimize": return [{ id: "win:min", label: "Minimize", run: win.minimize }];
    case "zoom": return [{ id: "win:max", label: ws.maximized ? "Restore" : "Maximize", run: win.maximize }];
    case "guide": return [{ id: "guide", label: "Togeda Guide", run: () => openOutside("https://togeda.app/docs") }];
    case "togeda": case "inFront": case "bringAll": return [];
    default: return null;
  }
}
/** The menu bar as the toolbar's More menu, in a browser: each menu a submenu; the Mac-only items (Open Recent, Window) left out. On Windows, the window's menu row (`win`). */
function browserMenus(inWin = false): MenuEntry[] {
  const menus = menuBar.build(), runs = menuBar.runs();
  const MAC_EDIT: Partial<Record<string, string>> = { undo: "undo", redo: "redo", cut: "cut", copy: "copy", paste: "paste", selectAll: "select-all" };
  const tidy = (list: MenuEntry[]) => list.filter((e, i, a) => e !== "-" || (i > 0 && i < a.length - 1 && a[i - 1] !== "-"));
  const conv = (items: AppMenuItem[]): MenuEntry[] => tidy(items.flatMap((i): MenuEntry[] => {
    if (i === "-") return ["-"];
    if ("native" in i) {
      const own = inWin ? winNative(i) : null;
      if (own) return own;
      if (i.native === "guide") return [{ id: "guide", label: "Togeda Guide", run: () => { window.open("https://togeda.app/docs", "_blank", "noopener"); } }];
      const id = MAC_EDIT[i.native], c = id ? commands.find((x) => x.id === id) : undefined;
      if (!id || !c) return [];
      return [{ id, label: i.label ?? (id === "select-all" ? "Select All" : c.label), keys: c.keys[0] ? keyLabel(c.keys[0]) : undefined,
        disabled: i.enabled === false || !canRun(c), run: () => menuBar.runCommand(id) }];
    }
    if ("items" in i) return [{ id: i.id, label: i.label, items: conv(i.items) }];
    // A Cmd chord the Mac's menu runs (New Project): its key written out.
    const keys = i.keys ?? (i.key ? keyLabel([...i.key.m.map((x) => ({ cmd: "Mod", shift: "Shift", alt: "Alt", ctrl: "Ctl" })[x]), i.key.k.toUpperCase()].join("+")) : undefined);
    return [{ id: i.id, label: i.label, keys, checked: i.checked, disabled: i.enabled === false, run: runs.get(i.id) ?? (() => menuBar.runCommand(i.id)) }];
  }));
  return menus.filter((m) => inWin || m.title !== "Window").map((m) => ({ id: `menu-${m.title.toLowerCase()}`, label: m.title, items: conv(m.items) }));
}

(window as unknown as { __arrange: unknown }).__arrange = {
  get model() { return model; }, get undo() { return undo; }, get media() { return media; }, get pipe() { return pipe; }, engine, st, get sync() { return sync; }, rec, bridge, midi, fxPanel, drops,
  get session() { return ctx.session; }, canvas: () => canvas, act: ctx.act, get browse() { return ctx.browse; }, get autoEdit() { return autoEdit; }, commit,
  heardModel: () => heardModel(), get pic() { return pic; }, get picEdit() { return picEdit; }, get tempoEdit() { return tempoEdit; }, get planEdit() { return planEdit; }, zoomTo, quantize: quantizeApi, project: () => project,
  copy: ctx.copy,
  reviewLag: () => reviewLag,
  /** Tests: Commit Track, Consolidate and Render with Plug-in as their commands run them (in the window the app makes them). */
  tools: {
    commit: (id: string) => commitTrack({ model, media, engine, bridge, undo }, id),
    commitMany: (ids: string[]) => commitTracks({ model, media, engine, bridge, undo }, ids),
    consolidate: (tracks: string[], s: number, e: number) => consolidate(toolDeps, tracks, s, e),
    process: (ids: string[], plugin: { id: string; name: string }, params: Record<string, number>) =>
      processClips({ model, media, bridge, project, undo }, model.clips().filter((c) => ids.includes(c.id)),
        { plugin: { ...plugin, vendor: "", format: "test" } as never, state: null, params }, sync.user),
  },
  // Tests: one export's files, as the dialog would make them (./export.ts).
  lastLoudness: () => lastLoudness,
  exportRender: (o: ExportOptions) => renderExport({ model, media, engine, bridge, user: sync.user, project: "Test", projectId: project },
    o, () => {}, new AbortController().signal),
  scene: () => scene,
  /** Tests: resolves when an agent's edit may come in (no drag, no typing; ui stage 2 pick 24). */
  untilFree: () => untilFree(),
  rows: () => rows,
  collab: () => collab,
  /** Tests: Share's Put Online for a song that's only here. */
  putOnline: () => putOnline(project),
  /** Tests: a newer copy of the project's folder file (bytes), brought in as an agent's edit to the folder is. */
  folderEdit: (bytes: Uint8Array) => folderEdits(project, "", true, [], async () => bytes),
  lastLanded: () => lastLanded,
  /** Tests: a .togeda opened as a new project on this computer (./openFile.ts), as the Finder's Open does for one from elsewhere. */
  openAsNew: async (bytes: Uint8Array, name: string) => openAsNewSong(await readSongFile(bytes), { token: "", name, audio: [] }, (id) => location.assign(projectUrl(id))),
  /** Tests: a .togeda's bytes brought into the open song as if opened from the Finder (./songMerge.ts); the window only. */
  bringIn: async (bytes: Uint8Array, name: string) => {
    const { readSongFile } = await import("./songFile");
    const parts = await readSongFile(bytes);
    return bringIn({
      project, song: sync, comments: collab?.commentsClient() ?? null, local: isLocalProject(project), owners: peerOwners,
      saveVersion: async (n) => { await collab?.saveNamedVersion(n); },
      storeSetting: (b64) => storeFxState(project, b64), importSounds: async () => 0,
      openAsNew: async () => {}, ask: async () => true, say: toast,
    }, parts, name);
  },
  /** Tests: the open song as a .togeda file (./songFile.ts). */
  songFileBytes: async () => {
    const { songFileBlob } = await import("./songFile");
    const blob = songFileBlob({ project, name: projectName(), song: sync.doc.export({ mode: "snapshot" }), comments: collab?.commentsClient()?.doc.export({ mode: "snapshot" }) ?? null, plugins: new Map() });
    return new Uint8Array(await blob.arrayBuffer());
  },

  outbox: { waiting, flushOutbox, sendOrKeep },
  status: () => ({ text: sync.statusText(), unacked: sync.unacked(), joined: sync.joined(), engine: engine.ready, quanta: engine.quanta() }),
  play, stop, locate,
  /** Tests: scrolls a track's row into view, out from behind a pinned Main. */
  revealTrack: (id: string) => reveal(id, null),
  /** Tests: the toolbar's More menu tree in a browser (the menu bar's menus). */
  menuTree: () => browserMenus(),
  menus: () => menuReport(),
  /** Tests: selects clips (by id), as a click would. */
  select: (ids: string[]) => select(ids),
  /** Tests: runs a command by id, as its menu item would (a command without a key). */
  command: (id: string) => { const c = commands.find((x) => x.id === id); if (c) { cmdFrom = "panel"; c.run(); } },
  rulerH: RULER_H,
  /** Tests: the play strip's hold before a new loop draws (ms), so a slow runner's quick drag stays quick. */
  loopHold: (ms: number) => { loopHold = ms; },
  /** Plug-in settings (base64) by hash, as this page has them. */
  fxState: (hash: string) => loadFxState(project, hash),
  /** Tests: an exported movie against the linked original: tracks copied byte for byte, and its sound. */
  movCheck: async (out: Blob) => {
    const f = new File([out], "out.mov"), o = await readSource(f), s = await readSource(pic.file!);
    const bytesOf = async (m: MovSource, i: number) => new Uint8Array(await new Blob(m.tracks[i].chunks.map((c) => m.file.slice(c.at, c.at + c.size))).arrayBuffer());
    let same = o.tracks.length === s.tracks.length;
    for (let i = 0; same && i < s.tracks.length; i++) {
      const [x, y] = await Promise.all([bytesOf(s, i), bytesOf(o, i)]);
      same = x.length === y.length && x.every((v, k) => v === y[k]);
    }
    const snd = await soundTracks(f), t = snd[0];
    const pcm = t?.pcm ? await readPcm(f, t, () => {}) : [];
    const [l = new Float32Array(0), r = new Float32Array(0)] = pcm;
    let onset = 0, peak = 0, right = 0;
    while (onset < l.length && Math.abs(l[onset]) < 0.1) onset++;
    for (const x of l) peak = Math.max(peak, Math.abs(x));
    for (const x of r) right = Math.max(right, Math.abs(x));
    return { problem: o.problem, codec: o.codec, dur: o.dur, tracks: o.tracks.length, same, sounds: snd.length, format: t?.format, rate: t?.rate, ch: t?.ch,
      frames: l.length, onset: onset / (t?.rate || 1), peak, right };
  },
  // To Share's .mp4: its picture as the worker reads it, its sound decoded, and the burn-in box in its first frame.
  shareCheck: async (out: Blob) => {
    const p = await probeShare(new File([out], "out.mp4"));
    const ac = new OfflineAudioContext(2, 48000, 48000);
    const buf = await ac.decodeAudioData(await out.arrayBuffer());
    const l = buf.getChannelData(0);
    let onset = 0;
    while (onset < l.length && Math.abs(l[onset]) < 0.1) onset++;
    const v = document.createElement("video"), url = URL.createObjectURL(out);
    v.muted = true;
    v.src = url;
    await new Promise((ok) => { v.onloadeddata = ok; v.onerror = ok; });
    v.currentTime = 0.5;
    await new Promise((ok) => { v.onseeked = ok; setTimeout(ok, 3000); });
    const c = document.createElement("canvas");
    c.width = v.videoWidth; c.height = v.videoHeight;
    const g = c.getContext("2d")!;
    g.drawImage(v, 0, 0);
    // The burn-in box as the worker draws it (centered, near the bottom): its right half, where the frame digits are.
    const size = Math.max(12, Math.round(c.height * 0.026)), boxH = Math.round(size * 1.5), top = c.height - boxH - Math.round(size * 0.8);
    const px = g.getImageData(Math.round(c.width / 2) + Math.round(size / 2), top, size * 2, boxH).data;
    let white = 0, dark = 0;
    for (let i = 0; i < px.length; i += 4) {
      const y = (px[i] + px[i + 1] + px[i + 2]) / 3;
      if (y > 230) white++; else if (y < 30) dark++;
    }
    URL.revokeObjectURL(url);
    return { w: p?.w, h: p?.h, fps: p?.fps, dur: p?.dur, codec: p?.codec, sound: buf.duration, onset: onset / buf.sampleRate, white, dark, area: px.length / 4 };
  },
};

if (REVIEW) void loadReviewMix();
const collabHooks = (): Parameters<typeof mountCollab>[0] => ({
  project, relayUrl, sync, model, version, canvasEl, fmtPos, toast, review: REVIEW,
  commentKey: () => commentKey(keySet),
  media: pipe,
  // A voice note plays on its own; the song stops where it is.
  pauseSong: () => { if (engine.playing()) togglePlay(); },
  changed: () => ui.bump(),
  // A client listening in reads minutes and seconds, not bars (the scenario run, 2026-10-28).
  versionSaved: (pid, id, name) => versionMix(pid, id, name),
  roleKnown: (edits) => { if (!edits && !clockChosen && !REVIEW) { st.clock = "time"; clockChosen = true; invalidate(false); } },
  rows: () => rows,
  hit: (x, y) => {
    const hh = canvas.hit(scene, view(), x, y, true);
    if (hh.area !== "lane") return { tick: hh.tick, trackId: null, clipId: null };
    const row = hh.row !== null ? rows[hh.row] : null;
    return { tick: hh.tick, trackId: row && row.kind !== "master" && row.kind !== "picture" ? row.trackId : null, clipId: hh.clip?.editable ? hh.clip.clipId : null };
  },
  reveal: (tick, o) => { st.scrollTick = Math.max(0, tick - (size.w * 0.25) / st.pxPerTick); if (o?.keepPlaying && engine.playing()) viewChanged(); else locate(tick); },
  selectFor: (a) => {
    if (a.k === "clip") { if (model.clip(a.clip)) select([a.clip]); return; }
    if (a.k !== "time" || a.e === null || a.e <= a.s) { if (st.range || st.selection.length) select([]); return; } // a point: nothing selected
    const tracks = a.track && model.track(a.track) ? [a.track] : model.tracks().filter((t) => !st.hidden.has(t.id)).map((t) => t.id);
    select([], { s: a.s, e: a.e, tracks });
  },
  here: () => {
    const sel = st.range ? [] : model.clips().filter((c) => st.selection.includes(c.id));
    return {
      playhead: heardTick(),
      range: st.range ? { s: st.range.s, e: st.range.e, track: st.range.tracks.length === 1 ? st.range.tracks[0] : null } : null,
      clip: sel.length === 1 ? { id: sel[0].id, name: sel[0].name, len: Math.round(model.lengthTicks(sel[0])) } : null,
      track: st.selectedTrack,
    };
  },
});
collab = await mountCollab(collabHooks());
if (LISTEN) collab?.showChat(); // the listen view opens on the project's Chat
if (albumMix()?.project === project) collab?.openShare("review");
invalidate();
sweepExportFiles();
// ---------- Native, always (./native.ts) ----------
// The Togeda window plays the project through the app's own engine (Leo
// 2026-11-08 "do 6" on a Mac, Windows since W2 through WASAPI). Since B1 (Leo
// 2026-11-30, "browser will be now just for listening mostly or reviewing",
// "merge all dont wait for me") it is always Native: no Playback Engine choice.
// The browser engine plays only when Native can't start (the Audio menu says
// why and offers Try Native) and for a microphone take or Calibrate, which use
// the web view's input: Native hands over for them and comes back after.
async function startNative() {
  if (!nativeHere || engine.nativeOn) return;
  exclusiveAsked = inWinApp && nativeExclusive();
  const on = bridge.state === "ready" && await bridge.nativeOn(project, nativeBuffer(), exclusiveAsked).catch(() => false);
  if (!on) {
    nativeWhy ??= bridge.state === "ready" ? "the app didn't start its engine" : "the window isn't connected to the app yet";
    ui.bump();
    return;
  }
  nativeWhy = null;
  engine.setNative(new BridgePlayback(bridge));
  ui.bump();
}
/** A microphone take or Calibrate: the browser engine plays meanwhile (it has the web view's input). */
function borrowBrowser() {
  if (!engine.nativeOn || appOnly) return; // with no WebAssembly the app records and calibrates the microphone itself
  if (engine.playing()) stop();
  engine.setNative(null);
  bridge.nativeOff();
  handBack = true;
  ui.bump();
}
/** Native again after a borrow, once the app has let the output go. */
function giveBackNative() {
  if (!handBack) return;
  handBack = false;
  setTimeout(() => void startNative(), 1500);
}
// Buffer Size in Native (Leo 2026-11-09, picks 1-3; Pro Tools' H/W Buffer Size): frames per cycle at the Mac's
// output, 256 to start (5.3 ms), remembered on this Mac. The browser engine can't pick one (Web Audio): Low and Safe there.
const BUFFER_KEY = "togeda.nativeBuffer";
function nativeBuffer(): number {
  try { const n = Number(localStorage.getItem(BUFFER_KEY)); if (BUFFER_SIZES.includes(n)) return n; } catch { /* storage blocked */ }
  return 256;
}
function setNativeBuffer(frames: number) {
  if (!BUFFER_SIZES.includes(frames)) return;
  try { localStorage.setItem(BUFFER_KEY, String(frames)); } catch { /* storage blocked: this visit only */ }
  if (engine.nativeOn) bridge.nativeBuffer(frames);
  ui.bump();
}
// Low Latency (Exclusive) on Windows (Leo 2026-11-10, pick 4d): off to start, the person's own switch, remembered on
// this computer. When the output can't (another app has it, Sound settings forbid it, no 48 kHz) Togeda plays shared
// and says why, once per ask.
const EXCLUSIVE_KEY = "togeda.nativeExclusive";
let exclusiveAsked = false;
function nativeExclusive(): boolean {
  try { return localStorage.getItem(EXCLUSIVE_KEY) === "1"; } catch { return false; }
}
function setNativeExclusive(on: boolean) {
  try { localStorage.setItem(EXCLUSIVE_KEY, on ? "1" : "0"); } catch { /* storage blocked: this visit only */ }
  exclusiveAsked = on;
  if (engine.nativeOn) bridge.nativeMode(on);
  ui.bump();
}
bridge.onNativeOut = (out) => {
  if (exclusiveAsked && out.canExclusive && !out.exclusive && out.note) toast(`Low Latency couldn't start: ${out.note}. Togeda plays shared with other apps.`);
  if (out.canExclusive) exclusiveAsked = false;
  ui.bump();
};
bridge.onNativeMissing = (hashes) => toast(`${hashes.length === 1 ? "A file of this project isn't" : `${hashes.length} files of this project aren't`} in its folder yet, so ${hashes.length === 1 ? "it plays" : "they play"} silent in Native. Togeda copies them there within a minute.`);
bridge.onNativeError = (text) => {
  toast(text);
  nativeWhy = text;
  if (engine.nativeOn) { engine.setNative(null); bridge.nativeOff(); }
  ui.bump();
};
// Native from the start, once the window is paired with its app.
if (nativeHere) {
  const again = setInterval(() => {
    // A project tab opened behind (tabs coming back at launch) waits until it's in front: only the front tab plays.
    if (bridge.state !== "ready" || !tabs.front()) return;
    clearInterval(again);
    void startNative();
  }, 500);
}

/** Whose this song's peers are on the server (./songMerge.ts: only this person's edits can go up from here). */
async function peerOwners(peers: string[]): Promise<PeerOwners> {
  const r = await api(`/v1/projects/${project}/peers?ids=${peers.join(",")}`, { project, raw: true });
  const json = JSON.parse(new TextDecoder().decode(r)) as { peers: Record<string, { mine: boolean; name: string }> };
  return new Map(Object.entries(json.peers));
}

// Song files opened from the Finder (./openFile.ts): the window opens them,
// and a new song made from one gets its tracks or sounds once it's open.
if (inApp && !REVIEW) {
  // A .togeda of a song this computer has: its new edits brought in, after asking (./songMerge.ts).
  const mergeFile = (song: SongParts, f: Offer) => bringIn({
    project, song: sync, comments: collab?.commentsClient() ?? null, local: isLocalProject(project), owners: peerOwners,
    saveVersion: async (name) => { await collab?.saveNamedVersion(name); },
    storeSetting: (b64) => storeFxState(project, b64),
    importSounds: async () => {
      let n = 0;
      for (const name of f.audio) {
        try { await media.importFile(new File([await bridge.openRead(f.token, name) as BlobPart], name)); n++; } catch { /* the rest still come */ }
      }
      return n;
    },
    openAsNew: () => openAsNewSong(song, f, (id) => openProjectTab(id)),
    ask: (o) => askConfirm(o),
    say: toast,
  }, song, f.name);
  let opening = false;
  // Opened from the Finder, Open Recent or the Dock: the loader shows from the moment there's a file (Leo 2026-11-28,
  // "ui feedback"), and the project opens in this page, no reload ("cant be in place?"; switchProject).
  const take = async () => {
    if (opening || bridge.state !== "ready" || !tabs.front()) return; // a tab behind leaves files to the one in front
    opening = true;
    const busy = (on: boolean) => { if (!switching) { st.loading = on; ui.bump(); } };
    try {
      await takeOpens(bridge, project, (id) => { if (id !== project) openProjectTab(id); }, toast,
        (song, f) => { busy(false); return mergeFile(song, f); }, busy);
    } finally {
      opening = false;
      busy(false);
    }
  };
  bridge.onOpensWaiting = () => void take();
  // What waits for a project opened from a file (a DAWproject's tracks, a copied project's sounds): once per project,
  // on a page load and after each switch in this page.
  const pendingRan = new Set<string>();
  const runPending = () => {
    if (bridge.state !== "ready" || !sync || switching || pendingRan.has(project)) return;
    pendingRan.add(project);
    void runPendingOpen(project, bridge, {
      importProject: importProjectFile,
      importAudio: (f) => media.importFile(f),
      merge: mergeFile,
      say: toast,
    });
  };
  addEventListener("togeda:opened", runPending);
  const ready = setInterval(() => {
    if (bridge.state !== "ready" || !sync) return;
    clearInterval(ready);
    void take();
    runPending();
  }, 500);
}

/**
 * Agents' edits wait while you work (Leo 2026-11-28, stage 2 pick 24): an edit
 * from the project folder lands after a drag ends (a note, a clip, a fader),
 * and after you stop typing in a field or a comment box (at most 30 s), so
 * nothing moves under your hands. The info bar says it's waiting.
 */
async function untilFree() {
  const typing = () => { const a = document.activeElement as HTMLElement | null; return !!a && (a.tagName === "INPUT" || a.tagName === "TEXTAREA" || a.isContentEditable); };
  const t0 = Date.now();
  let said = false;
  while (dragging() || (typing() && Date.now() - t0 < 30_000)) {
    if (!said) { info.drag("An agent's edit is waiting: it comes in when you let go."); said = true; }
    await new Promise((r) => setTimeout(r, 200));
  }
  if (said) info.drag("");
}

// The Togeda window copies the open song to ~/Music/Togeda (./songFolder.ts); not a version or a review.
// Headless agents (../traced.ts togedaAgent.bringIn): a newer copy of this project's file, brought in
// as edits from the project's folder are (the bounce app keeps one project open and takes each change).
agentHook.bringIn = async (songB64, sounds) => {
  if (!sync) return "no project open";
  const parts = await readSongFile(fromBase64(songB64));
  const r = await takeOutside({
    project, song: sync, comments: collab?.commentsClient() ?? null, local: true, owners: peerOwners,
    saveVersion: async () => {}, // a throwaway copy (the bounce app): the project's own versions are in its file's window
    storeSetting: (b64) => storeFxState(project, b64),
    importSounds: async () => {
      let n = 0;
      for (const f of sounds) { try { await media.importFile(new File([fromBase64(f.data) as BlobPart], f.name)); n++; } catch { /* the rest still come */ } }
      return n;
    },
    openAsNew: async () => {}, ask: async () => true, say: () => {},
    agentIcon: (name) => { const v = model.meta.get(`agentIcon:${name}`); return typeof v === "string" && /^data:image\/(svg\+xml|png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/.test(v) ? v : null; },
  }, parts, "the project file");
  return r;
};

startAgentAsk(bridge, () => ui.bump(), toast);
// The folder opens after the song: a picture an agent put in it is looked for then (./video.ts fromFolder).
onSongFolderOpen((p) => {
  if (p === project && pic.state === "missing") void pic.refresh();
  if (p === project) void findAlternatives(altFamily(p));
});
/**
 * Alternatives an agent made in the folder (`togeda alt`, `togeda fold`): listed under their Main here, their history
 * read from their file the first time (rec 3). Once per family a page.
 */
const altsLooked = new Set<string>();
async function findAlternatives(main: string) {
  if (altsLooked.has(main) || bridge.state !== "ready" || !isLocalProject(main)) return;
  altsLooked.add(main);
  try {
    for (const a of await bridge.songAlts(main)) {
      if (a.project === main) continue;
      const known = localProjects().find((x) => x.id === a.project);
      if (known && known.altOf === main && !known.trashed) continue;
      const song = known ? null : await readSongFile(await bridge.openRead(a.token));
      if (song) for (const [hash, b64] of song.plugins) await putKept(`fx:${hash}`, b64);
      await adoptAlternative(main, a.project, a.name, song?.song ?? new Uint8Array(), song?.comments ?? null);
      if (song?.versions?.length) await keepLocalVersions(a.project, song.versions);
    }
    window.dispatchEvent(new Event("togeda:projects"));
  } catch (e) { console.warn("alternatives in the folder", e); }
}
/** An empty window's Demo Song gets no folder until the app says it has no project to open instead (rec 6). */
let folderHeld: string | null = inApp && params.has("demo") && localProjects().length === 1 && localProjects()[0].id === project ? project : null;
startSongFolder(bridge, () => {
  const name = collab?.info?.name;
  return REVIEW || version || switching || !name || folderHeld === project ? null : { project, name, doc: sync.doc, comments: collab?.commentsDoc() ?? null, model, media };
}, (p, token, changed, audio) => folderEdits(p, token, changed, audio));

/**
 * Edits to the project's folder from outside the window (headless agents, ./songMerge.ts takeOutside). True when
 * the song now holds all the file holds; false keeps the window from writing over the file (./songFolder.ts).
 * `read` reads the file (the app's token; tests hand the bytes in).
 */
async function folderEdits(p: string, token: string, changed: boolean, audio: string[], read = () => bridge.openRead(token)): Promise<boolean> {
  if (p !== project || !sync) return false;
  await untilFree();
  if (p !== project || !sync) return false;
  const name = `${collab?.info?.name ?? "the project"}.togeda`;
  let parts: SongParts;
  try {
    parts = changed ? await readSongFile(await read()) : { project, name: null, song: sync.doc.export({ mode: "snapshot" }), comments: null, plugins: new Map() };
  } catch {
    toast(`Couldn't read ${name} in the project's folder, so Togeda left it as it is and stopped saving there. This window keeps your project.`);
    return false;
  }
  if (p !== project || !sync || switching) return false; // another project opened while the file was read
  // Versions an agent saved (`togeda version`, rec 2) join this computer's list.
  if (parts.versions?.length && isLocalProject(p)) void keepLocalVersions(p, parts.versions);
  await takeOutside({
    project, song: sync, comments: collab?.commentsClient() ?? null, local: isLocalProject(project), owners: peerOwners,
    saveVersion: async (n) => { await collab?.saveNamedVersion(n); },
    storeSetting: (b64) => storeFxState(project, b64),
    importSounds: async () => {
      let n = 0;
      for (const a of audio) {
        try { await media.importFile(new File([await bridge.openRead(token, a) as BlobPart], a)); n++; } catch { /* the rest still come */ }
      }
      return n;
    },
    openAsNew: () => openAsNewSong(parts, { token, name: collab?.info?.name ?? "Project", audio }, (id) => openProjectTab(id)),
    ask: (o) => askConfirm(o),
    say: toast,
    agentIcon: (n) => { const v = model.meta.get(`agentIcon:${n}`); return typeof v === "string" && /^data:image\/(svg\+xml|png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/.test(v) ? v : null; },
    when: onNextBar,
  }, parts, name);
  // The agent's cursor: where its newest run changed things (Leo 2026-11-29, "5").
  for (const e of recentAgentEdits().slice().sort((a, b) => b.order - a.order)) {
    const places = editPlaces(model.doc, model, e);
    if (!places.length) continue;
    const first = places.reduce((a, b) => (b.s < a.s ? b : a));
    placeAgent(e.by, { tick: first.s, track: first.track });
    break;
  }
  if (p !== project || !changed) return p === project;
  try { const f = new LoroDoc(); f.import(parts.song); return holds(sync.doc.oplogVersion(), f.oplogVersion()); } catch { return false; }
}

/** The last edit from the folder that waited for a bar: where it went in (tests read it). */
let lastLanded: { label: string; tick: number; bar: number; queued: number } | null = null;
/**
 * On the next bar (Leo 2026-11-28, live agent edits 2): while playing, an edit from the project's folder goes in
 * at the next bar line, or at the next section's start when it moves things (tempo, signature, sections, tracks,
 * clips), so it never lands mid-bar or makes a jump; the loop's end counts as its start. When stopped it goes in at
 * once. The info bar says what comes and from where: "Claude: Bass −6 dB, from bar 17".
 */
async function onNextBar(structural: boolean, label: string): Promise<void> {
  if (!engine.playing()) return;
  const map = model.tempoMap(), queued = model.framesToTicks(engine.position());
  let target = map.tickOfBar(map.pos(queued).bar + 1);
  if (structural) target = model.markers().find((m) => m.tick > queued)?.tick ?? target;
  const wraps = st.loop.on && st.loop.e > st.loop.s && queued < st.loop.e && target >= st.loop.e;
  if (wraps) target = st.loop.s;
  const bar = map.pos(target).bar + 1;
  const text = `${label}, from bar ${bar}`;
  info.drag(text);
  let last = queued;
  while (engine.playing()) {
    const now = model.framesToTicks(engine.position());
    if (wraps ? now < last : now >= target) break;
    last = now;
    await new Promise((r) => setTimeout(r, 4));
  }
  lastLanded = { label, tick: target, bar, queued };
  setTimeout(() => { if (info.text() === text) info.drag(""); }, 3000);
}


// ---------- Agents and the window talk (Leo 2026-11-29, "do recs and 5" on agent ↔ app comms) ----------
// `togeda selection` asks what's selected here, `togeda show` selects, scrolls to and plays bars here (asks through
// the project folder's inbox, ./songFolder.ts), and `togeda watch --window` reads this window's live events: edits,
// comments, play and stop, selection (bridge songEvent, the folder's .togeda-events.jsonl).
const barText = (t: number) => { const p = model.tempoMap().pos(Math.max(0, t)); return `${p.bar + 1}.${p.beat + 1}.${Math.floor(p.ticks / (PPQ / 4)) + 1}`; };
const trackName = (id: string) => model.track(id)?.name ?? (model.masterTrack()?.id === id ? "Main" : id);
function selectionNow() {
  const byId = new Map(model.clips().map((c) => [c.id, c]));
  const clips = st.selection.map((id) => byId.get(id)).filter((c): c is Clip => !!c);
  let picked: unknown[] = [];
  if (st.noteSel.ids.length) { try { picked = readNotes(model, st.noteSel.clip).filter((n) => st.noteSel.ids.includes(n.id)).slice(0, 512); } catch { /* not a MIDI clip now */ } }
  const notes = st.noteSel.ids.length ? { clip: st.noteSel.clip, count: st.noteSel.ids.length, notes: picked } : null;
  return {
    tracks: selectedTracks().map(trackName),
    range: st.range ? { from: barText(st.range.s), to: barText(st.range.e), tracks: st.range.tracks.map(trackName) } : null,
    clips: clips.slice(0, 256).map((c) => ({ id: c.id, name: c.name, track: trackName(c.span.t), from: barText(c.span.s), to: barText(model.clipEnd(c)) })),
    notes,
    playhead: barText(engine.playing() ? playheadTick() : st.stopTick),
    playing: engine.playing(),
  };
}
onAgentAsk(async (p, body) => {
  if (p !== project) throw new Error("another project is open");
  if (body.op === "selection") return JSON.stringify(selectionNow());
  if (body.op === "show") {
    const map = model.tempoMap(), bar = (x: unknown) => Math.max(0, Number(String(x ?? "1").split(".")[0]) - 1);
    const s = map.tickOfBar(bar(body.from)), e = body.to ? map.tickOfBar(bar(body.to)) : s + map.ticksPerBarAt(s);
    const want = typeof body.track === "string" ? model.tracks().find((t) => t.name.toLowerCase() === String(body.track).toLowerCase()) : null;
    if (body.track && !want) throw new Error(`no track ${body.track}`);
    const tracks = want ? [want.id] : model.tracks().map((t) => t.id);
    ctx.act.selectRange({ s, e: Math.max(e, s + 1), tracks });
    if (want) selectTrack(want.id);
    reveal(want?.id ?? tracks[0] ?? "", s);
    locate(s);
    if (body.play) { if (engine.playing()) ctx.act.stop(); locate(s); ctx.act.play(); }
    invalidate();
    return JSON.stringify({ shown: { from: barText(s), to: barText(e), track: want?.name ?? null }, playing: !!body.play });
  }
  throw new Error(`no ask "${String(body.op)}"`);
});
{
  let lastSel = "", lastPlay = false, lastBar = "", editTimer = 0, docSeen: unknown = null, commentsSeen: unknown = null, commentTimer = 0;
  const say = (e: Record<string, unknown>) => { if (inApp && bridge.state === "ready" && songFolderShown(project)) bridge.songEvent(project, e); };
  setInterval(() => {
    if (!inApp || bridge.state !== "ready" || !sync || !songFolderShown(project)) return;
    // Your edits: one event a burst, with Undo's name for it.
    if (docSeen !== sync.doc) {
      docSeen = sync.doc;
      (sync.doc as unknown as { subscribeLocalUpdates?: (f: () => void) => unknown }).subscribeLocalUpdates?.(() => {
        clearTimeout(editTimer);
        editTimer = window.setTimeout(() => say({ t: "edit", what: undo.next() ?? "edit" }), 400);
      });
    }
    // Your comments and replies: an event, the agent reads them with `togeda comments`.
    const cdoc = collab?.commentsDoc() ?? null;
    if (cdoc && cdoc !== commentsSeen) {
      commentsSeen = cdoc;
      (cdoc as unknown as { subscribeLocalUpdates?: (f: () => void) => unknown }).subscribeLocalUpdates?.(() => {
        clearTimeout(commentTimer);
        commentTimer = window.setTimeout(() => say({ t: "comment" }), 400);
      });
    }
    const playing = engine.playing(), at = barText(playing ? playheadTick() : st.stopTick).split(".")[0];
    if (playing !== lastPlay) { say({ t: playing ? "play" : "stop", bar: at }); lastPlay = playing; lastBar = at; }
    else if (playing && at !== lastBar) { say({ t: "position", bar: at }); lastBar = at; }
    const sel = JSON.stringify([st.selection, st.range, st.noteSel.ids.length, selectedTracks()]);
    if (sel !== lastSel) { lastSel = sel; const n = selectionNow(); say({ t: "select", tracks: n.tracks, range: n.range, clips: n.clips.length, notes: n.notes?.count ?? 0 }); }
  }, 250);
}

// ---------- Another project in this page ----------
// Opening a project from the browser panel's Projects swaps the project
// under the page instead of loading a new one, so the panel stays as it is
// (Leo 2026-10-28, "could it not be reloaded with page on project change?").
// The engine, Togeda Bridge, MIDI, the canvas and the panel carry on; the
// project's sync, media, comments, picture and this browser's view of it
// are made again. Back and Forward step between projects the same way.

// Share on a song that's only here (Leo 2026-11-09, cloud upload picks 3, 4):
// a clean copy goes online and opens; this song stays here, "(before sharing)".
const copyOnline: CopyOnline = {
  plan: () => sharePlan(project, sync.doc, async (h) => (await pipe.meta(h).catch(() => null))?.size ?? null),
  share: async (keep) => {
    // Someone on the waitlist can't put songs online: no copy is made for nothing.
    const me = await api("/v1/me", { schema: meReply }).catch((e: unknown) => (e instanceof ApiError ? null : undefined));
    if (me === null || me?.allowed === false) throw new Error("waitlist");
    const myId = me?.id ?? knownUserId();
    if (!myId) throw new Error("not signed in");
    const r = await shareCleanCopy({
      project, song: sync.doc, comments: collab?.commentsDoc() ?? null, keep, me: myId,
      nameOf: (id) => { const n = collab?.nameOf(id); return n && n !== "Someone" && n !== "You" ? n : null; },
      size: async (h) => (await pipe.meta(h).catch(() => null))?.size ?? null,
      renameFolder: renameSongFolder,
    });
    await switchProject(r.id);
    return r.online;
  },
};

// Stop Sharing (cloud upload pick 7): the owner takes a shared project back
// to this Mac (./stopSharing.ts), which then opens; the Togeda window only.
const stopShare: StopSharer | undefined = inApp && isMac && !REVIEW && !version ? {
  run: async (o) => {
    const id = await stopSharing({
      project, name: collab?.info?.name ?? "Untitled", song: sync.doc, comments: collab?.commentsDoc() ?? null,
      keep: (h, n) => pipe.keepOriginal(h, n),
      size: async (h) => (await pipe.meta(h).catch(() => null))?.size ?? null,
      voice: (h) => pipe.fetchBlob(h, () => {}),
      setting: (h) => loadFxState(project, h),
      moveFolder: moveSongFolder,
      ...o,
    });
    if (!id) return false;
    void switchProject(id);
    return true;
  },
} : undefined;

/** Counts switches: a wait for plug-ins ends when another switch starts. */
let switchSerial = 0;
// ---------- Alternatives (./alternatives.ts; Leo 2026-11-30, recs 1 and 4) ----------
// A variant of a project on this computer lives inside it, as Logic's Project Alternatives: the toolbar's name and
// File › Alternatives list them, and switching between them keeps the spot (switchProject).
/** Alternatives are on this computer only for now (online later, rec 8). */
function altsHere(): boolean { return !REVIEW && !LISTEN && !version && isLocalProject(project); }
function altItems(): MenuEntry[] {
  if (!altsHere()) return [];
  const main = altFamily(project), alt = !!mainOf(project), ed = canEdit();
  const list = alternativesOf(main);
  return [
    { id: "alt-head", label: "Alternatives", header: true, run: () => {} },
    { id: "alt-main", label: "Main", checked: project === main, run: () => void switchProject(main), data: { alt: "Main" } },
    ...list.map((p): MenuEntry => ({ id: `alt-${p.id}`, label: p.name, hint: whenAt(p.at), checked: p.id === project, run: () => void switchProject(p.id), data: { alt: p.name } })),
    "-",
    { id: "alt-new", label: "New Alternative…", run: () => void newAlternative(), disabled: !ed, edit: true },
    ...(alt ? [
      { id: "alt-use", label: "Use as Main", run: () => void useAsMain(), disabled: !ed, edit: true },
      { id: "alt-bring", label: "Bring Tracks to Main…", run: () => void bringToMain(), disabled: !ed, edit: true },
      "-",
      { id: "alt-rename", label: "Rename Alternative…", run: () => void renameAlternative() },
      { id: "alt-delete", label: "Delete Alternative…", run: () => void deleteAlternative(), danger: true },
    ] as MenuEntry[] : []),
  ];
}
/** New Alternative…: the project as it is now, as an alternative that opens; the one you were in stays as it was. */
async function newAlternative() {
  if (!canEdit() || !altsHere()) return;
  const main = altFamily(project);
  const name = (await askText({ title: "New Alternative", label: "Name", value: freeAltName(main, "Alternative"), ok: "Make", max: 100 }))?.trim();
  if (!name || !altsHere()) return;
  try {
    await sync.flush();
    const id = await makeAlternative(main, doc, name);
    await switchProject(id);
    if (project === id) toast(`Made the alternative “${projectName()}”. Edits here leave “${mainName(main)}” as it was.`);
  } catch (e) {
    console.warn("new alternative", e);
    toast("Couldn't make the alternative. Try again.");
  }
}
/**
 * Use as Main: the Main becomes this alternative's project (as new edits, so its history and links stay), and what the
 * Main was is kept as the alternative "Main before <name>". This alternative goes to Trash: Restore brings it back.
 */
async function useAsMain() {
  const alt = project, main = mainOf(alt), a = localProjects().find((p) => p.id === alt);
  if (!main || !a || !canEdit()) return;
  if (!(await askConfirm({ title: `Use “${a.name}” as Main?`, ok: "Use as Main",
    message: `“${mainName(main)}” becomes this alternative. What it was now stays as the alternative “Main before ${a.name}”.` }))) return;
  try {
    await sync.flush();
    doc.commit();
    const target = new LoroDoc();
    target.import(doc.export({ mode: "snapshot" }));
    await switchProject(main);
    if (project !== main) return;
    const kept = await makeAlternative(main, doc, `Main before ${a.name}`);
    const by = collab?.nameOf(collab.myId()) ?? sync.user;
    undo.step(`Use “${a.name}” as Main`, () => {
      applyState(doc, target, by);
      doc.setNextCommitMessage(`use alternative ${a.name}`);
      doc.commit();
    });
    trashLocalProject(alt, true);
    window.dispatchEvent(new Event("togeda:projects"));
    dirtyModel = dirtyEngine = true;
    invalidate();
    ui.bump();
    toast(`“${a.name}” is the Main now. What it was is the alternative “${localProjects().find((p) => p.id === kept)?.name ?? "Main before"}”.`);
  } catch (e) {
    console.warn("use as main", e);
    toast("Couldn't use the alternative as Main. Nothing changed in the Main.");
  }
}
/** Bring Tracks to Main…: the Main opens with this alternative's tracks to pick (Import Tracks' picker). */
async function bringToMain() {
  const alt = project, main = mainOf(alt), name = projectName();
  if (!main || !canEdit()) return;
  await sync.flush();
  await switchProject(main);
  if (project === main) await importFrom(alt, name);
}
async function renameAlternative() {
  if (!mainOf(project)) return;
  const name = (await askText({ title: "Rename Alternative", label: "Name", value: projectName(), ok: "Rename", max: 100 }))?.trim();
  if (name && name !== projectName()) await ctx.act.renameProject(freeAltName(altFamily(project), name));
}
/** Delete Alternative…: to Projects' Trash, the Main opens. Empty Trash deletes it and its folder. */
async function deleteAlternative() {
  const alt = project, main = mainOf(alt);
  if (!main) return;
  if (!(await askConfirm({ title: `Delete the alternative “${projectName()}”?`, ok: "Move to Trash", danger: true,
    message: "It goes to Trash in Projects. Restore brings it back." }))) return;
  await switchProject(main);
  if (project !== main) return;
  trashLocalProject(alt, true);
  window.dispatchEvent(new Event("togeda:projects"));
}

/**
 * Opens a project: in the Togeda window's tabs (Leo 2026-11-30), its own tab, or a new one right of this one; a
 * browser, or an app without tabs, opens it in this page.
 */
function openProjectTab(id: string) {
  if (id === project) return;
  if (!inTabs) { void switchProject(id); return; }
  tabs.open(projectUrl(id), id);
}

async function switchProject(id: string, push = true) {
  if (id === project || switching) return;
  // Already in another tab: that tab comes to the front instead of a second copy here.
  const other = inTabs ? tabs.list().find((t) => t.project === id && t.id !== tabs.me()) : undefined;
  if (other) { tabs.select(other.id); return; }
  // The loader covers the window at once, from the click (ui/ProjectLoader.tsx), until the new project has drawn.
  st.loading = true;
  ui.bump();
  const load = () => {
    if (push) location.assign(projectUrl(id)); else location.reload();
    // Staying (the page asked about unsent edits and the person said no): this project again after a while.
    setTimeout(() => { if (!switching) { st.loading = false; ui.bump(); } }, 4000);
  };
  // A take, an export, an import or a Commit still writing into this project: the page loads instead (it asks first).
  if (REVIEW || LISTEN || version || rec.on || rec.saving || exporting || importing || sendingReviews || committing.size) { load(); return; }
  switching = true;
  // A switch that never finishes (Leo 2026-11-28, "it hangs": a step waited for ever, the page idle under the loader)
  // loads the project's page instead, as a reload opens it from scratch.
  const stuck = setTimeout(() => { console.warn("switch project: stuck, loading the page"); location.assign(projectUrl(id)); }, 12_000);
  // Between a project's alternatives (rec 4, Leo 2026-11-30) the same spot plays in the other: the playhead, the view
  // and the loop come along, and it plays on if it played.
  const spot = altFamily(id) === altFamily(project)
    ? { tick: engine.playing() ? heardTick() : st.stopTick, scrollTick: st.scrollTick, pxPerTick: st.pxPerTick, scrollY: st.scrollY, loop: { ...st.loop }, playing: engine.playing() }
    : null;
  try {
    saveView();
    if (engine.playing()) stop();
    // Native plays one song's folder: off for the switch, on again for the new song.
    const wasNative = engine.nativeOn;
    if (wasNative) { engine.setNative(null); bridge.nativeOff(); }
    if (wasNative) setTimeout(() => void startNative(), 1500);
    preview.stop();
    st.menu = null; st.inlineEdit = null;
    // Edits out before it goes: anything still unsent after 3 s, and the page loads (and asks) as before. A project
    // only on this computer has no server to answer: once flush has it on disk it's saved (before, every switch
    // from one waited 3 s on the old project and then reloaded the page).
    await sync.flush();
    const local = isLocalProject(project);
    const until = performance.now() + 3000;
    while (!local && sync.unacked() > 0 && performance.now() < until) await new Promise((r) => setTimeout(r, 100));
    if (!local && sync.unacked() > 0) { switching = false; load(); return; }
    st.loading = true;
    ui.bump();
    const next = await openProject<Presence>({ project: id, relayUrl, devUser, local: localSync(id) }, initialOf());
    // The project that goes.
    collab?.close();
    collab = null;
    pic.close();
    media.close();
    await sync.close();
    // The one that comes, all at once so nothing reads half of each.
    project = id;
    if (push) history.pushState(null, "", projectUrl(id));
    VIEW_KEY = `daw.view.${project}`;
    HEIGHTS_KEY = `daw.heights.${project}`;
    ARMED_KEY = `daw.armed.${project}`;
    HIDDEN_KEY = `daw.hidden.${project}`;
    TEMPO_NOTE_KEY = `daw.tempoNote.${project}`;
    sync = next;
    ({ doc, me } = sync);
    model = new Model(doc, sync.user);
    undo = newUndo();
    sessionData = new Session(model, sync.user);
    launcher = new Launcher();
    pipe = newPipe();
    offeredFiles = new Set();
    media = newMedia();
    autoRec = newAutoRec();
    autoEdit = newAutoEdit();
    tempoEdit = newTempoEdit();
    planEdit = newPlanEdit();
    pic = newPic();
    picEdit = newPicEdit();
    Object.assign(ctx, { model, sync, undo, media, picture: { track: pic, edit: picEdit }, tempo: tempoEdit, plan: planEdit, session: newSession() });
    Object.assign(st, freshState(), { loading: true });
    clockChosen = false;
    restoreView();
    if (spot) Object.assign(st, { stopTick: spot.tick, scrollTick: spot.scrollTick, pxPerTick: spot.pxPerTick, scrollY: spot.scrollY, loop: spot.loop });
    drag = null; fadeDraft = null; hoverClip = null; fileGhost = null; mark = null;
    importReport = null; picSeen = null; pendingPreview = null; fadesOpen = false; stripOpen = false; stripLevels.clear(); stripMemo = null; quantOpen = false; quantView = null; zoomBack = null; zoomHist = [];
    neededAudio = new Set(); arrived = false; demoQueued = false; lastBridge = ""; lastPresenceKey = "";
    meterHold.clear(); meterShown.clear(); outFiles.clear();
    switched = true;
    canvas.forget();
    wireProject();
    midi.rebind(); // the new project's mappings and document
    root.render(<App ctx={ctx} project={project} />);
    sync.connect();
    collab = await mountCollab(collabHooks());
    if (st.loop.e > st.loop.s) applyLoop();
    dirtyModel = dirtyEngine = true;
    invalidate();
    ui.bump();
    // The loader goes once the new project has drawn (two frames: the layout, then the canvas), so it shows whole.
    // In the Mac app the new project's plug-ins load first (./openWait.ts); the switch itself is done, so the
    // stuck timer stops here.
    clearTimeout(stuck);
    const mine = ++switchSerial;
    await untilPluginsLoaded(() => mine !== switchSerial || project !== id);
    await new Promise<void>((r) => { requestAnimationFrame(() => requestAnimationFrame(() => r())); if (document.hidden) setTimeout(r, 250); }); // no frames in a hidden tab
    st.loading = false;
    ui.bump();
    if (spot?.playing) queueMicrotask(() => { if (project === id && !engine.playing()) play(); }); // once the switch is over
    window.dispatchEvent(new Event("togeda:projects")); // the list's "Open now" and edit times
    queueMicrotask(() => window.dispatchEvent(new Event("togeda:opened"))); // after `switching` is off (finally)
  } catch (e) {
    console.warn("switch project", e);
    load();
  } finally {
    clearTimeout(stuck);
    switching = false;
    invalidate(); // the scene again with edits allowed (it was built while switching, as if read only)
  }
}
// The open project renamed in Projects: its name in the toolbar, the title, the folder and the plug-in host, in place.
addEventListener("togeda:renamed", () => { collab?.reloadInfo(); dirtyModel = true; invalidate(); ui.bump(); });
addEventListener("popstate", () => { const id = projectFromUrl(); if (id && id !== project) void switchProject(id, false); });

let reviewLag: number | null = null; // tests: how late the decoder had the mix, in frames
/** A reviewer's page plays the mix through the engine: download it once, decode it and line it up (../review/mix.ts). */
async function loadReviewMix() {
  const r = REVIEW!.data;
  try {
    const blob = await pipe.fetchBlob(r.mix, () => {}, "audio/mp4");
    if (!blob) throw new Error("no mix");
    const info = r.info ?? {};
    const sync = info.sync as { at: number; data: string } | undefined;
    const d = await decodeMix(blob, reviewFrames, sync && typeof sync.at === "number" && typeof sync.data === "string" ? sync : null);
    media.putHeld(r.mix, d.channels);
    reviewLag = d.lag;
    invalidate();
  } catch (e) {
    console.warn("review mix", e);
    toast("Couldn't load the mix. Check your connection and reload the page.");
  }
}
