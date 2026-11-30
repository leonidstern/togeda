// Togeda Bridge client (main thread): finds the bridge app on this computer,
// pairs, keeps each track's plug-in chain on the bridge in step with the
// project, and turns the engine's links on for tracks whose chain is
// running. Audio flows in ./worker.ts, never here.
//
// The bridge answers plain ws on 127.0.0.1 only (no TLS): the Togeda window's
// page is served from 127.0.0.1 too, and browsers no longer reach the app (B3).
//
// Chrome (147 and later) asks before a site may reach apps on this device
// (Local Network Access, the "loopback-network" permission). The prompt comes
// with the first socket to a running Togeda Bridge, and that socket waits
// until it's answered, so a probe waits too while the answer is pending.
// Blocked, the page says where to allow it, and connects once it's allowed.

import type { DawArrange } from "../engine";
import { fxAutomation } from "../automation";
import { fxState, loadFxState } from "../fxstates";
import { fxOff, type FxParamInfo, type FxSlot, type Model, type Track } from "../model";
import { catalogSeen } from "./catalog";
import type { BridgeMessage, HardwareStatus, NativeOutInfo } from "./messages";

/** How an export the app made ended (exportRun). */
export type ExportDone = Extract<BridgeMessage, { t: "exportDone" }>;
import type { FromWorker, LinkStats, ToWorker } from "./worker";
import { BRIDGE, BRIDGE_START } from "./name";
import { freshPrints, keepPrint, printKey, readPrint } from "./printCache";
import type { AppVoice } from "../voice";
import { isKit, kitFiles } from "../sampler";
import { b64ToText } from "../plist";
import { onSongAudio, songFolderHas } from "../songAudio";
import { hex, toBase64 } from "../../bytes";

// The Togeda window in a test run of the Mac app says its own Bridge's port (bridge/src/mac/Studio.mm, test mode).
const PORT = (globalThis as { __togedaBridgePort?: number }).__togedaBridgePort ?? 47800;
const BRIDGE_URL = `ws://127.0.0.1:${PORT}/v1`;
export const LINKS = 64;       // daw::kBridgeLinks
const STORE = "daw.bridge";    // pairing for this origin: { id, token }
const RENDER = "render:";      // track id prefix of render chains (render())
const PROCESS = "process:";    // track id prefix of Process Clip's plug-in (openProcess())
const RENDER_BLOCK = 4096;     // frames per block (bridge kMaxFrames)
/** The longest print the cache takes (stereo floats): about 11 minutes, held twice while it prints. */
const CACHE_MOST = 256 * 2 ** 20;
const RENDER_AHEAD = 16;       // blocks in flight: the bridge queues whatever it is sent

/** tags: what the plug-in says it is ("Fx|EQ", "audio-effect|delay"), "|" between. */
export type PluginInfo = { id: string; format: string; name: string; vendor: string; version: string; category: string; tags?: string };
/** An instrument (Leo 2026-11-28): a MIDI track's first plug-in, which plays its notes. */
export const isInstrument = (p: Pick<PluginInfo, "category" | "format" | "tags">) =>
  p.category === "Instrument" || (p.format === "CLAP" && /(^|\|)instrument(\||$)/.test(p.tags ?? ""));
const SLEEP_KEY = "daw-plugin-sleep";
/** Togeda Bridge closed while loading a song's plug-ins: how often in a row, and what was loading (safe mode). */
export type LoadCrash = { n: number; plugin?: string; track?: string };
const crashKey = (project: string) => `daw-load-crash:${project}`;
function readCrash(project: string): LoadCrash | null {
  try { const v = localStorage.getItem(crashKey(project)); return v ? JSON.parse(v) as LoadCrash : null; } catch { return null; }
}
function writeCrash(project: string, c: LoadCrash | null) {
  try { if (c) localStorage.setItem(crashKey(project), JSON.stringify(c)); else localStorage.removeItem(crashKey(project)); } catch { /* private window */ }
}
function readSleep(): boolean {
  try { return localStorage.getItem(SLEEP_KEY) !== "0"; } catch { return true; }
}

/** status: ok, loading, missing, failed (didn't load), limit, or stopped (it stopped working while it ran: it plays without it,
 *  lined up, until Reload; error says why). */
export type SlotStatus = { key: string; plugin: string; name?: string; status: string; error?: string; warning?: string;
  latency?: number; editor?: boolean };
