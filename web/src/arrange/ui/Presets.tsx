// Presets on the device (Leo 2026-10-29: design A of the UX round, as Pro
// Tools' and Logic's plug-in headers): under each rack's title bar and each
// plug-in card's, ‹ and › step through the presets, the name opens the
// preset menu, Compare plays the preset as loaded and back, and Save saves
// it. The menu lists your presets for this plug-in and format (or your rack
// presets), then the plug-in's own and its preset files through Togeda
// Bridge. Data: ../presets.ts.

import { useEffect, useState, type ReactNode } from "react";
import { Button, Form } from "react-aria-components";
import { askConfirm, askText } from "../../ui/ask";
import { cx, fieldClass, Push, Sheet, sheetH2 } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { signal, useSignal } from "../../ui/store";
import { COLLECTIONS, collectionName, useCollections } from "../collections";
import { DRAG } from "../browser";
import { newId, presetOf, type Track } from "../model";
import {
  backToPreset, copyUnit, deletePreset, factoryPresets, isComparing, loadFactoryPreset, loadPreset, presetsFor, presetsLoaded, presetState,
  presets, rackPresets, renamePreset, savePreset, unitIndex, usePresets, type FactoryPreset, type PresetEntry, type PresetHost,
} from "../presets";
import { useApp, type MenuEntry } from "./ctx";

const arrow = "h-5 w-5 grid place-items-center flex-none text-text2 hover:bg-white/6 data-disabled:opacity-40";
const tiny = "h-ctl-xs px-1.5 text-xs leading-none whitespace-nowrap flex-none border-0 rounded-1 bg-ctl text-text data-disabled:opacity-40";

/** What the preset line and menus need from the page. */
export function usePresetHost(): PresetHost & { canEdit: () => boolean; toast: (t: string) => void } {
  const { model, bridge, projectId, canEdit, toast } = useApp();
  return { model, bridge, project: projectId, user: () => model.user, canEdit, toast };
}

/** A running plug-in's own presets and preset files ([] until Togeda Bridge lists them, or when it doesn't run here). */
function useFactory(t: Track, key: string | null): FactoryPreset[] {
  const { bridge } = useApp();
  const s = key ? t.fx.find((x) => x.key === key) : undefined;
  const running = !!s && bridge.state === "ready" && bridge.chains.get(t.id)?.slots.find((x) => x.key === s.key)?.status === "ok";
  const [list, setList] = useState<{ plugin: string; items: FactoryPreset[] } | null>(null);
  useEffect(() => {
    if (!running || !s) return;
    let live = true;
    void factoryPresets(bridge, t, s.key, s.plugin).then((items) => { if (live) setList({ plugin: s.plugin, items }); });
    return () => { live = false; };
  }, [running, s?.plugin]); // eslint-disable-line react-hooks/exhaustive-deps
  return running && s && list?.plugin === s.plugin ? list.items : [];
}

type Choice = { kind: "mine"; e: PresetEntry } | { kind: "factory"; i: number; f: FactoryPreset };

/**
 * The preset line of a rack (`rack:<id>`) or plug-in card: ‹ name › Compare
 * Save. `onUnit` follows the rack or slot when a preset replaces it (a new
 * key), so a selection can move with it.
 */
