// Audio menu in the info bar (Leo 2026-10-28: Audio as an icon there): latency mode (Low or Safe, ../latency.ts), the
// output latency the browser reports, the dropouts heard while playing with where and why (../dropouts.ts), long files
// playing from disk (../streamer.ts), a warning when the output device is not at 48 kHz, and the MIDI controllers
// Togeda Bridge sees (../midi, MIDI Map mode). Text is short (Leo 2026-11-10, "suppose user know details"): settings
// and numbers, plus a line only where something needs doing; the guide explains the rest.

import { useEffect, useState } from "react";
import { Button, Dialog, DialogTrigger, Popover } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, popPanel, Push, Seg, segItem, segOn, Tip } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { BACKOFF_EVENTS, BACKOFF_WINDOW_MS, ENGINE_RATE, HIGH_LATENCY_MS } from "../latency";
import { useApp } from "./ctx";
import { missingPlugins, songPluginCount } from "../missingPlugins";
import { RECORDING } from "../features";
import { isMac, keyLabel } from "../keys";
import { dropText } from "../dropouts";
import { BRIDGE, PLUGINS_HERE } from "../bridge/name";
import { inApp } from "../../app";
import { BUFFER_SIZES } from "../native";
import type { NativeOutInfo } from "../bridge/messages";
import { HardwareInterface } from "./Hardware";

const khz = (r: number) => `${(r / 1000).toFixed(r % 1000 ? 1 : 0)} kHz`;
/** Native's buffer in ms at the device's rate. */
const bufMs = (o: NativeOutInfo) => (o.rate > 0 ? (o.buffer / o.rate) * 1000 : 0);
/** Native's whole output latency: the buffer and the device's own. */
const outMs = (o: NativeOutInfo) => bufMs(o) + o.deviceMs;

/** The info bar's Audio button: the gauge and the latency it reads, opening the menu upward. */
export function AudioMenu() {
  const app = useApp();
  const a = app.audio(), nout = app.act.nativeOut();
  const ms = a.baseMs !== null && a.outputMs !== null ? ` · ${(a.baseMs + a.outputMs).toFixed(1)} ms` : "";
  const what = nout ? `Buffer Size ${nout.buffer} · ${outMs(nout).toFixed(1)} ms` : a.started ? `${a.mode === "low" ? "Low" : "Safe"}${ms}` : "";
  return (
    <DialogTrigger>
      {/* Just the icon, as its neighbours in the info bar (Leo 2026-10-28); pointing at it names it with the latency. */}
      <Tip text={`Audio: latency${what ? ` (${what})` : ""}, output device and MIDI controllers`}><Button id="audio-toggle" aria-label="Audio"
        className="size-ctl-xs p-0 border-0 rounded-2 bg-transparent text-text2 inline-flex items-center justify-center hover:bg-white/6 hover:text-text data-pressed:bg-ctl">
        <Icon name="gauge" />
      </Button></Tip>
      <Popover placement="top end" offset={6} containerPadding={8}
        className={cx("w-[300px] text-base leading-[1.35]", popPanel)}>
        <Dialog id="audio-menu" aria-label="Audio" className="outline-none p-3.5 flex flex-col gap-3"><AudioBody /></Dialog>
      </Popover>
    </DialogTrigger>
  );
}

/**
 * The Togeda window always plays through Native (B1, Leo 2026-11-30): only when
 * it couldn't start does the browser engine play, and this says why.
 */
function NativeProblem() {
  const app = useApp();
  const why = app.act.nativeWhy();
  if (why === null) return null;
  return (
    <section id="native-problem" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <div className="flex items-center gap-2">
        <span className="flex-1 text-yellow">Native couldn't start: {why}</span>
        <Push small data-try-native onPress={() => app.act.setPlaybackEngine("native")}>Try Native</Push>
      </div>
    </section>
  );
}

/**
 * Recording's latency (rec 4 of the recording page): a take from the input
 * moves back by the round trip; Calibrate measures it through a loop-back
 * cable instead of trusting the browser's estimate.
 */