/** Why a render can't use a slot, for the message that names it. */
const notUsable = (x: SlotStatus) => `${x.name ?? x.plugin}: ${x.status === "failed" ? `didn't load (${x.error ?? ""})` : x.status === "missing" ? "not installed"
  : x.status === "limit" ? "too many plug-ins open" : x.status === "stopped" ? `stopped working (${x.error ?? ""})`
  : x.status === "away" ? x.error ?? "its gear is on another Mac" : x.status}`;
/** One block's levels after a device, in dB: what went in, what came out, and the gain reduction the plug-in reports (null when it doesn't). */
export type Level = { epoch: number; pos: number; frames: number; in: number; out: number; gr: number | null;
  /** With the spectrum on: band levels in dB, 48 log-spaced bands from 20 Hz to 20 kHz. */
  bandsIn?: number[]; bandsOut?: number[];
  /** With stereo on: the output's L/R correlation, -1..1. */
  corr?: number | null };
/** def: the default, 0..1, when the plug-in says. */
export type Param = { i: number; id: string; name: string; unit: string; v: number; text: string; steps: number; def?: number };
export type BridgeState = "off" | "connecting" | "unreachable" | "pairing" | "ready";
/** render(): the track's dry audio comes in through read() and its processed audio goes out through write(). */
export type RenderOptions = {
  /** Dry input at stream positions pos .. pos + n (position 0 is the first frame rendered). */
  read(pos: number, n: number): [Float32Array, Float32Array] | Promise<[Float32Array, Float32Array]>;
  /** Processed audio at the same positions, the chain's latency already taken out. Called in order. */
  write(pos: number, left: Float32Array, right: Float32Array): void | Promise<void>;
  /** Frames of silence fed in after the input, so reverbs and delays ring out (default 2 s). */
  tail?: number;
  /** Timeline frame of position 0, and the tempo, for tempo-synced plug-ins. */
  timeline?: number; bpm?: number; sigNum?: number; sigDen?: number;
  /** An instrument's notes at pos .. pos + n: 8-byte events, frames within that block (Protocol.h MidiEvent). */
  events?(pos: number, n: number): Uint8Array | null;
  /** These plug-ins instead of the track's (Process Clip): one chain made for this render. */
  chain?: { name: string; slots: RenderSlot[] };
  signal?: AbortSignal;
  onProgress?(done: number): void;
  /** The render's plug-ins are loaded (or it failed before): prints.ts lets the next chain load then. */
  onLoaded?(): void;
};
export type RenderSlot = { key: string; plugin: string; state: string | null; params: Record<string, number>; by: string };
export type BridgePlace = { id: string; name: string };
/** A MIDI port on this computer (bridge core/Midi.h): on unless switched off, open once Bridge has it, error why not. */
export type MidiPort = { name: string; on: boolean; open: boolean; error?: string };
export type BridgeEntry = { name: string; dir?: boolean; size?: number };

/** A slot's lanes as JSON, made once per answer of fxAutomation (it keeps them until a lane or the tempo changes). */
const autoJsons = new WeakMap<object, string>();
const autoJson = (lanes: object) => { let j = autoJsons.get(lanes); if (j === undefined) autoJsons.set(lanes, (j = JSON.stringify(lanes))); return j; };
const hexBytes = (h: string) => new Uint8Array(h.match(/../g)!.map((x) => parseInt(x, 16)));
async function hmac(tokenHex: string, text: string): Promise<string> {
  const key = await crypto.subtle.importKey("raw", hexBytes(tokenHex), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return hex(await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(text)));
}
const isSafari = () => /^((?!chrome|android|crios|fxios).)*safari/i.test(navigator.userAgent);

/** Chrome's "Apps on device" permission (Local Network Access); null where the browser has none. */
export type LocalAccess = PermissionState | null;
let accessStatus: Promise<PermissionStatus | null> | null = null;
function localAccess(): Promise<PermissionStatus | null> {
  // "loopback-network" since Chrome 145, "local-network-access" before.
  accessStatus ??= (async () => {
    for (const name of ["loopback-network", "local-network-access"]) {
      try { return await navigator.permissions.query({ name: name as PermissionName }); } catch { /* not this browser */ }
    }
    return null;
  })();
  return accessStatus;
}
const PROBE_MS = 4000;
const ASKING_MS = 120_000; // the prompt is open: the socket waits for the answer

/** A claim (POST /v1/blobs/check) the app sends from the project's folder. */
export interface AppUpload { project: string; hash: string; upload: string; token: string; size: number; multipart: boolean; partSize: number; edge: string; api: string }
export type AppUploadState = Extract<BridgeMessage, { t: "uploads" }>["items"][number];

/** Base64 to bytes: the browser's own decoder where it has one (Safari 18.2, Chrome 140), else atob. */
function fromB64(s: string): Uint8Array {
  const native = (Uint8Array as unknown as { fromBase64?: (s: string) => Uint8Array }).fromBase64;
  if (native) return native(s);
  const bin = atob(s), bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

export class BridgeClient {
  state: BridgeState = "off";
  message = "";
  /** Chrome's answer to "may this site reach apps on this device": "prompt" while it may still ask. */
  access: LocalAccess = null;
  url = "";
  version = "";
  /** What this app does that older ones don't ("setState", "liveTrack"), from its hello. */
  can = new Set<string>();
  /** Each playing slot's settings as the plug-in has them (base64), by "track|key": sent with the chain, given
   *  with setState, or read back from it. New settings in the project that differ go to the plug-in that plays. */
  private inPlugin = new Map<string, string>();
  /** Slots sent new settings the app hasn't taken yet: settings they report till then are the old ones. */
  private pushing = new Set<string>();
  plugins: PluginInfo[] = [];              // what the picker offers: the formats shown in Settings › Plug-ins
  private hiddenIds = new Set<string>();   // installed, in a hidden format: not offered, still loads and plays
  scanning = false;                        // the bridge is still reading installed plug-ins; the list grows
  chains = new Map<string, { stream: number; latency: number; slots: SlotStatus[] }>();
  params = new Map<string, Param[]>();     // "track|key"
  editors = new Set<string>();             // "track|key" with an open native window
  links = new Map<string, number>();       // track id -> engine link
  linkStats: LinkStats[] = [];
  bridgeStats: { cpu: number; net?: number; tracks: { track: string; load: number; latency: number; backlog: number; resets?: number; late?: number;
    slots?: { key: string; load: number }[] }[] } | null = null;
  /** A plug-in's share of one core while playing, smoothed over the last few seconds; undefined before it has played. */
  slotLoad = new Map<string, number>(); // "track|key"
  /** Plug-ins resting on silence ("track|key"): Togeda Bridge skips them until sound comes (Pro Tools' Dynamic Plug-in Processing). */
  asleep = new Set<string>();
  /** Whether silent plug-ins sleep (the Audio menu; on unless turned off). */
  sleepSilent = readSleep();
  /** Safe mode (Ardour's "Disable all Plugins"): this song plays without its plug-ins and Togeda Bridge loads none. */
  safe = false;
  /** Togeda Bridge closed twice in a row while loading this song's plug-ins: what it was loading. The bar asks until answered. */
  safeAsk: LoadCrash | null = null;
  private safeProject = "";
  private retried = false;     // "Load Plug-ins" picked: no asking again for this song in this tab
  traffic = { sentKBs: 0, recvKBs: 0 };
  /** Recent levels per "track|key" with its meters on (meter()), oldest first. Not reactive: meters read them each frame. */
  levels = new Map<string, Level[]>();
  private seen = new Map<number, { pos: number; at: number }>(); // link -> position last read, and when it last moved
  /** Folders picked in Togeda Bridge (Places for browsers that can't open folders). */
  places: BridgePlace[] = [];
  canAddPlace = false;
  /** Saves a plug-in's settings into the project (main.ts writes the model). */
  onState: (track: string, key: string, plugin: string, data: string, params: (FxParamInfo & { v: number })[]) => void = () => {};
  /** A parameter the plug-in changed itself (its window): main.ts writes the model. */
  onParam: (track: string, key: string, id: string, v: number) => void = () => {};
  onChange: () => void = () => {};
  /** MIDI controllers: the ports, and whether this page owns them (the tab last clicked in gets their messages). */
  midiIns: MidiPort[] = [];
  midiOuts: MidiPort[] = [];
  midiMine = false;
  /** A controller's message (one complete message), for ../midi/. */
  /** ageMs: how long ago the app got it (older apps: 0). */
  onMidi: (port: string, data: number[], ageMs: number) => void = () => {};
  /** The ports or the owner changed. */
  onMidiChange: () => void = () => {};
  /** Tests: feedback that went out to a test port. */
  onMidiSent: (data: number[]) => void = () => {};
  /** The app's plug-in formats (hello): "Hardware" when it runs outboard gear (bridge core/Hardware.h). */
  formats: string[] = [];
  /** Outboard gear: the Audio menu's Hardware Interface, as the app last said. */
  hardware: HardwareStatus | null = null;
  /** A hardware plug-in's own state, "track|key": on this Mac or where the gear is, and its MIDI port. */
  hw = new Map<string, { here: boolean; mac: string; instrument: boolean; port: string }>();
  /** Ping on a hardware plug-in, "track|key": running, or how it went. */
  hwPings = new Map<string, { busy: boolean; ok?: boolean; frames?: number; error?: string }>();

  private worker: Worker | null = null;
  private attempt = 0;                        // the latest connect(); disconnect() ends it
  private nonce = "";
  private sent = new Map<string, string>();  // track -> chain signature last sent
  private on = new Set<number>();            // links switched on in the engine
  private stateTimers = new Map<string, number>();
  private editorPoll = 0;
  private lastSync: [Model, string, string] | null = null;
  private kitWatch: (() => void) | null = null;
  private noState = new Set<string>();        // settings hashes that couldn't be fetched: load with defaults
  private values = new Map<string, Record<string, number>>(); // "track|key" -> parameter values the bridge has
  /** "track|key" -> the automation lanes sent (JSON), and the parameter ids they play: their moves aren't the project's. */
  private autoSent = new Map<string, string>();
  private automated = new Map<string, Set<string>>();
  /** "track|key|id" held by my Touch or Latch: its lane lets go of it until released (as Pro Tools). */
  private heldFx = new Set<string>();
  private lastModel: Model | null = null;
  /** A parameter its lane plays was moved in the plug-in's own window (Touch and Latch record it). */
  onAutoParam: (track: string, key: string, id: string, v: number) => void = () => {};
  /** Holds a parameter against its lane (my Touch or Latch), or lets go. */
  holdFx(track: string, key: string, id: string, on: boolean) {
    const k = `${track}|${key}|${id}`;
    if (on === this.heldFx.has(k)) return;
    if (on) this.heldFx.add(k); else this.heldFx.delete(k);
    if (this.lastModel && this.state === "ready") this.syncAuto(this.lastModel, this.sent);
  }
  /** Lets go of every held parameter (Stop). */
  releaseFx() {
    if (!this.heldFx.size) return;
    this.heldFx.clear();
    if (this.lastModel && this.state === "ready") this.syncAuto(this.lastModel, this.sent);
  }
  private mod: DawArrange | null = null;
  private nextReq = 1;
  private waiting = new Map<number, { ok: (m: BridgeMessage) => void; fail: (e: Error) => void }>();
  private adding: ((id: string | null) => void) | null = null;
  private model: Model | null = null;        // the project as last synced, for render()
  private nextRender = 1;
  private renders = new Map<string, { chain(m: Extract<BridgeMessage, { t: "chain" }>): void; block(d: ArrayBuffer): void; fail(e: Error): void;
    late?(count: number): void }>();

  /** Call once the engine has loaded. */
  attach(mod: DawArrange) {
    this.mod = mod;
  }
  /**
   * The Togeda window with no WebAssembly engine (Leo 2026-11-30): plug-ins play in the app's Native engine, so
   * the page needs no links of its own to them; it still loads, edits and prints them through the app.
   */
  private engineless = false;
  attachNone() { this.engineless = true; }

  private change(state?: BridgeState, message?: string) {
    if (state) this.state = state;
    if (message !== undefined) this.message = message;
    if (this.state === "ready") { for (const f of this.readyWaits) f(); this.readyWaits = []; }
    this.onChange();
  }
  private readyWaits: (() => void)[] = [];
  /** Settles once the app is connected and paired, or after `ms` (true when ready). */
  untilReady(ms: number): Promise<boolean> {
    if (this.state === "ready") return Promise.resolve(true);
    return new Promise((ok) => {
      const f = () => { clearTimeout(t); ok(true); };
      const t = setTimeout(() => { this.readyWaits = this.readyWaits.filter((x) => x !== f); ok(this.state === "ready"); }, ms);
      this.readyWaits.push(f);
    });
  }

  /** Looks for the bridge; pairs if this browser is already known to it.
   *  quiet: the page's own reconnect on load, which stays off without a
   *  message when Togeda Bridge isn't running. */
  async connect(quiet = false) {
    if (!this.mod && !this.engineless) return this.change("unreachable", "Audio isn't ready yet. Try again in a moment.");
    const me = ++this.attempt;
    const access = await this.watchAccess();
    if (me !== this.attempt) return; // Disconnect (or a newer Connect) came while waiting
    if (access?.state === "denied") return this.change(quiet ? "off" : "unreachable", blockedText());
    this.change("connecting", access?.state === "prompt" ? askingText() : "");
    // A first socket on the page: Chrome shows its local-network prompt for
    // the page, then the worker's socket is allowed too.
    const found = await probe(BRIDGE_URL, access);
    if (me !== this.attempt) return;
    if (!found) {
      if (this.access === "denied") return this.change(quiet ? "off" : "unreachable", blockedText());
      if (quiet) return this.change("off", "");
      return this.change("unreachable", `Can't reach ${BRIDGE}. Is it running?`);
    }
    this.url = BRIDGE_URL;
    if (!this.worker) {
      this.worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
      this.worker.onmessage = (e: MessageEvent<FromWorker>) => this.fromWorker(e.data);
      const mod = this.mod;
      this.post({ type: "init", buffer: mod ? mod.HEAPU8.buffer as SharedArrayBuffer : null, links: mod ? mod._daw_bridge_links() : 0,
        linkSize: mod ? mod._daw_bridge_link_size() : 0 });
    }
    this.post({ type: "connect", url: BRIDGE_URL });
  }

  /** Connects, starting Togeda Bridge first through its togeda-bridge:// link
   *  when it isn't running (the browser asks once). A page can't tell whether
   *  the link worked, so it looks for Bridge for 20 s, then says what to do. */
  async open() {
    if ((await this.watchAccess())?.state === "denied") return this.change("unreachable", blockedText());
    if (!(await reachable())) {
      this.change("connecting", this.access === "prompt" ? `Opening ${BRIDGE}… ${askingText()}` : `Opening ${BRIDGE}…`);
      const a = document.createElement("a");
      a.href = "togeda-bridge://open";
      a.click();
      for (const until = Date.now() + 20_000; Date.now() < until;) {
        await new Promise((r) => setTimeout(r, 1000));
        if (await reachable()) break;
      }
    }
    await this.connect();
    if (this.state === "unreachable" && !isSafari())
      this.change(undefined, `${BRIDGE_START} didn't open. If it isn't on this computer yet, download it, open it once, then try again.`);
  }

  private watching = false;
  /** Reads Chrome's answer, and follows it: the page says what's going on while
   *  the prompt is open, and connects by itself once the site is allowed. */
  private async watchAccess(): Promise<PermissionStatus | null> {
    const status = await localAccess();
    if (!status) return null;
    this.access = status.state;
    if (!this.watching) {
      this.watching = true;
      status.addEventListener("change", () => {
        const was = this.access;
        this.access = status.state;
        const waiting = this.state === "unreachable" || (this.state === "off" && this.message === blockedText());
        if (status.state === "granted" && was !== "granted" && waiting) void this.connect();
        else if (status.state === "denied" && this.state !== "ready") this.change("unreachable", blockedText());
        else this.onChange();
      });
    }
    return status;
  }

  disconnect() {
    this.attempt++; // a probe still running must not reopen Bridge
    this.post({ type: "close" });
    this.change("off", "");
  }

  async pair(code: string) {
    this.send({ t: "pair", code: code.replace(/\D/g, ""), name: browserName() });
  }

  private post(m: ToWorker) { this.worker?.postMessage(m); }
  send(msg: Record<string, unknown>) { this.post({ type: "json", msg }); }

  private async fromWorker(m: FromWorker) {
    if (m.type === "open") return;
    if (m.type === "closed") {
      const was = this.state;
      // Closed while plug-ins were still loading: likely one of them crashed it. Twice in a row offers safe mode.
      const loading = was === "ready" && !this.safe ? this.loadingSlot() : null;
      if (loading && this.project.id) writeCrash(this.project.id, { n: (readCrash(this.project.id)?.n ?? 0) + 1, ...loading });
      this.state = was === "off" ? "off" : "unreachable";
      this.chains.clear();
      this.sent.clear();
      this.autoSent.clear();
      this.places = [];
      this.midiIns = [];
      this.midiOuts = [];
      this.midiMine = false;
      this.hardware = null;
      this.hw.clear();
      this.hwPings.clear();
      this.onMidiChange();
      for (const w of this.waiting.values()) w.fail(new Error(`${BRIDGE_START} closed the connection.`));
      this.waiting.clear();
      this.adding?.(null);
      this.adding = null;
      for (const r of [...this.renders.values()]) r.fail(new Error(`${BRIDGE_START} closed the connection.`));
      // The app stops an export whose window's connection went (Bridge::onClose).
      for (const [job, e] of [...this.exportJobs]) e.done({ t: "exportDone", job, error: `${BRIDGE_START} closed the connection.`, files: [] } as ExportDone);
      this.exportEarly.clear(); // a job number means nothing on the next connection
      this.syncLinks();
      return this.change(undefined, was === "off" ? "" : `${BRIDGE_START} closed the connection. Tracks play without their plug-ins.`);
    }
    if (m.type === "rendered") {
      for (const r of this.renders.values()) r.block(m.data); // each render takes only its own stream
      return;
    }
    if (m.type === "stats") {
      this.linkStats = m.links;
      this.traffic = { sentKBs: m.sentKBs, recvKBs: m.recvKBs };
      return this.onChange();
    }
    const msg = m.msg;
    // Render chains (render()) are the page's own business: only their chain status matters.
    if ("track" in msg && typeof msg.track === "string" && msg.track.startsWith(RENDER)) {
      if (msg.t === "chain") this.renders.get(msg.track)?.chain(msg);
      if (msg.t === "renderLate") this.renders.get(msg.track)?.late?.(msg.count);
      return;
    }
    switch (msg.t) {
      case "hello": {
        this.nonce = msg.nonce;
        this.version = msg.version ?? "";
        this.can = new Set(msg.can ?? []);
        this.inPlugin.clear(); // a new connection: its chains start from the project's settings
        this.pushing.clear();
        this.formats = msg.formats ?? [];
        const saved = loadPairing();
        if (!saved) return this.change("pairing", "");
        const mine = hex(crypto.getRandomValues(new Uint8Array(16)).buffer);
        this.pending = { token: saved.token, nonce: mine };
        this.send({ t: "auth", id: saved.id, nonce: mine, mac: await hmac(saved.token, `client|${this.nonce}|${mine}`) });
        return;
      }
      case "paired":
        localStorage.setItem(STORE, JSON.stringify({ id: msg.id, token: msg.token }));
        this.pending = null;
        return;
      case "ready": {
        // The bridge proves it holds our token: not some other app on the port (security critique 9).
        if (this.pending && msg.mac !== await hmac(this.pending.token, `bridge|${this.pending.nonce}|${this.nonce}`)) {
          this.disconnect();
          return this.change("unreachable", `Another app is using the port ${BRIDGE} needs. Quit that app, then open ${BRIDGE} again.`);
        }
        this.pending = null;
        this.thru = null; // a new connection: the page says it again
        this.change("ready", "");
        this.send({ t: "plugins" });
        this.send({ t: "midiOn" });
        this.send({ t: "sleep", on: this.sleepSilent });
        if (this.formats.includes("Hardware")) this.send({ t: "hwStatus" });
        return;
      }
      case "plugins":
        this.plugins = msg.list;
        this.hiddenIds = new Set(msg.hidden ?? []);
        this.scanning = msg.scanning ?? false;
        return this.onChange();
      case "chain": {
        this.chains.set(msg.track, { stream: msg.stream, latency: msg.latency, slots: msg.slots });
        // A hardware plug-in that just loaded: where its gear is and its MIDI port.
        for (const sl of msg.slots)
          if (sl.status === "ok" && sl.plugin.startsWith("Hardware:") && !this.hw.has(`${msg.track}|${sl.key}`))
            this.send({ t: "hw", track: msg.track, key: sl.key });
        if (this.project.id && !this.loadingSlot() && readCrash(this.project.id)) writeCrash(this.project.id, null);  // all loaded: the count starts again
        this.syncLinks();
        return this.onChange();
      }
      case "latency": {
        const c = this.chains.get(msg.track);
        if (c) c.latency = msg.samples;
        return this.onChange();
      }
      case "params": {
        this.params.set(`${msg.track}|${msg.key}`, msg.list);
        const plugin = this.chains.get(msg.track)?.slots.find((x) => x.key === msg.key)?.plugin;
        const info = this.plugins.find((p) => p.id === plugin);
        if (info) catalogSeen(info, msg.list);
        return this.onChange();
      }
      case "param": {
        const k = `${msg.track}|${msg.key}`;
        const p = this.params.get(k)?.find((x) => x.i === msg.i);
        if (p) { p.v = msg.v; p.text = msg.text; }
        const id = msg.id ?? "";
        if (msg.track.startsWith(PROCESS)) { if (!msg.echo) this.processRev++; return this.onChange(); }
        // An echo of our own "set": its text only, the value is already ours.
        // A parameter its lane plays: the lane's value, not a change to keep (unless I'm recording it).
        // Surfing: a sound only this person hears moves the plug-in's parameters; the project keeps its values until Keep.
        if (this.surfing.has(k)) return this.onChange();
        if (id && !msg.echo && this.automated.get(k)?.has(id)) this.onAutoParam(msg.track, msg.key, id, msg.v);
        else if (id && !msg.echo) {
          (this.values.get(k) ?? this.values.set(k, {}).get(k)!)[id] = msg.v;
          this.onParam(msg.track, msg.key, id, msg.v);
        }
        return this.onChange();
      }
      case "dirty":
        if (msg.track.startsWith(PROCESS)) { this.processRev++; return this.onChange(); }
        return this.saveSoon(msg.track, msg.key);
      case "state":
        if (msg.req !== undefined && this.waiting.has(msg.req)) { this.waiting.get(msg.req)!.ok(msg); this.waiting.delete(msg.req); }
        if (msg.track.startsWith(PROCESS)) {
          this.stateWaiting.get(msg.track)?.({ data: msg.data, params: msg.params ?? [] });
          this.stateWaiting.delete(msg.track);
          return;
        }
        // Read before it took new settings (a reply that crossed a Load Preset): not the project's any more.
        if (this.pushing.has(`${msg.track}|${msg.key}`)) return;
        // Surfing: what it plays is only this person's until Keep.
        if (this.surfing.has(`${msg.track}|${msg.key}`)) return;
        this.inPlugin.set(`${msg.track}|${msg.key}`, msg.data); // what it holds: never sent back to it
        return this.onState(msg.track, msg.key, msg.plugin, msg.data, msg.params ?? []);
      case "editor": {
        const k = `${msg.track}|${msg.key}`;
        msg.open ? this.editors.add(k) : this.editors.delete(k);
        // Changes made inside a plug-in's own window count (Leo 2026-11-28, "i made different presets from omni,
        // its not count as changes?"): a patch or preset loaded there moves no parameter, so its settings are read
        // when the window closes and every 3 s while one is open; the project only changes when they did.
        if (!msg.open) this.send({ t: "state", track: msg.track, key: msg.key });
        if (this.editors.size && !this.editorPoll) this.editorPoll = window.setInterval(() => {
          if (!this.editors.size) { clearInterval(this.editorPoll); this.editorPoll = 0; return; }
          for (const e of this.editors) { const [track, key] = e.split("|"); if (!this.stateTimers.has(e)) this.send({ t: "state", track, key }); }
        }, 3000);
        return this.onChange();
      }
      case "stats":
        this.bridgeStats = { cpu: msg.cpu, net: msg.net, tracks: msg.tracks };
        this.asleep.clear();
        for (const t of msg.tracks) for (const s of t.slots ?? []) if (s.asleep) this.asleep.add(`${t.track}|${s.key}`);
        for (const t of msg.tracks) {
          if (t.load <= 0 || t.track.startsWith(RENDER)) continue; // stopped: keep the last playing figure
          for (const s of t.slots ?? []) {
            const k = `${t.track}|${s.key}`, was = this.slotLoad.get(k);
            this.slotLoad.set(k, was === undefined ? s.load : was * 0.6 + s.load * 0.4);
          }
        }
        return this.onChange();
      case "levels":
        // 20 a second: kept for the meters to read, no re-render.
        for (const sl of msg.slots) {
          const k = `${msg.track}|${sl.key}`, list = this.levels.get(k);
          if (!list) continue;  // turned off since
          sl.w.forEach(([epoch, pos, frames, i, o, gr], n) => {
            const sp = sl.s?.[n], c = sl.c?.[n];
            list.push({ epoch, pos, frames, in: i, out: o, gr, ...(sp ? { bandsIn: sp[0], bandsOut: sp[1] } : {}), ...(c !== undefined ? { corr: c } : {}) });
          });
          if (list.length > 128) list.splice(0, list.length - 128);
        }
        return;
      case "places":
        this.places = msg.list;
        this.canAddPlace = !!msg.canAdd;
        if (this.adding && msg.added !== undefined) { this.adding(msg.added); this.adding = null; }
        return this.onChange();
      case "midiPorts":
        this.midiIns = msg.ins;
        this.midiOuts = msg.outs;
        this.onMidiChange();
        return this.onChange();
      case "midiOwner":
        this.midiMine = msg.mine;
        this.onMidiChange();
        return this.onChange();
      case "midi":
        msg.ev.forEach(([port, d], i) => this.onMidi(port, d, msg.age?.[i] ?? 0));
        return;
      case "midiSent":
        return this.onMidiSent(msg.d);
      case "hwStatus":
        this.hardware = msg;
        return this.onChange();
      case "hw":
        this.hw.set(`${msg.track}|${msg.key}`, { here: msg.here, mac: msg.mac, instrument: msg.instrument, port: msg.port });
        return this.onChange();
      case "hwCalibrated":
        this.hwCalibration = msg.ok ? { state: "done", frames: msg.frames } : { state: "error", text: msg.error ?? "It didn't work." };
        return this.onChange();
      case "hwPing":
        this.hwPings.set(`${msg.track}|${msg.key}`, { busy: false, ok: msg.ok, frames: msg.frames, error: msg.error });
        return this.onChange();
      case "native":
        this.nativeOnNow = msg.on;
        this.nativeOutInfo = msg.on ? msg.out ?? null : null;
        this.nativeWait?.(msg.on);
        this.nativeWait = null;
        if (this.nativeOutInfo) this.onNativeOut(this.nativeOutInfo);
        return this.onChange();
      case "nativeState":
        this.nativeState = { playing: msg.playing, pos: msg.pos, at: performance.now() };
        msg.peaks.forEach((p, i) => { this.nativePeaks[i] = Math.max(this.nativePeaks[i] ?? 0, p); });
        this.nativeMain = msg.peaks.length - 1;
        if (msg.loud) this.nativeLoud = msg.loud.map((v) => v ?? -Infinity);
        if (msg.missing.length) this.onNativeMissing(msg.missing);
        if (msg.drops) {
          this.nativeDrops.over += msg.drops.over;
          this.nativeDrops.plugins += msg.drops.plugins;
          this.nativeDrops.disk += msg.drops.disk;
        }
        return;
      case "nativeOut":
        this.nativeOutInfo = msg.out;
        this.onNativeOut(msg.out);
        return this.onChange();
      case "opensWaiting":
        this.onOpensWaiting();
        return;
      case "songInboxWaiting":
        this.onInboxWaiting(msg.project);
        return;
      case "agentDone":
        this.onAgentDone(msg);
        return;
      case "songCopying":
        this.onCopying(msg.p);
        return;
      case "exportProgress":
        this.exportJobs.get(msg.job)?.progress(msg.p);
        return;
      case "exportDone": {
        if (msg.req !== undefined && this.waiting.has(msg.req)) { this.waiting.get(msg.req)!.ok(msg); this.waiting.delete(msg.req); return; }
        const e = this.exportJobs.get(msg.job);
        if (e) e.done(msg);
        else this.exportEarly.set(msg.job, msg);
        return;
      }
      case "exportStarted":
      case "exportNoted":
      case "exportSaved":
        this.waiting.get(msg.req)?.ok(msg);
        this.waiting.delete(msg.req);
        return;
      case "uploads":
        if (msg.req !== undefined) { this.waiting.get(msg.req)?.ok(msg); this.waiting.delete(msg.req); }
        this.onUploads(msg.items);
        return;
      case "listing":
      case "file":
      case "song":
      case "songAlts":
      case "songFolded":
      case "songForgot":
      case "songLatest":
      case "songMoved":
      case "songLocked":
      case "songWritten":
      case "songChecked":
      case "songInboxDone":
      case "songPictured":
      case "songDownloaded":
      case "songCopied":
      case "agentStarted":
      case "opens":
      case "openFile":
      case "songQuick":
      case "songUploading":
      // More in the app (#411): the answers to songParts, songAdopt, audioConvert, exportCopy, linkedFile, analyze,
      // voiceStart, voiceLevel, voiceStop and nativeMicCalibrate (they had no case here, so each waited out its time
      // and fell back or failed).
      case "songNeed":
      case "songAdopted":
      case "mediaKey":
      case "analyzed":
      case "voiceLevel":
      case "audioConverted":
      case "exportCopied":
      case "linkedFile":
      case "voiceStarted":
      case "voiceStopped":
      case "nativeMicCalibrated":
        this.waiting.get(msg.req)?.ok(msg);
        this.waiting.delete(msg.req);
        return;
      // The app's recording answers (nativeRecord, nativeRecordStop, nativeTakeRead): by their request.
      case "nativeRec":
      case "nativeTake":
      case "nativeTakeData":
        if (msg.req !== undefined) { this.waiting.get(msg.req)?.ok(msg); this.waiting.delete(msg.req); }
        return;
      case "presets":
      case "presetLoaded":
      case "library":
        if (msg.t === "presetLoaded") this.inPlugin.set(`${msg.track}|${msg.key}`, msg.data);
        if (msg.req !== undefined) { this.waiting.get(msg.req)?.ok(msg); this.waiting.delete(msg.req); }
        return;
      case "stateSet":
        this.pushing.delete(`${msg.track}|${msg.key}`);
        return;
      case "error":
        if (msg.for === "setState" && msg.track && msg.key) this.pushing.delete(`${msg.track}|${msg.key}`);
        // The app's engine (Native): said in a toast, not as the connection's status.
        if (msg.for?.startsWith("native")) {
          this.nativeWait?.(false);
          this.nativeWait = null;
          this.onNativeError(msg.message ?? `${BRIDGE_START} couldn't play the project itself.`);
          return;
        }
        if (msg.req !== undefined && this.waiting.has(msg.req)) {
          // The code goes along, for callers that act on it (songWrite: "song-changed").
          this.waiting.get(msg.req)!.fail(Object.assign(new Error(msg.message ?? `${BRIDGE_START} refused the connection. Pair again.`), { code: msg.code }));
          this.waiting.delete(msg.req);
          return;
        }
        if (msg.for === "addPlace" && this.adding) { this.adding(null); this.adding = null; }
        if (msg.code === "unpaired") {
          localStorage.removeItem(STORE);
          return this.change("pairing", `${BRIDGE_START} doesn't know this browser any more. Pair again.`);
        }
        if (msg.code === "bad-code" || msg.code === "code-changed") return this.change("pairing", msg.message ?? `That code doesn't match. Check the code ${BRIDGE} shows and try again.`);
        // After 3 wrong codes Bridge stops pairing until a new code is made in its window.
        if (msg.code === "pairing-paused") return this.change("pairing", msg.message ?? `${BRIDGE_START} stopped pairing after 3 wrong codes. Choose New Pairing Code in ${BRIDGE}, then type the new code.`);
        if (msg.message) this.change(undefined, msg.message);
        return;
    }
  }
  private pending: { token: string; nonce: string } | null = null;

  private request(msg: Record<string, unknown>, timeoutMs = 0): Promise<BridgeMessage> {
    const req = this.nextReq++;
    return new Promise((ok, fail) => {
      // An older Togeda Bridge doesn't know newer requests: they time out.
      const timer = timeoutMs ? setTimeout(() => { this.waiting.delete(req); fail(new Error(`${BRIDGE_START} didn't answer. Update it from its menu.`)); }, timeoutMs) : 0;
      this.waiting.set(req, { ok: (m) => { clearTimeout(timer); ok(m); }, fail: (e) => { clearTimeout(timer); fail(e); } });
      this.send({ ...msg, req });
    });
  }
  /** A running slot's settings now, and all its parameter values (saving a preset). */
  async slotState(track: string, key: string): Promise<{ data: string; params: (FxParamInfo & { v: number })[] }> {
    const m = await this.request({ t: "state", track, key }, 10_000);
    if (m.t !== "state") throw new Error(`${BRIDGE_START} sent something else.`);
    return { data: m.data, params: m.params ?? [] };
  }
  // ---------- Preset surfing (Leo 2026-11-30, "surf options for fx/vst presets right away") ----------
  // A slot being surfed plays sounds only this person hears: the project keeps its settings until Keep (../surf.ts),
  // so the settings it reports meanwhile aren't saved and the project's aren't pushed back into it.
  private surfing = new Set<string>(); // "track|key"
  /** Starts or ends a surf on a slot. Ending it with `now` (the settings it plays) tells pushStates what it holds. */
  surf(track: string, key: string, on: boolean, now?: string) {
    const k = `${track}|${key}`;
    if (on) this.surfing.add(k);
    else { this.surfing.delete(k); if (now !== undefined) this.inPlugin.set(k, now); }
  }
  isSurfing(track: string, key: string) { return this.surfing.has(`${track}|${key}`); }
  /** The plug-in's own presets (factory and preset files), in the plug-in's order: load one by its place. */
  async pluginPresets(track: string, key: string): Promise<{ name: string; folder: string; file: boolean }[]> {
    const m = await this.request({ t: "presets", track, key }, 30_000);
    return m.t === "presets" ? m.list : [];
  }
  /** One of the plug-in's own presets into the plug-in that plays; its settings. */
  async loadPluginPreset(track: string, key: string, i: number): Promise<{ data: string; params: (FxParamInfo & { v: number })[] }> {
    const m = await this.request({ t: "loadPreset", track, key, i }, 30_000);
    if (m.t !== "presetLoaded") throw new Error(`${BRIDGE_START} sent something else.`);
    return { data: m.data, params: m.params ?? [] };
  }
  /** A Spectrasonics library's patches ([folder, name]) from the library files on this computer (Mac app only). */
  async library(product: string): Promise<[string, string][]> {
    const m = await this.request({ t: "library", product }, 120_000);
    return m.t === "library" ? m.list : [];
  }
  /** A library patch into the plug-in that plays (part 1); its settings. */
  async loadLibraryPatch(track: string, key: string, product: string, folder: string, name: string): Promise<{ data: string; params: (FxParamInfo & { v: number })[] }> {
    const m = await this.request({ t: "libraryPatch", track, key, product, folder, name }, 30_000);
    if (m.t !== "presetLoaded") throw new Error(`${BRIDGE_START} sent something else.`);
    return { data: m.data, params: m.params ?? [] };
  }
  /** Settings into the plug-in that plays, without the project (a surf step, or back to where it started). */
  playSettings(track: string, key: string, data: string, params: Record<string, number>) {
    const k = `${track}|${key}`;
    this.inPlugin.set(k, data);
    this.pushing.add(k);
    this.send({ t: "setState", track, key, data, params });
  }

  /** Shows Togeda Bridge's folder dialog; the new place's id, or null if cancelled. */
  addPlace(): Promise<string | null> {
    this.adding?.(null);
    return new Promise((ok) => { this.adding = ok; this.send({ t: "addPlace" }); });
  }
  removePlace(id: string) { this.send({ t: "removePlace", place: id }); }
  /** A folder in Places: its subfolders and audio files. */
  async listPlace(place: string, path: string): Promise<BridgeEntry[]> {
    const m = await this.request({ t: "list", place, path });
    return m.t === "listing" ? m.entries : [];
  }
  /** A file in Places, read a chunk at a time. */
  async readPlace(place: string, path: string, name: string): Promise<File> {
    const parts: Uint8Array[] = [];
    for (let offset = 0, size = 1; offset < size;) {
      const m = await this.request({ t: "read", place, path, offset });
      if (m.t !== "file" || m.offset !== offset) throw new Error(`${BRIDGE_START} sent the wrong part of the file.`);
      const bytes = fromB64(m.data);
      parts.push(bytes);
      size = m.size;
      offset += bytes.length;
      if (!bytes.length && offset < size) throw new Error(`${BRIDGE_START} stopped reading the file.`);
    }
    return new File(parts, name);
  }

  // ---------- The Togeda window's song folder (../songFolder.ts) ----------

  /** Opens (or makes) the song's folder under ~/Music/Togeda: where, and the sounds already in it. */
  async songOpen(project: string, name: string, altOf?: string): Promise<{ folder: string; have: string[]; locked?: boolean; altOf?: string }> {
    const m = await this.request({ t: "songOpen", project, name, ...(altOf ? { altOf } : {}) }, 10_000);
    if (m.t !== "song") throw new Error(`${BRIDGE_START} sent something else.`);
    return { folder: m.folder, have: m.have, locked: m.locked, altOf: m.altOf || undefined };
  }
  // ---------- Alternatives (Leo 2026-11-30, version control recs 1-6; ../alternatives.ts) ----------
  /** The song's alternatives in its folder, each with a token that reads its file. [] from an app that can't. */
  async songAlts(project: string): Promise<{ project: string; name: string; token: string }[]> {
    if (!this.can.has("songAlts")) return [];
    const m = await this.request({ t: "songAlts", project }, 10_000).catch(() => null);
    return m?.t === "songAlts" ? m.alts : [];
  }
  /** Combine into One Project: `project`'s folder becomes the alternative `name` in `into`'s. */
  async songFold(project: string, into: string, name: string): Promise<void> {
    const m = await this.request({ t: "songFold", project, into, name }, 60_000);
    if (m.t !== "songFolded") throw new Error(`${BRIDGE_START} sent something else.`);
  }
  /** An alternative deleted for good: its folder goes to the Trash. */
  async songForget(project: string): Promise<void> {
    if (!this.can.has("songAlts")) return;
    const m = await this.request({ t: "songForget", project }, 10_000);
    if (m.t !== "songForgot") throw new Error(`${BRIDGE_START} sent something else.`);
  }
  /** An empty window: the newest project with a folder here is offered as a file opened from the Finder (then `opens`). */
  async songLatest(): Promise<boolean> {
    if (!this.can.has("songAlts")) return false;
    const m = await this.request({ t: "songLatest" }, 10_000).catch(() => null);
    return m?.t === "songLatest" && m.offered;
  }
  /** Stop Sharing: the project made on this Mac from `project` takes its folder (and its Audio Files). */
  async songMove(project: string, to: string): Promise<void> {
    const m = await this.request({ t: "songMove", project, to }, 10_000);
    if (m.t !== "songMoved") throw new Error(`${BRIDGE_START} sent something else.`);
  }
  /**
   * A project opened from a copy of its folder (an agent's): that folder becomes the project's, so one project
   * stays one folder (Leo 2026-11-28, "it should not open tons of scores projects"). False when it couldn't.
   */
  async songRelink(project: string, token: string, name: string): Promise<boolean> {
    const m = await this.request({ t: "songRelink", project, token, name }, 10_000).catch(() => null);
    return m?.t === "song";
  }
  /**
   * Settings of every plug-in whose own window is open, read now and saved (an agent asked for the project as it
   * is: songFolder.ts flush). Resolves once they're in, at most 3 s.
   */
  async readOpenEditors(): Promise<void> {
    const asks = [...this.editors].map((e) => { const [track, key] = e.split("|"); return this.request({ t: "state", track, key }, 3000).catch(() => null); });
    await Promise.all(asks);
    await new Promise((r) => setTimeout(r, 150)); // saveState's store, then the project
  }
  /** Lock to This Mac (cloud upload pick 8): the app then never uploads the project's audio. */
  async songLock(project: string, on: boolean): Promise<boolean> {
    const m = await this.request({ t: "songLock", project, on }, 10_000);
    if (m.t !== "songLocked") throw new Error(`${BRIDGE_START} sent something else.`);
    return m.locked;
  }
  /**
   * Whether the song file changed outside the window (headless agents) since
   * this app wrote or saw it: then a token to read it (openRead), and the
   * sounds another writer put in Audio Files. An older app never says so.
   */
  async songCheck(project: string): Promise<{ changed: boolean; token?: string; audio: string[]; inbox: { id: string; kind: "flush" | "edit" | "ask"; token?: string; body?: string }[] }> {
    const m = await this.request({ t: "songCheck", project, inbox: true }, 10_000); // inbox: this page answers agents' asks
    if (m.t !== "songChecked") return { changed: false, audio: [], inbox: [] };
    return { changed: m.changed, token: m.token, audio: m.audio, inbox: m.inbox ?? [] };
  }
  /** An agent's ask is answered: it goes from the inbox, and "<id>.done" tells the agent (`error`: why not). */
  async songInboxDone(project: string, id: string, error?: string, answer?: string): Promise<void> {
    await this.request({ t: "songInboxDone", project, id, ...(error ? { error } : {}), ...(answer ? { answer } : {}) }, 10_000);
  }
  /** One live event for agents watching the window (`togeda watch --window`), a JSON object. */
  songEvent(project: string, event: Record<string, unknown>) { this.send({ t: "songEvent", project, line: JSON.stringify({ at: Date.now(), ...event }) }); }
  /**
   * The project's picture as an agent put it in the folder's Picture (`togeda picture --attach`):
   * a token to read it (openRead) and its size, or null when it isn't there (or the app is older).
   */
  async songPicture(project: string, name: string): Promise<{ token: string; size: number } | null> {
    const m = await this.request({ t: "songPicture", project, name }, 10_000).catch(() => null);
    return m?.t === "songPictured" && m.token && typeof m.size === "number" ? { token: m.token, size: m.size } : null;
  }
  /**
   * A video from a link (rec 12 of the picture pins page): the app downloads `url` into the project folder's
   * Picture as `name` and answers once it's there (no timeout: a big file takes long), with a token to read it.
   */
  async songDownload(project: string, url: string, name: string): Promise<{ token: string; size: number } | { error: string }> {
    const m = await this.request({ t: "songDownload", project, url, name }).catch((e: unknown) => String((e as Error)?.message ?? e));
    if (typeof m === "string") return { error: m };
    if (m.t !== "songDownloaded") return { error: "the app didn't answer" };
    return m.token && typeof m.size === "number" ? { token: m.token, size: m.size } : { error: m.error || "the app didn't answer" };
  }
  /**
   * Make Playable Copy… (rec 11): the app asks for the video and writes an H.264 copy into the project folder's
   * Picture; null when the person canceled. onCopying(0..1) while it runs.
   */
  async songPlayableCopy(project: string): Promise<{ token: string; name: string; size: number } | { error: string } | null> {
    const m = await this.request({ t: "songPlayableCopy", project }).catch((e: unknown) => String((e as Error)?.message ?? e));
    if (typeof m === "string") return { error: m };
    if (m.t !== "songCopied") return { error: "the app didn't answer" };
    if (m.token && m.name && typeof m.size === "number") return { token: m.token, name: m.name, size: m.size };
    return m.error ? { error: m.error } : null;
  }
  onCopying: (p: number) => void = () => {};
  /**
   * Ask Agent (../agentAsk.ts): the app starts Claude Code on the project's folder for this comment, `resume`
   * going on in the thread's earlier session. Answers once it started; onAgentDone says how it ended.
   */
  async agentAsk(project: string, thread: string, text: string, resume?: string): Promise<void> {
    const m = await this.request({ t: "agentAsk", project, thread, text, ...(resume ? { resume } : {}) }, 10_000);
    if (m.t !== "agentStarted") throw new Error(`${BRIDGE_START} sent something else.`);
  }
  agentStop(thread: string): void {
    this.send({ t: "agentStop", thread });
  }
  /**
   * The key for the window's media connection (bridge core/MediaStore.h, ../../media/app.ts): the app keeps,
   * decodes and reads the window's audio, so the window loads no WebAssembly. Null in a browser or an older app.
   */
  async mediaKey(): Promise<{ url: string; key: string } | null> {
    if (this.state !== "ready" || !this.can.has("media")) return null;
    const m = await this.request({ t: "mediaKey" }, 10_000).catch(() => null);
    return m?.t === "mediaKey" ? { url: BRIDGE_URL, key: m.key } : null;
  }
  /** One piece of a file in the song's folder; whether the file is now in place, or was there already. */
  /**
   * Imports straight from disk (rec 17): a sound the window took from the Finder, File › Import or Places goes into
   * the project's Audio Files from where it is on disk. False when the app can't (not seen there, an older app):
   * the page sends it with songWrite then.
   */
  async songAdopt(project: string, hash: string, name: string, size: number): Promise<boolean> {
    if (this.state !== "ready" || !this.can.has("songAdopt")) return false;
    const m = await this.request({ t: "songAdopt", project, hash, name, size }, 300_000).catch(() => null);
    return m?.t === "songAdopted" && m.done;
  }
  /**
   * The .togeda written by the app (rec 21): which of the song's plug-in settings it must be sent (the rest are in
   * the song file now). Starts a new set of parts. Throws with code "song-changed" when another writer changed it.
   */
  async songParts(project: string, plugins: string[]): Promise<string[]> {
    const m = await this.request({ t: "songParts", project, plugins }, 30_000);
    if (m.t !== "songNeed") throw new Error(`${BRIDGE_START} sent something else.`);
    return m.need;
  }
  /** The parts sent (songWrite kind "part"): the app writes the song file from them and the settings it holds. */
  async songAssemble(project: string, name: string, comments: boolean, plugins: string[]): Promise<void> {
    const m = await this.request({ t: "songAssemble", project, name, comments, plugins }, 60_000);
    if (m.t !== "songWritten" || !m.done) throw new Error(`${BRIDGE_START} sent something else.`);
  }
  async songWrite(piece: { project: string; kind: "song" | "audio" | "part"; hash?: string; name?: string; offset: number; size: number; data: string }): Promise<{ done: boolean; skipped: boolean }> {
    const m = await this.request({ t: "songWrite", ...piece }, 30_000);
    // A refusal comes as an error with its code: "song-changed" when the file changed outside the window (songCheck first).
    if (m.t !== "songWritten") throw new Error(`${BRIDGE_START} sent something else.`);
    return { done: !!m.done, skipped: !!m.skipped };
  }

  // ---------- Song files opened from the Finder (../openFile.ts) ----------

  /** Song files waiting to open (they're then taken). */
  async opens(): Promise<Extract<BridgeMessage, { t: "opens" }>["files"]> {
    const m = await this.request({ t: "opens" }, 10_000);
    return m.t === "opens" ? m.files : [];
  }
  /** An opened file (or one of the sounds in Audio Files beside a .togeda), a piece at a time. */
  async openRead(token: string, audio?: string): Promise<Uint8Array> {
    const parts: Uint8Array[] = [];
    let total = 0;
    for (let offset = 0, size = 1; offset < size;) {
      const m = await this.request({ t: "openRead", token, ...(audio ? { audio } : {}), offset }, 30_000);
      if (m.t !== "openFile" || m.offset !== offset) throw new Error(`${BRIDGE_START} sent the wrong part of the file.`);
      const bytes = fromB64(m.data);
      parts.push(bytes);
      total += bytes.length;
      size = m.size;
      offset += bytes.length;
      if (!bytes.length && offset < size) throw new Error(`${BRIDGE_START} stopped reading the file.`);
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const p of parts) { out.set(p, at); at += p.length; }
    return out;
  }
  /**
   * The quick copy (opus-v1) the app makes of a sound in the song's Audio
   * Files, made once and kept (cloud upload pick 5). Null when the app can't
   * (an older app, not in the folder yet, a file it can't read).
   */
  async songQuick(project: string, hash: string): Promise<Uint8Array | null> {
    const parts: Uint8Array[] = [];
    let total = 0;
    for (let offset = 0, size = 1; offset < size;) {
      const m = await this.request({ t: "songQuick", project, hash, offset }, 120_000).catch(() => null);
      if (m?.t !== "songQuick" || m.offset !== offset) return null;
      const bytes = fromB64(m.data);
      parts.push(bytes);
      total += bytes.length;
      size = m.size;
      offset += bytes.length;
      if (!bytes.length && offset < size) return null;
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const p of parts) { out.set(p, at); at += p.length; }
    return out;
  }
  /**
   * Hands a claimed file of the project to the app, which sends it from the
   * project's Audio Files (cloud upload pick 6, bridge core/Uploads.h). False
   * when it can't (an older app, the file not in the folder yet): the page sends it.
   */
  async songUpload(job: AppUpload): Promise<boolean> {
    const m = await this.request({ t: "songUpload", ...job }, 10_000).catch(() => null);
    return m?.t === "songUploading";
  }
  /** No new upload starts while the window exports (or imports, or saves a project): it's on until said off or the window closes. */
  songUploadsPause(on: boolean) { this.send({ t: "songUploadsPause", on }); }
  /** The app's uploads changed: each file's state and bytes sent. */
  onUploads: (items: AppUploadState[]) => void = () => {};
  /** An agent asked from a comment finished (../agentAsk.ts). */
  onAgentDone: (m: { project: string; thread: string; ok: boolean; session?: string; message?: string }) => void = () => {};
  /** Song files were opened from the Finder: the page asks for them (opens). */
  onOpensWaiting: () => void = () => {};
  /** An agent asked something of the open project (../songFolder.ts looks at once). */
  onInboxWaiting: (project: string) => void = () => {};
  /** Whether the window has edits its song file doesn't: agents skip asking for a save when it hasn't. */
  songDirty(project: string, dirty: boolean) { this.send({ t: "songDirty", project, dirty }); }
  songReveal(project: string) { this.send({ t: "songReveal", project }); }
  /** This page's tab came to the front of the window (project tabs): save sheets offer its project's folder. */
  songFront() { if (this.state === "ready") this.send({ t: "songFront" }); }

  // ---------- The native engine (../native.ts, bridge core/NativeEngine.h) ----------

  /** Native plays: the app's own engine (the Togeda window only; the browser engine stands in when it can't). */
  nativeOnNow = false;
  /** The last state it sent: playhead and when it came. */
  nativeState = { playing: false, pos: 0, at: 0 };
  /** Peaks since the page last read each (tracks, then Main at nativeMain). */
  nativePeaks: number[] = [];
  nativeMain = 0;
  /** Main's loudness from the app's engine: momentary, short-term, integrated, true peak. */
  nativeLoud: number[] = [-Infinity, -Infinity, -Infinity, -Infinity];
  /** Files the song uses that aren't in its folder (each said once). */
  onNativeMissing: (hashes: string[]) => void = () => {};
  /** The Mac output's Buffer Size, range, rate, latency and name; null with an app too old to say. */
  nativeOutInfo: NativeOutInfo | null = null;
  /** Dropouts the app heard since the page last took them (takeNativeDrops). */
  private nativeDrops = { over: 0, plugins: 0, disk: 0 };
  takeNativeDrops() { const d = this.nativeDrops; this.nativeDrops = { over: 0, plugins: 0, disk: 0 }; return d; }
  /** Buffer Size (Leo 2026-11-09): frames per cycle at the Mac's output; the app answers with nativeOut. */
  nativeBuffer(frames: number) { this.send({ t: "nativeBuffer", frames }); }
  onNativeError: (text: string) => void = () => {};
  /** The output in Native changed (Buffer Size, Low Latency, another device). */
  onNativeOut: (out: NativeOutInfo) => void = () => {};
  private nativeWait: ((on: boolean) => void) | null = null;
  /** Low Latency (Exclusive) on Windows (Leo 2026-11-10): the output to Togeda alone; the app answers with nativeOut. */
  nativeMode(exclusive: boolean) { this.send({ t: "nativeMode", exclusive }); }
  /** Turns the app's engine on for this song; false when it couldn't (the message says why). */
  nativeOn(project: string, buffer: number, exclusive = false): Promise<boolean> {
    return new Promise((ok) => {
      const timer = setTimeout(() => { this.nativeWait = null; ok(false); }, 5000);
      this.nativeWait = (on) => { clearTimeout(timer); ok(on); };
      this.send({ t: "nativeOn", project, buffer, exclusive });
    });
  }
  /** Recording in Native: a take of an engine track's output ({track}) or an interface input pair ({pair}) from the next block that plays. */
  async nativeRecord(from: { track: number } | { pair: number } | { mic: true }): Promise<void> {
    const m = await this.request({ t: "nativeRec", ...from }, 5000);
    if (m.t !== "nativeRec") throw new Error(m.t === "error" && m.message ? m.message : `${BRIDGE_START} didn't start recording.`);
  }
  /**
   * Calibrate for the microphone in Native (rec 18): a beep out of the Mac's output into its microphone; the round
   * trip in frames, kept by the app for that input and buffer. Throws the app's sentence when it couldn't hear it.
   */
  async nativeMicCalibrate(): Promise<number> {
    const m = await this.request({ t: "nativeMicCalibrate" }, 10_000);
    if (m.t !== "nativeMicCalibrated") throw new Error(`${BRIDGE_START} didn't calibrate.`);
    if (!m.ok) throw new Error(m.error ?? "it didn't hear the beep");
    return m.frames;
  }
  /** Stops it: where the take starts in the song (frames) and its stereo samples, interleaved. */
  async nativeRecordStop(): Promise<{ start: number; pcm: Float32Array; lost: boolean }> {
    const t = await this.request({ t: "nativeRecStop" }, 10_000);
    if (t.t !== "nativeTake") throw new Error(`${BRIDGE_START} didn't stop recording.`);
    const bytes = new Uint8Array(t.frames * 8);
    for (let offset = 0; offset < bytes.length;) {
      const m = await this.request({ t: "nativeTakeRead", offset }, 30_000);
      if (m.t !== "nativeTakeData" || m.offset !== offset) throw new Error(`${BRIDGE_START} sent the wrong part of the take.`);
      const bin = atob(m.data);
      if (!bin.length) break;
      for (let i = 0; i < bin.length && offset + i < bytes.length; i++) bytes[offset + i] = bin.charCodeAt(i);
      offset += bin.length;
    }
    this.send({ t: "nativeTakeDone" });
    return { start: t.start, pcm: new Float32Array(bytes.buffer), lost: t.lost };
  }
  /** Input monitoring in Native: interface pair `pair` plays into Main at engine track `track`'s fader and pan; -1 off. */
  nativeMonitor(track: number, pair: number) {
    const key = `${track}|${pair}`;
    if (key === this.monitorSent) return;
    this.monitorSent = key;
    this.send({ t: "nativeMonitor", track, pair });
  }
  private monitorSent = "-1|-1";
  nativeOff() {
    this.monitorSent = "-1|-1";
    this.nativeOnNow = false;
    this.nativeOutInfo = null;
    this.send({ t: "nativeOff" });
  }
  songClose() { this.send({ t: "songClose" }); }

  /** Sends changed chains to the bridge. Call after model changes. */
  /**
   * Plug-ins an agent added and is still building ("<track>|<slot key>", ../agentHold.ts): bypassed for this person
   * until it's done, as if their own bypass were on.
   */
  held = new Set<string>();
  sync(model: Model, project: string, projectName: string) {
    this.lastSync = [model, project, projectName];
    this.kitWatch ??= onSongAudio(() => { if (this.lastSync) this.sync(...this.lastSync); });
    this.model = model;
    this.project = { id: project, name: projectName };
    if (this.safeProject !== project) { this.safeProject = project; this.safe = false; this.safeAsk = null; this.retried = false; }
    const crash = !this.safe && !this.retried ? readCrash(project) : null;
    if (crash && crash.n >= 2) { this.safe = true; this.safeAsk = crash; queueMicrotask(() => this.onChange()); }
    if (this.state !== "ready") return;
    // Engine links first: the Master, then returns, then tracks, so with more
    // plug-in tracks than links the last tracks play dry, never the whole mix.
    // Only chains with a link run on the bridge; the others show "plays without".
    const master = model.masterTrack()?.id;
    const rank = (t: Track) => (t.id === master ? 0 : t.kind === "return" ? 1 : 2);
    const fx = this.safe ? [] : model.fxTracks().filter((t) => t.fx.length).sort((a, b) => rank(a) - rank(b));
    const has = new Set(fx.slice(0, LINKS).map((t) => t.id));
    let changed = false;
    for (const id of [...this.links.keys()]) if (!has.has(id)) { this.links.delete(id); changed = true; }
    const used = new Set(this.links.values());
    const free = [...Array(LINKS).keys()].filter((i) => !used.has(i));
    for (const t of fx) {
      if (this.links.has(t.id)) continue;
      const k = free.shift();
      if (k === undefined) break;
      this.links.set(t.id, k);
      changed = true;
    }
    if (changed) this.post({ type: "links", tracks: Object.fromEntries(this.links) });
    this.unlinked = new Set(fx.filter((t) => !this.links.has(t.id)).map((t) => t.id));
    const want = new Map<string, string>();
    for (const t of fx) {
      if (!this.links.has(t.id)) continue;
      // A drum kit is sent again once its sounds are all in the project's folder here (until then the app holds it back).
      const kitHere = (s: FxSlot) => isKit(s) && !!s.state && kitFiles(b64ToText(s.state)).every((h) => songFolderHas(project, h));
      const off = (s: FxSlot) => fxOff(t, s) || this.held.has(`${t.id}|${s.key}`);
      const sig = JSON.stringify(t.fx.map((s) => [s.key, s.plugin, off(s), ...(isKit(s) ? [kitHere(s)] : [])])); // off with its rack too
      want.set(t.id, sig);
      if (this.sent.get(t.id) === sig) { this.pushStates(project, t); continue; }
      // Settings stored by hash come from the bucket first; the chain waits for them.
      const waiting = t.fx.filter((s) => s.stateHash && fxState(s.stateHash) === undefined && !this.noState.has(s.stateHash));
      if (waiting.length) {
        // Until then the track keeps the chain it had (if any), and the next sync tries again.
        const had = this.sent.get(t.id);
        if (had === undefined) want.delete(t.id);
        else want.set(t.id, had);
        for (const s of waiting) {
          void loadFxState(project, s.stateHash!).then((b64) => {
            if (b64 === null) this.noState.add(s.stateHash!);
            if (this.lastSync) this.sync(...this.lastSync);
          });
        }
        continue;
      }
      const state = (s: FxSlot) => (s.stateHash ? (fxState(s.stateHash) ?? null) : s.state);
      const auto = fxAutomation(model, t.id);
      this.send({ t: "chain", track: t.id, trackName: t.name, project, projectName, rate: 48000,
        slots: t.fx.map((s: FxSlot) => ({ key: s.key, plugin: s.plugin, bypass: off(s), state: state(s), by: s.by, params: s.params, auto: auto[s.key] ?? {} })) });
      for (const s of t.fx) this.autoSent.set(`${t.id}|${s.key}`, JSON.stringify(auto[s.key] ?? {}));
      // A chain sent again keeps the plug-ins it has (with their settings): new settings for those go with setState.
      this.pushStates(project, t);
      for (const s of t.fx) {
        this.inPlugin.set(`${t.id}|${s.key}`, state(s) ?? ""); // "" = its own defaults
        this.pushing.delete(`${t.id}|${s.key}`);
      }
    }
    this.syncAuto(model, want);
    this.syncValues(model);
    for (const id of this.sent.keys()) {
      if (want.has(id)) continue;
      this.send({ t: "unchain", track: id });
      this.chains.delete(id);
    }
    this.sent = want;
    this.syncLinks();
  }

  /** Settings the project has now for a slot of a chain already playing (Load Preset of the same plug-in, Compare,
   *  Undo, a collaborator's change): the plug-in that plays takes them (Leo 2026-11-29, live edits), no new copy.
   *  An app from before setState makes a new one from them instead (Reload: the old one plays until it's ready). */
  private pushStates(project: string, t: Track) {
    for (const s of t.fx) {
      const k = `${t.id}|${s.key}`;
      const had = this.inPlugin.get(k);
      if (had === undefined) continue; // not in a chain the app has yet: it gets the project's settings with it
      if (this.surfing.has(k)) continue; // a sound only this person hears, until Keep or Back
      let now: string | null | undefined = s.state;
      if (s.stateHash) {
        now = fxState(s.stateHash);
        if (now === undefined) {
          if (!this.noState.has(s.stateHash)) void loadFxState(project, s.stateHash).then((b64) => {
            if (b64 === null) this.noState.add(s.stateHash!);
            else if (this.lastSync) this.sync(...this.lastSync);
          });
          continue;
        }
      }
      if (now === had || (!now && !had)) continue;
      this.inPlugin.set(k, now ?? "");
      // Back to no settings (Undo of the first preset): only a new copy has the plug-in's own defaults.
      if (now && this.can.has("setState")) {
        this.pushing.add(k);
        this.send({ t: "setState", track: t.id, key: s.key, data: now, params: s.params });
      } else this.reload(t.id, s.key);
    }
  }

  /** A track with plug-ins that plays without them: every engine link is taken (LINKS). */
  noLink(trackId: string): boolean { return this.unlinked.has(trackId); }
  /** This computer has the plug-in, offered or in a format hidden in Settings › Plug-ins. */
  installed(id: string): boolean { return this.hiddenIds.has(id) || this.plugins.some((p) => p.id === id); }
  private unlinked = new Set<string>();
  private project = { id: "", name: "" };
  /** The project the plug-ins load for (its folder in the Togeda app). */
  get projectId(): string { return this.project.id; }

  /** Renders a track's, return's or Main's plug-in chain offline: Togeda Bridge
   *  loads its own copy of the chain (the project's plug-ins and settings) and
   *  runs blocks through it as fast as the plug-ins go. Live playback and open
   *  plug-in windows carry on. Without plug-ins (or with all of them off) the
   *  input comes back as it went in, Bridge or not. Rejects with a message that
   *  names the plug-in when one isn't installed or doesn't load. */
  async render(trackId: string, frames: number, o: RenderOptions): Promise<{ latency: number }> {
    // Outboard gear prints in real time (Leo 2026-11-28, pick 13): a CPU hiccup that makes a block miss its moment
    // leaves a gap in the print. Togeda Bridge counts them; the render then runs again once, and fails saying so
    // if the second one misses too, rather than finish a file with a gap.
    const first = await this.renderOnce(trackId, frames, o);
    if (!first.late) return { latency: first.latency };
    const again = await this.renderOnce(trackId, frames, o);
    if (again.late) throw new Error("The outboard gear print missed its timing twice (the computer was too busy). Close other apps or raise Buffer Size in the Audio menu, then try again.");
    return { latency: again.latency };
  }

  private async renderOnce(trackId: string, frames: number, o: RenderOptions): Promise<{ latency: number; late: number }> {
    const t = o.chain ? null : this.model?.fxTracks().find((x) => x.id === trackId);
    const tail = Math.max(0, Math.round(o.tail ?? 2 * 48000)), total = frames + tail;
    const input = async (pos: number, n: number): Promise<[Float32Array, Float32Array]> => {
      const l = new Float32Array(n), r = new Float32Array(n);
      const k = Math.min(n, frames - pos);
      if (k > 0) {
        const [a, b] = await o.read(pos, k);
        l.set(a.subarray(0, k)); r.set(b.subarray(0, k));
      }
      return [l, r];
    };
    if (!o.chain && (!t || !t.fx.some((s) => !fxOff(t, s)))) {
      for (let pos = 0; pos < total; pos += RENDER_BLOCK) {
        if (o.signal?.aborted) throw new Error("Render canceled.");
        const n = Math.min(RENDER_BLOCK, total - pos), [l, r] = await input(pos, n);
        await o.write(pos, l, r);
        o.onProgress?.(pos + n);
      }
      return { latency: 0, late: 0 };
    }
    if (this.state !== "ready") throw new Error(`${BRIDGE_START} isn't connected, so these plug-ins can't render.`);
    if (o.signal?.aborted) throw new Error("Render canceled."); // an abort that came before the listener below is never replayed

    const id = `${RENDER}${this.nextRender++}:${trackId}`;
    const inbox: ArrayBuffer[] = [];
    let wake: (() => void) | null = null, failed: Error | null = null, stream = -1;
    let loaded: { ok(m: { stream: number; latency: number }): void; no(e: Error): void } | null = null;
    const fail = (e: Error) => { failed ??= e; wake?.(); loaded?.no(e); };
    this.renders.set(id, {
      chain: (m) => {
        // A plug-in that stops working mid-render stops it too (Togeda Bridge sends no more audio then): no file without it.
        const bad = m.slots.filter((x) => x.status !== "ok" && x.status !== "loading");
        if (bad.length) return fail(new Error(bad.map(notUsable).join("; ")));
        if (m.slots.every((x) => x.status === "ok")) loaded?.ok({ stream: m.stream, latency: m.latency });
      },
      block: (d) => { if (new DataView(d).getUint16(2, true) === stream) { inbox.push(d); wake?.(); } },
      fail,
    });
    const abort = () => fail(new Error("Render canceled."));
    o.signal?.addEventListener("abort", abort);
    try {
      const slots = o.chain ? o.chain.slots.map((s) => ({ ...s, bypass: false })) : await this.printSlots(t!);
      // The print cache (Leo 2026-11-29, speed recs 1 and 2): the dry input and the notes are read first, and a print
      // of this same chain with this same input comes from the browser's files without loading a plug-in. Outboard
      // gear plays in real time and is never kept; neither is a print too long to hold twice (about 11 minutes).
      const gearHere = slots.some((x) => x.plugin.startsWith("Hardware:"));
      let read = input, events = o.events, kept: Float32Array | null = null, key: string | null = null;
      if (!gearHere && total * 8 <= CACHE_MOST) {
        const inL = new Float32Array(frames), inR = new Float32Array(frames), evs: Uint8Array[] = [];
        const evAt = new Map<number, Uint8Array | null>();
        for (let pos = 0; pos < frames; pos += RENDER_BLOCK) {
          if (o.signal?.aborted) throw new Error("Render canceled.");
          const n = Math.min(RENDER_BLOCK, frames - pos), [a, b] = await o.read(pos, n);
          inL.set(a.subarray(0, n), pos); inR.set(b.subarray(0, n), pos);
          const ev = o.events?.(pos, n) ?? null;
          evAt.set(pos, ev ? ev.slice() : null);
          if (ev?.length) evs.push(new Uint8Array(new Int32Array([pos, ev.length]).buffer), ev);
        }
        read = async (pos, n) => {
          const l = new Float32Array(n), r = new Float32Array(n), k = Math.min(n, frames - pos);
          if (k > 0) { l.set(inL.subarray(pos, pos + k)); r.set(inR.subarray(pos, pos + k)); }
          return [l, r];
        };
        events = o.events ? (pos) => evAt.get(pos) ?? null : undefined;
        const versions = slots.map((x) => this.plugins.find((p) => p.id === x.plugin)?.version ?? "");
        key = await printKey({ v: 1, slots, versions, frames, total, timeline: o.timeline ?? 0, bpm: o.bpm ?? 120, sig: [o.sigNum ?? 4, o.sigDen ?? 4] }, [inL, inR, ...evs]);
        const hit = key ? await readPrint(key, total) : null;
        if (hit) {
          o.onLoaded?.();
          for (let pos = 0; pos < total; pos += RENDER_BLOCK) {
            const n = Math.min(RENDER_BLOCK, total - pos);
            await o.write(pos, hit.audio.slice(pos, pos + n), hit.audio.slice(total + pos, total + pos + n));
            o.onProgress?.(pos + n);
          }
          return { latency: hit.latency, late: 0 };
        }
        if (key) kept = new Float32Array(total * 2);
      }
      const ready = await new Promise<{ stream: number; latency: number }>((ok, no) => {
        const timer = setTimeout(() => no(new Error(`${BRIDGE_START} took too long to load the plug-ins.`)), 120_000);
        loaded = { ok: (v) => { clearTimeout(timer); ok(v); }, no: (e) => { clearTimeout(timer); no(e); } };
        if (failed) return loaded.no(failed);
        this.send({ t: "chain", track: id, trackName: `${o.chain?.name ?? t!.name} (render)`, project: this.project.id, projectName: this.project.name, rate: 48000, slots });
      });
      loaded = null;
      o.onLoaded?.();
      stream = ready.stream;
      this.post({ type: "render", stream, on: true });
      // The last `latency` frames come out after that much more input. Input goes on (the caller's silence past the
      // end) until every frame came back: a plug-in whose latency grows while it prints realigns, and the positions
      // it sent come round again (Chain::processBlock), the later copy wins (plugin-torture-test, AUPitch). Cap: 10 s.
      const end = total + Math.max(ready.latency, 10 * 48000);
      let sent = 0, got = 0;
      const next = () => new Promise<ArrayBuffer>((ok, no) => {
        const take = () => {
          if (failed) return no(failed);
          const d = inbox.shift();
          if (d) return ok(d);
          const timer = setTimeout(() => fail(new Error(`${BRIDGE_START} stopped sending audio back.`)), 30_000);
          wake = () => { clearTimeout(timer); wake = null; take(); };
        };
        take();
      });
      while (got < total) {
        while (sent < end && sent - got < RENDER_AHEAD * RENDER_BLOCK) {
          if (failed) throw failed;
          const n = Math.min(RENDER_BLOCK, end - sent), [l, r] = await read(sent, n);
          const ev = sent < frames ? events?.(sent, Math.min(n, frames - sent)) ?? null : null, ne = ev ? ev.length >> 3 : 0;
          const data = new ArrayBuffer(64 + n * 8 + ne * 8), dv = new DataView(data);
          dv.setUint8(0, 1); dv.setUint8(1, 2); dv.setUint16(2, stream, true);
          dv.setInt32(4, 1, true); dv.setInt32(8, sent, true); dv.setInt32(12, n, true);
          dv.setInt32(16, 1, true); // playing
          dv.setInt32(20, o.sigNum ?? 4, true); dv.setInt32(24, o.sigDen ?? 4, true); dv.setInt32(28, ne, true);
          dv.setFloat64(32, (o.timeline ?? 0) + sent, true); dv.setFloat64(40, o.bpm ?? 120, true);
          const audio = new Float32Array(data, 64, n * 2);
          audio.set(l); audio.set(r, n);
          if (ne) new Uint8Array(data, 64 + n * 8).set(ev!.subarray(0, ne * 8));
          this.worker?.postMessage({ type: "block", data } satisfies ToWorker, [data]);
          sent += n;
        }
        const d = await next(), dv = new DataView(d);
        const pos = dv.getInt32(8, true), n = dv.getInt32(12, true);
        if (pos > got) throw new Error(`${BRIDGE_START} skipped some audio.`);
        const audio = new Float32Array(d, 64, n * 2), keep = Math.min(n, total - pos);
        if (keep > 0) {
          const l = audio.slice(0, keep), r = audio.slice(n, n + keep);
          if (kept) { kept.set(l, pos); kept.set(r, total + pos); }
          await o.write(pos, l, r);
        }
        got = pos + n;
        o.onProgress?.(Math.min(got, total));
      }
      // With outboard gear in the chain: did any block miss its moment?
      const gear = (o.chain?.slots ?? t?.fx ?? []).some((x) => x.plugin.startsWith("Hardware:"));
      let late = 0;
      if (gear) {
        late = await new Promise<number>((ok) => {
          const r = this.renders.get(id);
          const timer = setTimeout(() => ok(0), 2000);
          if (r) r.late = (n) => { clearTimeout(timer); ok(n); };
          this.send({ t: "renderLate", track: id });
        });
      }
      if (kept && key && !late) void keepPrint(key, ready.latency, kept);
      return { latency: ready.latency, late };
    } finally {
      o.signal?.removeEventListener("abort", abort);
      this.renders.delete(id);
      if (stream >= 0) this.post({ type: "render", stream, on: false });
      this.send({ t: "unchain", track: id });
    }
  }

  /** A track's slots for a print: settings stored by hash come from the bucket first (fxstates.ts), plug-in
   *  automation (the lanes in Read) goes along at the print's timeline frames. */
  private printSlots(t: Track) {
    const renderAuto = this.model ? fxAutomation(this.model, t.id) : {};
    // Each plug-in as it plays now (Leo 2026-11-28, "its not what in togeda"): the live chain's settings, read
    // from the plug-in itself, so a patch loaded in its own window a moment ago prints too. Its kept parameter
    // values stay out then (the settings hold them). Saved settings only for a plug-in not playing here.
    const live = (key: string) => this.chains.get(t.id)?.slots.some((x) => x.key === key && x.status === "ok")
      ? this.slotState(t.id, key).then((r) => r.data || null, () => null) : Promise.resolve(null); // an empty blob: none
    return Promise.all(t.fx.map(async (s: FxSlot) => {
      const now = await live(s.key);
      return { key: s.key, plugin: s.plugin, bypass: fxOff(t, s), by: s.by, params: now !== null ? {} : s.params, auto: renderAuto[s.key] ?? {},
        state: now ?? (s.stateHash ? (await loadFxState(this.project.id, s.stateHash)) ?? s.state : s.state) };
    }));
  }

  /**
   * A copy of a track's (or Main's) chain for an export the app makes itself (exportRun): loaded beside the
   * playing one as render() loads its own, but fed by the app. Resolves with its track id once every plug-in is
   * ready; rejects naming a plug-in that isn't installed or doesn't load. unloadPrint lets it go.
   */
  async loadPrint(trackId: string, signal?: AbortSignal, chain?: { name: string; slots: RenderSlot[] }): Promise<string> {
    const t = chain ? null : this.model?.fxTracks().find((x) => x.id === trackId);
    if (!chain && !t) throw new Error("That track has no plug-ins.");
    if (this.state !== "ready") throw new Error(`${BRIDGE_START} isn't connected, so these plug-ins can't render.`);
    const id = `${RENDER}${this.nextRender++}:${trackId}`;
    // `chain`: plug-ins of no track (Render with Plug-in's), as render() takes them.
    const slots = chain ? chain.slots.map((s) => ({ ...s, bypass: false })) : await this.printSlots(t!);
    // The chain's print key (rec 12): with what goes in, the app keeps the print in the project's Print Cache.
    const versions = slots.map((x) => this.plugins.find((p) => p.id === x.plugin)?.version ?? "");
    const keyOf = freshPrints() ? Promise.resolve(null) : printKey({ v: 1, slots, versions }, []).catch(() => null);
    try {
      await new Promise<void>((ok, no) => {
        const timer = setTimeout(() => end(new Error(`${BRIDGE_START} took too long to load the plug-ins.`)), 120_000);
        const end = (e?: Error) => { clearTimeout(timer); signal?.removeEventListener("abort", abort); if (e) no(e); else ok(); };
        const abort = () => end(new Error("cancelled"));
        signal?.addEventListener("abort", abort);
        this.renders.set(id, {
          chain: (m) => {
            const bad = m.slots.filter((x) => x.status !== "ok" && x.status !== "loading");
            if (bad.length) return end(new Error(bad.map(notUsable).join("; ")));
            if (m.slots.every((x) => x.status === "ok")) end();
          },
          block: () => {},
          fail: (e) => end(e),
        });
        if (signal?.aborted) return abort();
        this.send({ t: "chain", track: id, trackName: `${chain?.name ?? t!.name} (render)`, project: this.project.id, projectName: this.project.name, rate: 48000, slots });
      });
    } catch (e) {
      this.unloadPrint(id);
      throw e;
    }
    const key = await keyOf;
    if (key) this.printKeys.set(id, key);
    return id;
  }
  /** A loaded print chain's key for the app's Print Cache (rec 12); null: not kept (fresh prints, no crypto). */
  printKeyOf(id: string): string | null { return this.printKeys.get(id) ?? null; }
  private printKeys = new Map<string, string>();
  unloadPrint(id: string) {
    this.printKeys.delete(id);
    this.renders.delete(id);
    this.send({ t: "unchain", track: id });
  }

  // ---------- Exports the app makes (bridge core/NativeExport.h, Leo 2026-11-30) ----------
  private exportJobs = new Map<number, { progress(p: number): void; done(m: ExportDone): void }>();
  private exportEarly = new Map<number, ExportDone>();
  /**
   * Renders an export in the app, from the project's folder into its Bounced Files: `body` is exportRun's
   * (bridge Bridge.cpp handleExport). Resolves with exportDone, error included ("cancelled" after the signal).
   */
  async exportRun(body: Record<string, unknown>, progress: (p: number) => void, signal?: AbortSignal): Promise<ExportDone> {
    const m = await this.request({ t: "exportRun", ...body }, 30_000);
    if (m.t === "exportDone") return m; // nothing started (files not in the folder yet)
    if (m.t !== "exportStarted") throw new Error(`${BRIDGE_START} sent something else.`);
    const job = m.job;
    const cancel = () => this.send({ t: "exportCancel", job });
    signal?.addEventListener("abort", cancel);
    if (signal?.aborted) cancel(); // canceled while the app was starting it
    try {
      return await new Promise<ExportDone>((ok) => {
        const early = this.exportEarly.get(job);
        if (early) { this.exportEarly.delete(job); return ok(early); }
        this.exportJobs.set(job, { progress, done: ok });
      });
    } finally {
      this.exportJobs.delete(job);
      signal?.removeEventListener("abort", cancel);
    }
  }
  /** Voice notes recorded by the app (rec 16, ../voice.ts AppVoice); null when it can't (not the window, an older app). */
  voice(): AppVoice | null {
    if (this.state !== "ready" || !this.can.has("voiceRecord")) return null;
    return {
      start: async (most) => {
        const m = await this.request({ t: "voiceStart", most }, 120_000); // the macOS microphone question waits for the person
        if (m.t !== "voiceStarted") throw new Error("Togeda couldn't start recording.");
      },
      level: async () => {
        const m = await this.request({ t: "voiceLevel" }, 5_000);
        return m.t === "voiceLevel" ? { level: m.level, secs: m.secs } : { level: 0, secs: 0 };
      },
      stop: async (keep) => {
        const m = await this.request({ t: "voiceStop", keep }, 10_000);
        if (m.t !== "voiceStopped" || !m.token) return null;
        const bytes = await this.openRead(m.token).finally(() => this.send({ t: "exportDiscard", tokens: [m.token] }));
        return { blob: new Blob([bytes as BlobPart], { type: "audio/mp4" }), secs: m.secs };
      },
    };
  }
  /**
   * A file the page can't decode (M4A, AAC, ALAC, CAF…) converted by the app with Apple's decoders (rec 9): sent
   * across a piece at a time, then the app's 24-bit FLAC of it read back, named like the file. Null when the app
   * can't (not the window, an older app, a format Apple's decoders don't read either).
   */
  async convertAudio(file: File): Promise<File | null> {
    if (this.state !== "ready" || !this.can.has("audioConvert") || !this.projectId || file.size > 2e9) return null;
    const PIECE = 4 << 20;
    let job = 0;
    try {
      for (let offset = 0; offset < file.size || offset === 0;) {
        const bytes = new Uint8Array(await file.slice(offset, offset + PIECE).arrayBuffer());
        const m = await this.request({ t: "audioConvert", project: this.projectId, job, name: file.name.slice(0, 200), offset, size: file.size, data: toBase64(bytes) }, 300_000);
        if (m.t !== "audioConverted") return null;
        job = m.job;
        offset += bytes.length;
        if (!m.token) { if (!bytes.length) return null; continue; }
        const out = await this.openRead(m.token);
        this.send({ t: "exportDiscard", tokens: [m.token] });
        return new File([out as BlobPart], `${file.name.replace(/\.[^.]*$/, "")}.flac`, { type: "audio/flac" });
      }
    } catch { /* not converted: the page says it can't read the file */ }
    return null;
  }
  /**
   * Save to Computer in the window (rec 14): the app copies the project's sound into Bounced Files and shows it
   * in the Finder. Its new name, or null when the app can't (not the window, an older app, not in the folder yet).
   */
  async exportCopy(hash: string, name: string): Promise<string | null> {
    if (this.state !== "ready" || !this.can.has("exportCopy") || !this.projectId) return null;
    const m = await this.request({ t: "exportCopy", project: this.projectId, hash, name }, 120_000).catch(() => null);
    if (m?.t !== "exportCopied") return null;
    this.send({ t: "exportReveal", token: m.token });
    return m.name;
  }
  /**
   * An AAF's linked audio file read from disk by the app (rec 15): the Blob, or a sentence why not (not on this
   * computer, not audio); null when the app can't (not the window, an older app).
   */
  async linkedRead(url: string): Promise<Blob | string | null> {
    if (this.state !== "ready" || !this.can.has("linkedRead") || !this.projectId) return null;
    const m = await this.request({ t: "linkedRead", project: this.projectId, url }, 10_000).catch((e: unknown) => String((e as Error)?.message ?? e));
    if (typeof m === "string") return m;
    if (m.t !== "linkedFile") return null;
    return new Blob([await this.openRead(m.token) as BlobPart]);
  }
  /**
   * Beats, hits or levels of a project's file found in the app (bridge core/Analyze.h, rec 11), natively from
   * the project's Audio Files. Null when the app can't: an older app, not the window, the file not in the folder.
   */
  async analyze(hash: string, what: "beats" | "hits" | "levels", ch?: number | null): Promise<Extract<BridgeMessage, { t: "analyzed" }> | null> {
    if (this.state !== "ready" || !this.can.has("analyze") || !this.projectId) return null;
    try {
      const m = await this.request({ t: "analyze", project: this.projectId, hash, what, ...(ch != null && ch >= 0 ? { ch } : {}) }, 300_000);
      return m.t === "analyzed" ? m : null;
    } catch { return null; }
  }
  /** A piece of an export the page made, into Bounced Files (bridge Bridge.cpp exportSave). */
  async exportSave(piece: { project: string; folder?: string; fresh?: boolean; name: string; offset: number; size: number; data: string }):
    Promise<{ folder?: string; done?: boolean; name?: string; token?: string }> {
    const m = await this.request({ t: "exportSave", ...piece }, 60_000);
    if (m.t !== "exportSaved") throw new Error(`${BRIDGE_START} didn't save it.`);
    return m;
  }
  /** A text file beside an export in Bounced Files (Session info.txt). */
  async exportNote(project: string, folder: string, name: string, text: string): Promise<void> {
    await this.request({ t: "exportNote", project, folder, name, text }, 10_000);
  }

  /** Process Clip: a plug-in of its own, loaded but not playing, for its card and window. Returns its track id (key "p"). */
  openProcess(plugin: string, state: string | null, params: Record<string, number>, name: string): string {
    const id = `${PROCESS}${this.nextRender++}`;
    this.send({ t: "chain", track: id, trackName: name, project: this.project.id, projectName: this.project.name, rate: 48000,
      slots: [{ key: "p", plugin, bypass: false, state, by: "", params }] });
    return id;
  }
  closeProcess(id: string) {
    this.send({ t: "unchain", track: id });
    this.chains.delete(id);
    this.params.delete(`${id}|p`);
    this.stateWaiting.delete(id);
  }
  /** The process plug-in's settings now: base64 and its parameter values. */
  processState(id: string): Promise<{ data: string; params: { id: string; v: number }[] }> {
    return new Promise((ok, no) => {
      const timer = setTimeout(() => { this.stateWaiting.delete(id); no(new Error(`${BRIDGE_START} didn't send the plug-in's settings.`)); }, 15_000);
      this.stateWaiting.set(id, (s) => { clearTimeout(timer); ok(s); });
      this.send({ t: "state", track: id, key: "p" });
    });
  }
  /** Goes up when a process plug-in's settings change (its card or its window). */
  processRev = 0;
  private stateWaiting = new Map<string, (s: { data: string; params: { id: string; v: number }[] }) => void>();

  // Collaborators' parameter changes reach running plug-ins as they happen.
  // A slot that has just started gets every value again (it may have loaded
  // with values older than the project's).
  /**
   * Plug-in automation to the running chains: a slot's lanes when they
   * change. A parameter whose lane stops playing gets its own value back
   * (syncValues sends it again).
   */
  private syncAuto(model: Model, chains: Map<string, string>) {
    this.lastModel = model;
    for (const t of model.fxTracks()) {
      if (!chains.has(t.id)) continue;
      const auto = fxAutomation(model, t.id);
      for (const s of t.fx) {
        const k = `${t.id}|${s.key}`, all = auto[s.key] ?? {}, json = JSON.stringify(Object.keys(all).filter((id) => this.heldFx.has(`${k}|${id}`))) + autoJson(all);
        // A held parameter's lane stays out (my hand has it), but its moves still aren't the project's.
        const lanes = Object.fromEntries(Object.entries(all).filter(([id]) => !this.heldFx.has(`${k}|${id}`)));
        const was = this.automated.get(k), now = new Set(Object.keys(all));
        for (const id of was ?? []) if (!now.has(id)) delete this.values.get(k)?.[id];
        if (now.size) this.automated.set(k, now); else this.automated.delete(k);
        if (this.autoSent.get(k) === json) continue;
        this.autoSent.set(k, json);
        this.send({ t: "auto", track: t.id, key: s.key, lanes });
      }
    }
  }

  private syncValues(model: Model) {
    const running = new Set<string>();
    for (const t of model.fxTracks()) {
      const chain = this.chains.get(t.id);
      for (const s of t.fx) {
        const k = `${t.id}|${s.key}`;
        if (chain?.slots.find((x) => x.key === s.key)?.status !== "ok") continue;
        running.add(k);
        const have = this.values.get(k) ?? this.values.set(k, {}).get(k)!;
        for (const [id, v] of Object.entries(s.params)) {
          if (have[id] !== undefined && Math.abs(have[id] - v) < 1e-6) continue;
          have[id] = v;
          this.send({ t: "set", track: t.id, key: s.key, id, v });
        }
      }
    }
    for (const k of this.values.keys()) if (!running.has(k)) this.values.delete(k);
  }

  /** Every track's engine link that plays through its chain now ({track id: link}), for the app's native engine (../native.ts). */
  liveLinks(): Record<string, number> {
    return Object.fromEntries([...this.links].filter(([, k]) => this.on.has(k)));
  }

  /** The engine link a track plays through, or -1 to play its clips dry. */
  linkOf(trackId: string): number {
    const k = this.links.get(trackId);
    return k !== undefined && this.on.has(k) ? k : -1;
  }

  // A link is on when the bridge runs at least one plug-in of its chain. A
  // stopped one counts: it passes its sound lined up, as bypass does.
  private syncLinks() {
    if (!this.mod) return;
    const want = new Set<number>();
    if (this.state === "ready")
      for (const [track, k] of this.links)
        if (this.chains.get(track)?.slots.some((s) => s.status === "ok" || s.status === "stopped")) want.add(k);
    for (let k = 0; k < LINKS; k++) {
      const on = want.has(k);
      if (on !== this.on.has(k)) {
        const latency = [...this.chains.entries()].find(([t]) => this.links.get(t) === k)?.[1].latency ?? 0;
        this.mod._daw_bridge_set(k, on ? 1 : 0, 14400 + latency);
        on ? this.on.add(k) : this.on.delete(k);
      }
    }
  }

  requestParams(track: string, key: string) { this.send({ t: "params", track, key }); }
  /** A device's meters are on screen (or not): the bridge sends its levels while on, and its spectrum and correlation when asked. */
  meter(track: string, key: string, on: boolean, spectrum = false, stereo = false) {
    const k = `${track}|${key}`;
    if (on && !this.levels.has(k)) this.levels.set(k, []);
    if (!on) this.levels.delete(k);
    this.send({ t: "meter", track, key, on, spectrum, stereo });
  }
  /** The levels of the block playing now on a device's track, or null when nothing of it is playing. */
  levelNow(track: string, key: string): Level | null {
    const list = this.levels.get(`${track}|${key}`), link = this.links.get(track), mod = this.mod;
    if (!list?.length || link === undefined || !mod || !this.on.has(link)) return null;
    // The engine's link (daw::BridgeLink): epoch at word 1, the stream position playing now at word 8.
    const w = new Int32Array(mod.HEAPU8.buffer, mod._daw_bridge_links() + link * mod._daw_bridge_link_size(), 9);
    const epoch = w[1], pos = w[8], now = performance.now();
    // Stopped: the position stands still, and the meters fall.
    const seen = this.seen.get(link);
    if (!seen || seen.pos !== pos) this.seen.set(link, { pos, at: now });
    else if (now - seen.at > 150) return null;
    for (let i = list.length - 1; i >= 0; i--) {
      const l = list[i];
      if (l.epoch === epoch && pos >= l.pos && pos < l.pos + l.frames) return l;
    }
    return null;
  }
  /** Returns the parameter's id, for the project. */
  setParam(track: string, key: string, i: number, v: number): string | null {
    const k = `${track}|${key}`;
    const p = this.params.get(k)?.find((x) => x.i === i);
    if (p) {
      p.v = v;
      (this.values.get(k) ?? this.values.set(k, {}).get(k)!)[p.id] = v;
    }
    this.send({ t: "set", track, key, i, v });
    return p?.id ?? null;
  }
  /** A parameter by its id, as a MIDI mapping moves it (the page may not have its list). */
  setParamById(track: string, key: string, id: string, v: number) {
    const k = `${track}|${key}`;
    const p = this.params.get(k)?.find((x) => x.id === id);
    if (p) p.v = v;
    (this.values.get(k) ?? this.values.set(k, {}).get(k)!)[id] = v;
    this.send({ t: "set", track, key, id, v });
  }
  /** This page takes the MIDI controllers (a click in it). */
  /** The track whose instrument plays what the controllers play (pick 1), or none. */
  /** Tracks I'm touching (selected, played from my controller) and tracks with their plug-in window open run with a
   *  short lead, so a knob, preset or note there is heard almost at once (Leo 2026-11-29, live edits; Logic's live
   *  track), and so do the plug-ins they play or send into (below: the tracks a track's sound goes through, itself
   *  included), so a fader into Main's or a return's plug-in is heard at once too (live edits 2). In Native the app
   *  leads them (an app that can); in Browser this page's worker does, from the round trips it measures (live edits 3).
   *  Sent only when it changes. */
  focus(tracks: (string | null)[], below: (track: string) => Set<string> = (t) => new Set([t])) {
    if (this.state !== "ready") { this.focusSent = ""; return; }
    const touched = new Set(tracks.filter((t): t is string => !!t));
    for (const e of this.editors) touched.add(e.split("|")[0]);
    const ids = new Map<string, string[]>();
    for (const t of touched) for (const d of below(t)) if (!ids.has(d)) ids.set(d, [...below(d)].filter((x) => x !== d));
    const native = this.nativeOnNow;
    if (native && !this.can.has("liveTrack")) { this.focusSent = ""; return; }
    // Browser: each track's tracks below count too (an Output changed between two touched tracks).
    const sig = native ? "n:" + [...ids.keys()].sort().join("|")
      : "b:" + [...ids].map(([t, b]) => `${t}>${[...b].sort().join(",")}`).sort().join("|");
    if (sig === this.focusSent) return;
    if (native && this.focusSent.startsWith("b:")) this.post({ type: "focus", tracks: [] });
    if (!native && this.focusSent.startsWith("n:")) this.send({ t: "nativeFocus", tracks: [] });
    this.focusSent = sig;
    if (native) this.send({ t: "nativeFocus", tracks: [...ids.keys()] });
    else this.post({ type: "focus", tracks: [...ids].map(([track, b]) => ({ track, below: b })) });
  }
  private focusSent = "";
  midiThru(track: string | null) { if (this.state === "ready" && track !== this.thru) { this.thru = track; this.send({ t: "midiThru", track }); } }
  private thru: string | null = null;
  midiFocus() { if (this.state === "ready" && !this.midiMine) this.send({ t: "midiFocus" }); }
  /** Switches a port on or off for Togeda; Bridge remembers it on this computer. */
  midiSet(port: string, dir: "in" | "out", on: boolean) { this.send({ t: "midiSet", port, dir, on }); }

  // ---- Outboard gear (bridge core/Hardware.h) ----
  /** The Audio menu's Hardware Interface: "" picks the first interface with inputs and outputs. */
  hwPick(id: string) { this.send({ t: "hwPick", id }); }
  /** Calibrate in Native: the interface's round trip, a click out of Out 1-2 back into In 1-2 through a cable. */
  hwCalibrate(out = 0, inPair = 0) {
    this.hwCalibration = { state: "running" };
    this.send({ t: "hwCalibrate", out, in: inPair });
    this.onChange();
  }
  hwCalibration: { state: "idle" | "running" } | { state: "done"; frames: number } | { state: "error"; text: string } = { state: "idle" };
  /** Use the gear of a hardware plug-in set up on another Mac on this one. */
  hwHere(track: string, key: string) { this.send({ t: "hw", track, key, op: "here" }); }
  /** A Hardware Instrument's MIDI port ("" none). */
  hwPort(track: string, key: string, port: string) { this.send({ t: "hw", track, key, op: "port", port }); }
  /** Ping: the round trip through the gear, which becomes its Delay. */
  hwPing(track: string, key: string) {
    this.hwPings.set(`${track}|${key}`, { busy: true });
    this.send({ t: "hw", track, key, op: "ping" });
    this.onChange();
  }
  /** Feedback to a controller: one or more complete messages. */
  midiOut(port: string, d: number[]) { if (this.midiMine) this.send({ t: "midiOut", port, d }); }
  openEditor(track: string, key: string) { this.send({ t: "editor", track, key }); }
  rescan() { this.send({ t: "scan" }); }

  // Settings go into the project a moment after the last change (one write, not one per knob step).
  private saveSoon(track: string, key: string) {
    const k = `${track}|${key}`;
    clearTimeout(this.stateTimers.get(k));
    this.stateTimers.set(k, window.setTimeout(() => {
      this.stateTimers.delete(k);
      this.send({ t: "state", track, key });
    }, 1500));
  }

  /** The first plug-in still loading on Togeda Bridge, if any (a chain it hasn't answered counts too). */
  private loadingSlot(): { track: string; plugin?: string } | null {
    for (const id of this.sent.keys()) {
      const c = this.chains.get(id);
      if (!c) return { track: id };
      const s = c.slots.find((x) => x.status === "loading");
      if (s) return { track: id, plugin: s.name ?? s.plugin };
    }
    return null;
  }

  /** Reload on a card whose plug-in stopped working: Togeda Bridge makes a new one from the project's settings (sent first). */
  reload(track: string, key: string) {
    this.sent.delete(track);
    if (this.lastSync) this.sync(...this.lastSync);
    this.send({ t: "reload", track, key });
  }

  /** Safe mode on (plug-ins off for this song), or off: load them again, and the crash count starts over. */
  setSafe(on: boolean) {
    this.safeAsk = null;
    if (on === this.safe) return this.onChange();
    this.safe = on;
    if (!on) { this.retried = true; if (this.project.id) writeCrash(this.project.id, null); }
    if (this.lastSync) this.sync(...this.lastSync);
    this.onChange();
  }
  /** The bar's Keep Off: plug-ins stay off, the question goes away. */
  keepSafe() { this.safeAsk = null; this.onChange(); }

  /** Silent plug-ins sleep, or always run (some make sound from silence, like noise or tape hiss). */
  setSleep(on: boolean) {
    this.sleepSilent = on;
    try { localStorage.setItem(SLEEP_KEY, on ? "1" : "0"); } catch { /* private window: this tab only */ }
    if (this.state === "ready") this.send({ t: "sleep", on });
    this.onChange();
  }

  /** The plug-ins that cost the most CPU while playing, heaviest first (the Audio menu). */
  heaviestList(n: number): { track: string; key: string; name: string; load: number }[] {
    const out: { track: string; key: string; name: string; load: number }[] = [];
    for (const [k, load] of this.slotLoad) {
      const [track, key] = k.split("|");
      const s = this.chains.get(track)?.slots.find((x) => x.key === key);
      if (s && s.status === "ok") out.push({ track, key, name: s.name ?? s.plugin, load });
    }
    return out.sort((a, b) => b.load - a.load).slice(0, n);
  }

  /** A track's plug-in that took the most CPU while playing, by name, for the dropout log. */
  heaviest(track: string): string | undefined {
    let best: { key: string; load: number } | undefined;
    for (const [k, load] of this.slotLoad) {
      const [t, key] = k.split("|");
      if (t === track && (!best || load > best.load)) best = { key, load };
    }
    const s = best && this.chains.get(track)?.slots.find((x) => x.key === best.key);
    return s ? (s.name ?? s.plugin) : undefined;
  }

  /** One line per measure, for the panel and for benchmarks. */
  /** The link numbers for the Togeda Bridge menu, or null before any audio went through it. */
  stats() {
    const ls = this.linkStats.filter((l) => l.blocks > 0 || l.dropouts > 0);
    if (!ls.length) return null;
    const med = (a: number[]) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
    const ahead = ls.map((l) => l.minAheadMs).filter((x) => x >= 0);
    const b = this.bridgeStats;
    return {
      rtt50: med(ls.map((l) => l.rtt50)), rtt95: Math.max(...ls.map((l) => l.rtt95)), rttMax: Math.max(...ls.map((l) => l.rttMax)),
      dropouts: ls.reduce((a, l) => a + l.dropouts, 0), warmup: ls.reduce((a, l) => a + l.warmup, 0),
      ahead: ahead.length ? Math.min(...ahead) : null,
      cpu: b ? b.cpu : null, load: b ? b.tracks.reduce((a, t) => a + t.load, 0) : null, chains: b ? b.tracks.length : 0,
      resets: b ? b.tracks.reduce((a, t) => a + (t.resets ?? 0), 0) : 0, net: b?.net ?? null,
      late: b ? b.tracks.reduce((a, t) => a + (t.late ?? 0), 0) : 0,
      outMBs: this.traffic.sentKBs / 1024, backMBs: this.traffic.recvKBs / 1024,
    };
  }

  /** The same numbers as text lines (panel.ts and scripts/bridge-e2e.mjs). */
  summary(): string[] {
    const s = this.stats();
    if (!s) return [];
    const lines = [
      `Round trip ${s.rtt50.toFixed(1)} ms median, ${s.rtt95.toFixed(1)} ms p95, ${s.rttMax.toFixed(1)} ms max`,
      `Dropouts ${s.dropouts} (gaps since Play), start-up ${s.warmup}`,
    ];
    if (s.ahead !== null) lines.push(`Headroom: processed audio at least ${s.ahead.toFixed(0)} ms ahead of playback`);
    if (s.cpu !== null) lines.push(`${BRIDGE_START} CPU ${s.cpu.toFixed(0)}% of one core, plug-ins ${(s.load! * 100).toFixed(1)}% of real time (${s.chains} chains)`);
    if (s.cpu !== null && s.net !== null) lines.push(`Of that: streaming ${s.net.toFixed(1)}%, the app and plug-in windows ${Math.max(0, s.cpu - s.load! * 100 - s.net).toFixed(1)}%`);
    if (s.late) lines.push(`${BRIDGE_START} fell behind: skipped ${s.late} late block${s.late === 1 ? "" : "s"} in the last second to catch up`);
    if (s.resets) lines.push(`Plug-ins reset ${s.resets} time${s.resets === 1 ? "" : "s"} in the last second (play, seek or edit)`);
    lines.push(`Traffic ${s.outMBs.toFixed(1)} MB/s out, ${s.backMBs.toFixed(1)} MB/s back`);
    return lines;
  }
}

