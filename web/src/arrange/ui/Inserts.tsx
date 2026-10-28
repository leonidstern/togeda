// A track's inserts in its header (Leo 2026-10-28, Pro Tools' Edit window
// inserts, one per line under the track name): each plug-in or rack with its
// on/off square and full name, in the order they play, then where the track
// plays to. Track View stays where its knobs are; a click here opens it on
// that plug-in. The same list is on Main's header.

import { useRef, useState, type ReactNode } from "react";
import { Button, Dialog, DialogTrigger, Popover } from "react-aria-components";
import { cx, popPanel } from "../../ui/kit";
import { DRAG } from "../browser";
import { newId, type Track } from "../model";
import { useApp } from "./ctx";
import { PluginPicker, units } from "./TrackView";

/**
 * One line: an insert, the + under them, "N more", or Audio To. 18 px tall
 * with 2 px between, the size of the 0.0 and S boxes and level with their
 * rows (Leo 2026-10-28), so a 64 px track has two.
 */
export const INSERT_LINE = 20;
/** How many lines fit under the name line in a header `h` px tall (4 px above the name, 2 below the last line). */
export const insertLines = (h: number) => Math.max(0, Math.floor((h - 4 - 18 - 2 + 2) / INSERT_LINE));

const line = "h-ctl-xs flex-none flex items-center gap-1 pl-[3px] pr-1.5 rounded-1 text-xs whitespace-nowrap min-w-0";
const STATUS: Record<string, string> = { missing: "Missing", failed: "Failed", limit: "Too many", crashed: "Crashed" };

/** The plug-in's name without its maker in front or a format at the end ("FabFilter Pro-Q 4 (Mono)" is Pro-Q 4). */
export function insertName(name: string, vendor: string): string {
  let n = name.trim();
  if (vendor && n.toLowerCase().startsWith(`${vendor.toLowerCase()} `)) n = n.slice(vendor.length + 1);
  n = n.replace(/\s*\((mono|stereo|m|s|m\/s|s\/m)\)$/i, "").replace(/\s+(vst3?|au|clap|x64)$/i, "");
  return n || name;
}

/**
 * `sel` is what selecting the track sets ("master" for Main); `tail` are the
 * lines after the inserts (Audio To). When they don't all fit, the last line
 * says how many plug-ins more and opens Track View.
 */
