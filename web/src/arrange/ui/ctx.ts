// What the arrangement panels read and call. main.ts owns the state, the
// engine and the canvas; it builds one Ctx and bumps `ui` when the panels
// should re-render.

import type { OpenProgress } from "../openWait";
import type { Anchor } from "../collab";
import type { PickState, SaveState } from "../trackCopy";
import type { FadesApi } from "../fadePresets";
import type { StripSettings } from "../strip";
import type { QuantizeSettings } from "../quantize";
import { createContext, useContext } from "react";
import type { SyncClient } from "../../sync/client";
import type { Undo } from "../undo";
import type { PanelSignal, Signal } from "../../ui/store";
import type { BridgeClient } from "../bridge/client";
import type { NativeOutInfo } from "../bridge/messages";
import type { createPluginPanel } from "../bridge/panel";
import type { Row } from "../canvas";
import type { Media } from "../media";
import type { AutoTarget, Clip, Model, Span, Track, Warp, WarpMode } from "../model";
import type { AutoMode } from "../automation";
import type { Collab } from "../collab";
import type { ExportContext } from "../export";
import type { ImportReport } from "../dawproject/apply";
import type { Command } from "../keys";
import type { KeySet } from "../keySet";
import type { Engine } from "../engine";
import type { DropoutLog } from "../dropouts";
import type { LatencyMode } from "../latency";
import type { LibraryFile, Preview } from "../browser";
import type { Session } from "../session";
import type { PictureTrack } from "../video";
import type { PictureEdit } from "../pictureEdit";
import type { TempoEdit } from "../tempoEdit";
import type { PlanEdit } from "../planEdit";
import type { MidiControl } from "../midi/control";
import type { CopyOnline, ReviewSender, StopSharer } from "../../ShareDialog";

export type Calibration =
  | { state: "idle" | "running" | "no-signal" | "unreliable" }
  | { state: "done"; ms: number }
  | { state: "error"; text: string };

export type Presence = {
  user: string; colorIdx: number; area: "arr" | "session";
  cursor: [number, string] | null;          // tick, row key
  sel: string[];
  drag: { target: string; value: Span } | null;
  play: number | null;                       // my playhead tick while playing (PUX-44)
  slot?: [string, string] | null;            // Session View: track id, scene id under my pointer
  launch?: Record<string, string>;           // Session clips I play or am about to, by track (launches are mine, PUX-3)
  view?: [number, number] | null;            // the ticks I see in the arrangement, for others' overviews (overview.ts)
};

