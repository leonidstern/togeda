// Outboard gear in Track View (Leo 2026-11-09, "do 1-3" on the external
// hardware page): the cards of Hardware Insert (Pro Tools' H/W Insert) and
// Hardware Instrument (a synth or drum machine that follows the song's
// tempo by MIDI Clock), and the Audio menu's Hardware Interface. The gear
// runs in the Togeda app (bridge/src/core/Hardware.h); its settings are a
// plug-in's, so presets, Commit Track and exports go through it as through
// any plug-in.

import { Button } from "react-aria-components";
import { Checkbox, cx, Push, Select } from "../../ui/kit";
import type { Param } from "../bridge/client";
import type { FxSlot, Track } from "../model";
import { Knob } from "./Knob";
import { useApp } from "./ctx";
import { Icon } from "../../ui/Icon";

export const isHardware = (plugin: string) => plugin.startsWith("Hardware:");

const pairs = (io: "Out" | "In", channels: number) =>
  Array.from({ length: Math.max(1, Math.floor(Math.min(channels, 32) / 2)) }, (_, n) => ({ id: String(n), label: `${io} ${n * 2 + 1}-${n * 2 + 2}` }));

/** A hardware plug-in's controls, in place of a plug-in's knobs. */
export function HardwareBody({ t, s, params, ok }: { t: Track; s: FxSlot; params: Param[] | undefined; ok: boolean }) {
  const { bridge, canEdit, fxPanel } = useApp();
  const k = `${t.id}|${s.key}`;
  const hw = bridge.hw.get(k), status = bridge.hardware, ping = bridge.hwPings.get(k);
  const instrument = s.plugin === "Hardware:Instrument";
  const edit = canEdit() && ok;
  const p = (id: string) => params?.find((x) => x.id === id);
  // Pop-ups and switches set a parameter in one step (one undo).
  const set = (id: string, v: number) => {
    const x = p(id);
    if (!x) return;
    fxPanel.setDragging(true);
    fxPanel.setParam(t.id, s.key, x.i, v);
    fxPanel.setDragging(false);
  };
  const stepTo = (id: string, n: number) => { const x = p(id); if (x) set(id, x.steps > 1 ? n / (x.steps - 1) : 0); };
  const stepOf = (id: string) => { const x = p(id); return x && x.steps > 1 ? Math.round(x.v * (x.steps - 1)) : 0; };
  const dev = status?.device;
  const knob = (id: string, label: string) => {
    const x = p(id);
    if (!x) return null;
    return <Knob key={id} name={label} value={x.v} steps={x.steps} def={x.def} midi={`param:${t.id}:${s.key}:${id}`} disabled={!edit}
      text={`${x.text}${x.unit && !x.text.includes(x.unit) ? ` ${x.unit}` : ""}`}
      onStart={() => fxPanel.setDragging(true)} onChange={(v) => fxPanel.setParam(t.id, s.key, x.i, v)} onEnd={(keep) => fxPanel.setDragging(false, keep)} />;
  };
  const row = "grid grid-cols-[52px_1fr] items-center gap-x-1.5 gap-y-1 text-xs";

  // On another Mac: what it is and where the gear is.
  if (ok && hw && !hw.here)
    return (
      <div data-hw-away={s.key} className="flex flex-col gap-1.5 text-xs leading-[1.4]">
        <p className="m-0 text-text2">
          The gear is on <span className="text-text">{hw.mac}</span>. Here the track plays without it, in time.
          You hear the gear once its track is committed on that Mac.
        </p>
        <Push small isDisabled={!canEdit()} onPress={() => bridge.hwHere(t.id, s.key)} data-hw-here={s.key}>Use on This Mac</Push>
      </div>
    );
  if (!ok || !params) return <p className="m-0 text-xs text-text3 leading-[1.4]">{ok ? "Loading…" : `${instrument ? "Hardware Instrument" : "Hardware Insert"} runs in the Togeda app with your audio interface.`}</p>;

  const midi = [{ id: "", label: "None" }, ...(status?.midi ?? []).map((m) => ({ id: m, label: m }))];
  if (hw?.port && !midi.some((m) => m.id === hw.port)) midi.push({ id: hw.port, label: `${hw.port} (not connected)` });
  return (
    <div data-hw={s.key} className="flex flex-col gap-1.5">
      {status && !status.open && (
        <p data-hw-closed className="m-0 text-xs leading-[1.4] text-orange">
          {status.error ?? (status.devices.length ? "The audio interface is opening…" : "Connect an audio interface with inputs and outputs.")}
        </p>
      )}
      <div className={row}>
        {instrument ? <>
          <span className="text-text2">MIDI</span>
          <Select small label="MIDI port" data-hw-port={s.key} value={hw?.port ?? ""} options={midi} isDisabled={!edit}
            onChange={(v) => bridge.hwPort(t.id, s.key, v)} />
          <span className="text-text2">Channel</span>
          <Select small label="MIDI channel" data-hw-channel={s.key} value={String(stepOf("channel"))} isDisabled={!edit}
            options={Array.from({ length: 16 }, (_, n) => ({ id: String(n), label: `Ch ${n + 1}` }))} onChange={(v) => stepTo("channel", Number(v))} />
        </> : <>
          <span className="text-text2">Output</span>
          <Select small label="Output" data-hw-out={s.key} value={String(stepOf("out"))} isDisabled={!edit}
            options={pairs("Out", dev?.outs ?? 32)} onChange={(v) => stepTo("out", Number(v))} />
        </>}
        <span className="text-text2">Input</span>
        <Select small label="Input" data-hw-in={s.key} value={String(stepOf("in"))} isDisabled={!edit}
          options={pairs("In", dev?.ins ?? 32)} onChange={(v) => stepTo("in", Number(v))} />
      </div>
      {/* Knobs, then the switches beside them (an instrument has one knob) or under them. */}
      <div className="grid grid-cols-4 gap-x-1 items-center justify-items-center">
        {instrument ? knob("return", "Return") : <>{knob("send", "Send")}{knob("return", "Return")}{knob("mix", "Mix")}</>}
        {instrument && <div className="col-span-3 justify-self-start flex flex-col gap-1 text-xs pl-1">
          <Checkbox data-hw-clock={s.key} isDisabled={!edit} isSelected={stepOf("clock") === 1} onChange={(on) => set("clock", on ? 1 : 0)}>MIDI Clock</Checkbox>
          <Checkbox data-hw-invert={s.key} isDisabled={!edit} isSelected={stepOf("invert") === 1} onChange={(on) => set("invert", on ? 1 : 0)}>Invert</Checkbox>
        </div>}
      </div>
      {!instrument && <div className="text-xs">
        <Checkbox data-hw-invert={s.key} isDisabled={!edit} isSelected={stepOf("invert") === 1} onChange={(on) => set("invert", on ? 1 : 0)}>Invert</Checkbox>
      </div>}
      <div className="flex items-center gap-1.5 text-xs">
        <span className="text-text2">Delay</span>
        <span className="flex-1 min-w-0 tabular-nums" data-hw-delay={s.key}>{p("delay")?.text}</span>
        <Button data-hw-ping={s.key} isDisabled={!edit || ping?.busy || (instrument && !hw?.port)} onPress={() => bridge.hwPing(t.id, s.key)}
          className="h-ctl-xs px-1.5 text-xs leading-none flex-none border-0 rounded-1 bg-ctl text-text data-disabled:opacity-40">
          {ping?.busy ? "Pinging…" : "Ping"}
        </Button>
      </div>
      {ping && !ping.busy && (
        <p data-hw-ping-result={s.key} className={cx("m-0 text-xs leading-[1.4] flex gap-1", ping.ok ? "text-text2" : "text-orange")}>
          <Icon name="info" />
          <span className="min-w-0">{ping.ok ? `Round trip ${ping.frames} samples: Delay set.` : ping.error}</span>
        </p>
      )}
      {instrument && !hw?.port && <p className="m-0 text-xs leading-[1.4] text-text2">Pick the synth's MIDI port: it plays its own pattern in the song's tempo while the song plays.</p>}
    </div>
  );
}

