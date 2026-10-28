// MIDI Map mode (Leo 2026-10-28), as Live's: the MIDI button or Alt+M tints
// every control a controller can move; click one, move a knob, fader or
// button on the controller, and it's mapped. The panel on the right lists
// the mappings in full text with their settings, and the controls that every
// project has (transport, Main, the selected track). The mapping engine is
// ../midi/control.ts; the controller's messages come through Togeda Bridge.

import { useEffect, useState } from "react";
import { Button } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Push, Select, Tool } from "../../ui/kit";
import { KNOB_MODES } from "../midi/decode";
import { TAKEOVERS, type Mapping } from "../midi/control";
import { alwaysThere } from "../midi/targets";
import { useApp } from "./ctx";
import { BridgeStatus } from "./TrackView";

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
            className={cx("absolute rounded-[1px] grid place-items-center overflow-hidden",
              // Mapped: solid, with its source written on it over the control (as Live); not yet: a see-through tint.
              on ? "bg-accent shadow-[inset_0_0_0_2px_#fff]" : m ? "bg-accent" : "bg-accent/35 shadow-[inset_0_0_0_1px_var(--color-accent)]")}
            style={{ left: b.x, top: b.y, width: b.w, height: b.h }}>
            {text && b.w >= text.length * 6 + 4 && b.h >= 12 && <span className="text-[10px] leading-none font-medium text-white whitespace-nowrap">{text}</span>}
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
  const { midi, bridge, model, canEdit } = app;
  if (!midi.mapping) return null;
  const learning = midi.learning ? midi.target(midi.learning) : null;
  const ins = bridge.midiIns.filter((p) => p.open);
  const list = midi.all();
  return (
    <aside id="midi-panel" className="w-[300px] flex-none flex flex-col bg-side border-l border-line min-h-0">
      <div className="flex items-center gap-1.5 pt-2.5 pr-2.5 pb-1.5 pl-3">
        <h2 className="m-0 text-[13px] font-medium">MIDI Map</h2><span className="flex-1" />
        <Tool data-close aria-label="Close MIDI Map mode" className="!text-text2 !min-w-6 !h-6" onPress={() => midi.setMapping(false)}>✕</Tool>
      </div>
      <div className="flex-1 overflow-auto px-3 pt-1 pb-4 flex flex-col gap-3 text-[12px] leading-[1.35] [&>*]:flex-none">
        <p id="midi-status" className={cx("m-0", learning ? "text-text" : "text-text2")}>
          {bridge.state !== "ready" ? "MIDI controllers come in through Togeda Bridge. Open it to use yours."
            : !ins.length ? "No MIDI controller found. Plug one in and it shows up here by itself."
            : !bridge.midiMine ? "Another Togeda tab has your controllers. Click anywhere in this tab to bring them here."
            : learning ? <>Now move a knob, fader or button on your controller for <b className="font-medium">{learning.label}</b>.</>
            : "Click a control in Togeda, then move a knob, fader or button on your controller. Esc leaves MIDI Map mode."}
        </p>
        {bridge.state !== "ready" && <BridgeStatus stacked />}
        {bridge.state === "ready" && ins.length > 0 && <p className="m-0 text-text3">Controllers: {ins.map((p) => p.name).join(", ")}</p>}
        {learning && <Push small className="self-start" onPress={() => midi.learn(null)}>Cancel</Push>}

        <section>
          <h3 className="m-0 mb-1.5 text-[11px] font-medium text-text2">In every project</h3>
          <div className="grid grid-cols-2 gap-1">
            {alwaysThere(model).map((t) => {
              const m = midi.forTarget(t.key);
              return (
                <Button key={t.key} data-midi={t.key} onPress={() => midi.learn(t.key)}
                  className={cx("min-h-[30px] px-2 py-1 rounded-[2px] border-0 text-left text-[11px] leading-tight text-text flex flex-col items-start justify-center",
                    midi.learning === t.key ? "bg-accent text-white" : m ? "bg-accent/30" : "bg-ctl")}>
                  <span className="font-medium">{t.label}</span>
                  {m && <span className="text-[10px] opacity-80">{midi.srcText(m.src)}</span>}
                </Button>
              );
            })}
          </div>
        </section>

        <section id="midi-mappings">
          <h3 className="m-0 mb-1.5 text-[11px] font-medium text-text2">Mappings ({list.length})</h3>
          {!list.length && <p className="m-0 text-text3">None yet.{!canEdit() && " With view access you can map the controls above."}</p>}
          <div className="flex flex-col gap-1.5">
            {list.map((m) => <MappingRow key={m.id} m={m} />)}
          </div>
        </section>
      </div>
    </aside>
  );
}

const pct = (v: number) => `${Math.round(v * 100)}`;

function MappingRow({ m }: { m: Mapping }) {
  const { midi } = useApp();
  const t = midi.target(m.target), cont = t?.kind === "cont";
  const global = t?.global ?? false;
  return (
    <div data-mapping={m.target} className={cx("rounded-[2px] bg-head px-2 py-1.5 flex flex-col gap-1", midi.lastHit === m.id && "shadow-[inset_0_0_0_1px_var(--color-accent)]")}>
      <div className="flex items-start gap-1.5">
        <div className="flex-1 min-w-0">
          <div className={cx("font-medium", !t && "text-text3")}>{midi.label(m)}</div>
          <div className="text-text2 text-[11px]">{m.src.port} · {midi.srcText(m.src)}{global ? " · all projects" : ""}</div>
        </div>
        <Tool aria-label={`Delete the mapping for ${midi.label(m)}`} className="!text-text2 !min-w-6 !h-6 text-[11px]" onPress={() => midi.remove(m.id)}>Delete</Tool>
      </div>
      {cont && <div className="grid grid-cols-[auto_1fr_auto_1fr] items-center gap-x-1.5 gap-y-1 text-[11px]">
        <span className="text-text2">Min</span>
        <RangeField label={`Minimum of ${midi.label(m)}`} value={m.min} onSet={(v) => midi.update(m.id, { min: v })} />
        <span className="text-text2">Max</span>
        <RangeField label={`Maximum of ${midi.label(m)}`} value={m.max} onSet={(v) => midi.update(m.id, { max: v })} />
        <span className="text-text2">Takeover</span>
        <Select small label="Takeover" value={m.takeover} options={TAKEOVERS} className="col-span-3"
          onChange={(v) => midi.update(m.id, { takeover: v as Mapping["takeover"] })} />
        {m.src.kind === "cc" && !m.src.hi && <>
          <span className="text-text2">Knob</span>
          <Select small label="Knob type" value={m.knob} options={KNOB_MODES} className="col-span-3"
            onChange={(v) => midi.update(m.id, { knob: v as Mapping["knob"] })} />
        </>}
      </div>}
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
        className="h-[18px] w-full min-w-0 rounded-[1px] border-0 bg-lane text-text text-[11px] text-right px-1 tabular-nums outline-none shadow-[inset_0_0_0_1px_var(--color-seg)]" />
      <span className="text-text3">%</span>
    </span>
  );
}