/** Local state (PUX 1.1: never shared). */
export type LocalState = {
  selection: string[];                       // clip ids, or comp piece keys
  /** A range of time on some tracks (Pro Tools' Selector): ticks [s, e), track ids top to bottom. */
  range: { s: number; e: number; tracks: string[] } | null;
  /** A range selected on one take lane, for Copy Selection to Main (Pro Tools' playlists). */
  laneSel: { track: string; lane: string; s: number; e: number } | null;
  selectedTrack: string | null;
  /** Several selected tracks (Cmd- or Shift-click on headers), with selectedTrack among them; empty for one. */
  trackSel: string[];
  /** Group tracks folded closed on this screen (their members hidden). */
  closedGroups: Set<string>;
  armed: string | null;                      // track that records (one at a time in the MVP)
  solo: Set<string>;
  audition: { track: string; lane: string } | null;
  takeFocus: { track: string; section: string } | null;
  /** Tracks whose take lanes are open (they start hidden). */
  takesShown: Set<string>;
  heights: Map<string, number>;
  detailHidden: boolean;                     // Detail View folded away (Alt+D, N9)              // this browser's track heights (C5)
  loop: { on: boolean; s: number; e: number };
  /** The piano roll (Live ideas, Leo 2026-11-28): fold to the notes' rows or the scale's, Draw mode (B), the lane under the grid, the selected notes. */
  rollFold: "off" | "notes" | "scale";
  rollDraw: boolean;
  /** The clip selection when a track's header was last clicked: while it's still the selection, the Clip View follows that track. */
  trackClick: string[] | null;
  /** A drum track's clip in the Clip View: the step sequencer (pick 4) or the piano roll. */
  /** The lanes under the roll, top first (at most two, Leo 2026-11-29 pick 74): velocity, chance, or a controller lane `cc:<id>` (ccLanes.ts); none hides them. */
  rollLanes: RollLane[];
  /** Each lane's height in px (pick 74), the roll's row height (pick 71) and Expand (pick 72): per person, kept in localStorage. */
  rollLaneH: number;
  rollRow: number;
  rollExpanded: boolean;
  noteSel: { clip: string; ids: string[] };
  /** Multi-clip editing (Leo 2026-11-28, pick 14, Live's): the selected MIDI clip the piano roll edits; the others show. */
  rollFocus: string | null;
  /** Before on an agent's edit (ui/Collab.tsx): the MIDI clips it changed play and show their notes from before it. Its key: the edit's id. */
  notesOver: { key: string; map: Map<string, import("../model").Note[]> } | null;
  /**
   * Before on an agent's edit as take A (Leo 2026-11-28, live agent edits 3): the engine plays this, the project
   * now without the edit (levels, plug-ins, tempo too, not only notes), in place and never saved; B (After) is the
   * project. `at`: the doc's frontiers it was made from, so later edits come into it too.
   */
  tryEdit: { edit: import("../agentEdits").AgentEdit[]; key: string; model: Model; at: string } | null;
  /**
   * A clip's or kit pad's offered sound playing for this person only (../offers.ts, ui/Offers.tsx): the engine and
   * plug-ins play `model`, the project with option `id` in, made again when the project changes (`at`).
   */
  tryOffer: { place: import("../offers").OfferPlace; id: string; model: Model | null; at: string } | null;
  /** Tracks and plug-ins an agent added and is still building: muted and bypassed for this person (../agentHold.ts). */
  held: import("../agentHold").Held;
  stopTick: number;
  snap: string;
  /** What the arrows move by (Pro Tools' Nudge): "grid", a note ("16"), milliseconds ("10ms") or "frame". */
  nudge: string;
  pxPerTick: number;
  scrollTick: number;
  scrollY: number;
  sidebar: boolean;
  fx: boolean;                               // Detail View shows the selected track (Track View), else the clip
  process: boolean;                          // Alt+R asked the Clip View to open its Process plug-in picker
  fxSel: string[];                           // devices selected in Track View: slot keys, or "rack:<id>"
  insertEdit: { track: string; unit: string } | null; // an insert's Swap… from its menu
  macroMap: { rack: string; n: number } | null; // a rack in Map mode, and the macro a click maps to
  clock: "bars" | "time";
  liveVol: Map<string, number>;              // fader drags: heard live, saved on release (ENG-113)
  livePan: Map<string, number>;
  dropRow: number | null;
  trackDrop: number | null;                  // moving a track: the y of the line where it will go (headers and lanes)
  loading: boolean;                          // canvas and engine still starting
  opening: OpenProgress | null;              // in the Mac app: the project's plug-ins loading under the loader (../openWait.ts)
  menu: MenuState | null;                    // right-click menu
  shortcuts: boolean;                        // shortcut sheet (Cmd+/)
  renaming: string | null;                   // track whose name field is open
  view: "arrange" | "session";              // Cmd+= (Session View, PUX-220)
  sessionSel: string[];                      // selected Session clips
  slot: { track: string; scene: string } | null; // the Session View's focused slot; track "main" is the scene's own cell
  sessionMixerH: number;                     // the Session View's mixer height, this browser's
  sessionRename: string | null;              // "scene:<id>" or "clip:<id>" whose name field is open
  /** The clip launcher beside the timeline (ui/Launcher.tsx), this person's: null shows it while there are scenes. */
  launcher: boolean | null;
  mono: boolean;                             // Main folded to mono, for me only (a mono check)
  bypass: boolean;                           // every plug-in bypassed, for me only (a before/after check)
  autoShow: boolean;                         // automation shown on the tracks (A, as in Live), more lanes under them
  /** The tempo track shown (./tempoEdit.ts); null: shown when the song has tempo or signature changes. */
  tempoShow: boolean | null;
  /** The selected tempo change's id. */
  tempoSel: string | null;
  /** The Plan row shown (../planEdit.ts); null: shown when the project has a plan. */
  planShow: boolean | null;
  /** Bars selected on the Plan row (1-based, inclusive). */
  planSel: { from: number; to: number } | null;
  /** Asks sent to Claude from the Plan row, while it works on them (planEdit.ts PlanAsk). */
  planAsks: { thread: string; from: number; to: number; at: number }[];
  autoShown: Map<string, AutoTarget[]>;      // lanes shown per track ("master" for Main); default Volume
  autoMode: Map<string, AutoMode>;           // my Touch or Latch per track (Pro Tools' modes); Read when unset
  autoSel: { node: string; target: AutoTarget; s: number; e: number; ids: string[] } | null; // time selection and points in one lane
  /** Pro Tools' Automation Follows Edit, mine only (main.tsx placeFollowing). */
  autoFollows: boolean;
  /** Project Settings is open (ui/ProjectSettings.tsx). */
  settings: boolean;
  /** Find Track is open (Pro Tools' Scroll to Track, Cmd+Option+F). */
  findTrack: boolean;
  /** Tracks I've hidden (Pro Tools' Tracks list): this browser's, per project; others still see them. */
  hidden: Set<string>;
  inlineEdit: { key: string; x: number; y: number; w: number; h: number; value: string; commit: (v: string) => void } | null; // a name typed on the timeline
};

