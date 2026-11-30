// MIDI Map mode (Leo 2026-10-28), as Live's: the MIDI button or Alt+M tints
// every control a controller can move; click one, move a knob, fader or
// button on the controller, and it's mapped. The panel on the right is Live's
// mapping list: each mapping in full text with its MIDI, Min and Max, and its
// takeover and knob type. Only controls on screen are mapped (Leo dropped the
// selected-track list, 2026-10-28; older such mappings still list and work). The mapping engine is
// ../midi/control.ts; the controller's messages come through Togeda Bridge.

import { useEffect, useState } from "react";
import { useSignal } from "../../ui/store";
import { cx, Push, Select, Tool } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { KNOB_MODES } from "../midi/decode";
import { TAKEOVERS, type Mapping } from "../midi/control";
import { useApp } from "./ctx";
import { BridgeStatus } from "./TrackView";
import { BRIDGE, PLUGINS_HERE } from "../bridge/name";

/** Blocks the controls' own clicks in Map mode: a click picks what to map instead. */
function useMapClicks() {
  const { midi } = useApp();
  useEffect(() => {
    if (!midi.mapping) return;
    const pick = (e: Event) => {
      const el = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-midi]");
      if (!el) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.type === "pointerdown") midi.learn(el.dataset.midi!);
    };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); midi.setMapping(false); } };
    const kinds = ["pointerdown", "pointerup", "mousedown", "mouseup", "click", "dblclick", "wheel", "keydown"] as const;
    for (const k of kinds) addEventListener(k, pick, { capture: true, passive: false });
    addEventListener("keydown", key, { capture: true });
    return () => {
      for (const k of kinds) removeEventListener(k, pick, { capture: true });
      removeEventListener("keydown", key, { capture: true });
    };
  }, [midi, midi.mapping]);
}

type Box = { key: string; x: number; y: number; w: number; h: number };

/** The tint over every control that can be mapped, and what each is mapped to. */
export function MidiOverlay() {
  const app = useApp();
  useSignal(app.ui);
  const { midi } = app;
  useMapClicks();
  const [boxes, setBoxes] = useState<Box[]>([]);
  useEffect(() => {
    if (!midi.mapping) { setBoxes([]); return; }
    let raf = 0, last = "";
    const loop = () => {
      const list: Box[] = [];
      for (const el of document.querySelectorAll<HTMLElement>("[data-midi]")) {
        const r = el.getBoundingClientRect();
        if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.top > innerHeight) continue;
        if (el.closest("#midi-panel")) continue; // the panel's own buttons show their mapping as text
        list.push({ key: el.dataset.midi!, x: r.left, y: r.top, w: r.width, h: r.height });
      }
      const sig = list.map((b) => `${b.key}@${Math.round(b.x)},${Math.round(b.y)},${Math.round(b.w)},${Math.round(b.h)}`).join("|");
      if (sig !== last) { last = sig; setBoxes(list); }
      raf = requestAnimationFrame(loop);
    };
    loop();
    return () => cancelAnimationFrame(raf);
  }, [midi.mapping]);
  if (!midi.mapping) return null;
  return (
    <div id="midi-overlay" className="fixed inset-0 z-40 pointer-events-none" aria-hidden="true">
      {boxes.map((b, i) => {
        const m = midi.forTarget(b.key), on = midi.learning === b.key;
        const text = m ? midi.srcText(m.src, true) : "";
        return (
          <div key={`${b.key}-${i}`} data-midi-box={b.key}
            className={cx("absolute rounded-1 grid place-items-center overflow-hidden",
              // Mapped: solid, with its source written on it over the control (as Live); not yet: a see-through tint.
              on ? "bg-accent shadow-[inset_0_0_0_2px_#fff]" : m ? "bg-accent" : "bg-accent/35 shadow-[inset_0_0_0_1px_var(--color-accent)]")}
            style={{ left: b.x, top: b.y, width: b.w, height: b.h }}>
            {text && b.w >= text.length * 6 + 4 && b.h >= 12 && <span className="text-micro leading-none font-medium text-white whitespace-nowrap">{text}</span>}
          </div>
        );
      })}
    </div>
  );
}