function RecordLatency() {
  const app = useApp();
  const c = app.act.calibration();
  const source = c.source === "calibrated" ? "calibrated" : c.source === "estimate" ? "the browser's estimate" : "a guess";
  return (
    <section id="record-latency" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <div className="flex items-center gap-2">
        <span className="flex-1 font-medium">Recording</span>
        <Push small data-calibrate isDisabled={c.state === "running" || app.audio().recording} onPress={() => app.act.calibrate()}>
          {c.state === "running" ? "Calibrating…" : "Calibrate"}
        </Push>
      </div>
      {c.takeMs !== null && <p className="m-0 text-text2">Takes move back {c.takeMs.toFixed(1)} ms, {source}.</p>}
      <p className="m-0 text-text2">To calibrate, cable an output to an input and turn your speakers down.</p>
      {/* Done needs no line: the one above says "calibrated". */}
      <p data-calibration={c.state} className="m-0 text-yellow" hidden={c.state === "idle" || c.state === "running" || c.state === "done"}>
        {c.state === "no-signal" && "No sound came back: check the cable and the input."}
        {c.state === "unreliable" && "Readings didn't agree: turn off input effects and try again."}
        {c.state === "error" && `Couldn't calibrate: ${c.text}`}
      </p>
    </section>
  );
}

function AudioBody() {
  const app = useApp();
  useSignal(app.ui);
  // Live numbers while the menu is open.
  const [, tick] = useState(0);
  useEffect(() => { const t = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(t); }, []);
  const a = app.audio();
  const nout = app.act.nativeOut();
  const total = a.baseMs !== null && a.outputMs !== null ? a.baseMs + a.outputMs : null;
  if (nout) return <NativeBody out={nout} />;
  return (
    <>
      <div className="flex items-center gap-2">
        <span className="flex-1 font-medium">Latency</span>
        <Seg role="group" aria-label="Latency">
          {(["low", "safe"] as const).map((m) => (
            <Button key={m} data-mode={m} isDisabled={a.recording} aria-pressed={a.mode === m}
              className={cx(segItem, a.mode === m && segOn, "disabled:opacity-40")} onPress={() => app.act.setLatency(m)}>
              <span className="lbl">{m === "low" ? "Low" : "Safe"}</span>
            </Button>
          ))}
        </Seg>
      </div>
      <NativeProblem />
      {a.backedOff !== null && a.mode === "safe" && (
        <p id="audio-backed-off" className="m-0 text-sm text-yellow">
          Switched to Safe at {new Date(a.backedOff).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })} after
          {BACKOFF_EVENTS} dropouts in {BACKOFF_WINDOW_MS / 1000} s.
        </p>
      )}
      <dl id="audio-status" className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
        <dt className="text-text2">Output latency</dt>
        <dd className="m-0" data-field="latency">
          {total === null ? "Shown once audio plays" : `${total.toFixed(1)} ms`}
          {total !== null && <span className="text-text3"> ({a.baseMs!.toFixed(1)} buffer + {a.outputMs!.toFixed(1)} device)</span>}
        </dd>
        <dt className="text-text2">Dropouts</dt>
        <dd className="m-0" data-field="dropouts">{app.drops.list.length ? `${app.drops.total()} while playing`
          : a.dropouts === null ? (a.started ? "None from plug-ins (not reported by this browser)" : "–") : "None while playing"}</dd>
        {a.disk && <><dt className="text-text2">From disk</dt><dd className="m-0" data-field="disk">
          {a.disk.files} long {a.disk.files === 1 ? "file" : "files"}{a.disk.mbs >= 0.05 ? ` · reading ${a.disk.mbs.toFixed(1)} MB/s` : ""}
          {a.disk.broken > 0 && <span className="text-yellow"> · {a.disk.broken} unreadable: reload the page</span>}
        </dd></>}
        {a.deviceRate !== null && <><dt className="text-text2">Output device</dt><dd className="m-0" data-field="rate">{khz(a.deviceRate)}</dd></>}
      </dl>
      <DropList />
      {total !== null && total > HIGH_LATENCY_MS && (
        <p id="audio-slow-warning" className="m-0 text-sm text-yellow">
          Slow output, likely Bluetooth: use wired headphones or your interface.
        </p>
      )}
      {a.deviceRate !== null && a.deviceRate !== ENGINE_RATE && (
        <p id="audio-rate-warning" className="m-0 text-sm text-yellow">
          Output at {khz(a.deviceRate)} adds latency: set it to 48 kHz{isMac ? " in Audio MIDI Setup" : ""}, then reload.
        </p>
      )}
      {RECORDING && <RecordLatency />}
      <Plugins />
      <HardwareInterface />
      <MidiPorts />
    </>
  );
}

