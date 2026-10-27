// What the arrangement panels read and call. main.ts owns the state, the
// engine and the canvas; it builds one Ctx and bumps `ui` when the panels
// should re-render.

import { createContext, useContext } from "react";
import type { SyncClient } from "../../sync/client";
import type { Signal } from "../../ui/store";
import type { BridgeClient } from "../bridge/client";
import type { createPluginPanel } from "../bridge/panel";
import type { Row } from "../canvas";
import type { Media } from "../media";
import type { Clip, Model, Span, Track, WarpMode } from "../model";
import type { Collab } from "../collab";
import type { ExportContext } from "../export";
import type { ImportReport } from "../dawproject/apply";
import type { Command } from "../keys";
import type { Engine } from "../engine";
import type { LatencyMode } from "../latency";
import type { LibraryFile, Preview } from "../browser";

export type Presence = {
  user: string; colorIdx: number; area: "arr";
  cursor: [number, string] | null;          // tick, row key
  sel: string[];
  drag: { target: string; value: Span } | null;
  play: number | null;                       // my playhead tick while playing (PUX-44)
};

/** Local state (PUX 1.1: never shared). */
export type LocalState = {
  selection: string[];                       // clip ids, or comp piece keys
  selectedTrack: string | null;
  armed: string | null;                      // track that records (one at a time in the MVP)
  solo: Set<string>;
  audition: { track: string; lane: string } | null;
  takeFocus: { track: string; section: string } | null;
  folded: Set<string>;
  heights: Map<string, number>;
  detailHidden: boolean;                     // Detail View folded away (Alt+D, N9); the Mixer still opens              // this browser's track heights (C5)
  loop: { on: boolean; s: number; e: number };
  stopTick: number;
  snap: string;
  pxPerTick: number;
  scrollTick: number;
  scrollY: number;
  sidebar: boolean;
  mixer: boolean;
  fx: boolean;                               // Detail View shows the selected track (Track View), else the clip
  fxSel: string[];                           // devices selected in Track View: slot keys, or "rack:<id>"
  macroMap: { rack: string; n: number } | null; // a rack in Map mode, and the macro a click maps to
  clock: "bars" | "time";
  liveVol: Map<string, number>;              // fader drags: heard live, saved on release (ENG-113)
  livePan: Map<string, number>;
  dropRow: number | null;
  loading: boolean;                          // canvas and engine still starting
  menu: MenuState | null;                    // right-click menu
  shortcuts: boolean;                        // shortcut sheet (Cmd+/)
  renaming: string | null;                   // track whose name field is open
  inlineEdit: { key: string; x: number; y: number; w: number; h: number; value: string; commit: (v: string) => void } | null; // a name typed on the timeline
};

/** A right-click menu entry; "-" is a separator. */
export type MenuEntry = "-"
  | { id: string; label: string; keys?: string; run: () => void; disabled?: boolean; danger?: boolean; checked?: boolean; swatch?: string;
      /** Runs inside the click, not after focus returns: file and folder pickers need the click (Safari). */
      gesture?: boolean }
  | { id: string; label: string; items: MenuEntry[] };
export type MenuState = { x: number; y: number; items: MenuEntry[]; keyboard?: boolean }; // keyboard: opened with Shift+F10 or the Menu key

export type Ctx = {
  ui: Signal;
  model: Model;
  sync: SyncClient<Presence>;
  media: Media;
  bridge: BridgeClient;
  fxPanel: ReturnType<typeof createPluginPanel>;
  st: LocalState;
  rec: { on: boolean; saving: boolean; track: string; from: string | null };
  collab: () => Collab | null;
  rows: () => Row[];
  canEdit: () => boolean;
  myColor: () => string;
  others: () => [string, Presence][];
  trackColor: (t: { color: number }) => string;
  personColor: (name: string) => string;
  fmtPos: (tick: number) => string;
  /** The playhead, in ticks (moves while playing). */
  playhead: () => number;
  /** A tick on the arrangement's snap grid (free: no snapping). */
  snap: (tick: number, free?: boolean) => number;
  audioState: (blob: string | null) => string;
  /** A warped clip whose render at the current tempo is still on the way (./warp.ts). */
  warpPending: (c: Clip) => boolean;
  fxTrouble: (t: Track) => boolean;
  projectName: () => string;
  projectId: () => string;
  toast: (text: string) => void;
  toasts: { listen(f: (text: string) => void): () => void };
  exporting: () => ExportContext | null;
  audio: () => ReturnType<Engine["audioStatus"]> & { started: boolean; recording: boolean };
  /** The last DAWproject import's report while its sheet is open. */
  importReport: () => ImportReport | null;
  commands: Command[];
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
    importOnly(files: File[]): void;
    library(): { files: LibraryFile[] | null; error: string; loading: boolean };
    loadLibrary(): void;
    /** Save to Computer: the file as it came in. */
    save(hash: string): void;
    /** Drag to the desktop (Chrome, Edge): readies the file, then out() gives the DownloadURL value. */
    prepareOut(hash: string): void;
    out(hash: string): string | null;
  };
  act: {
    play(): void; stop(): void; record(): void; toggleLoop(): void; setLoop(s: number, e: number): void; toggleClock(): void;
    setSnap(v: string): void; setTempo(bpm: number): void; setSig(n: number, d: number): void;
    warp(clip: string, on: boolean): void; warpMode(clip: string, mode: WarpMode): void; segBpm(clip: string, bpm: number): void;
    toggleSidebar(): void; toggleMixer(): void; toggleFx(): void; exportDialog(): void;
    /** Detail View: the selected clip or the selected track (Shift+Tab). */
    setDetail(view: "clip" | "track"): void;
    locate(tick: number): void;
    importFiles(files: File[]): void; addTrack(): void; loadDemo(): void;
    fold(track: string): void; mute(track: string): void; solo(track: string): void; arm(track: string): void;
    audition(key: string): void; openFx(track: string): void; selectTrack(track: string): void;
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
    useTake(track: string, section: string, lane: string): void;
    clipGain(db: number): void;
    closeExport(): void;
    setLatency(mode: LatencyMode): void;
    closeImportReport(): void;
    trackMenu(track: string, x: number, y: number): void;
    /** Track View's devices (Live's racks): select one (`add`: Shift or Cmd held), group the selection (Cmd+G), ungroup (Cmd+Shift+G). */
    selectFx(unit: string | null, add?: boolean): void;
    groupFx(only?: string): void;
    ungroupFx(only?: string): void;
    macroMap(v: { rack: string; n: number } | null): void;
    /** Drops a volume, pan or send drag's live value (Esc): back to what is written. */
    dropLive(key: string): void;
    /** One track's height, or every track's (null); written to this browser on commit. */
    trackHeight(track: string | null, h: number, commit: boolean): void;
    /** Moves a track before another one, or to the end (null). */
    moveTrack(track: string, before: string | null): void;
    closeMenu(): void;
    /** Our right-click menu at x, y; keyboard: opened with Shift+F10 or the Menu key (its first item is lit). */
    openMenu(x: number, y: number, items: MenuEntry[], keyboard?: boolean): void;
    setShortcuts(open: boolean): void;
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