export function Inserts({ t, sel, lines, tail = [] }: { t: Track; sel: string; lines: number; tail?: ReactNode[] }) {
  const app = useApp();
  const { act, bridge, model, canEdit, st, fxPanel, ui } = app;
  const [at, setAt] = useState<number | null>(null); // where a dragged insert would go
  const lineEls = useRef(new Map<string, HTMLDivElement>());
  // Rename… or Swap… from an insert's menu, on one of these lines.
  const editing = st.insertEdit?.track === t.id ? st.insertEdit : null;
  const endEdit = () => { st.insertEdit = null; ui.bump(); };
  const edit = canEdit();
  const all = units(t);
  const ready = bridge.state === "ready";
  const chain = bridge.chains.get(t.id);
  // The inserts, then the tail; the + only when there's a line left for it.
  const room = Math.max(0, lines - tail.length);
  const fits = all.length <= room;
  const shown = fits ? all : all.slice(0, Math.max(0, room - 1));
  const more = all.length - shown.length;
  const plus = edit && fits && all.length < room;
  const keep = Math.max(0, lines - shown.length - (more ? 1 : 0) - (plus ? 1 : 0));
  const accepts = (dt: DataTransfer) => edit && (dt.types.includes(DRAG.plugin) || dt.types.includes(DRAG.fx));
  /** The place under the pointer: before the insert whose middle is below it. */
  const placeAt = (e: React.DragEvent<HTMLElement>) => {
    const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-insert]")];
    const i = rows.findIndex((r) => { const b = r.getBoundingClientRect(); return e.clientY < b.top + b.height / 2; });
    return i < 0 ? rows.length : i;
  };
  const chainIndex = (place: number) => (place < shown.length ? t.fx.indexOf(shown[place].slots[0]) : t.fx.length);
  if (!lines) return null;
  return (
    <div className="inserts relative flex flex-col gap-0.5 min-w-0" data-inserts={t.id}
      onDragOver={(e) => {
        if (!accepts(e.dataTransfer)) return;
        e.preventDefault(); e.stopPropagation();
        e.dataTransfer.dropEffect = e.dataTransfer.types.includes(DRAG.fx) ? (e.altKey ? "copy" : "move") : "copy";
        setAt(placeAt(e));
      }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setAt(null); }}
      onDrop={(e) => {
        setAt(null);
        if (!accepts(e.dataTransfer)) return;
        e.preventDefault(); e.stopPropagation();
        const i = chainIndex(placeAt(e));
        const id = e.dataTransfer.getData(DRAG.plugin), moved = e.dataTransfer.getData(DRAG.fx);
        const p = id && bridge.plugins.find((x) => x.id === id);
        if (p) { fxPanel.insert(p, t.id, i); return; }
        if (!moved) return;
        const [track, unit] = moved.split("|");
        if (track === t.id && !e.altKey) {
          // as in Track View: a slot or a rack's slots no longer count where they were
          const before = t.fx.slice(0, i).filter((s) => (unit.startsWith("rack:") ? s.rack === unit.slice(5) : s.key === unit)).length;
          model.placeUnit(t.id, unit, i - before);
        } else if (!unit.startsWith("rack:")) {
          // another track (moves; Option copies), or Option on its own track (copies)
          model.copyFx(track, unit, t.id, i, !e.altKey, newId());
        } else app.toast("Racks move within their own track. Drag the plug-ins in it one by one.");
      }}>
      {shown.map((u, n) => {
        const s = u.slots[0], rack = u.rack;
        const unit = rack ? `rack:${rack.id}` : s.key;
        const off = rack ? rack.bypass : s.bypass;
        const status = !rack && ready ? chain?.slots.find((x) => x.key === s.key)?.status : undefined;
        const word = status && status !== "ok" && status !== "loading" ? STATUS[status] ?? "Not running" : null;
        const name = rack ? rack.name : s.label || insertName(s.name, s.vendor);
        const renaming = editing?.mode === "rename" && editing.unit === unit;
        const picked = st.selectedTrack === sel && st.fxSel.includes(unit);
        return (
          <div key={unit} ref={(el) => { if (el) lineEls.current.set(unit, el); else lineEls.current.delete(unit); }} data-insert={unit} role="group" aria-label={name} draggable={edit && !renaming}
            onDragStart={(e) => { e.stopPropagation(); e.dataTransfer.setData(DRAG.fx, `${t.id}|${unit}`); e.dataTransfer.effectAllowed = "copyMove"; }}
            onClick={(e) => { if ((e.target as HTMLElement).closest("button, input")) return; act.selectTrack(sel); act.selectFx(unit); }}
            onDoubleClick={() => { if (!rack && ready && status === "ok") bridge.openEditor(t.id, s.key); }}
            onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); act.insertMenu(sel, t.id, unit, e.clientX, e.clientY); }}
            className={cx(line, "insert cursor-default", word ? "warn bg-[color-mix(in_srgb,var(--color-yellow)_22%,var(--color-lane))]" : "bg-lane",
              picked && "picked shadow-[inset_0_0_0_1px_var(--color-text)]",
              // Where a dragged insert goes: a 1 px line in the gap above it, or under the last one.
              n === at && "relative before:absolute before:inset-x-0 before:-top-[1.5px] before:h-px before:bg-accent before:pointer-events-none",
              n === shown.length - 1 && at === shown.length && "relative after:absolute after:inset-x-0 after:-bottom-[1.5px] after:h-px after:bg-accent after:pointer-events-none")}>
            <Button data-insert-bypass={unit} aria-label={off ? `Turn on ${name}` : `Turn off ${name}`} aria-pressed={!off} isDisabled={!edit}
              onPress={() => rack ? model.setRack(t.id, rack.id, { bypass: !off }) : model.setFxBypass(t.id, s.key, !off)}
              className="size-3.5 grid place-items-center flex-none border-0 p-0 bg-transparent ">
              {/* Live's device switch, as in Track View: filled while on, an outline while off. */}
              <i className={cx("block size-2 rounded-1", word ? "bg-yellow" : off ? "shadow-[inset_0_0_0_1px_var(--color-text3)]" : "bg-accent")} />
            </Button>
            {renaming
              ? <input data-insert-rename={unit} aria-label={`Rename ${name}`} autoFocus defaultValue={name} maxLength={64}
                  className="flex-1 min-w-0 h-4 px-1 -ml-1 rounded-1 bg-panel text-text text-xs outline-none shadow-[0_0_0_1px_rgba(255,255,255,0.3)]"
                  onFocus={(e) => e.target.select()}
                  onBlur={(e) => { if (st.insertEdit) { const v = e.target.value; endEdit(); if (v.trim() !== name) rack ? model.setRack(t.id, rack.id, { name: v.trim() || rack.name }) : model.setFxLabel(t.id, s.key, v); } }}
                  onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") e.currentTarget.blur(); else if (e.key === "Escape") { endEdit(); } }} />
              : <span className={cx("nm", off && "text-text3")}>{name}</span>}
            {/* Off is the outlined square and the grey name (Leo 2026-10-28: no "Off" word). */}
            {(rack || word) && <span className={cx("ml-auto pl-1.5 text-micro", word ? "text-yellow" : "text-text3")}>
              {word ?? u.slots.length}</span>}
          </div>
        );
      })}
      {more > 0 && (
        <Button data-insert-more={t.id} onPress={() => act.openFx(sel)}
          className={cx(line, "border-0 bg-transparent text-text2 text-micro pl-[18px] outline-none data-hovered:text-text")}>
          {more} more in Track View
        </Button>
      )}
      {plus && <AddInsert t={t} label={all.length ? "+" : "+ Add Plug-in"} />}
      {editing?.mode === "swap" && (() => {
        const s = t.fx.find((x) => x.key === editing.unit), el = lineEls.current.get(editing.unit);
        if (!s || !el) return null;
        const name = s.label || insertName(s.name, s.vendor);
        return (
          <Popover isOpen onOpenChange={(o) => { if (!o) endEdit(); }} triggerRef={{ current: el }} placement="bottom start" offset={4} containerPadding={8}
            className={cx(popPanel, "w-[240px] h-[260px]")}>
            <Dialog aria-label={`Swap ${name}`} className="h-full outline-none p-2 flex flex-col">
              {/* As the card's swap button: the new plug-in takes this one's place, rack and on/off. */}
              <PluginPicker label={`Swap ${name} for`} onClose={endEdit} onPick={(p) => {
                endEdit();
                model.swapFx(t.id, s.key, { key: newId(), plugin: p.id, name: p.name, vendor: p.vendor, format: p.format });
              }} />
            </Dialog>
          </Popover>
        );
      })()}
      {tail.slice(0, keep)}
    </div>
  );
}