/** The Audio menu's Hardware Interface: the interface outboard gear plays through. */
export function HardwareInterface() {
  const { bridge } = useApp();
  const st = bridge.hardware;
  if (bridge.state !== "ready" || !bridge.formats.includes("Hardware") || !st) return null;
  const options = [{ id: "", label: "Automatic" }, ...st.devices.map((d) => ({ id: d.id, label: `${d.name} (${d.ins} in, ${d.outs} out)` }))];
  if (st.picked && !st.devices.some((d) => d.id === st.picked)) options.push({ id: st.picked, label: "Not connected" });
  return (
    <section id="hardware-interface" className="flex flex-col gap-1.5 border-t border-white/10 pt-2.5 text-sm">
      <span className="font-medium text-base">Hardware Interface</span>
      <Select label="Hardware Interface" value={st.picked} options={options} onChange={(v) => bridge.hwPick(v)} />
      <p className="m-0 text-text2" data-field="hardware">
        {st.error ? <span className="text-yellow">{st.error}</span>
          : st.open && st.device ? `${st.device.name} is open at 48 kHz, buffer ${st.device.buffer}.`
          : st.devices.length ? "Opens while a track has Hardware Insert or Hardware Instrument."
          : "No interface with inputs and outputs is connected."}
        {" "}Your compressors, EQs and synths play through it on {st.mac}.
      </p>
    </section>
  );
}
