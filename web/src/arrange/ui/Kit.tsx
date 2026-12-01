// A kit's card in Track View (Leo 2026-11-30, "do pad grid" on the kit card designs, then "recs" on how Live and
// Bitwig do it): the pads of a kit Togeda made in AUSampler (Combine into Kit, Slice to MIDI Track) as Live's Drum
// Rack Pad View. A map of all 128 keys on the left boxes the 16 in view (drag it, or ↑ ↓; Cmd a row); each pad has
// its name and key in full with Mute, Solo and Play on it, lights while its notes play, and an empty one shows its
// key and General MIDI drum; the picked pad gets a strip as in Bitwig's Drum Machine (M, S, Level knob, Listen; "all
// controls like this not sliders"); Update Kit for a kit made from tracks. No pan: AUSampler's zones aren't known to
// take one (not checked on a Mac yet).
// Pads, names and levels: ../kitTracks.ts (kitPads, setPadLevel); mute and solo: model.ts setPadSwitch; sounds an
// agent offered for a pad: ./Offers.tsx under the grid.

import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { Button } from "react-aria-components";
import { cx, Push } from "../../ui/kit";
import type { FxSlot, Track } from "../model";
import { PPQ } from "../model";
import { kitPads, setPadLevel, trackHits, type KitPad } from "../kitTracks";
import { drumName } from "../midiTools";
import { DRAG } from "../browser";
import { Knob } from "./Knob";
import { noteName } from "./PianoRoll";
import { useApp } from "./ctx";
import { OfferLine } from "./Offers";

/** Pads in view, 4 across, the lowest key bottom left (Live, MPCs). */
const PAGE = 16, ROW = 4, TOP = 128 - PAGE;
/** The level knob's range: a pad's level goes -30 to +12 dB here (agents go down to -60). */
const LO = -30, HI = 12;
const toV = (db: number) => (Math.max(LO, Math.min(HI, db)) - LO) / (HI - LO);
const toDb = (v: number) => Math.round((LO + v * (HI - LO)) * 10) / 10;
const dbText = (db: number) => `${db > 0 ? "+" : db < 0 ? "−" : ""}${Math.abs(db).toFixed(1)} dB`;
const title = (s: string) => s.replace(/\b\w/g, (c) => c.toUpperCase()).replace(/ 2b$/, " 2");
/** A pad lights this long after its note starts when the note is shorter (ticks). */
const FLASH = PPQ / 6;
/** The map: one cell a key, 4 a row, the lowest at the bottom; each row this tall (px). */
const MAP_ROW = 3;