export function PresetLine({ t, unit, onUnit, inline, children }: {
  t: Track; unit: string; onUnit?: (unit: string) => void; inline?: boolean;
  /** After the save arrow (the rack's ··· menu), so it stays at the right end. */
  children?: ReactNode;
}) {
  const app = useApp();
  const h = usePresetHost();
  usePresets();
  const rack = unit.startsWith("rack:");
  const slot = rack ? null : t.fx.find((s) => s.key === unit) ?? null;
  const factory = useFactory(t, slot?.key ?? null);
  const { ref, changed } = presetState(t, unit);
  const comparing = isComparing(t.id, unit);
  const edit = h.canEdit();
  const mine = rack ? rackPresets() : slot ? presetsFor(slot).here : [];
  const choices: Choice[] = [...mine.map((e): Choice => ({ kind: "mine", e })), ...factory.map((f, i): Choice => ({ kind: "factory", i, f }))];
  const at = choices.findIndex((c) => (c.kind === "mine" ? c.e.id === ref?.id : !!ref?.factory && c.f.name === ref.name));
  const what = rack ? "rack" : slot?.name ?? "plug-in";

  const run = (p: Promise<string | null | void> | string | null | void) => {
    void Promise.resolve(p).then((u) => { if (typeof u === "string") onUnit?.(u); }, (e: unknown) => h.toast(e instanceof Error ? e.message : String(e)));
  };
  const load = (c: Choice) => {
    if (!edit) return;
    if (c.kind === "mine") run(loadPreset(h, c.e, t.id, unitIndex(t, unit), unit));
    else if (slot) run(loadFactoryPreset(h, t, slot.key, c.i, c.f.name));
  };
  const step = (dir: 1 | -1) => {
    if (!choices.length) return;
    load(choices[at < 0 ? (dir > 0 ? 0 : choices.length - 1) : (at + dir + choices.length) % choices.length]);
  };
  const save = () => run(askAndSave(h, t, unit, ref?.name ?? (rack ? t.racks.find((r) => r.id === unit.slice(5))?.name : slot?.name) ?? ""));
  const menu = (x: number, y: number, keyboard = false) => app.act.openMenu(x, y, presetMenu(h, t, unit, choices, at, changed, load, onUnit), keyboard);

  return (
    // ‹ name › and then Compare and the arrow: one row when there is room, else
    // Compare and the arrow wrap to the right of a second row. Names wrap
    // between words. In a rack's title bar (`inline`) it sits after the name.
    <div data-preset-line={unit} className={cx("flex flex-wrap items-center gap-x-0.5 pr-0.5 min-w-0",
      inline ? "flex-1 basis-[232px] min-h-5" : "flex-none min-h-5 bg-raised border-b border-line")}
      data-info={`${rack ? "Rack" : "Plug-in"} presets: ‹ and › step through them, the name lists them, Compare plays the preset as loaded, the arrow saves.`}>
      <span className="flex-1 basis-[96px] min-h-5 flex items-center gap-0.5">
        <Button aria-label={`Previous ${what} preset`} isDisabled={!edit || !choices.length} onPress={() => step(-1)} className={arrow}>
          <Icon name="chevron" className="rotate-90" />
        </Button>
        <Button data-preset-menu={unit} aria-label={`Presets for ${what}: ${ref?.name ?? "no preset"}`}
          onPress={(e) => { const r = (e.target as HTMLElement).getBoundingClientRect(); menu(r.left, r.bottom + 2, e.pointerType === "keyboard"); }}
          className="flex-1 min-h-5 flex items-center gap-1 px-1 py-px text-left text-xs leading-[13px] hover:bg-white/6">
          <span className={cx("break-words", !ref && "text-text3")} data-preset-name={unit}>{ref?.name ?? "No preset"}</span>
          <Icon name="chevron" className="text-text2 flex-none" />
        </Button>
        <Button aria-label={`Next ${what} preset`} isDisabled={!edit || !choices.length} onPress={() => step(1)} className={arrow}>
          <Icon name="chevron" className="-rotate-90" />
        </Button>
      </span>
      <span className="ml-auto min-h-5 flex-none flex items-center gap-0.5">
        <Button data-preset-compare={unit} aria-pressed={comparing} isDisabled={!edit || (!changed && !comparing)}
          onPress={() => run(backToPreset(h, t, unit, true))}
          className={cx(tiny, comparing && "bg-accent text-white")}>Compare</Button>
        <Button data-preset-save={unit} aria-label={`Save ${what} preset`} onPress={save} className={arrow}>
          <Icon name="save" />
        </Button>
        {children}
      </span>
    </div>
  );
}