/** The panel on the right while MIDI Map mode is on. */
export function MidiPanel() {
  const app = useApp();
  useSignal(app.ui);
  const { midi, bridge, canEdit } = app;
  if (!midi.mapping) return null;
  const learning = midi.learning ? midi.target(midi.learning) : null;
  const ins = bridge.midiIns.filter((p) => p.open);
  const list = midi.all();
  return (
    <aside id="midi-panel" className="w-[360px] flex-none flex flex-col bg-side border-l border-line min-h-0">
      <div className="flex items-center gap-1.5 pt-2.5 pr-2.5 pb-1.5 pl-3">
        <h2 className="m-0 text-base font-medium">MIDI Map</h2><span className="flex-1" />
        <Tool dim small data-close aria-label="Close MIDI Map mode" onPress={() => midi.setMapping(false)}><Icon name="close" /></Tool>
      </div>
      <div className="flex-1 overflow-auto px-3 pt-1 pb-4 flex flex-col gap-3 text-sm leading-[1.35] [&>*]:flex-none">
        <p id="midi-status" className={cx("m-0", learning ? "text-text" : "text-text2")}>
          {bridge.state !== "ready" ? (PLUGINS_HERE ? `MIDI controllers come in through ${BRIDGE}. Open it to use yours.` : "MIDI controllers work in the Togeda app.")
            : !ins.length ? "No MIDI controller found. Plug one in and it shows up here by itself."
            : !bridge.midiMine ? "Another Togeda tab has your controllers. Click anywhere in this tab to bring them here."
            : learning ? <>Now move a knob, fader or button on your controller for <b className="font-medium">{learning.label}</b>.</>
            : "Click a control in Togeda, then move a knob, fader or button on your controller. Esc leaves MIDI Map mode."}
        </p>
        {bridge.state !== "ready" && <BridgeStatus stacked />}
        {bridge.state === "ready" && ins.length > 0 && <p className="m-0 text-text3">Controllers: {ins.map((p) => p.name).join(", ")}</p>}
        {learning && <Push small className="self-start" onPress={() => midi.learn(null)}>Cancel</Push>}

        <section id="midi-mappings">
          <h3 className="m-0 mb-1.5 text-xs font-medium text-text2">Mappings ({list.length})</h3>
          {!list.length && <p className="m-0 text-text3">None yet.{!canEdit() && " With view access you can map Play, Stop, Loop and Main's volume."}</p>}
          {list.length > 0 && <>
            {/* Live's mapping list: what it moves, from which control, over which part of its travel. */}
            <div aria-hidden="true" className={cx(COLS, "px-2 pb-1 text-xs text-text3")}>
              <span>Control</span><span>MIDI</span><span className="text-right">Min</span><span className="text-right">Max</span>
            </div>
            <div className="flex flex-col gap-px">
              {list.map((m) => <MappingRow key={m.id} m={m} />)}
            </div>
          </>}
        </section>
      </div>
    </aside>
  );
}

const pct = (v: number) => `${Math.round(v * 100)}`;

const COLS = "grid grid-cols-[minmax(0,1fr)_auto_46px_46px] gap-x-2 items-center";

function MappingRow({ m }: { m: Mapping }) {
  const { midi } = useApp();
  const t = midi.target(m.target), cont = t?.kind === "cont";
  const global = t?.global ?? false;
  return (
    <div data-mapping={m.target} className={cx("bg-panel px-2 py-1.5 flex flex-col gap-1", midi.lastHit === m.id && "shadow-[inset_0_0_0_1px_var(--color-accent)]")}>
      <div className={COLS}>
        <span className="min-w-0">
          <span className={cx("font-medium break-words", !t && "text-text3")}>{midi.label(m)}</span>
          {global && <span className="text-text2 text-xs"> · all projects</span>}
          <span className="block text-xs text-text3 break-words">{m.src.port}</span>
        </span>
        <span className="text-xs whitespace-nowrap">{midi.srcText(m.src)}</span>
        {cont ? <>
          <RangeField label={`Minimum of ${midi.label(m)}`} value={m.min} onSet={(v) => midi.update(m.id, { min: v })} />
          <RangeField label={`Maximum of ${midi.label(m)}`} value={m.max} onSet={(v) => midi.update(m.id, { max: v })} />
        </> : <><span className="text-right text-text3">–</span><span className="text-right text-text3">–</span></>}
      </div>
      <div className="flex items-center gap-1.5 text-xs">
        {cont && <>
          <span className="text-text2">Takeover</span>
          <Select small label="Takeover" value={m.takeover} options={TAKEOVERS} className="w-[72px]"
            onChange={(v) => midi.update(m.id, { takeover: v as Mapping["takeover"] })} />
          {m.src.kind === "cc" && !m.src.hi && <>
            <span className="text-text2 ml-1">Knob</span>
            <Select small label="Knob type" value={m.knob} options={KNOB_MODES} className="w-[96px]"
              onChange={(v) => midi.update(m.id, { knob: v as Mapping["knob"] })} />
          </>}
        </>}
        <span className="flex-1" />
        <Tool aria-label={`Delete the mapping for ${midi.label(m)}`} dim small className="text-xs" onPress={() => midi.remove(m.id)}>Delete</Tool>
      </div>
    </div>
  );
}

/** A percentage, typed: Enter or leaving the field sets it. */
function RangeField({ label, value, onSet }: { label: string; value: number; onSet: (v: number) => void }) {
  const [text, setText] = useState(pct(value));
  useEffect(() => setText(pct(value)), [value]);
  const done = () => {
    const n = Number(text.replace("%", ""));
    if (Number.isFinite(n)) onSet(Math.max(0, Math.min(100, n)) / 100);
    else setText(pct(value));
  };
  return (
    <span className="flex items-center gap-0.5">
      <input aria-label={label} value={text} inputMode="numeric" onChange={(e) => setText(e.target.value)} onBlur={done}
        onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
        className="h-ctl-xs w-full min-w-0 rounded-1 border-0 bg-lane text-text text-xs text-right px-1 tabular-nums outline-none shadow-[inset_0_0_0_1px_var(--color-seg)]" />
      <span className="text-text3">%</span>
    </span>
  );
}