/** The pads of a kit, in place of AUSampler's knobs. */
export function KitBody({ t, s }: { t: Track; s: FxSlot }) {
  const { model, undo, canEdit, browse, trackColor, act, playing, playhead } = useApp();
  const pads = kitPads(model, t.id, s);
  const byKey = new Map(pads.map((p) => [p.key, p]));
  const [picked, setPicked] = useState<number | null>(null);
  const first = pads[0]?.key ?? 36;
  const [view, setView] = useState<number | null>(null);
  const at = Math.max(0, Math.min(TOP, view ?? (first >= 36 && pads.every((p) => p.key < 52) ? 36 : first - (first % ROW))));
  const [live, setLive] = useState<number | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const mute = new Set(s.pads?.mute ?? []), solo = new Set(s.pads?.solo ?? []);
  const edit = canEdit();

  // Pads light while their notes play (both Live and Bitwig): the kit track's notes at the playhead, set straight
  // on the pads so nothing renders per frame.
  useEffect(() => {
    let raf = 0, hits: ReturnType<typeof trackHits> | null = null, read = 0;
    const tick = () => {
      raf = requestAnimationFrame(tick);
      const el = grid.current;
      if (!el) return;
      if (!playing()) { if (hits) { hits = null; for (const b of el.querySelectorAll("[data-lit]")) b.removeAttribute("data-lit"); } return; }
      const now = performance.now();
      if (!hits || now - read > 2000) { hits = trackHits(model, t.id); read = now; }
      const ph = playhead(), on = new Set<number>();
      let lo = 0, hi = hits.length;
      while (lo < hi) { const mid = (lo + hi) >> 1; if (hits[mid].tick <= ph) lo = mid + 1; else hi = mid; }
      for (let i = lo - 1; i >= 0 && hits[i].tick > ph - 8 * PPQ; i--) if (ph < Math.max(hits[i].end, hits[i].tick + FLASH)) on.add(hits[i].p);
      for (const b of el.querySelectorAll<HTMLElement>("[data-kit-pad]")) {
        const lit = on.has(Number(b.dataset.kitPad));
        if (lit !== b.hasAttribute("data-lit")) b.toggleAttribute("data-lit", lit);
      }
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [model, t.id, playing, playhead]);

  if (!pads.length) return <p className="m-0 text-xs text-text3 leading-[1.4]">This kit has no pads.</p>;
  const pad = byKey.get(picked ?? -1) ?? pads[0];
  const colorOf = (from: string | null) => trackColor(model.track(from ?? "") ?? t);
  const sources = model.kitSources(t.id).length > 0;
  const db = live ?? pad.gainDb;
  const src = pad.from ? model.track(pad.from) : null;
  const hear = (p: KitPad) => browse.play(`pad:${p.hash}`, DRAG.blob, p.hash, p.name);
  const flip = (p: KitPad, which: "mute" | "solo") => {
    const on = !(which === "mute" ? mute : solo).has(p.key);
    undo.step(`${on ? "" : "Un"}${on ? (which === "mute" ? "Mute" : "Solo") : which} Pad`, () => { model.setPadSwitch(t.id, s.key, p.key, which, on); });
  };
  const move = (to: number) => setView(Math.max(0, Math.min(TOP, to - (to % ROW))));
  const onMapKey = (e: KeyboardEvent) => {
    const step = e.metaKey || e.ctrlKey ? ROW : PAGE;
    if (e.key === "ArrowUp") { e.preventDefault(); move(at + step); }
    else if (e.key === "ArrowDown") { e.preventDefault(); move(at - step); }
  };
  // A press or drag on the map puts the box's middle under the pointer.
  const onMap = (e: PointerEvent<HTMLDivElement>) => {
    if (e.type === "pointermove" && !(e.buttons & 1)) return;
    if (e.type === "pointerdown") e.currentTarget.setPointerCapture(e.pointerId);
    const r = e.currentTarget.getBoundingClientRect();
    const row = Math.floor((r.bottom - e.clientY) / MAP_ROW);
    move((row - 2) * ROW);
  };
  const sw = (on: boolean, kind: "m" | "s") => cx("w-[15px] h-[13px] p-0 border-0 rounded-1 text-micro leading-[13px] text-center data-disabled:opacity-40",
    on ? (kind === "m" ? "bg-orange text-black" : "bg-accent text-white") : "bg-black/30 text-text2");
  return (
    <div data-kit={s.key} className="flex flex-col gap-1.5">
      <div className="flex gap-2 items-start">
        {/* All 128 keys (Live's pad overview, Bitwig's chain scroll area): pads in their track's color, the box the 16 in view. */}
        <div role="slider" tabIndex={0} aria-label={`${t.name} pads in view`} aria-valuemin={0} aria-valuemax={TOP} aria-valuenow={at}
          aria-valuetext={`${noteName(at)} to ${noteName(at + PAGE - 1)}`} data-kit-map={at}
          data-info={`Pads ${noteName(at)} to ${noteName(at + PAGE - 1)} in view. Drag or click to show others, or use ↑ ↓ (Cmd for one row).`}
          onKeyDown={onMapKey} onPointerDown={onMap} onPointerMove={onMap}
          className="relative flex-none grid grid-cols-4 gap-x-px bg-black/40 p-px outline-none focus-visible:outline-1 focus-visible:outline-accent cursor-default"
          style={{ gridTemplateRows: `repeat(32, ${MAP_ROW}px)` }}>
          {Array.from({ length: 128 }, (_, i) => {
            const key = (31 - Math.floor(i / ROW)) * ROW + (i % ROW), p = byKey.get(key);
            return <i key={key} className="block w-[6px] h-[2px]" style={{ background: p ? colorOf(p.from) : "var(--color-ctl)" }} />;
          })}
          <span className="absolute -inset-x-px border border-accent pointer-events-none" style={{ bottom: (at / ROW) * MAP_ROW, height: (PAGE / ROW) * MAP_ROW + 1 }} />
        </div>
        <div ref={grid} className="grid grid-cols-4 gap-[3px] flex-none" role="group" aria-label={`${t.name} pads`}>
          {Array.from({ length: PAGE }, (_, i) => {
            const key = at + (PAGE / ROW - 1 - Math.floor(i / ROW)) * ROW + (i % ROW), p = byKey.get(key);
            if (!p) {
              const gm = drumName(key);
              return (
                <div key={key} className="w-[72px] h-[50px] rounded-1 bg-white/3 px-1 py-0.5 flex flex-col justify-between text-xs leading-[12px] text-text3"
                  data-info={`${noteName(key)}: no pad${gm ? ` (General MIDI's ${gm})` : ""}`}>
                  <span className="[overflow-wrap:anywhere]">{gm ? title(gm) : ""}</span><span className="text-micro tabular-nums">{noteName(key)}</span>
                </div>
              );
            }
            const on = p.key === pad.key, quiet = mute.has(p.key) || (solo.size > 0 && !solo.has(p.key));
            return (
              <div key={key} data-kit-pad={p.key} aria-current={on || undefined}
                className={cx("w-[72px] h-[50px] rounded-1 border-l-[3px] border-solid flex flex-col bg-ctl data-[lit]:bg-[#5c5c63]", /* ds-ok: a lit pad, one step over ctl */ on && "outline outline-1 outline-accent")}
                style={{ borderLeftColor: colorOf(p.from) }}>
                <Button data-kit-pick={p.key} aria-pressed={on} aria-label={`${p.name}, ${noteName(p.key)}`} onPress={() => { setPicked(p.key); setLive(null); }}
                  data-info={`${p.name} on ${noteName(p.key)}${p.from ? `, from ${model.track(p.from)?.name ?? "a deleted track"}` : ""}. Click to pick it.`}
                  className="flex-1 min-h-0 border-0 bg-transparent px-1 pt-0.5 flex items-start text-left text-xs leading-[12px] font-medium [overflow-wrap:anywhere] hover:brightness-110">
                  <span className={cx("line-clamp-2", quiet ? "text-text3" : "text-text")}>{p.name}</span>
                </Button>
                <div className="flex items-center gap-[2px] px-1 pb-0.5">
                  <span className="text-micro leading-[11px] text-text3 tabular-nums mr-auto">{noteName(p.key)}</span>
                  <Button data-kit-mute={p.key} aria-pressed={mute.has(p.key)} aria-label={`Mute ${p.name}`} isDisabled={!edit} onPress={() => flip(p, "mute")}
                    data-info={`Mute ${p.name}: its notes don't play, for everyone`} className={sw(mute.has(p.key), "m")}>M</Button>
                  <Button data-kit-solo={p.key} aria-pressed={solo.has(p.key)} aria-label={`Solo ${p.name}`} isDisabled={!edit} onPress={() => flip(p, "solo")}
                    data-info={`Solo ${p.name}: only soloed pads play, for everyone`} className={sw(solo.has(p.key), "s")}>S</Button>
                  <Button data-kit-play={p.key} aria-label={`Play ${p.name}`} onPress={() => hear(p)} data-info={`Play ${p.name}`}
                    className="w-[15px] h-[13px] p-0 border-0 rounded-1 bg-black/30 grid place-items-center">
                    <i className="block w-0 h-0 border-y-[3.5px] border-y-transparent border-l-[6px] border-l-text2" />
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
        {/* The picked pad, as Bitwig's selected chain strip: its own M and S, then knobs. */}
        <div className="flex-1 min-w-0 flex flex-col items-center gap-1 text-xs text-center" data-kit-picked={pad.key}>
          <span className="font-medium text-sm leading-[15px] [overflow-wrap:anywhere]">{pad.name}</span>
          <span className="text-text2 leading-[14px] [overflow-wrap:anywhere]">
            {noteName(pad.key)}{pad.from ? ` · from ${src?.name ?? "a deleted track"}` : ""}
          </span>
          <div className="flex gap-1">
            <Button aria-pressed={mute.has(pad.key)} aria-label={`Mute ${pad.name}`} isDisabled={!edit} onPress={() => flip(pad, "mute")}
              className={cx("w-6 h-ctl-xs p-0 border-0 rounded-1 text-xs data-disabled:opacity-40", mute.has(pad.key) ? "bg-orange text-black" : "bg-ctl text-text")}>M</Button>
            <Button aria-pressed={solo.has(pad.key)} aria-label={`Solo ${pad.name}`} isDisabled={!edit} onPress={() => flip(pad, "solo")}
              className={cx("w-6 h-ctl-xs p-0 border-0 rounded-1 text-xs data-disabled:opacity-40", solo.has(pad.key) ? "bg-accent text-white" : "bg-ctl text-text")}>S</Button>
          </div>
          <Knob name={`${pad.name} level`} label="Level" value={toV(db)} steps={0} def={toV(0)} disabled={!edit} text={dbText(db)}
            onStart={() => setLive(pad.gainDb)} onChange={(v) => setLive(toDb(v))}
            onEnd={(keep) => {
              const to = live;
              setLive(null);
              if (keep === false || to === null || to === pad.gainDb) return;
              undo.step("Pad Level", () => { setPadLevel(model, t.id, s.key, pad.key, to); });
            }} />
          <Push small data-kit-listen={pad.key} onPress={() => hear(pad)}>Listen</Push>
        </div>
      </div>
      {/* Sounds an agent offered for the picked pad (../offers.ts, `togeda offer <kit>/<pad>`): ‹ › in place, for you only. */}
      {(s.offers?.filter((x) => x.pad === pad.key).length ?? 0) > 1 && <OfferLine key={pad.key} place={{ kind: "pad", track: t.id, key: s.key, pad: pad.key }} />}
      <div className="flex items-center gap-1 text-xs text-text2">
        <span className="tabular-nums whitespace-nowrap">{noteName(at)}–{noteName(at + PAGE - 1)}</span>
        <span className="flex-1" />
        {sources && <Push small isDisabled={!edit} data-kit-update={t.id} onPress={() => act.updateKit(t.id)}>Update Kit</Push>}
        <span className="tabular-nums whitespace-nowrap">{pads.length} pad{pads.length === 1 ? "" : "s"}{mute.size ? ` · ${mute.size} muted` : ""}{solo.size ? ` · ${solo.size} soloed` : ""}</span>
      </div>
    </div>
  );
}