/** What a panel owns that the Mac's menu bar also runs (File › New Album…): set while the panel is mounted. */
export const lifted: {
  newAlbum?: () => Promise<void>;
  /** The person's albums (Share's Review tab offers the ones this project is on). */
  albums?: () => { id: string; name: string; songs: { id: string }[] }[];
  /** Opens an album's Send Album for Review window. */
  openAlbum?: (id: string) => void;
} = {};

/** A right-click menu entry; "-" is a separator. */
export type MenuEntry = "-"
  | { id: string; label: string; keys?: string; run: () => void; disabled?: boolean; danger?: boolean; checked?: boolean; swatch?: string;
      /** Runs inside the click, not after focus returns: file and folder pickers need the click (Safari). */
      gesture?: boolean;
      /** Quieter text after the label (who and when). */
      hint?: string;
      /** A heading over the items after it, not an item (the menu bar shows it greyed out). */
      header?: boolean;
      /** data-* attributes on the item, for tests (`{ "card-preset": name }`). */
      data?: Record<string, string>;
      /** It changes the song: left out for someone who can only view or comment, greyed out while editing is paused. */
      edit?: boolean }
  | { id: string; label: string; items: MenuEntry[] };
/** A menu as drawn: no separator first, last or next to another (../menuRules.ts). */
export { tidy } from "../menuRules";
export type MenuState = { x: number; y: number; items: MenuEntry[]; keyboard?: boolean; /** What the menu is for, for screen readers ("Track Bass"). */ label?: string }; // keyboard: opened with Shift+F10 or the Menu key