const reachable = async () => {
  const access = await localAccess();
  return probe(BRIDGE_URL, access);
};

/** Whether Togeda Bridge answers at url. While Chrome's prompt may be open the
 *  socket waits for the answer, so the probe does too, and gives up when the
 *  site is blocked. */
function probe(url: string, access: PermissionStatus | null): Promise<boolean> {
  return new Promise((resolve) => {
    let ws: WebSocket;
    try { ws = new WebSocket(url); } catch { resolve(false); return; } // Safari: ws:// from https throws
    const blocked = () => { if (access?.state === "denied") done(false); };
    const done = (ok: boolean) => {
      clearTimeout(timer);
      access?.removeEventListener("change", blocked);
      ws.onmessage = ws.onerror = ws.onclose = null;
      ws.close();
      resolve(ok);
    };
    const timer = setTimeout(() => done(false), access?.state === "prompt" ? ASKING_MS : PROBE_MS);
    access?.addEventListener("change", blocked);
    ws.onmessage = (e) => done(typeof e.data === "string" && e.data.includes('"hello"'));
    ws.onerror = () => done(false);
    ws.onclose = () => done(false);
  });
}

/** While Chrome may still ask: what the prompt is and what to choose. */
export function askingText(): string {
  const b = /Edg\//.test(navigator.userAgent) ? "Edge" : "Chrome";
  return `If ${b} asks whether Togeda may find apps on this device, choose Allow: that's how it reaches ${BRIDGE}.`;
}

/** What to do when Chrome blocks the site from reaching apps on this device. */
export function blockedText(): string {
  const b = /Edg\//.test(navigator.userAgent) ? "Edge" : "Chrome";
  return `${b} blocks Togeda from finding apps on this device, so it can't reach ${BRIDGE}. To allow it, click the icon left of the address bar, choose Site settings, and set “Apps on device” (in older versions “Local network access”) to Allow.`;
}

function loadPairing(): { id: string; token: string } | null {
  try {
    const p = JSON.parse(localStorage.getItem(STORE) ?? "null");
    return p && typeof p.id === "string" && typeof p.token === "string" ? p : null;
  } catch { return null; }
}

function browserName(): string {
  const ua = navigator.userAgent;
  const b = /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : isSafari() ? "Safari" : "Browser";
  return `${b} on ${/Mac/.test(ua) ? "Mac" : /Win/.test(ua) ? "Windows" : "this computer"}`;
}