/** The preset menu's entries: the presets to load, then Save, Save as New, Rename, Delete and Back To. */
function presetMenu(h: ReturnType<typeof usePresetHost>, t: Track, unit: string, choices: Choice[], at: number, changed: boolean,
  load: (c: Choice) => void, onUnit?: (u: string) => void): MenuEntry[] {
  const rack = unit.startsWith("rack:");
  const slot = rack ? null : t.fx.find((s) => s.key === unit) ?? null;
  const { ref } = presetState(t, unit);
  const own = ref?.id ? choices.find((c): c is Extract<Choice, { kind: "mine" }> => c.kind === "mine" && c.e.id === ref.id)?.e ?? null : null;
  const edit = h.canEdit();
  const head = (id: string, label: string): MenuEntry => ({ id, label, disabled: true, run: () => {} });
  const out: MenuEntry[] = [head("h-mine", rack ? "Your rack presets" : `Your ${slot?.name} presets (${slot?.format})`)];
  const mine = choices.filter((c) => c.kind === "mine");
  if (!mine.length) out.push(head("none", rack ? "None saved yet: save this rack with the arrow" : "None saved yet"));
  choices.forEach((c, i) => {
    if (c.kind === "factory" && (i === 0 || choices[i - 1].kind === "mine" || (choices[i - 1] as Extract<Choice, { kind: "factory" }>).f.folder !== c.f.folder)) {
      out.push("-", head(`h-f${i}`, c.f.file ? `Preset files${c.f.folder ? `: ${c.f.folder}` : ""}` : `${slot?.name}'s own presets`));
    }
    out.push({ id: `p${i}`, label: c.kind === "mine" ? c.e.name : c.f.name, checked: i === at, disabled: !edit, run: () => load(c) });
  });
  const other = slot ? presetsFor(slot).other : 0;
  const name = ref?.name ?? "";
  const run = (p: Promise<unknown>) => void p.catch((e: unknown) => h.toast(e instanceof Error ? e.message : String(e)));
  out.push("-",
    { id: "save", label: own ? `Save "${name}"` : "Save", disabled: !own || !changed, run: () => run(savePreset(h, t.id, unit, own!.name, own!.colors, own)) },
    { id: "save-new", label: "Save as New Preset…", run: () => run(askAndSave(h, t, unit, name)) },
    { id: "rename", label: "Rename Preset…", disabled: !own, run: () => run((async () => {
      const v = await askText({ title: "Rename Preset", label: "Name", value: name, ok: "Rename" });
      if (v && own) { await renamePreset(own, v); if (edit) h.model.setPresetRef(t.id, unit, { ...ref!, name: v.trim().slice(0, 64) }); }
    })()) },
    { id: "delete", label: "Delete Preset…", danger: true, disabled: !own, run: () => run((async () => {
      if (own && await askConfirm({ title: `Delete "${own.name}"?`, message: "It goes from your presets. Racks and plug-ins already loaded with it keep their settings.", ok: "Delete", danger: true }))
        await deletePreset(own);
    })()) },
    { id: "back", label: name ? `Back to "${name}"` : "Back to the Preset", disabled: !edit || !changed, run: () => { const u = backToPreset(h, t, unit, false); if (u) onUnit?.(u); } },
  );
  if (other) out.push("-", head("other", `${other} preset${other === 1 ? "" : "s"} of another format of ${slot?.name} don't load here.`));
  return out;
}

// ---------- Save as New ----------

type Ask = { title: string; name: string; saved: string[]; taken: PresetEntry[]; done: (v: { name: string; colors: number } | null) => void };
let asking: Ask | null = null;
const askChanged = signal();

export async function askAndSave(h: ReturnType<typeof usePresetHost>, t: Track, unit: string, name: string): Promise<string | null> {
  if (!presetsLoaded()) { h.toast("Sign in to save presets: they're kept in your account."); return null; }
  const got = presetOf(t, unit);
  if (!got) return null;
  const rack = got.body.rack;
  const mapped = rack ? rack.macros.filter((m) => m.maps.length).length : 0;
  const names = got.slots.map((s) => `${s.name} (${s.format})`).join(", ");
  const saved = rack
    ? [`Saved: ${names}, each with its settings, and the 8 macros with their names, values and mappings (${mapped} in use).`]
    : [`Saved: ${names} with its settings and Configure look.`];
  saved.push("Not saved: the track, its volume, sends and automation.", "Saved to your account, for every project on every computer.");
  const taken = rack ? rackPresets() : presetsFor(got.slots[0]).here;
  const answer = await new Promise<{ name: string; colors: number } | null>((done) => {
    asking?.done(null);
    asking = { title: rack ? "Save Rack Preset" : "Save Plug-in Preset", name, saved, taken, done };
    askChanged.bump();
  });
  if (!answer) return null;
  const over = taken.find((e) => e.name.toLowerCase() === answer.name.trim().toLowerCase()) ?? null;
  const e = await savePreset(h, t.id, unit, answer.name, answer.colors, over);
  h.toast(`Saved "${e.name}" to your presets.`);
  return null;
}