export type Ctx = {
  ui: PanelSignal;
  /** Bumped when the tempo or signature at the playhead changes (the toolbar's fields). */
  here: Signal;
  /** Bumped while a time selection is dragged out (the info bar's Start, End and Length), without `ui`. */
  selTime: Signal;
  /** Bumped when track heights change (the headers, the comment pins), after the timeline's rows have. */
  layout: Signal;
  /** Bumped when scrolling moves rowWin: the part of the rows (row space, px) whose headers are in the page, a screen past each edge. */
  rowWindow: Signal;
  rowWin(): readonly [number, number];
  /** This page's transport is playing. */
  playing(): boolean;
  model: Model;
  sync: SyncClient<Presence>;
  /** Undo and Redo, and named steps (../undo.ts). */
  undo: Undo;
  /** A click in the Undo History list: back or forward to just after a step, or to the start (null). */
  undoTo(id: number | null): void;
  media: Media;
  bridge: BridgeClient;
  /** MIDI controllers: MIDI Map mode and the mappings (../midi/control.ts). */
  midi: MidiControl;
  fxPanel: ReturnType<typeof createPluginPanel>;
  st: LocalState;
  rec: { on: boolean; saving: boolean; track: string; from: string | null };
  collab: () => Collab | null;
  rows: () => Row[];
  /** The selected tracks in track order (one, or several with Cmd- or Shift-click). */
  selectedTracks: () => string[];
  /** Whether a track is inside a closed group, or hidden, so its row and column don't show. */
  inClosedGroup: (t: Track) => boolean;
  canEdit: () => boolean;
  myColor: () => string;
  others: () => [string, Presence][];
  /** Whose playback you follow, if anyone's. */
  following: () => { key: string; user: string } | null;
  trackColor: (t: { color: number }) => string;
  personColor: (name: string) => string;
  fmtPos: (tick: number) => string;
  /** A typed position (bars "17.2.3" or a time "1:23.45") in ticks; null when it can't be read. */
  parsePos: (text: string) => number | null;
  /** The playhead, in ticks (moves while playing). */
  playhead: () => number;
  /** A tick on the arrangement's snap grid (free: no snapping). */
  snap: (tick: number, free?: boolean) => number;
  audioState: (blob: string | null) => string;
  /** A warped clip whose render at the current tempo is still on the way (./warp.ts). */
  warpPending: (c: Clip) => boolean;
  /** Its render at the project tempo failed (shown in the Clip View). */
  warpFailed: (c: Clip) => boolean;
  /** A file's transients (source frames) once found; asks for them the first time (./warp.ts). */
  onsets: (blob: string) => Uint32Array | null;
  fxTrouble: (t: Track) => boolean;
  projectName: () => string;
  /** Alternatives of the open project (../alternatives.ts): the Main's name when this is one, and the name menu's items (none online). */
  alternatives: () => { main: string | null; items: MenuEntry[] };
  projectId: () => string;
  toast: (text: string) => void;
  toasts: { listen(f: (text: string) => void): () => void };
  exporting: () => ExportContext | null;
  audio: () => ReturnType<Engine["audioStatus"]> & { started: boolean; recording: boolean };
  /** In a browser: the Mac menu bar's menus, for the toolbar's More menu (main.tsx browserMenus). */
  menuTree: () => MenuEntry[];
  /** Dropouts heard while playing, with where and why (../dropouts.ts). */
  drops: DropoutLog;
  /** A lane's node: the track id, or Main's for "master". */
  autoNode: (track: string) => string | null;
  /** The lanes a track shows (automation's first, then those under it). */
  autoShownOf: (track: string) => string[];
  /** Main's loudness while playing; reset starts integrated and true peak again. */
  loudness: (reset?: boolean) => ReturnType<Engine["loudness"]>;
  /** Tracks from another song (../trackCopy.ts): Bring Back Tracks, Import Tracks, Save as New Project. */
  copy: {
    pick(): PickState | null;
    toggle(id: string): void;
    all(on: boolean): void;
    place(p: "time" | "insert"): void;
    /** Import Tracks from the key: a project from the list. */
    choose(project: string, name: string): void;
    /** Import Tracks… from a project's menu in the browser panel. */
    importFrom(project: string, name: string): void;
    /** Bring Back Tracks… from a version card in History. */
    bringBack(version: string): void;
    go(): void;
    close(): void;
    save(): SaveState | null;
    setSave(patch: Partial<Pick<SaveState, "name" | "onlyRange" | "comments">>): void;
    create(): void;
    closeSave(): void;
  };
  /** The last DAWproject import's report while its sheet is open. */
  importReport: () => ImportReport | null;
  commands: Command[];
  /** The key set the commands follow: Pro Tools (default) or Live. */
  keySet: () => KeySet;
  /** The picture track: this browser's file and window (../video.ts) and the timeline side (../pictureEdit.ts). */
  picture: { track: PictureTrack; edit: PictureEdit };
  /** The tempo track (../tempoEdit.ts). */
  tempo: TempoEdit;
  plan: PlanEdit;
  /** The Fades dialog (Cmd+F): ../fadePresets.ts. Changes bump `ui`. */
  fades: FadesApi;
  /** Strip Silence's panel (Pro Tools): what it would do to the selection now, its settings, Strip and Separate. */
  strip: {
    info(): { clips: number; tracks: number; kept: number; cut: number; range: boolean; waiting: string } | null;
    settings(): StripSettings;
    set(v: StripSettings): void;
    close(): void;
    apply(separate: boolean): void;
  };
  /** Quantize Audio (ui/QuantizeSheet.tsx, ../quantize.ts). */
  quantize: QuantizeApi;
  /** Find Loop (ui/LoopSheet.tsx, ../loops.ts). */
  loops: LoopApi;
  /** Session View (clip launcher): data and what its grid does. */
  session: {
    data: Session;
    /** Selects Session clips and puts the focus on a slot. */
    select(ids: string[], slot: { track: string; scene: string } | null): void;
    /** A drop on a slot: browser items or files become Session clips there. */
    drop(dt: DataTransfer, track: string, scene: string | null): boolean;
    /** Moves (or with copy, duplicates) a Session clip to a slot; scene null: a new scene at the end. */
    place(id: string, track: string, scene: string | null, copy: boolean): void;
    addScene(at?: number): void;
    /** Opens a name field: "scene:<id>" or "clip:<id>". */
    startRename(key: string): void;
    /** Closes it, saving `name` (null: Esc). */
    endRename(name: string | null): void;
    resetPeak(id: string): void;
    deleteSelected(): void;
    fromSections(): void;
    /** A Session clip or a scene dropped on the timeline (SESSION_DRAG): arrangement clips at `tick`; false when the drop carried neither. */
    dropOnTimeline(dt: DataTransfer, track: string | null, tick: number): boolean;
    /** A scene's clips onto the timeline at `tick`, each on its track. */
    sceneToArrangement(scene: string, tick: number): void;
    setLaunchQ(v: string): void;
    slotMenu(track: string, scene: string, x: number, y: number): void;
    sceneMenu(scene: string | null, x: number, y: number): void;
    /** Where my pointer is in the grid, for collaborators' cursors. */
    hover(slot: [string, string] | null): void;
    setMixerHeight(h: number, commit: boolean): void;
    /** Launching (../launcher.ts): a slot's clip (an empty slot stops its track), a scene's row, stops. */
    launch(track: string, scene: string): void;
    launchScene(scene: string): void;
    stopTrack(track: string): void;
    stopAll(): void;
    backToArrangement(): void;
    /** True while a launched clip keeps a track off the arrangement. */
    overriding(): boolean;
    overridden(track: string): boolean;
    /** Loop, loop length and launch quantise of a Session clip (Clip View). */
    setClip(id: string, f: { loop?: boolean; len?: number; lq?: string }): void;
  };
  /** The browser panel (ui/Browser.tsx, ../browser.ts). Item types and data are DRAG types and their payloads. */
  browse: {
    preview: Preview;
    previewOn(): boolean;
    setPreviewOn(on: boolean): void;
    /** Plays an item, or stops it if it is the one playing. */
    play(key: string, type: string, data: string, title?: string): void;
    /** Adds an item to the project: on `track` at `tick`, else the selected track (or a new one) at the playhead. */
    add(type: string, data: string, track?: string | null, tick?: number | null): void;
    /** A drop from the panel or the desktop; false if it carried nothing for us. */
    drop(dt: DataTransfer, track: string | null, tick: number | null): boolean;
    selectClips(ids: string[]): void;
    /** Files dropped on the panel: into Project Audio, not onto the timeline. */
    importOnly(files: File[], folder?: string | null): void;
    library(): { files: LibraryFile[] | null; error: string; loading: boolean };
    loadLibrary(): void;
    /** Save to Computer: the file as it came in. */
    save(hash: string): void;
    /** Drag to the desktop (Chrome, Edge): readies the file, then out() gives the DownloadURL value. */
    prepareOut(hash: string): void;
    out(hash: string): string | null;
  };
  act: {
    play(): void; stop(): void; record(): void;
    /** Clip FX Preview starting: stops the song only if it plays (never the second Stop that goes to the start). */
    stopForPreview(): void; toggleLoop(): void; setLoop(s: number, e: number): void; toggleClock(): void;
    setSnap(v: string): void; setNudge(v: string): void; setTempo(bpm: number): void; setSig(n: number, d: number): void;
    warp(clip: string, on: boolean): void;
    /** Finds the clip's beats in its file and warps it to them, a marker on every bar (Live's Auto-Warp). */
    autoWarp(clip: string): void;
    warpMode(clip: string, mode: WarpMode): void; segBpm(clip: string, bpm: number): void;
    warpSet(clip: string, patch: Partial<Pick<Warp, "transpose" | "formants">>): void;
    toggleSidebar(): void; toggleFx(): void; exportDialog(): void;
    /** Project Settings: the song's start timecode (time stamps). */
    projectSettings(open: boolean): void;
    /** Can review in the Share window: a new version for these people, or more people on one sent (../../ShareDialog.tsx). */
    sendReview: ReviewSender["send"];
    /** A sent review's cover picture, for the Review tab. */
    reviewCover: ReviewSender["loadCover"];
    /** Draws the project link's preview card and keeps it with the link, when the song changed since the last one. */
    shareCard: () => void;
    /** Share on a song that's only here: its clean copy (../shareCopy.ts). */
    copyOnline: CopyOnline;
    /** Stop Sharing: the Togeda window on a Mac only. */
    stopSharing?: StopSharer;
    /** Download Originals: a shared project's originals over 2 GB that waited for a yes come down. */
    downloadOriginals(): void;
        /** Arrangement or Session View (Cmd+=). */
    setView(view: "arrange" | "session"): void;
    /** Detail View: the selected clip, the selected track (Clip | Track), or Process for the clip (Alt+R). */
    setDetail(view: "clip" | "track" | "process"): void;
    locate(tick: number): void;
    /** A range of time (Pro Tools' Selector), with the clips it touches selected; null clears it. */
    selectRange(range: { s: number; e: number; tracks: string[] } | null): void;
    importFiles(files: File[]): void; addTrack(kind?: "audio" | "midi"): void; loadDemo(): void;
    /** The project's name, for everyone (owners and editors). */
    /** Opens another project in this page, the browser panel staying as it is (main.tsx switchProject). */
    openProject(id: string): void;
    /** The open project went (Move to Trash): `id` opens in its place, or in the Togeda window's tabs this tab closes. */
    replaceProject(id: string): void;
    /** Album A2: opens that project (switching to it here) with Share's Review tab for the album in ../../albumMix.ts. */
    sendAlbumMix(id: string): void;
    renameProject(name: string): Promise<void>;
    /** Mute or solo a track (and the other selected ones); all: every track, as Option-click in Pro Tools. */
    fold(track: string): void; mute(track: string, all?: boolean): void; solo(track: string, all?: boolean): void; arm(track: string): void;
    /** A song section (Ardour's section edits): go there, duplicate it, or delete it with its time. */
    section(key: string, op: "go" | "duplicate" | "delete-time"): void;
    /** Moves a section's time before or after another section, every track with it. */
    /** Moves (or with `copy`, copies) a section before or after another one. */
    moveSection(key: string, target: string, after: boolean, copy?: boolean): void;
    /** Solo Safe on or off (Pro Tools' Cmd-click on S), on the track and the other selected ones. */
    soloSafe(track: string): void;
    /** Hides or shows tracks for me (Pro Tools' Tracks list). */
    hideTracks(ids: string[], hide: boolean): void;
    /** Selects a track and scrolls it into view (Find Track, the Tracks list). */
    showTrack(track: string): void;
    /** Follow a collaborator's playback (their presence key), or null to stop. */
    follow(key: string | null): void;
    /** Put your playhead where they are. */
    goToPlayhead(key: string): void;
    findTrack(open: boolean): void;
    audition(key: string): void; openFx(track: string): void; selectTrack(track: string, how?: "toggle" | "extend"): void; foldGroup(track: string): void;
    rename(track: string, name: string): void;
    volume(id: string, db: number, commit: boolean): void;
    /** A track's send to a return (ENG-24): level heard live while dragging, saved on commit. */
    send(track: string, ret: string, db: number, commit: boolean): void;
    sendPre(track: string, ret: string, pre: boolean): void;
    addReturn(): void;
    /** Audio To (null: the master) and Audio From (null: the microphone). */
    audioTo(track: string, to: string | null): void;
    audioFrom(track: string, from: string | null): void;
    pan(id: string, v: number, commit: boolean): void;
    /** Update Kit: prints a kit's source tracks again into its pads (../kitTracks.ts). */
    updateKit(track: string): void;
    /** Copies the selection on take `lane` (or all of it) to the main track. */
    copyToMain(track: string, lane: string): void;
    clipGain(db: number): void;
    /** Mono check and a before/after with every plug-in bypassed, both heard only by me. */
    toggleMono(): void;
    toggleBypass(): void;
    /** Automation lanes on or off (A). */
    toggleAuto(): void;
    /** A lane row's target: shows `to` in place of `from` on a track ("master" for Main). */
    autoTarget(track: string, from: AutoTarget, to: AutoTarget): void;
    /** Shows another lane on a track, or hides one. */
    autoLaneShown(track: string, target: AutoTarget, on: boolean): void;
    /** Off (shared), Read, or my Touch or Latch, for a track's lanes. */
    autoMode(track: string, mode: "off" | AutoMode): void;
    /** A lane row's right-click menu. */
    autoMenu(track: string, target: AutoTarget, x: number, y: number): void;
    closeExport(): void;
    setLatency(mode: LatencyMode): void;
    /** Input Monitoring in Native: an armed track whose Input is the interface plays it into Main (this Mac's choice). */
    inputMonitoring(): boolean;
    setInputMonitoring(on: boolean): void;
    /** Calibrate Latency: measures the input's round trip through a loop-back cable. */
    calibrate(): void;
    /** The last calibration, and how far a take from the input moves back now (null until the input has opened). */
    calibration(): Calibration & { takeMs: number | null; source: "calibrated" | "estimate" | "default" | null };
    /** The Togeda window (Mac, Windows): play through the web view's engine or the app's own (../native.ts). */
    setPlaybackEngine(which: "browser" | "native"): void;
    /** Which plays now in the Togeda window; null in a browser or a review. Native always, unless it couldn't start. */
    playbackEngine(): "browser" | "native" | null;
    /** Why Native couldn't start in the Togeda window (the Audio menu says it, with Try Native); null otherwise. */
    nativeWhy(): string | null;
    /** Native's Mac output (Buffer Size, its range, rate, latency, name); null in Browser or with an app too old to say. */
    nativeOut(): NativeOutInfo | null;
    /** Buffer Size in Native: frames per cycle at the Mac's output (64 to 2048), remembered on this Mac. */
    setNativeBuffer(frames: number): void;
    /** Windows in Native: Low Latency (Exclusive) asked for (remembered on this computer). */
    nativeExclusive(): boolean;
    setNativeExclusive(on: boolean): void;
    closeImportReport(): void;
    trackMenu(track: string, x: number, y: number): void;
    /** An insert's right-click menu in a track header: `sel` selects the track ("master" for Main), `track` holds the chain. */
    insertMenu(sel: string, track: string, unit: string, x: number, y: number): void;
    /** A plug-in's or rack's menu entries, as its card's ··· in Track View shows them (the insert line's, with the card's own items). */
    fxMenu(track: string, unit: string, o: { configure?: (() => void) | null; swap?: () => void; rename?: () => void; fold?: () => void }): MenuEntry[];
    /** Track View's devices (Live's racks): select one (`add`: Shift or Cmd held), group the selection (Cmd+G), ungroup (Cmd+Shift+G). */
    selectFx(unit: string | null, add?: boolean): void;
    groupFx(only?: string): void;
    ungroupFx(only?: string): void;
    macroMap(v: { rack: string; n: number } | null): void;
    /** MIDI Map mode on or off; no argument switches it. */
    midiMap(on?: boolean): void;
    /** Drops a volume, pan or send drag's live value (Esc): back to what is written. */
    dropLive(key: string): void;
    /** One track's height, or every track's (null); written to this browser on commit. */
    trackHeight(track: string | null, h: number, commit: boolean): void;
    /** Moves a track before another one, or to the end (null). */
    moveTrack(track: string, before: string | null): void;
    closeMenu(): void;
    /** Our right-click menu at x, y; keyboard: opened with Shift+F10 or the Menu key (its first item is lit). */
    openMenu(x: number, y: number, items: MenuEntry[], keyboard?: boolean): void;
    /** Add Comment… (with `comment`) and Ask Agent… on a piece, for a menu (rec 1 of the comment menu page). */
    pieceItems(anchor: Anchor, o?: { comment?: boolean }): MenuEntry[];
    setShortcuts(open: boolean): void;
    /** Switches the keys to Pro Tools' or Live's and saves the choice to the account. */
    setKeySet(set: KeySet): void;
    endEdit(value: string | null): void;
    invalidate(): void;
  };
};