/** The + under the inserts: search the plug-ins Togeda Bridge lists and add one at the end. */
function AddInsert({ t, label }: { t: Track; label: string }) {
  const { bridge, fxPanel, toast } = useApp();
  const [open, setOpen] = useState(false);
  const ready = bridge.state === "ready";
  return (
    <DialogTrigger isOpen={open} onOpenChange={(o) => {
      if (o && !ready) { toast("Adding plug-ins needs Togeda Bridge: it lists your plug-ins. Connect to it at the top of Track View."); return; }
      setOpen(o);
    }}>
      <Button data-insert-add={t.id} aria-label={`Add a plug-in to ${t.name}`}
        className={cx(line, "justify-start px-1.5 border-0 bg-transparent text-text3 shadow-[inset_0_0_0_1px_var(--color-lane)] data-hovered:text-text")}>
        {label}
      </Button>
      <Popover placement="bottom start" offset={4} containerPadding={8}
        className={cx("w-[240px] h-[260px]", popPanel)}>
        <Dialog aria-label={`Add a plug-in to ${t.name}`} className="h-full outline-none p-2 flex flex-col">
          <PluginPicker label="Search plug-ins" onClose={() => setOpen(false)} onPick={(p) => { fxPanel.insert(p, t.id); setOpen(false); }} />
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}

/** A line after the inserts, framed so it doesn't read as one: Audio To, a feedback loop warning, Audio From. */
export function TailLine({ children, className, ...p }: { children: ReactNode; className?: string } & Record<`data-${string}`, string>) {
  return <span {...p} className={cx(line, "px-1.5 text-micro text-text2 shadow-[inset_0_0_0_1px_var(--color-ctl)]", className)}>{children}</span>;
}