/**
 * The Audio menu in Native (Leo 2026-11-09, picks 1-3): Buffer Size at the
 * Mac's output instead of Low and Safe, the latency it makes, the dropouts
 * the app heard (the Mac's overloads among them) and the output device.
 */
/**
 * Recording in Native (recording recs 1, 4 and 8): takes from the audio
 * interface's inputs move back by its round trip, which Calibrate measures
 * through a cable; Input Monitoring plays an armed track's input through
 * Togeda at its fader and pan.
 */
function NativeRecording({ out }: { out: NativeOutInfo }) {
  const app = useApp();
  const hw = app.bridge.hardware, cal = app.bridge.hwCalibration;
  if (!hw) return null;
  const ms = (f: number) => ((f * 1000) / ENGINE_RATE).toFixed(1);
  const other = hw.device && out.device && out.device !== hw.device.name;
  return (
    <section id="native-recording" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <div className="flex items-center gap-2">
        <span className="flex-1 font-medium">Recording</span>
        <Push small data-hw-calibrate isDisabled={cal.state === "running" || app.audio().recording} onPress={() => app.bridge.hwCalibrate(0, 0)}>
          {cal.state === "running" ? "Calibrating…" : "Calibrate"}
        </Push>
      </div>
      {hw.roundTrip !== undefined && (
        <p className="m-0 text-text2">Takes move back {ms(hw.roundTrip)} ms, {hw.measured ? "measured" : "estimated"}.</p>
      )}
      <p className="m-0 text-text2">To calibrate, cable Out 1-2 to In 1-2 and turn your speakers down.</p>
      {cal.state === "error" && <p data-hw-calibration={cal.state} className="m-0 text-yellow">{cal.text}</p>}
      {other && (
        <p className="m-0 text-yellow">
          Make {hw.device!.name} the Mac's output (System Settings › Sound) so takes land on time.
        </p>
      )}
      <Checkbox id="input-monitoring" isSelected={app.act.inputMonitoring()} onChange={(on) => app.act.setInputMonitoring(on)}>
        Input Monitoring
      </Checkbox>
    </section>
  );
}

function NativeBody({ out }: { out: NativeOutInfo }) {
  const app = useApp();
  const total = outMs(out);
  return (
    <>
      <section id="audio-buffer" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
        <div className="flex items-center gap-2">
          <span className="flex-1 font-medium">Buffer Size</span>
          <span className="text-text2 tabular-nums" data-field="buffer">{out.buffer} samples · {bufMs(out).toFixed(1)} ms</span>
        </div>
        <Seg role="group" aria-label="Buffer Size" className="!grid grid-cols-6">
          {BUFFER_SIZES.map((n) => (
            <Button key={n} data-buffer={n} aria-pressed={out.buffer === n} isDisabled={n < out.min || n > out.max}
              className={cx(segItem, "px-0 tabular-nums", out.buffer === n && segOn)} onPress={() => app.act.setNativeBuffer(n)}>
              <span className="lbl">{n}</span>
            </Button>
          ))}
        </Seg>
        {out.min > BUFFER_SIZES[0] && (
          <p className="m-0 text-text2">{out.device || "This output"} can't go below {out.min}{out.canExclusive && !out.exclusive ? " when shared" : ""}.</p>
        )}
      </section>
      {out.canExclusive && <LowLatency out={out} />}
      <dl id="audio-status" className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
        <dt className="text-text2">Output latency</dt>
        <dd className="m-0" data-field="latency">
          {total.toFixed(1)} ms <span className="text-text3">({bufMs(out).toFixed(1)} buffer + {out.deviceMs.toFixed(1)} device)</span>
        </dd>
        <dt className="text-text2">Dropouts</dt>
        <dd className="m-0" data-field="dropouts">{app.drops.list.length ? `${app.drops.total()} while playing` : "None while playing"}</dd>
        <dt className="text-text2">Output device</dt>
        <dd className="m-0" data-field="rate">{out.device ? `${out.device} · ` : ""}{khz(out.rate)}</dd>
      </dl>
      <DropList />
      {total > HIGH_LATENCY_MS && (
        <p id="audio-slow-warning" className="m-0 text-sm text-yellow">
          Slow output, likely Bluetooth: use wired headphones or your interface.
        </p>
      )}
      {RECORDING && <NativeRecording out={out} />}
      {/* No interface open: Calibrate measures the microphone, which records through the browser engine (B1). */}
      {RECORDING && !app.bridge.hardware && <RecordLatency />}
      <Plugins />
      <HardwareInterface />
      <MidiPorts />
    </>
  );
}

