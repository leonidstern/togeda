// Find Loop (Leo 2026-11-30, sample cutting pick 4): the cleanest 1 to 16 bar loops in a long take, best first,
// each with what's wrong at its seam; Listen loops it on the timeline, Make Loop puts it on its own track, warped to
// its bars and repeated with a crossfade into each repeat (../loopPlace.ts, the same as `togeda loop --pick`).

import { useState } from "react";
import { Form } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, Push, Sheet } from "../../ui/kit";
import { ScrubField } from "./ScrubField";
import { useApp } from "./ctx";

export function LoopSheet() {
  const app = useApp();
  useSignal(app.ui);
  const info = app.loops.info();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) app.loops.close(); }} id="find-loop" label="Find Loop" side className="w-[min(460px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && <LoopBody info={info} />}
    </Sheet>
  );
}

function LoopBody({ info }: { info: NonNullable<ReturnType<ReturnType<typeof useApp>["loops"]["info"]>> }) {
  const { loops } = useApp();
  const [pick, setPick] = useState(1);
  const [times, setTimes] = useState(4);
  const [ring, setRing] = useState(false);
  const [error, setError] = useState("");
  const row = info.rows.find((r) => r.n === pick) ?? info.rows[0];
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); if (!row) return; const r = loops.make(row.n, { times, ring }); if (!r.ok) setError(r.text); }}>
      <h2 className="m-0 text-title font-medium">Find Loop</h2>
      <p className="m-0 -mt-1.5 text-fg-2 text-sm">{info.name}</p>
      {info.status !== "ready" && <p id="find-loop-status" role={info.status === "error" ? "alert" : undefined} className={cx("m-0 text-sm", info.status === "error" && "text-danger")}>{info.text}</p>}
      {info.status === "ready" && (
        <div role="radiogroup" aria-label="Loops found" className="flex flex-col gap-1 max-h-[46vh] overflow-y-auto">
          {info.rows.map((r) => (
            <div key={r.n} className={cx("grid grid-cols-[1fr_auto] items-center gap-2 rounded-2 px-2 py-1.5", r.n === row?.n ? "bg-accent/15" : "bg-page")}>
              <button type="button" role="radio" aria-checked={r.n === row?.n} id={`find-loop-${r.n}`} onClick={() => setPick(r.n)}
                className="text-left bg-transparent border-0 p-0 text-fg text-sm cursor-default outline-none">
                <span>{r.n}. {r.where} · {r.bars === 1 ? "1 bar" : `${r.bars} bars`} · {r.bpm} BPM · score {r.score}</span>
                <span className="block text-fg-2 text-xs">{r.time} · {r.notes.length ? r.notes.join("; ") : "clean seam"}{r.also ? ` · ${r.also}` : ""}</span>
              </button>
              <Push small id={`find-loop-listen-${r.n}`} onPress={() => { setPick(r.n); loops.listen(r.n); }}>Listen</Push>
            </div>
          ))}
        </div>
      )}
      {info.status === "ready" && (
        <div className="flex items-center gap-4 text-sm">
          <span className="flex items-center gap-1.5 text-fg-2">
            Plays
            <ScrubField id="find-loop-times" label="Times it plays" value={times} digits={0} min={1} max={64} step={1} fine={1}
              onSet={(n) => setTimes(Math.round(n))} onLive={(n) => setTimes(Math.round(n))}
              className="w-[44px] h-ctl-sm bg-page border-0 rounded-2 px-2 text-sm text-fg shadow-[inset_0_0_0_1px_var(--color-fill-2)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]" />
            times
          </span>
          <Checkbox id="find-loop-ring" isSelected={ring} onChange={setRing}>Ring Over Seams</Checkbox>
        </div>
      )}
      {info.status === "ready" && row?.tail && !ring && <p className="m-0 text-warning text-xs">This loop cuts a tail at its end: Ring Over Seams lets the take play on into each repeat.</p>}
      {error && <p role="alert" className="m-0 text-danger text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        <Push data-cancel onPress={() => loops.close()}>Cancel</Push>
        <Push type="submit" primary id="find-loop-ok" isDisabled={info.status !== "ready"}>Make Loop</Push>
      </div>
    </Form>
  );
}
