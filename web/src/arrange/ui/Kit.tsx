// A kit's card in Track View (Leo 2026-11-30, "do pad grid" on the kit card designs): the pads of a kit Togeda made
// in AUSampler (Combine into Kit, Slice to MIDI Track) as a 4 × 4 grid like Live's Drum Rack, 16 a page, each with
// its name and key in full; the picked pad's level and Listen beside it, and Update Kit for a kit made from tracks.
// Pads, names and levels: ../kitTracks.ts (kitPads, setPadLevel), read from the kit's own state (../sampler.ts).

import { useState } from "react";
import { Button } from "react-aria-components";
import { cx, Push } from "../../ui/kit";
import type { FxSlot, Track } from "../model";
import { kitPads, setPadLevel } from "../kitTracks";
import { DRAG } from "../browser";
import { Knob } from "./Knob";
import { noteName } from "./PianoRoll";
import { useApp } from "./ctx";

const PAGE = 16;
/** The level knob's range: a pad's level goes -30 to +12 dB here (agents go down to -60). */
const LO = -30, HI = 12;
const toV = (db: number) => (Math.max(LO, Math.min(HI, db)) - LO) / (HI - LO);
const toDb = (v: number) => Math.round((LO + v * (HI - LO)) * 10) / 10;
const dbText = (db: number) => `${db > 0 ? "+" : db < 0 ? "−" : ""}${Math.abs(db).toFixed(1)} dB`;

/** The pads of a kit, in place of AUSampler's knobs. */
export function KitBody({ t, s }: { t: Track; s: FxSlot }) {
  const { model, undo, canEdit, browse, trackColor, act } = useApp();
  const pads = kitPads(model, t.id, s);
  const [picked, setPicked] = useState<number | null>(null);
  const [page, setPage] = useState(0);
  const [live, setLive] = useState<number | null>(null);
  if (!pads.length) return <p className="m-0 text-xs text-text3 leading-[1.4]">This kit has no pads.</p>;
  const pad = pads.find((p) => p.key === picked) ?? pads[0];
  const pages = Math.ceil(pads.length / PAGE), at = Math.min(page, pages - 1);
  const shown = pads.slice(at * PAGE, at * PAGE + PAGE);
  const colorOf = (from: string | null) => trackColor(model.track(from ?? "") ?? t);
  const sources = model.kitSources(t.id).length > 0;
  const edit = canEdit();
  const db = live ?? pad.gainDb;
  const src = pad.from ? model.track(pad.from) : null;
  return (
    <div data-kit={s.key} className="flex flex-col gap-1.5">
      <div className="flex gap-2.5 items-start">
        <div className="grid grid-cols-4 gap-[3px] flex-none" role="group" aria-label={`${t.name} pads`}>
          {Array.from({ length: PAGE }, (_, i) => {
            const p = shown[i];
            if (!p) return <div key={`e${i}`} className="w-[64px] h-[46px] rounded-1 bg-white/3" />;
            const on = p.key === pad.key;
            return (
              <Button key={p.key} data-kit-pad={p.key} aria-pressed={on} aria-label={`${p.name}, ${noteName(p.key)}`}
                onPress={() => { setPicked(p.key); setLive(null); browse.play(`pad:${p.hash}`, DRAG.blob, p.hash, p.name); }}
                data-info={`${p.name} on ${noteName(p.key)}${p.from ? `, from ${model.track(p.from)?.name ?? "a deleted track"}` : ""}. Click to pick it and hear it.`}
                className={cx("w-[64px] h-[46px] rounded-1 border-0 border-l-[3px] border-solid px-1 py-0.5 flex flex-col justify-between items-start text-left bg-ctl hover:brightness-110",
                  on && "outline outline-1 outline-accent")}
                style={{ borderLeftColor: colorOf(p.from) }}>
                <span className="text-xs leading-[12px] font-medium text-text line-clamp-2 [overflow-wrap:anywhere]">{p.name}</span>
                <span className="text-micro leading-[11px] text-text3 tabular-nums">{noteName(p.key)}</span>
              </Button>
            );
          })}
        </div>
        <div className="flex-1 min-w-0 flex flex-col gap-1 text-xs" data-kit-picked={pad.key}>
          <span className="font-medium text-sm leading-[15px] [overflow-wrap:anywhere]">{pad.name}</span>
          <span className="text-text2 leading-[14px] [overflow-wrap:anywhere]">
            {noteName(pad.key)}{pad.from ? ` · from ${src?.name ?? "a deleted track"}` : ""}
          </span>
          <Knob name={`${pad.name} level`} label="Level" value={toV(db)} steps={0} def={toV(0)} disabled={!edit} text={dbText(db)}
            onStart={() => setLive(pad.gainDb)} onChange={(v) => setLive(toDb(v))}
            onEnd={(keep) => {
              const to = live;
              setLive(null);
              if (keep === false || to === null || to === pad.gainDb) return;
              undo.step("Pad Level", () => { setPadLevel(model, t.id, s.key, pad.key, to); });
            }} />
          <Push small data-kit-listen={pad.key} onPress={() => browse.play(`pad:${pad.hash}`, DRAG.blob, pad.hash, pad.name)}>Listen</Push>
        </div>
      </div>
      <div className="flex items-center gap-1 text-xs text-text2">
        {pages > 1 && Array.from({ length: pages }, (_, n) => (
          <Button key={n} data-kit-page={n} aria-pressed={n === at} onPress={() => setPage(n)}
            className={cx("h-ctl-xs px-1.5 border-0 rounded-1 text-xs tabular-nums", n === at ? "bg-accent text-white" : "bg-ctl text-text")}>
            {n * PAGE + 1}-{Math.min(pads.length, n * PAGE + PAGE)}
          </Button>
        ))}
        <span className="flex-1" />
        {sources && <Push small isDisabled={!edit} data-kit-update={t.id} onPress={() => act.updateKit(t.id)}>Update Kit</Push>}
        <span className="tabular-nums whitespace-nowrap">{pads.length} pad{pads.length === 1 ? "" : "s"}</span>
      </div>
    </div>
  );
}