/**
 * Windows in Native (Leo 2026-11-10, pick 4d): Low Latency (Exclusive) gives
 * the output to Togeda alone (WASAPI exclusive mode), off to start.
 */
function LowLatency({ out }: { out: NativeOutInfo }) {
  const app = useApp();
  const on = app.act.nativeExclusive();
  return (
    <section id="audio-exclusive" className="flex flex-col gap-1.5 text-sm">
      <Checkbox isSelected={on} onChange={(v) => app.act.setNativeExclusive(v)}>Low Latency (Exclusive)</Checkbox>
      <p className="m-0 text-text2">Other apps go quiet while it's on.</p>
      {on && !out.exclusive && out.note && (
        <p id="audio-exclusive-note" className="m-0 text-yellow">Playing shared: {out.note}.</p>
      )}
    </section>
  );
}

/** Each dropout heard while playing, newest first: where, why, and a click goes there (Ardour's xrun markers). */
function DropList() {
  const app = useApp();
  const list = app.drops.list;
  if (!list.length) return null;
  const name = (id: string) => app.model.track(id)?.name ?? "A track";
  return (
    <section id="audio-drops" className="flex flex-col gap-1 text-sm">
      <div className="flex items-center gap-2">
        <span className="flex-1 text-text2">Click one to go there.</span>
        <Button id="audio-drops-clear" className="p-0 border-0 bg-transparent text-accent text-sm cursor-default outline-none" onPress={() => app.drops.clear()}>Clear</Button>
      </div>
      <div className="flex flex-col max-h-[132px] overflow-y-auto -mx-1">
        {[...list].reverse().slice(0, 50).map((d) => (
          <Button key={`${d.at}-${d.cause}-${d.track ?? ""}`} data-drop={d.cause} onPress={() => app.act.locate(d.tick)}
            className="grid grid-cols-[auto_1fr] gap-x-2 text-left px-1 py-0.5 border-0 rounded-1 bg-transparent text-text cursor-default outline-none hover:bg-white/6 data-focus-visible:bg-white/10">
            <span className="text-text2 tabular-nums">{app.fmtPos(d.tick)}</span>
            <span className="min-w-0 break-words">{dropText(d, name)}{d.n > 1 && <span className="text-text3"> · {d.n} times</span>}</span>
          </Button>
        ))}
      </div>
    </section>
  );
}

/**
 * One Plug-ins section (Leo 2026-11-10, there were two): in the Togeda window
 * how many were found and Rescan (Bridge redesign rec 5); the heaviest while
 * playing (Ableton 12's Performance Impact, Ardour's DSP load), the missing
 * ones, safe mode and sleeping on silence.
 */
