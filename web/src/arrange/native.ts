// Native playback (Togeda for Mac, Leo 2026-11-08 "do 6", phase 1; always on
// in the window since B1, 2026-11-30, with no Playback Engine switch): Native plays the
// song through the app's own engine (bridge core/NativeEngine.h, the same C++
// engine as ./engine.ts's Wasm, compiled for the Mac) instead of the web view's.
// The page keeps the song: ./engine.ts still writes each snapshot and hands
// it here with which engine source is which file, and sends transport and
// fader drags here instead of to its Wasm engine, which stays stopped. The
// playhead and meters come back 20 times a second; between them the playhead
// moves on at 48 kHz, as the engine does.
//
// Plug-in tracks (phase 2) play through the window's own chains in the app,
// the ones its plug-in windows and knobs already reach: the song carries which
// engine link is which track's chain. Audio comes from the song's folder
// (../songFolder.ts), so a file not copied there yet plays silent.

import type { BridgeClient } from "./bridge/client";
import type { RenderSpec } from "./warp";

const RATE = 48000;
/** Buffer Size in Native (Leo 2026-11-09): what the Audio menu offers, in samples; the output may allow fewer. */
export const BUFFER_SIZES = [64, 128, 256, 512, 1024, 2048];

export interface NativeOut {
  /** sources: [engine source id, sha256 or render key]; renders: how each render key is made from its file. */
  song(bytes: Uint8Array, sources: [number, string][], renders: RenderSpec[]): void;
  /** The tempo and signature where play starts (the plug-ins' host tempo). */
  tempo(bpm: number, num: number, den: number): void;
  play(from: number): void;
  stop(): void;
  did(playing: boolean, at: number): void;
  loop(on: boolean, start: number, end: number): void;
  live(i: number, what: number, v: number): void;
  playing(): boolean;
  position(): number;
  /** Peak since the last read, linear; -1 is Main. */
  peak(i: number): number;
  /** Main's loudness while playing (as Engine.loudness); reset starts integrated and true peak again. */
  loudness(reset: boolean): { momentary: number; shortTerm: number; integrated: number; truePeak: number };
  mono(on: boolean): void;
}

function base64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

export class BridgePlayback implements NativeOut {
  private loopOn = false;
  private loopStart = 0;
  private loopEnd = 0;
  private cmd: { playing: boolean; from: number; at: number } | null = null;
  private bpm = 120;
  private sig: [number, number] = [4, 4];
  constructor(private bridge: BridgeClient) {}

  song(bytes: Uint8Array, sources: [number, string][], renders: RenderSpec[]) {
    // links: which track's chain each engine link in the snapshot is (the app wires its own chains to them);
    // renders: warped clips' renders, which the app makes itself from the song's files with the same code.
    this.bridge.send({ t: "nativeSong", snap: base64(bytes), sources, links: this.bridge.liveLinks(), renders });
  }
  tempo(bpm: number, num: number, den: number) {
    this.bpm = bpm;
    this.sig = [num, den];
  }
  play(from: number) {
    this.cmd = { playing: true, from, at: performance.now() };
    this.bridge.send({ t: "nativePlay", from, bpm: this.bpm, num: this.sig[0], den: this.sig[1] });
  }
  stop() {
    this.cmd = { playing: false, from: this.position(), at: performance.now() };
    this.bridge.send({ t: "nativeStop" });
  }
  /** Play or Stop the app already did on a key (./appKeys.ts): the same as asking, without sending it again. */
  did(playing: boolean, at: number) {
    this.cmd = { playing, from: at, at: performance.now() };
  }
  loop(on: boolean, start: number, end: number) {
    this.loopOn = on;
    this.loopStart = start;
    this.loopEnd = end;
    this.bridge.send({ t: "nativeLoop", on, start, end });
  }
  live(i: number, what: number, v: number) {
    this.bridge.send({ t: "nativeLive", i, what, v });
  }
  /** Until the app has answered a command, what was asked, so the transport doesn't flicker back. */
  // Only a state that says what was asked settles it: a Play that waits for its first pages and plug-in blocks
  // sends nothing (or its stopped state) for a while, and taking that read as stopped and back at the old
  // place, then playing again (Leo 2026-11-28, "playhead on start glitching").
  private settled(): boolean {
    const st = this.bridge.nativeState;
    if (this.cmd && st.at > this.cmd.at + 30 && st.playing === this.cmd.playing && (!st.playing || this.fromHere(st.pos))) this.cmd = null;
    if (this.cmd && performance.now() - this.cmd.at > 4000) this.cmd = null; // the app never did it: what it says wins
    return !this.cmd;
  }
  /** A playing state from this Play, not from before it (a locate while playing): just past its place, or inside the loop. */
  private fromHere(pos: number): boolean {
    const from = this.cmd!.from;
    if (pos >= from - RATE * 0.05 && pos < from + RATE * 3) return true;
    return this.loopOn && this.loopEnd > this.loopStart && pos >= this.loopStart && pos < this.loopEnd && from >= this.loopStart - RATE * 0.05;
  }
  playing(): boolean { return this.settled() ? this.bridge.nativeState.playing : this.cmd!.playing; }
  position(): number {
    if (!this.settled()) return this.cmd!.from;
    const st = this.bridge.nativeState;
    if (!st.playing) return st.pos;
    let pos = st.pos + ((performance.now() - st.at) / 1000) * RATE;
    if (this.loopOn && this.loopEnd > this.loopStart && st.pos < this.loopEnd && pos >= this.loopEnd)
      pos = this.loopStart + ((pos - this.loopEnd) % (this.loopEnd - this.loopStart));
    return pos;
  }
  loudness(reset: boolean) {
    if (reset) this.bridge.send({ t: "nativeLoudReset" });
    const [momentary, shortTerm, integrated, truePeak] = this.bridge.nativeLoud;
    return { momentary, shortTerm, integrated, truePeak };
  }
  mono(on: boolean) { this.bridge.send({ t: "nativeMono", on }); }
  peak(i: number): number {
    const k = i < 0 ? this.bridge.nativeMain : i;
    const p = this.bridge.nativePeaks[k] ?? 0;
    this.bridge.nativePeaks[k] = 0;
    return p;
  }
}
