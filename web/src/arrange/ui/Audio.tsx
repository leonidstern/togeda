// Audio menu in the top bar: latency mode (Low or Safe, ../latency.ts), the
// output latency the browser reports, Chrome's dropout count, a warning when
// the output device is not at 48 kHz, and the direct monitoring tip.

import { useEffect, useState } from "react";
import { Button, Dialog, DialogTrigger, Popover } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Seg, segItem, segOn, Tip } from "../../ui/kit";
import { ENGINE_RATE, HIGH_LATENCY_MS } from "../latency";
import { useApp } from "./ctx";

const toolClass = "h-7 min-w-8 border-0 rounded-md bg-transparent text-text px-2 whitespace-nowrap inline-flex items-center justify-center gap-[5px] hover:bg-white/8 data-pressed:bg-ctl";
const khz = (r: number) => `${(r / 1000).toFixed(r % 1000 ? 1 : 0)} kHz`;

export function AudioMenu() {
  return (
    <DialogTrigger>
      <Tip text="Audio: latency and device"><Button id="audio-toggle" aria-label="Audio" className={cx(toolClass, "!text-text2")}>
        <svg width="18" height="14" viewBox="0 0 18 14" aria-hidden="true" className="stroke"><path d="M1.5 5h3l4-3.5v11l-4-3.5h-3zM11.5 4.5a3.5 3.5 0 0 1 0 5M13.8 2.2a6.8 6.8 0 0 1 0 9.6" /></svg>
      </Button></Tip>
      <Popover placement="bottom end" offset={6} containerPadding={8}
        className="w-[300px] rounded-lg bg-sheet text-text text-[13px] leading-[1.35] outline-none shadow-[0_10px_30px_rgba(0,0,0,0.55),inset_0_0_0_1px_rgba(255,255,255,0.1)]">
        <Dialog id="audio-menu" aria-label="Audio" className="outline-none p-3.5 flex flex-col gap-3"><AudioBody /></Dialog>
      </Popover>
    </DialogTrigger>
  );
}

function AudioBody() {
  const app = useApp();
  useSignal(app.ui);
  // Live numbers while the menu is open.
  const [, tick] = useState(0);
  useEffect(() => { const t = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(t); }, []);
  const a = app.audio();
  const total = a.baseMs !== null && a.outputMs !== null ? a.baseMs + a.outputMs : null;
  return (
    <>
      <div className="flex items-center gap-2">
        <span className="flex-1 font-semibold">Latency</span>
        <Seg role="group" aria-label="Latency">
          {(["low", "safe"] as const).map((m) => (
            <Button key={m} data-mode={m} isDisabled={a.recording} aria-pressed={a.mode === m}
              className={cx(segItem, a.mode === m && segOn, "disabled:opacity-40")} onPress={() => app.act.setLatency(m)}>
              {m === "low" ? "Low" : "Safe"}
            </Button>
          ))}
        </Seg>
      </div>
      <p className="m-0 text-text2 text-[12px]">
        Low uses the smallest buffer your browser allows. Safe uses a larger one: pick it if you hear clicks.
        {a.dropouts !== null && " Session switches to Safe by itself after repeated dropouts."}
      </p>
      <dl id="audio-status" className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[12px]">
        <dt className="text-text2">Output latency</dt>
        <dd className="m-0" data-field="latency">
          {total === null ? "Starts with playback" : `${total.toFixed(1)} ms`}
          {total !== null && <span className="text-text3"> ({a.baseMs!.toFixed(1)} buffer + {a.outputMs!.toFixed(1)} device)</span>}
        </dd>
        <dt className="text-text2">Dropouts</dt>
        <dd className="m-0" data-field="dropouts">{a.dropouts === null ? (a.started ? "Not reported by this browser" : "–") : a.dropouts}</dd>
        {a.deviceRate !== null && <><dt className="text-text2">Output device</dt><dd className="m-0" data-field="rate">{khz(a.deviceRate)}</dd></>}
      </dl>
      {total !== null && total > HIGH_LATENCY_MS && (
        <p id="audio-slow-warning" className="m-0 text-[12px] text-yellow">
          This output is slow, likely Bluetooth. Use wired headphones or your audio interface to record and play in time.
        </p>
      )}
      {a.deviceRate !== null && a.deviceRate !== ENGINE_RATE && (
        <p id="audio-rate-warning" className="m-0 text-[12px] text-yellow">
          Your output device runs at {khz(a.deviceRate)}, so the browser converts Session's 48 kHz audio, which adds latency.
          Set the device to 48 kHz (on a Mac: Audio MIDI Setup), then reload.
        </p>
      )}
      <p className="m-0 text-text2 text-[12px] border-t border-white/10 pt-2.5">
        Recording: to hear yourself without delay, use your audio interface's direct monitoring. Takes are moved back by the latency automatically.
      </p>
    </>
  );
}