/** The Save as New sheet; mounted once (App.tsx). */
export function SavePresetHost() {
  useSignal(askChanged);
  useCollections();
  const q = asking;
  const close = (v: { name: string; colors: number } | null) => {
    if (!q || asking !== q) return;
    asking = null;
    askChanged.bump();
    q.done(v);
  };
  return (
    <Sheet isOpen={!!q} onOpenChange={(o) => { if (!o) close(null); }} id="save-preset" label={q?.title ?? ""} className="w-[min(420px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {q && <SaveBody key={askChanged.get()} q={q} close={close} />}
    </Sheet>
  );
}

function SaveBody({ q, close }: { q: Ask; close: (v: { name: string; colors: number } | null) => void }) {
  const [name, setName] = useState(q.name);
  const [colors, setColors] = useState(0);
  const replaces = q.taken.some((e) => e.name.toLowerCase() === name.trim().toLowerCase());
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); if (name.trim()) close({ name: name.trim(), colors }); }}>
      <h2 className={sheetH2}>{q.title}</h2>
      <label className="flex flex-col gap-1 text-xs text-text2">Name
        <input name="preset-name" autoFocus value={name} maxLength={64} className={cx(fieldClass, "w-full text-base")}
          onChange={(e) => setName(e.target.value)} onFocus={(e) => e.target.select()} onKeyDown={(e) => e.stopPropagation()} />
      </label>
      <div className="flex flex-col gap-1">
        <span className="text-xs text-text2">Collections</span>
        <div className="flex flex-wrap gap-1" role="group" aria-label="Collections">
          {COLLECTIONS.map((c, i) => {
            const on = !!(colors & (1 << i));
            return (
              <Button key={i} data-preset-color={i} aria-pressed={on} onPress={() => setColors(colors ^ (1 << i))}
                className={cx("h-ctl px-2 flex items-center gap-1.5 rounded-2 text-sm", on ? "bg-accent text-white" : "bg-ctl text-text data-hovered:bg-sel")}>
                <span aria-hidden className="size-2 rounded-1" style={{ background: c.color }} />{collectionName(i)}
              </Button>
            );
          })}
        </div>
      </div>
      <ul className="m-0 pl-4 flex flex-col gap-1 text-sm text-text2 leading-[1.4]">
        {q.saved.map((s) => <li key={s}>{s}</li>)}
      </ul>
      <div className="flex justify-end gap-2 mt-1">
        <Push data-cancel onPress={() => close(null)}>Cancel</Push>
        <Push type="submit" primary data-ok isDisabled={!name.trim()}>{replaces ? "Replace Preset" : "Save Preset"}</Push>
      </div>
    </Form>
  );
}

// ---------- Drops on a chain (Track View and the inserts) ----------

/** Whether a drag can land in a chain besides plug-ins: presets, and racks and plug-ins from any chain. */
export const chainDrag = (dt: DataTransfer) => dt.types.includes(DRAG.preset) || dt.types.includes(DRAG.fx);

/**
 * A preset from the browser, or a rack or plug-in from another track's
 * chain (moved; Option copies, as Pro Tools' inserts), dropped at `index`
 * of `t`'s chain. False when it was something else (a move within the chain).
 */
export function dropOnChain(h: ReturnType<typeof usePresetHost>, dt: DataTransfer, t: Track, index: number, copy: boolean): boolean {
  const id = dt.getData(DRAG.preset);
  if (id) {
    const e = presets().find((x) => x.id === id);
    if (e) void loadPreset(h, e, t.id, index, null).catch((err: unknown) => h.toast(err instanceof Error ? err.message : String(err)));
    return true;
  }
  const moved = dt.getData(DRAG.fx);
  if (!moved) return false;
  const [track, unit] = moved.split("|");
  if (track === t.id && !copy) return false;
  const from = h.model.fxTracks().find((x) => x.id === track);
  if (!from) return true;
  if (unit.startsWith("rack:")) copyUnit(h, from, unit, t.id, index, !copy);
  else h.model.copyFx(track, unit, t.id, index, !copy, newId());
  return true;
}
