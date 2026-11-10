// Audio menu in the info bar (Leo 2026-10-28: Audio as an icon there): latency mode (Low or Safe, ../latency.ts), the
// output latency the browser reports, the dropouts heard while playing with where and why (../dropouts.ts), long files
// playing from disk (../streamer.ts), a warning when
// the output device is not at 48 kHz, the direct monitoring tip, and the
// MIDI controllers Togeda Bridge sees (../midi, MIDI Map mode).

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
import { BRIDGE } from "../bridge/name";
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
 * The Togeda window (Mac, Windows): Pro Tools' Playback Engine. Browser is the
 * web view's engine (the default); Native the app's own (../native.ts).
 */
function PlaybackEngine() {
  const app = useApp();
  const pe = app.act.playbackEngine();
  if (pe === null) return null;
  return (
    <section id="audio-engine" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <div className="flex items-center gap-2">
        <span className="flex-1 font-medium">Playback Engine</span>
        <Seg role="group" aria-label="Playback Engine">
          {(["browser", "native"] as const).map((e) => (
            <Button key={e} data-engine={e} aria-pressed={pe === e} className={cx(segItem, pe === e && segOn)} onPress={() => app.act.setPlaybackEngine(e)}>
              <span className="lbl">{e === "browser" ? "Browser" : "Native"}</span>
            </Button>
          ))}
        </Seg>
      </div>
      <p className="m-0 text-text2">
        Native plays the song in the Togeda app itself, straight to {isMac ? "the Mac's" : "your computer's"} sound output, outside the web view.
        Plug-ins, warped clips, Session View clips and the loudness meter run in the app too. A warped clip you change is silent for a moment while the app makes it again.
        {RECORDING && " Takes from your audio interface's inputs record in Native; the microphone records in Browser."}
      </p>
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
  const source = c.source === "calibrated" ? "calibrated" : c.source === "estimate" ? "the browser's estimate" : "a guess, until you calibrate";
  return (
    <section id="record-latency" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <div className="flex items-center gap-2">
        <span className="flex-1 font-medium">Recording Latency</span>
        <Push small data-calibrate isDisabled={c.state === "running" || app.audio().recording} onPress={() => app.act.calibrate()}>
          {c.state === "running" ? "Calibrating…" : "Calibrate"}
        </Push>
      </div>
      <p className="m-0 text-text2">
        Takes from your input move back by the time sound takes to go out and come back in.
        {c.takeMs !== null && <> Now {c.takeMs.toFixed(1)} ms, {source}.</>}
      </p>
      <p className="m-0 text-text2">
        To calibrate: connect an output of your interface to an input with a cable, turn your speakers down, and click Calibrate. Togeda plays a short sound and measures it.
      </p>
      <p data-calibration={c.state} className={cx("m-0", c.state === "done" ? "text-text" : "text-yellow")} hidden={c.state === "idle" || c.state === "running"}>
        {c.state === "done" && `Measured ${c.ms.toFixed(1)} ms. Takes from this input land exactly now.`}
        {c.state === "no-signal" && "The sound didn't come back. Check the cable and that the input is the one it's plugged into."}
        {c.state === "unreliable" && "The measurements didn't agree. Turn off effects on the input, make the room quiet, and try again."}
        {c.state === "error" && `Couldn't calibrate: ${c.text}`}
      </p>
      <p className="m-0 text-text2">To hear yourself without delay, use your audio interface's direct monitoring.</p>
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
      <p className="m-0 text-text2 text-sm">
        Low uses the smallest buffer your browser allows. Safe uses a larger one: pick it if you hear clicks.
        {a.dropouts !== null && " Togeda switches to Safe by itself after repeated dropouts while playing."}
      </p>
      <PlaybackEngine />
      {a.backedOff !== null && a.mode === "safe" && (
        <p id="audio-backed-off" className="m-0 text-sm text-yellow">
          Switched to Safe at {new Date(a.backedOff).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })} after
          {BACKOFF_EVENTS} dropouts in {BACKOFF_WINDOW_MS / 1000} seconds at Low. Pick Low to try it again.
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
          : a.dropouts === null ? (a.started ? "None from plug-ins; this browser doesn't report its own" : "–") : "None while playing"}</dd>
        {a.disk && <><dt className="text-text2">From disk</dt><dd className="m-0" data-field="disk">
          {a.disk.files} long {a.disk.files === 1 ? "file" : "files"}{a.disk.mbs >= 0.05 ? ` · reading ${a.disk.mbs.toFixed(1)} MB/s` : ""}
          {a.disk.broken > 0 && <span className="text-yellow"> · {a.disk.broken} couldn't be read and play silent: reload the page</span>}
        </dd></>}
        {a.deviceRate !== null && <><dt className="text-text2">Output device</dt><dd className="m-0" data-field="rate">{khz(a.deviceRate)}</dd></>}
      </dl>
      <DropList />
      {total !== null && total > HIGH_LATENCY_MS && (
        <p id="audio-slow-warning" className="m-0 text-sm text-yellow">
          This output is slow, likely Bluetooth. Use wired headphones or your audio interface to record and play in time.
        </p>
      )}
      {a.deviceRate !== null && a.deviceRate !== ENGINE_RATE && (
        <p id="audio-rate-warning" className="m-0 text-sm text-yellow">
          Your output device runs at {khz(a.deviceRate)}, so the browser converts Togeda's 48 kHz audio, which adds latency.
          Set the device to 48 kHz (on a Mac: Audio MIDI Setup), then reload.
        </p>
      )}
      {RECORDING && <RecordLatency />}
      <PluginLoad />
      {inApp && <PluginsHere />}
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
      <p className="m-0 text-text2">
        Pick In 1-2, In 3-4… as a track's Input to record from your audio interface.
        {hw.roundTrip !== undefined
          ? ` Takes move back by its round trip, ${ms(hw.roundTrip)} ms${hw.measured ? ", measured" : ", an estimate until you calibrate"}.`
          : " Takes move back by its round trip."}
      </p>
      <p className="m-0 text-text2">To calibrate: connect Out 1-2 to In 1-2 with a cable, turn your speakers down, and click Calibrate.</p>
      {(cal.state === "done" || cal.state === "error") && (
        <p data-hw-calibration={cal.state} className={cx("m-0", cal.state === "done" ? "text-text" : "text-yellow")}>
          {cal.state === "done" ? `Measured ${ms(cal.frames)} ms. Takes from the interface land exactly now.` : cal.text}
        </p>
      )}
      {other && (
        <p className="m-0 text-yellow">
          The Mac plays to {out.device}, not {hw.device!.name}. Takes from the interface land exactly when it is the Mac's output too (System Settings › Sound).
        </p>
      )}
      <Checkbox id="input-monitoring" isSelected={app.act.inputMonitoring()} onChange={(on) => app.act.setInputMonitoring(on)}>
        Input Monitoring: hear an armed track's input at its fader and pan
      </Checkbox>
    </section>
  );
}

function NativeBody({ out }: { out: NativeOutInfo }) {
  const app = useApp();
  const total = outMs(out);
  return (
    <>
      <PlaybackEngine />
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
        <p className="m-0 text-text2">
          Smaller answers sooner: Play, faders, plug-in knobs and MIDI controllers. Larger leaves more room for plug-ins: pick it if you hear clicks.
          {out.min > BUFFER_SIZES[0] && ` ${out.device || "This output"} can't go below ${out.min} samples${out.canExclusive && !out.exclusive ? " shared with other apps" : ""}.`}
        </p>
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
          This output is slow, likely Bluetooth. Use wired headphones or your audio interface to play in time.
        </p>
      )}
      {RECORDING && <NativeRecording out={out} />}
      <PluginLoad />
      {inApp && <PluginsHere />}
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
      <p className="m-0 text-text2">
        Togeda takes the output for itself: other apps go quiet while it's on, and the Buffer Size can go lower. Turn it off to hear other apps again.
      </p>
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
        <span className="flex-1 text-text2">Yellow marks on the ruler show where. Click a line to go there.</span>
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

/** Togeda Bridge's plug-ins: the heaviest ones while playing (Ableton 12's Performance Impact, Ardour's DSP load) and sleeping on silence. */
function PluginLoad() {
  const { bridge, model, act } = useApp();
  if (bridge.state !== "ready") {
    const n = songPluginCount(model);
    return n ? (
      <section id="audio-plugins" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
        <span className="font-medium text-base">Plug-ins</span>
        <p className="m-0 text-text2">This project uses {n === 1 ? "1 plug-in" : `${n} plug-ins`}. They play through {BRIDGE}, which isn't running here, so the project plays without them.</p>
      </section>
    ) : null;
  }
  const missing = missingPlugins(model, bridge) ?? [];
  const top = bridge.heaviestList(5).filter((x) => x.load >= 0.001 || bridge.asleep.has(`${x.track}|${x.key}`));
  return (
    <section id="audio-plugins" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <span className="font-medium text-base">Plug-ins</span>
      {top.length > 0 && <>
        <span className="text-text2">Heaviest while playing, as a share of one core. Click one to open its track.</span>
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
      {missing.length > 0 && <>
        <span className="text-text2">Not on {isMac ? "this Mac" : "this computer"}, so these tracks play without them. Click one to open its track.</span>
        <div id="audio-missing" className="flex flex-col -mx-1">
          {missing.flatMap((m) => m.tracks.map((t) => (
            <Button key={`${m.name}|${t.id}`} data-missing={m.name} onPress={() => { act.selectTrack(t.id); act.setDetail("track"); }}
              className="text-left px-1 py-0.5 border-0 rounded-1 bg-transparent text-text cursor-default outline-none hover:bg-white/6 data-focus-visible:bg-white/10">
              <span className="text-yellow">Missing</span> {m.name}<span className="text-text3"> · {t.name}{m.by.length ? ` · added by ${m.by.join(", ")}` : ""}</span>
            </Button>
          )))}
        </div>
      </>}
      <Checkbox id="audio-safe" isSelected={bridge.safe} onChange={(on) => bridge.setSafe(on)}>Plug-ins off for this project (safe mode)</Checkbox>
      <p className="m-0 text-text2">Opens the project without loading its plug-ins, for when one makes {BRIDGE} close. Togeda offers it by itself after that happens twice.</p>
      <Checkbox id="audio-sleep" isSelected={bridge.sleepSilent} onChange={(on) => bridge.setSleep(on)}>Sleep silent plug-ins</Checkbox>
      <p className="m-0 text-text2">A plug-in with a second of silence in and out rests until sound comes, which saves CPU in sparse projects. Turn this off if a plug-in makes sound on its own, like noise or tape hiss.</p>
    </section>
  );
}

/**
 * The Togeda window's plug-ins at a glance (Bridge redesign rec 5): how many,
 * what they cost and which stopped, here instead of a separate Bridge panel.
 */
function PluginsHere() {
  const { bridge } = useApp();
  const st = bridge.stats();
  const stopped = [...bridge.chains.values()].reduce((n, c) => n + c.slots.filter((x) => x.status === "stopped").length, 0);
  return (
    <section id="plugins-here" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <span className="font-medium text-base">Plug-ins</span>
      {bridge.state !== "ready" ? <p className="m-0 text-text2">The plug-in host isn't running. Quit and open Togeda again.</p> : <>
        <p className="m-0 text-text2 tabular-nums">
          {bridge.plugins.length} found{bridge.scanning ? ", looking for more" : ""}
          {st?.cpu != null ? ` · CPU ${st.cpu.toFixed(0)}% of one core` : ""}
          {stopped ? ` · ${stopped} stopped working` : ""}
        </p>
        <Push small onPress={() => bridge.rescan()}>Rescan Plug-ins</Push>
      </>}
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
      {bridge.state !== "ready" ? <p className="m-0 text-text2">MIDI controllers come in through {BRIDGE}. Open it to use yours.</p>
        : !names.length ? <p className="m-0 text-text2">None found. Plug one in and it shows up here by itself.</p>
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
      <p className="m-0 text-text2">Map knobs, faders and buttons in <Button id="audio-midi-map" className="inline p-0 border-0 bg-transparent text-accent text-sm cursor-default outline-none" onPress={() => act.midiMap(true)}>MIDI Map mode</Button> ({keyLabel("Alt+M")}).</p>
    </section>
  );
}