function Plugins() {
  const { bridge, model, act } = useApp();
  const head = (
    <div className="flex items-center gap-2">
      <span className="flex-1 font-medium text-base">Plug-ins</span>
      {inApp && bridge.state === "ready" && <Push small onPress={() => bridge.rescan()}>Rescan</Push>}
    </div>
  );
  if (bridge.state !== "ready") {
    const n = songPluginCount(model);
    if (!n && !inApp) return null;
    return (
      <section id="audio-plugins" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
        {head}
        <p className="m-0 text-text2">
          {inApp ? "The plug-in host isn't running. Quit and open Togeda again."
            : PLUGINS_HERE ? `Open ${BRIDGE} to hear this project's ${n === 1 ? "plug-in" : `${n} plug-ins`}.`
            : `This project's ${n === 1 ? "plug-in plays" : `${n} plug-ins play`} in the Togeda app. Here the tracks play without ${n === 1 ? "it" : "them"}.`}
        </p>
      </section>
    );
  }
  const missing = missingPlugins(model, bridge) ?? [];
  const top = bridge.heaviestList(5).filter((x) => x.load >= 0.001 || bridge.asleep.has(`${x.track}|${x.key}`));
  const st = inApp ? bridge.stats() : null;
  const stopped = inApp ? [...bridge.chains.values()].reduce((n, c) => n + c.slots.filter((x) => x.status === "stopped").length, 0) : 0;
  return (
    <section id="audio-plugins" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      {head}
      {inApp && (
        <p className="m-0 text-text2 tabular-nums">
          {bridge.plugins.length} found{bridge.scanning ? ", looking for more" : ""}
          {st?.cpu != null ? ` · CPU ${st.cpu.toFixed(0)}% of one core` : ""}
          {stopped ? <span className="text-yellow"> · {stopped} stopped working</span> : ""}
        </p>
      )}
      {top.length > 0 && <>
        <span className="text-text2">Heaviest, share of one core</span>
        <div className="flex flex-col -mx-1">
          {top.map((x) => (
            <Button key={`${x.track}|${x.key}`} data-heavy={x.key} onPress={() => { act.selectTrack(x.track); act.setDetail("track"); }}
              className="grid grid-cols-[1fr_auto] gap-x-2 text-left px-1 py-0.5 border-0 rounded-1 bg-transparent text-text cursor-default outline-none hover:bg-white/6 data-focus-visible:bg-white/10">
              <span className="min-w-0 break-words">{x.name}<span className="text-text3"> · {model.track(x.track)?.name ?? "Track"}</span></span>
              <span className="tabular-nums text-text2">{bridge.asleep.has(`${x.track}|${x.key}`) ? "Asleep" : `${(x.load * 100).toFixed(x.load < 0.1 ? 1 : 0)}%`}</span>
            </Button>
          ))}
        </div>
      </>}
      {missing.length > 0 && (
        <div id="audio-missing" className="flex flex-col -mx-1">
          {missing.flatMap((m) => m.tracks.map((t) => (
            <Button key={`${m.name}|${t.id}`} data-missing={m.name} onPress={() => { act.selectTrack(t.id); act.setDetail("track"); }}
              className="text-left px-1 py-0.5 border-0 rounded-1 bg-transparent text-text cursor-default outline-none hover:bg-white/6 data-focus-visible:bg-white/10">
              <span className="text-yellow">Missing</span> {m.name}<span className="text-text3"> · {t.name}{m.by.length ? ` · added by ${m.by.join(", ")}` : ""}</span>
            </Button>
          )))}
        </div>
      )}
      <Checkbox id="audio-safe" isSelected={bridge.safe} onChange={(on) => bridge.setSafe(on)}>Safe mode: plug-ins off for this project</Checkbox>
      <Checkbox id="audio-sleep" isSelected={bridge.sleepSilent} onChange={(on) => bridge.setSleep(on)}>Sleep silent plug-ins</Checkbox>
    </section>
  );
}

/** The controllers Togeda Bridge sees: Use takes its knobs and buttons, Feedback lights its LEDs and moves its motor faders. */
function MidiPorts() {
  const { bridge, act } = useApp();
  const names = [...new Set([...bridge.midiIns, ...bridge.midiOuts].map((p) => p.name))];
  return (
    <section id="midi-ports" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <span className="font-medium text-base">MIDI Controllers</span>
      {bridge.state !== "ready" ? <p className="m-0 text-text2">{PLUGINS_HERE ? `Open ${BRIDGE} to use them.` : "They work in the Togeda app."}</p>
        : !names.length ? <p className="m-0 text-text2">None connected.</p>
        : <div className="grid grid-cols-[1fr_auto_auto] gap-x-3 gap-y-1 items-center">
            <span className="text-text3">Controller</span><span className="text-text3">Use</span><span className="text-text3">Feedback</span>
            {names.map((n) => {
              const i = bridge.midiIns.find((p) => p.name === n), o = bridge.midiOuts.find((p) => p.name === n);
              const err = i?.error ?? o?.error;
              return (
                <div key={n} data-port={n} className="contents">
                  <span className="min-w-0 break-words">{n}{err && <span className="block text-yellow">{err}</span>}</span>
                  {i ? <Checkbox aria-label={`Use ${n}`} isSelected={i.on} onChange={(on) => bridge.midiSet(n, "in", on)} /> : <span />}
                  {o ? <Checkbox aria-label={`Feedback to ${n}`} isSelected={o.on} onChange={(on) => bridge.midiSet(n, "out", on)} /> : <span />}
                </div>
              );
            })}
          </div>}
      <p className="m-0 text-text2">Map controls in <Button id="audio-midi-map" className="inline p-0 border-0 bg-transparent text-accent text-sm cursor-default outline-none" onPress={() => act.midiMap(true)}>MIDI Map mode</Button> ({keyLabel("Alt+M")}).</p>
    </section>
  );
}