export const AppContext = createContext<Ctx | null>(null);

export function useApp(): Ctx {
  const c = useContext(AppContext);
  if (!c) throw new Error("no app context");
  return c;
}

/** What the Quantize Audio sheet asks of the page (main.tsx). */
export type LoopApi = {
  /** Open with: the clip's name, how far finding got, and the loops found, best first. */
  info(): { name: string; status: "finding" | "ready" | "error"; text: string;
    rows: { n: number; bars: number; where: string; time: string; bpm: number; score: number; notes: string[]; tail: boolean; also: string }[] } | null;
  /** Loops that stretch on the timeline and plays it. */
  listen(n: number): void;
  /** Makes loop n on a new track, `times` times (one undo step); `ring`: the take plays on over each seam. */
  make(n: number, o: { times: number; ring: boolean }): { ok: boolean; text: string };
  close(): void;
};

export type QuantizeApi = {
  /** Open with: the tracks, where, and the settings to start from. */
  info(): { tracks: { id: string; name: string }[]; where: string; start: QuantizeSettings; edits: { added: number; removed: number }; alt: string } | null;
  /** Shows the cuts and moves on the timeline; returns how many. */
  preview(v: QuantizeSettings): { hits: number; cuts: number; moving: number; waiting: string };
  close(): void;
  /** Quantizes (one undo step); returns what it did, or why it couldn't. */
  apply(v: QuantizeSettings): { ok: boolean; text: string };
  /** Beat Detective's Separate: cuts at the hits on every track without moving them (one undo step). */
  separate(v: QuantizeSettings): { ok: boolean; text: string };
  /** Forgets the hits added and taken out by hand. */
  clearEdits(): void;
};

export type RollLane = "vel" | "chance" | `cc:${string}`;
