// Track View (Detail View, Leo 2026-10-27): the selected track's plug-in chain
// as cards, signal flowing left to right, as Live's device view. Name, colour,
// volume, pan, sends and mute live in the track header, its right-click menu
// and the Mixer (Leo 16:41: no settings column here). Togeda Bridge runs the
// plug-ins; without it, or without a plug-in on this computer, a card is read-only
// and says the track plays without it (rendered copies for collaborators come
// later: bridge/conflicts.md).

import { useRef, useState, type ReactNode } from "react";
import { Button, Dialog, DialogTrigger, Menu, MenuItem, MenuTrigger, Popover, Separator, SubmenuTrigger } from "react-aria-components";
import { Checkbox, cx, fieldClass, menuItemLit, menuPop, nameBreaks, popPanel, Push, Select, useTypingFocus } from "../../ui/kit";
import { catalogOn, setCatalogOn } from "../bridge/catalog";
import { LINKS, type Param, type PluginInfo, type SlotStatus } from "../bridge/client";
import { macroValue, newId, type FxRack, type FxSlot, type Track } from "../model";
import { isMac, keyLabel } from "../keys";
import { Knob } from "./Knob";
import { FxPicture } from "./FxPicture";
import { IoMeter, useMeterOn } from "./meters";
import { bandGr, kindOf, measuredEq, picture, shortName, type Kind, type Picture } from "./pluginPicture";
import { useApp } from "./ctx";
import { Icon } from "../../ui/Icon";
import { DRAG } from "../browser";
import { collectionsOf, useCollections } from "../collections";
import { collectionEntries, collectionKey, CollectionDots } from "./Collections";
import { chainDrag, dropOnChain, PresetLine, useCardPresets, usePresetHost } from "./Presets";
import { fmtLatency } from "../latency";
import { BRIDGE, BRIDGE_DOWNLOAD, BRIDGE_GET, BRIDGE_START, BRIDGE_TITLE, BRIDGE_ZIP } from "../bridge/name";
import { inApp } from "../../app";

const STATUS: Record<string, string> = {
  loading: "Loading…",
  missing: `Not installed on this ${isMac ? "Mac" : "PC"}`,
  limit: "Too many plug-ins on this track",
};
const dot = (on: boolean, warn = false) => <span className={cx("size-2 rounded-full flex-none", warn ? "bg-yellow" : on ? "bg-green" : "bg-text3")} />;

/** Togeda Bridge's state and what to do about it: the Track View header and Places. */
// Where to get it (docs/guide/03-togeda-bridge.md): said on the page, not
// only in the guide (I1). Never in the Togeda window: it is the app.
const linkCls = "text-accent hover:underline whitespace-nowrap";
function GetBridge({ short = false }: { short?: boolean }) {
  if (inApp) return null;
  return <a href={BRIDGE_ZIP} target="_blank" rel="noopener" className={linkCls}>{short ? BRIDGE_GET : BRIDGE_DOWNLOAD}</a>;
}

/**
 * Togeda Bridge's state with what to do next. `quiet`: nothing here needs it
 * yet (no track selected), so Connect isn't the blue button. `stacked`: a
 * narrow panel, with a line on what Bridge is.
 */
export function BridgeStatus({ quiet = false, stacked = false }: { quiet?: boolean; stacked?: boolean }) {
  const { bridge: b } = useApp();
  const [code, setCode] = useState("");
  const pair = () => { if (code.replace(/\D/g, "").length === 6) void b.pair(code); };
  if (b.state === "ready") return <BridgeMenu />;
  if (b.state === "connecting") return <span className="flex items-center gap-2 text-sm text-text2">{dot(false)}{b.message || `Looking for ${BRIDGE}…`}</span>;
  if (b.state === "pairing") {
    return (
      <span className="flex items-center gap-2 text-sm text-text2">
        Enter the code {BRIDGE} shows:
        <input id="fx-code" inputMode="numeric" maxLength={7} placeholder="123 456" autoComplete="off" aria-label="Pairing code"
          value={code} onChange={(e) => setCode(e.target.value)} onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") pair(); }}
          className={cx(fieldClass, "h-6 w-[90px] tracking-[1px]")} />
        <Push small primary data-fx="pair" onPress={pair}>Pair</Push>
        {b.message && <span className="text-yellow">{b.message}</span>}
      </span>
    );
  }
  const status = <span className="flex items-center gap-2 min-w-0">{dot(false)}<span className="min-w-0" data-info={b.message}>{b.message || `${BRIDGE_START} isn't running`}</span></span>;
  // In the Togeda window Bridge is this app: try again instead of opening it.
  const connect = <Push small primary={!quiet} data-fx="connect" onPress={() => void (inApp ? b.connect() : b.open())}>{inApp ? "Try Again" : `Open ${BRIDGE_TITLE}`}</Push>;
  if (stacked) {
    return (
      <span className="flex flex-col items-start gap-2 text-sm text-text2">
        {!inApp && <span className="leading-[1.4]">{isMac
          ? "The Togeda app runs your Audio Unit, VST3 and CLAP plug-ins for Togeda in the browser, and opens Togeda in its own window."
          : "Togeda Bridge is a small app that runs your VST3 and CLAP plug-ins next to the browser."}</span>}
        {status}{connect}<GetBridge />
      </span>
    );
  }
  return (
    <span className="flex items-center gap-2 text-sm text-text2 min-w-0">
      {status}{connect}<GetBridge short />
    </span>
  );
}

/** A button that opens the bridge's numbers in full, written out (Leo
 *  2026-10-27: not in the Track View). Dropouts show on the button itself. */
function BridgeMenu() {
  const { bridge: b, canEdit, fxPanel } = useApp();
  const [share, setShare] = useState(catalogOn);
  const s = b.stats();
  const warn = !!s && s.dropouts > 0;
  const ms = (v: number) => `${v.toFixed(1)} ms`;
  const row = (k: string, v: ReactNode) => <><dt className="text-text2 whitespace-nowrap">{k}</dt><dd className="m-0 tabular-nums">{v}</dd></>;
  return (
    <DialogTrigger>
      <Button data-fx="bridge" className={cx("h-ctl-sm px-2 flex-none flex items-center gap-1.5 text-sm whitespace-nowrap rounded-2 bg-ctl data-hovered:bg-sel data-pressed:bg-sel",
        warn ? "text-yellow" : "text-text")}>
        {dot(true, warn)}{BRIDGE_TITLE}{warn && ` · ${s.dropouts} dropout${s.dropouts === 1 ? "" : "s"}`}<Icon name="chevron" />
      </Button>
      <Popover placement="bottom end" offset={6} containerPadding={8}
        className={cx("w-[300px] text-sm leading-[1.35]", popPanel)}>
        <Dialog id="bridge-menu" aria-label={BRIDGE_TITLE} className="outline-none p-3.5 flex flex-col gap-3">
          {({ close }) => <>
            <div className="flex items-center gap-2 text-base font-medium">{dot(true, warn)}{BRIDGE_TITLE}{inApp ? "" : ` ${b.version}`} · connected</div>
            <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
              {row("Plug-ins", <>{b.plugins.length} found{b.scanning && <span className="text-text3"> (looking for more…)</span>}</>)}
              {!b.url.startsWith("wss") && row("Connection", "Unencrypted, on this computer")}
              {s ? <>
                {row("Round trip", <>{ms(s.rtt50)} <span className="text-text3">(p95 {s.rtt95.toFixed(1)}, max {s.rttMax.toFixed(1)})</span></>)}
                {row("Dropouts", `${s.dropouts} since Play, ${s.warmup} at start`)}
                {s.ahead !== null && row("Headroom", `${s.ahead.toFixed(0)} ms ahead of playback`)}
                {s.cpu !== null && row("CPU", `${s.cpu.toFixed(0)}% of one core`)}
                {s.cpu !== null && s.net !== null && s.load !== null && row("Where it goes",
                  `Plug-ins ${(s.load * 100).toFixed(1)}%, streaming ${s.net.toFixed(1)}%, the app and plug-in windows ${Math.max(0, s.cpu - s.load * 100 - s.net).toFixed(1)}%`)}
                {s.load !== null && row("Plug-in load", `${(s.load * 100).toFixed(1)}% of real time, ${s.chains} track${s.chains === 1 ? "" : "s"}`)}
                {s.resets > 0 && row("Resets", `Plug-ins reset ${s.resets} time${s.resets === 1 ? "" : "s"} in the last second`)}
                {row("Traffic", `${s.outMBs.toFixed(1)} MB/s out, ${s.backMBs.toFixed(1)} MB/s back`)}
              </> : row("Performance", "Shown while plug-in tracks play")}
            </dl>
            <p className="m-0 text-text3">Collaborators who don't have these plug-ins running hear tracks without them for now.</p>
            <div className="flex flex-col gap-1">
              <Checkbox data-fx="catalog" isSelected={share} onChange={(on) => { setCatalogOn(on); setShare(on); }}>Share plug-in control names</Checkbox>
              <p className="m-0 pl-5 text-text3">Sends each plug-in's name and the names of its controls once, so Togeda can draw better device pictures. Never audio, settings or who you are.</p>
            </div>
            <div className="flex flex-wrap gap-1.5 border-t border-white/10 pt-2.5">
              <Push small onPress={() => { b.rescan(); close(); }}>Rescan Plug-ins</Push>
              {canEdit() && <Push small onPress={() => { fxPanel.bench(); close(); }}>Run Plug-in Stress Test</Push>}
              <Push small onPress={() => { b.disconnect(); close(); }}>Disconnect</Push>
            </div>
          </>}
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}

const menuItem = `flex items-center text-text text-base px-2.5 py-[3px] rounded-1 outline-none cursor-default ${menuItemLit} data-disabled:text-text3`;
const Dots = () => <Icon name="dots" />;

export function TrackView({ t }: { t: Track }) {
  const { model } = useApp();
  // A VCA has no plug-ins (Pro Tools' VCA Master): it lists the tracks it moves.
  if (t.vca) {
    const names = model.vcaMembers(t.id).map((x) => model.track(x)?.name ?? "");
    return (
      <div className="flex-1 min-h-0 p-3 text-sm text-text2" data-vca-view={t.id}>
        {names.length ? `${t.name} moves the volume, mute and solo of ${names.join(", ")}.` : `${t.name} moves no tracks yet: right-click a track and pick it under VCA.`}
      </div>
    );
  }
  return (
    <div className="flex-1 min-h-0 flex">
      <Chain t={t} />
    </div>
  );
}

/** The chain as Track View shows it: single slots, and racks with their slots. */
export function units(t: Track) {
  const out: { rack: FxRack | null; slots: FxSlot[] }[] = [];
  for (const s of t.fx) {
    const rack = s.rack ? t.racks.find((r) => r.id === s.rack) ?? null : null;
    const last = out.at(-1);
    if (rack && last?.rack === rack) last.slots.push(s);
    else out.push({ rack, slots: [s] });
  }
  return out;
}

/** A click on a device selects just it (Shift or Cmd adds), as in Live; its controls don't. */
function selectOnClick(act: ReturnType<typeof useApp>["act"], unit: string) {
  return (e: React.MouseEvent) => {
    if ((e.target as HTMLElement).closest("button, input, [role=slider], [role=listbox]")) return;
    act.selectFx(unit, e.shiftKey || e.metaKey || e.ctrlKey);
  };
}

/**
 * A folded rack or device, as Live's (Leo 2026-10-29, compact rack A): a
 * narrow strip with its switch, an arrow that opens it, and its full name and
 * preset written bottom to top (a long one wraps to a second line). A
 * double-click opens it too; drag it to move it.
 */
function Strip({ t, unit, name, preset, off, picked, rack, at, onSwitch, onOpen }: {
  t: Track; unit: string; name: string; preset: string | null; off: boolean; picked: boolean; rack?: boolean; at: number;
  onSwitch: () => void; onOpen: () => void;
}) {
  const { canEdit, act } = useApp();
  const edit = canEdit();
  return (
    <div data-fx-strip={unit} {...(rack ? {} : { "data-fx-slot": unit })} data-fx-at={at} role="group" aria-label={`${name}, folded`}
      data-info={`${name}${preset ? ` · ${preset}` : ""}: folded. Double-click or click the arrow to open it.`}
      className={cx("flex-none min-w-[22px] flex flex-col items-center gap-0.5 py-0.5", rack ? "bg-ctl" : "bg-seg", picked && "bg-accent/35")}
      draggable={edit} onClick={selectOnClick(act, unit)} onDoubleClick={(e) => { if (edit && !(e.target as HTMLElement).closest("button")) onOpen(); }}
      onDragStart={(e) => { e.dataTransfer.setData(DRAG.fx, `${t.id}|${unit}`); e.dataTransfer.effectAllowed = "move"; }}>
      <Button aria-label={off ? `Turn on ${name}` : `Turn off ${name}`} aria-pressed={!off} isDisabled={!edit} onPress={onSwitch}
        className="size-5 grid place-items-center flex-none">
        <i className={cx("block size-2.5", off ? "shadow-[inset_0_0_0_1.5px_var(--color-text3)]" : "bg-accent")} />
      </Button>
      <Button data-fx-open={unit} aria-label={`Open ${name}`} aria-expanded={false} isDisabled={!edit} onPress={onOpen}
        className="h-4 w-5 grid place-items-center flex-none text-text2 hover:bg-white/6">
        <Icon name="chevron" className="-rotate-90" />
      </Button>
      <span className="flex-1 min-h-0 px-[3px] [writing-mode:vertical-rl] rotate-180 text-xs leading-[16px] break-words">
        <span className={cx("font-medium", off ? "text-text3" : "text-text")}>{name}</span>
        {preset && <span className="text-text2"> · {preset}</span>}
      </span>
    </div>
  );
}

/** One of the rack's view buttons, written bottom to top (Live's view column). */
function ViewButton({ label, on, onPress, disabled, data }: { label: string; on: boolean; onPress: () => void; disabled?: boolean; data?: string }) {
  return (
    <Button data-rack-view={data ?? label} aria-pressed={on} isDisabled={disabled} onPress={onPress}
      className={cx("w-5 py-1.5 flex-none rounded-1 grid place-items-center text-xs leading-none data-disabled:opacity-40",
        on ? (label === "Map" ? "bg-accent text-white" : "bg-sel text-text") : "bg-ctl text-text2 data-hovered:bg-sel")}>
      <span className="[writing-mode:vertical-rl] rotate-180 whitespace-nowrap">{label}</span>
    </Button>
  );
}

/**
 * A rack (model.ts FxRack), as Live's (Leo 2026-10-29, compact rack A): the
 * title bar with its preset, then the view column on the left edge (Macros,
 * Devices, and Map and Rand while the macros show), the macros in use and
 * the devices. Folded, it is a strip beside the view column.
 */
function Rack({ t, rack, slots }: { t: Track; rack: FxRack; slots: FxSlot[] }) {
  const app = useApp();
  const { model, canEdit, act, st } = app;
  const mapping = st.macroMap?.rack === rack.id;
  const [name, setName] = useState<string | null>(null);
  const edit = canEdit();
  const unit = `rack:${rack.id}`;
  const sel = st.fxSel.includes(unit);
  const first = t.fx.indexOf(slots[0]);
  const i = units(t).findIndex((u) => u.rack?.id === rack.id), count = units(t).length;
  const commit = () => { const v = name?.trim(); if (v && v !== rack.name) model.setRack(t.id, rack.id, { name: v.slice(0, 64) }); setName(null); };
  const set = (patch: Parameters<typeof model.setRack>[2]) => model.setRack(t.id, rack.id, patch);
  const fold = () => { if (mapping) act.macroMap(null); set({ folded: true }); };
  // Opening a rack with both views hidden shows its devices.
  const open = () => set({ folded: false, ...(!rack.showMacros && !rack.showDevices ? { showDevices: true } : {}) });
  /** Macros or Devices: on a folded rack it opens with that view; hiding the last view folds it, as in Live. */
  const view = (which: "showMacros" | "showDevices") => {
    if (rack.folded) { set({ folded: false, [which]: true }); return; }
    const next = { showMacros: rack.showMacros, showDevices: rack.showDevices, [which]: !rack[which] };
    if (which === "showMacros" && !next.showMacros && mapping) act.macroMap(null);
    set({ [which]: next[which], ...(!next.showMacros && !next.showDevices ? { folded: true } : {}) });
  };
  const viewColumn = (
    <div className="flex-none w-[22px] flex flex-col items-center gap-px py-px bg-panel">
      <ViewButton label="Macros" on={!rack.folded && rack.showMacros} onPress={() => view("showMacros")} disabled={!edit} />
      <ViewButton label="Devices" on={!rack.folded && rack.showDevices} onPress={() => view("showDevices")} disabled={!edit} />
      {!rack.folded && rack.showMacros && <>
        <span className="h-1.5 flex-none" />
        <ViewButton label="Map" data={`map:${rack.id}`} on={mapping} disabled={!edit}
          onPress={() => act.macroMap(mapping ? null : { rack: rack.id, n: Math.max(0, rack.macros.findIndex((m) => m.maps.length)) })} />
        <ViewButton label="Rand" on={false} disabled={!edit || !rack.macros.some((m) => m.maps.length)} onPress={() => randomize(app, t, rack)} />
      </>}
    </div>
  );
  if (rack.folded) return (
    <div data-fx-rack={rack.id} role="group" aria-label={rack.name} data-fx-at={first} className="flex-none flex items-stretch gap-px bg-line shadow-[inset_0_0_0_1px_var(--color-sel)]">
      <Strip t={t} unit={unit} name={rack.name} preset={rack.preset?.name ?? null} off={rack.bypass} picked={sel} rack at={first}
        onSwitch={() => set({ bypass: !rack.bypass })} onOpen={open} />
      {viewColumn}
    </div>
  );
  return (
    <div data-fx-rack={rack.id} role="group" aria-label={rack.name} className="flex flex-col bg-panel shadow-[inset_0_0_0_1px_var(--color-sel)]"
      {...(!rack.showDevices ? { "data-fx-at": first } : {})}>
      {/* As wide as the rack's contents (w-0 min-w-full): the preset wraps under the name when the rack is narrow. */}
      <div className={cx("w-0 min-w-full flex-none flex flex-wrap items-center gap-x-1 pr-0.5", sel ? "bg-accent/35" : "bg-ctl")}
        draggable={edit && name === null} onClick={selectOnClick(act, unit)}
        onDoubleClick={(e) => { if (edit && !(e.target as HTMLElement).closest("button, input, [data-rack-name], [data-preset-line]")) fold(); }}
        onDragStart={(e) => {
          e.dataTransfer.setData(DRAG.fx, `${t.id}|${unit}`);
          e.dataTransfer.effectAllowed = "move";
          const card = e.currentTarget.parentElement;
          if (card) e.dataTransfer.setDragImage(card, e.nativeEvent.offsetX, e.nativeEvent.offsetY);
        }}>
        <span className="h-5 flex-1 basis-[120px] min-w-0 flex items-center gap-1">
          <Button aria-label={rack.bypass ? `Turn on ${rack.name}` : `Turn off ${rack.name}`} aria-pressed={!rack.bypass} isDisabled={!edit}
            onPress={() => set({ bypass: !rack.bypass })}
            className="size-5 grid place-items-center flex-none ">
            <i className={cx("block size-2.5", rack.bypass ? "shadow-[inset_0_0_0_1.5px_var(--color-text3)]" : "bg-accent")} />
          </Button>
          <Button aria-label={`Fold ${rack.name}`} aria-expanded={true} isDisabled={!edit} onPress={fold}
            className="h-5 w-4 grid place-items-center flex-none text-text2 ">
            <Icon name="chevron" />
          </Button>
          {name !== null
            ? <input autoFocus value={name} aria-label="Rack name" onFocus={(e) => e.target.select()} className={cx(fieldClass, "h-4 text-xs px-1 flex-1 min-w-0")}
                onChange={(e) => setName(e.target.value)} onBlur={commit}
                onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") commit(); if (e.key === "Escape") setName(null); }} />
            : <span data-rack-name className="text-xs font-medium flex-1 min-w-0 whitespace-nowrap" onDoubleClick={() => { if (edit) setName(rack.name); }}>{rack.name}</span>}
          {rack.bypass && <span className="text-micro leading-[14px] px-1 border border-sel text-text2 flex-none">Off</span>}
        </span>
        <PresetLine t={t} unit={unit} onUnit={(u) => { if (mapping) act.macroMap(null); if (sel) act.selectFx(u); }}>
          <MenuTrigger>
            <Button aria-label={`More for ${rack.name}`} className="h-5 w-5 grid place-items-center text-text2 hover:bg-white/6 "><Dots /></Button>
            <Popover className={menuPop}>
              <Menu className="outline-none" disabledKeys={edit ? [...(i === 0 ? ["left"] : []), ...(i === count - 1 ? ["right"] : [])] : ["left", "right", "rename", "ungroup", "remove", "fold"]}
                onAction={(k) => {
                  if (k === "left" || k === "right") model.moveRack(t.id, rack.id, k === "left" ? -1 : 1);
                  if (k === "fold") fold();
                  if (k === "rename") setName(rack.name);
                  if (k === "ungroup") act.ungroupFx(unit);
                  if (k === "remove") model.removeRack(t.id, rack.id);
                }}>
                <MenuItem id="left" className={menuItem}>Move Left</MenuItem>
                <MenuItem id="right" className={menuItem}>Move Right</MenuItem>
                <MenuItem id="fold" className={menuItem}>Fold</MenuItem>
                <MenuItem id="rename" className={menuItem}>Rename…</MenuItem>
                <MenuItem id="ungroup" className={menuItem}><span className="flex-1">Ungroup</span><span className="text-text3 ml-4">{keyLabel("Mod+Shift+G")}</span></MenuItem>
                <MenuItem id="remove" className={cx(menuItem, "text-red")}>Remove {rack.name} and Its Plug-ins</MenuItem>
              </Menu>
            </Popover>
          </MenuTrigger>
        </PresetLine>
      </div>
      <div className="flex-1 min-h-0 flex items-stretch gap-px bg-line">
        {viewColumn}
        <div className={cx("flex-1 flex items-stretch gap-px", rack.bypass && "opacity-55")}>
          {rack.showMacros && <Macros t={t} rack={rack} slots={slots} />}
          {rack.showDevices && slots.map((s) => <Card key={s.key} t={t} s={s} />)}
        </div>
      </div>
    </div>
  );
}

const tiny = "h-ctl-xs px-1.5 text-xs leading-none whitespace-nowrap flex-none border-0 rounded-1 bg-ctl text-text data-disabled:opacity-40";
type App = ReturnType<typeof useApp>;

/** A parameter's name and shown value: the bridge's when the plug-in runs here, else the ones saved with the project. */
function paramOf(app: App, t: Track, slot: string, id: string) {
  const live = app.bridge.params.get(`${t.id}|${slot}`)?.find((p) => p.id === id);
  const s = t.fx.find((x) => x.key === slot);
  const saved = s?.info?.find((p) => p.id === id);
  const name = live?.name ?? saved?.name ?? `Parameter ${id}`;
  const text = live ? `${live.text}${live.unit && !live.text.includes(live.unit) ? ` ${live.unit}` : ""}` : saved?.text ?? "";
  return { name, text, live, slotName: s?.name ?? "" };
}

/** Turns macro `n`: its value, and every parameter it's mapped to. Commit comes with setDragging(false). */
function turnMacro(app: App, t: Track, rack: FxRack, n: number, v: number) {
  app.model.setMacro(t.id, rack.id, n, v, false);
  for (const m of rack.macros[n].maps) {
    const pv = macroValue(m, v), p = paramOf(app, t, m.slot, m.param).live;
    if (p) app.fxPanel.setParam(t.id, m.slot, p.i, pv);
    else app.model.setFxParam(t.id, m.slot, m.param, pv, false); // not running here: collaborators who have it hear it
  }
}

/** Rand, as in Live: every macro that turns something jumps somewhere new. */
function randomize(app: App, t: Track, rack: FxRack) {
  rack.macros.forEach((m, n) => { if (m.maps.length) turnMacro(app, t, rack, n, Math.random()); });
  app.model.doc.commit();
}

const macroName = (app: App, t: Track, rack: FxRack, n: number) => {
  const m = rack.macros[n];
  return m.name ?? (m.maps.length ? paramOf(app, t, m.maps[0].slot, m.maps[0].param).name : `Macro ${n + 1}`);
};

/** Whether a macro shows: mapped, named, one of the first `macroCount`, or the one Map mode picked. */
const macroShown = (rack: FxRack, n: number, sel: number | null) =>
  n < rack.macroCount || rack.macros[n].maps.length > 0 || rack.macros[n].name !== null || n === sel;

/**
 * A rack's macros (Live's Macro Controls; Leo 2026-10-29, compact rack A):
 * one column of the ones in use, + Macro for another (8 at most), and in Map
 * mode what the chosen one turns.
 */
function Macros({ t, rack, slots }: { t: Track; rack: FxRack; slots: FxSlot[] }) {
  const app = useApp();
  const { model, canEdit, fxPanel, act, st } = app;
  const edit = canEdit();
  const sel = st.macroMap?.rack === rack.id ? st.macroMap.n : null;
  const [naming, setNaming] = useState<{ n: number; v: string } | null>(null);
  const commitName = () => { if (naming) model.setMacroName(t.id, rack.id, naming.n, naming.v); setNaming(null); };
  const shown = rack.macros.map((_, n) => n).filter((n) => macroShown(rack, n, sel));
  const next = rack.macros.findIndex((_, n) => !macroShown(rack, n, sel));
  return (
    <div data-rack-macros={rack.id} className="flex-none bg-panel flex gap-2 p-1.5 min-h-0">
      <div className="w-[136px] flex flex-col gap-1.5 min-h-0 overflow-y-auto">
        {shown.map((n) => {
          const m = rack.macros[n];
          const name = macroName(app, t, rack, n);
          const one = m.maps.length === 1 ? paramOf(app, t, m.maps[0].slot, m.maps[0].param) : null;
          return (
            <div key={n} data-macro={n} className="flex-none flex flex-col gap-0.5 min-w-0">
              {naming?.n === n
                ? <input autoFocus value={naming.v} aria-label={`Macro ${n + 1} name`} onFocus={(e) => e.target.select()} className={cx(fieldClass, "h-5 w-full text-xs px-1")}
                    onChange={(e) => setNaming({ n, v: e.target.value })} onBlur={commitName}
                    onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") commitName(); if (e.key === "Escape") setNaming(null); }} />
                : <button type="button" aria-pressed={sel === null ? undefined : sel === n}
                    className={cx("w-full min-h-5 px-1 py-[3px] text-xs leading-[13px] text-center break-words border-0 rounded-1",
                      sel === n ? "bg-accent text-white" : m.maps.length ? "bg-ctl text-text" : "bg-seg text-text3")}
                    onClick={() => { if (sel !== null) act.macroMap({ rack: rack.id, n }); }}
                    onDoubleClick={() => { if (edit) setNaming({ n, v: m.name ?? "" }); }}>{name}</button>}
              <Knob name={name} noLabel row value={m.v} steps={0} def={0} disabled={!edit} midi={`macro:${t.id}:${rack.id}:${n}`}
                text={one?.text || String(Math.round(m.v * 127))}
                onStart={() => fxPanel.setDragging(true)} onChange={(v) => turnMacro(app, t, rack, n, v)} onEnd={(keep) => fxPanel.setDragging(false, keep)} />
            </div>
          );
        })}
        {edit && next >= 0 && (
          <button type="button" data-macro-add className="flex-none min-h-6 text-xs text-text2 bg-transparent rounded-1 border border-dashed border-sel hover:bg-white/6"
            onClick={() => { model.setRack(t.id, rack.id, { macroCount: next + 1 }); if (sel !== null) act.macroMap({ rack: rack.id, n: next }); }}>+ Macro</button>
        )}
        {!shown.length && !edit && <p className="m-0 text-xs text-text3 leading-[1.4]">No macros in use.</p>}
      </div>
      {sel !== null && <MacroMaps t={t} rack={rack} n={sel} slots={slots} />}
    </div>
  );
}

/** Map mode: what the chosen macro turns, each with its range in % (Live's Min and Max). */
function MacroMaps({ t, rack, n, slots }: { t: Track; rack: FxRack; n: number; slots: FxSlot[] }) {
  const app = useApp();
  const maps = rack.macros[n].maps.filter((m) => slots.some((s) => s.key === m.slot));
  const name = macroName(app, t, rack, n);
  return (
    <div className="w-[210px] flex flex-col gap-1.5 border-l border-line pl-2 min-h-0 overflow-y-auto">
      <p className="m-0 text-xs text-text2 leading-[1.4]">Click a knob in this rack's plug-ins, or move a control in a Plug-in Window, to map it to {name}. Click a mapped knob again to unmap it.</p>
      {maps.map((m) => {
        const p = paramOf(app, t, m.slot, m.param);
        return (
          <div key={`${m.slot}:${m.param}`} data-macro-map={m.param} className="flex flex-col gap-0.5">
            <span className="text-xs text-text leading-[13px]">{p.slotName}: {p.name}</span>
            <div className="flex items-center gap-1 text-xs text-text2">
              Min <Percent value={m.min} label={`${p.name} minimum`} onSet={(v) => app.model.setMacroRange(t.id, rack.id, n, m.slot, m.param, v, m.max)} />
              Max <Percent value={m.max} label={`${p.name} maximum`} onSet={(v) => app.model.setMacroRange(t.id, rack.id, n, m.slot, m.param, m.min, v)} />
              <span className="flex-1" />
              <Button aria-label={`Unmap ${p.name}`} onPress={() => app.model.unmapMacro(t.id, rack.id, n, m.slot, m.param)}
                className={cx(tiny, "text-text2")}>Unmap</Button>
            </div>
          </div>
        );
      })}
    </div>
  );
}

/** A 0..1 value typed as 0 to 100 %. */
function Percent({ value, label, onSet }: { value: number; label: string; onSet: (v: number) => void }) {
  const [v, setV] = useState<string | null>(null);
  const cancel = useRef(false);
  const done = () => {
    const x = Number((v ?? "").replace("%", "").trim());
    if (!cancel.current && v !== null && v.trim() !== "" && Number.isFinite(x)) onSet(x / 100);
    cancel.current = false;
    setV(null);
  };
  return (
    <input aria-label={label} value={v ?? `${Math.round(value * 100)}%`} className={cx(fieldClass, "h-4 w-[56px] text-xs px-1 tabular-nums")}
      onFocus={(e) => { setV(String(Math.round(value * 100))); requestAnimationFrame(() => e.target.select()); }} onChange={(e) => setV(e.target.value)} onBlur={done}
      onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { cancel.current = true; e.currentTarget.blur(); } }} />
  );
}

export function Chain({ t }: { t: Track }) {
  const { bridge, canEdit, model, fxPanel, act } = useApp();
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ i: number; x: number } | null>(null); // where a dragged plug-in would go
  // Drop a plug-in from the browser into the chain, or drag a card by its title
  // bar to another place, as in Live's device view.
  const presetHost = usePresetHost();
  const accepts = (dt: DataTransfer) => canEdit() && (dt.types.includes(DRAG.plugin) || chainDrag(dt));
  /**
   * The chain index under `x`, and where its marker goes in the chain's own
   * coordinates. Each card is a place; a folded rack is one place standing
   * for all its slots (data-fx-at: its first slot's index).
   */
  const dropAt = (x: number) => {
    const el = box.current!, b = el.getBoundingClientRect();
    const places = [...el.querySelectorAll<HTMLElement>("[data-fx-at]")].map((s) => ({ r: s.getBoundingClientRect(), at: Number(s.dataset.fxAt) }));
    const found = places.findIndex((p) => x < p.r.left + p.r.width / 2);
    const i = found < 0 ? t.fx.length : places[found].at;
    // On the 1 px line between cards (or the chain's edge), so the drop line covers it.
    const edge = found < 0 ? places.at(-1)?.r.right ?? b.left + 8 : places[found].r.left - 1;
    return { i, x: edge - b.left + el.scrollLeft };
  };
  return (
    <div ref={box} className="fx-chain flex-1 min-w-0 p-2 flex items-stretch gap-2 bg-lane overflow-x-auto relative"
      onDragOver={(e) => { if (!accepts(e.dataTransfer)) return; e.preventDefault(); e.dataTransfer.dropEffect = e.dataTransfer.types.includes(DRAG.fx) && !e.altKey ? "move" : "copy"; setAt(dropAt(e.clientX)); }}
      onDragLeave={(e) => { if (!box.current?.contains(e.relatedTarget as Node)) setAt(null); }}
      onDrop={(e) => {
        setAt(null);
        if (!accepts(e.dataTransfer)) return;
        e.preventDefault();
        const i = dropAt(e.clientX).i;
        const id = e.dataTransfer.getData(DRAG.plugin);
        const p = id && bridge.plugins.find((x) => x.id === id);
        if (p) fxPanel.insert(p, t.id, i);
        else if (!dropOnChain(presetHost, e.dataTransfer, t, i, e.altKey)) {
          const moved = e.dataTransfer.getData(DRAG.fx);
          if (!moved) return;
          const unit = moved.split("|")[1];
          // a slot, or a rack's slots: they no longer count where they were
          const before = t.fx.slice(0, i).filter((s) => (unit.startsWith("rack:") ? s.rack === unit.slice(5) : s.key === unit)).length;
          model.placeUnit(t.id, unit, i - before);
        }
      }}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("[data-fx-slot], [data-fx-rack]")) act.selectFx(null); }}>
      {t.fx.length > 0 && (
        // Devices sit edge to edge with 1 px between them, as in Live.
        <div className="flex items-stretch gap-px bg-line border border-line flex-none">
          {units(t).map((u) => u.rack
            ? <Rack key={u.rack.id} t={t} rack={u.rack} slots={u.slots} />
            : <Card key={u.slots[0].key} t={t} s={u.slots[0]} />)}
        </div>
      )}
      {at && <div className="absolute top-2 bottom-2 w-px bg-accent pointer-events-none z-10" style={{ left: at.x }} />}
      <AddSlot t={t} disabled={!canEdit()} ready={bridge.state === "ready"} />
    </div>
  );
}

const requested = new Set<string>(); // "track|key": parameter lists asked of the bridge
const KNOBS = 8; // two rows of four, when there's no picture
const SHAPES = { bell: "Bell", lshelf: "Low Shelf", hshelf: "High Shelf", lcut: "Low Cut", hcut: "High Cut", notch: "Notch" } as const;
/** The band an EQ opens on: the one doing the most. */
const loudest = (bands: { g: number }[]) => bands.reduce((best, b, i) => (Math.abs(b.g) > Math.abs(bands[best].g) ? i : best), 0);

// Configure (Live's term): the picture each kind gets, in the words the guide uses.
const KIND_LABEL: Record<Kind, string> = { eq: "EQ", dyn: "Compressor / gate", delay: "Delay", reverb: "Reverb", filter: "Filter", sat: "Saturation",
  mod: "Chorus / flanger / phaser", trem: "Tremolo / auto-pan", crush: "Bitcrusher", width: "Stereo width",
  denoise: "De-noise", deess: "De-esser / de-plosive" };
const MAX_KNOBS = 8;
const picKind = (p: Picture): Kind => (p.kind === "lfo" ? (p.what === "mod" ? "mod" : "trem") : p.kind);

function Card({ t, s }: { t: Track; s: FxSlot }) {
  const { bridge, model, canEdit, fxPanel, act, st, toast } = useApp();
  const [swapping, setSwapping] = useState(false);
  const [configuring, setConfiguring] = useState(false);
  // In a rack: which macro turns each parameter, and whether the rack is in Map mode.
  const rack = s.rack ? t.racks.find((r) => r.id === s.rack) : undefined;
  const macroOf = new Map<string, number>();
  rack?.macros.forEach((m, n) => m.maps.forEach((x) => { if (x.slot === s.key) macroOf.set(x.param, n); }));
  const mapN = rack && st.macroMap?.rack === rack.id ? st.macroMap.n : null;
  const status: SlotStatus | undefined = bridge.chains.get(t.id)?.slots.find((x) => x.key === s.key);
  const edit = canEdit();
  const presets = useCardPresets(t, s.key, (u) => { if (st.fxSel.includes(s.key)) act.selectFx(u); });
  const i = t.fx.indexOf(s);
  const picked = st.fxSel.includes(s.key);
  const ready = bridge.state === "ready";
  const ok = ready && status?.status === "ok";
  const warn = ready && (bridge.noLink(t.id) || (!!status && status.status !== "ok" && status.status !== "loading"));
  const badge = !ready ? `Plays without it: ${BRIDGE} isn't running`
    : bridge.safe ? "Plays without it: plug-ins are off for this song (safe mode, in the Audio menu)"
    : bridge.noLink(t.id) ? `Plays without it: Togeda runs plug-ins on ${LINKS} tracks at most`
    : !status ? "" : status.status === "ok" ? status.warning ?? ""
    : status.status === "failed" ? `Didn't load: ${status.error ?? ""}`
    // It ran, then stopped working (Togeda Bridge passes the track's sound past it, in time): Reload makes it again.
    : status.status === "stopped" ? "Stopped working · Plays without it ·"
    : `${STATUS[status.status] ?? status.status}${status.status === "loading" ? "" : " · plays without it"}`;
  const stopped = ready && !bridge.safe && !bridge.noLink(t.id) && status?.status === "stopped";
  const pk = `${t.id}|${s.key}`;
  const cpu = bridge.slotLoad.get(pk);
  if (ok && !bridge.params.has(pk) && !requested.has(pk)) { requested.add(pk); bridge.requestParams(t.id, s.key); }
  const params = ok ? bridge.params.get(pk) : undefined;
  // Without the plug-in: the names and values saved with the project, read-only.
  const saved: Param[] = (s.info ?? []).map((p, n) => ({ i: n, id: p.id, name: p.name, unit: p.unit, text: p.text, v: s.params[p.id] ?? 0, steps: 0 }));
  const shown = params ?? (!ok ? saved : []);
  const count = params ? params.length : saved.length;
  // A picture for an EQ, compressor, delay, reverb, filter, saturator, modulation, tremolo, bitcrusher or width, with its four main knobs.
  const auto = kindOf(bridge.plugins.find((x) => x.id === s.plugin)?.tags ?? "", s.name);
  // Configure can pick another kind, or none, for everyone in the project.
  const kind = s.look.kind && s.look.kind in KIND_LABEL ? s.look.kind as Kind : auto;
  // An EQ whose parameters don't say its bands still gets a curve, measured from the sound while it plays here.
  const found = s.look.kind === "none" ? null : (shown.length ? picture(kind, shown, s.name) : null) ?? (kind === "eq" && ok ? measuredEq() : null);
  // a synced LFO's length follows the project's tempo
  const pic = found?.kind === "lfo" && found.beats !== null ? { ...found, bpm: model.bpm() } : found;
  const [band, setBand] = useState<number | null>(null);
  const sel = pic?.kind === "eq" && pic.bands.length ? Math.min(band ?? loudest(pic.bands), pic.bands.length - 1) : -1;
  // Knobs picked in Configure, in their order; else the picture's four, or the first eight.
  const mine = s.look.knobs?.map((id) => shown.find((p) => p.id === id)).filter((p): p is Param => !!p) ?? [];
  const knobs = mine.length ? mine : !pic || (pic.kind === "eq" && sel < 0) ? shown.slice(0, pic ? 4 : KNOBS)
    : pic.kind === "eq" ? [...pic.bands[sel].knobs, ...(pic.out ? [pic.out] : [])].slice(0, 4) : pic.knobs.slice(0, 4);
  // As wide as its knobs (up to four across), as Live's devices are.
  const cols = pic || configuring ? 4 : Math.min(4, Math.max(3, (mine.length ? mine : shown).length));
  // Levels while the device is on screen and runs here: in/out bars, the dot on a compressor's or gate's curve,
  // a compressor's squash, an EQ's or filter's spectrum, a width's correlation.
  const cardRef = useRef<HTMLDivElement>(null);
  const metered = useMeterOn(bridge, t.id, s.key, ok, cardRef, pic?.kind === "eq" || pic?.kind === "filter" || pic?.kind === "denoise" || pic?.kind === "deess", pic?.kind === "width");
  const dyn = pic?.kind === "dyn" ? pic : null;
  const live = metered && pic && pic.kind !== "delay" && pic.kind !== "reverb" && pic.kind !== "crush" ? () => {
    const l = bridge.levelNow(t.id, s.key);
    if (!l) return null;
    // The plug-in's own figure; else out minus in, less its makeup (an estimate: "GR ≈").
    // A de-esser's: its own, else how far its band comes out below what went in.
    const gr = pic.kind === "deess" ? l.gr ?? bandGr(pic, l.bandsIn, l.bandsOut)
      : !dyn ? null : l.gr ?? (l.in < -60 ? 0 : Math.min(0, l.out - l.in - dyn.mk));
    return { inDb: l.in, outDb: l.out, gr, reported: l.gr !== null, bandsIn: l.bandsIn, bandsOut: l.bandsOut, corr: l.corr };
  } : undefined;
  if (s.folded) return (
    <Strip t={t} unit={s.key} name={s.name} preset={s.preset?.name ?? null} off={s.bypass} picked={picked} at={i}
      onSwitch={() => model.setFxBypass(t.id, s.key, !s.bypass)} onOpen={() => model.setFxFolded(t.id, s.key, false)} />
  );
  return (
    <div ref={cardRef} data-fx-slot={s.key} data-fx-at={i} role="group" aria-label={s.name} style={{ width: cols * 56 + (metered ? 15 : 12) }} onClick={selectOnClick(act, s.key)}
      className={cx("bg-panel flex flex-col overflow-hidden", warn && "shadow-[inset_0_0_0_1px_rgba(255,159,10,0.6)]", picked && "shadow-[inset_0_0_0_1px_var(--color-accent)]")}>
      <div className={cx("h-5 flex-none flex items-center gap-1 pr-0.5", picked ? "bg-accent/35" : "bg-seg")} data-info={`${s.name} · ${s.vendor} · ${s.format}. Double-click to fold it.`} draggable={edit}
        onDoubleClick={(e) => { if (edit && !(e.target as HTMLElement).closest("button")) model.setFxFolded(t.id, s.key, true); }}
        onDragStart={(e) => { // drag the title bar to move the device (Chain takes the drop)
          e.dataTransfer.setData(DRAG.fx, `${t.id}|${s.key}`);
          e.dataTransfer.effectAllowed = "move";
          const card = e.currentTarget.parentElement;
          if (card) e.dataTransfer.setDragImage(card, e.nativeEvent.offsetX, e.nativeEvent.offsetY);
        }}>
        <Button data-fx-bypass={s.key} aria-label={s.bypass ? `Turn on ${s.name}` : `Turn off ${s.name}`} aria-pressed={!s.bypass} isDisabled={!edit}
          onPress={() => model.setFxBypass(t.id, s.key, !s.bypass)}
          className="size-5 grid place-items-center flex-none ">
          {/* Live's device switch: a filled square while on, an outline while off. */}
          <i className={cx("block size-2.5", s.bypass ? "shadow-[inset_0_0_0_1.5px_var(--color-text3)]" : "bg-accent", !ok && !s.bypass && "opacity-50")} />
        </Button>
        <Button data-fx-fold={s.key} aria-label={`Fold ${s.name}`} aria-expanded={true} isDisabled={!edit} onPress={() => model.setFxFolded(t.id, s.key, true)}
          className="h-5 w-4 grid place-items-center flex-none text-text2">
          <Icon name="chevron" />
        </Button>
        <span className="nm text-xs leading-[13px] font-medium line-clamp-2 [overflow-wrap:anywhere] flex-1 min-w-0">{nameBreaks(s.name)}</span>
        {s.bypass && <span className="text-micro leading-[14px] px-1 border border-sel text-text2 flex-none">Off</span>}
        {pic?.approx && <span className="text-micro leading-[14px] px-1 border border-sel text-text2 flex-none" data-info="The picture is a sketch from the plug-in's settings">approx.</span>}
        <Button data-fx-swap={s.key} aria-label={`Swap ${s.name} for another plug-in`} aria-pressed={swapping} isDisabled={!edit} onPress={() => { if (ready) { setConfiguring(false); setSwapping(!swapping); } else toast(`Swapping needs ${BRIDGE}: it lists your plug-ins. Connect to it at the top of Track View.`); }}
          className={cx("h-5 w-5 grid place-items-center flex-none text-text2 hover:bg-white/6 data-disabled:opacity-40", swapping && "bg-accent text-white")}>
          <Icon name="swap" />
        </Button>
        <MenuTrigger>
          <Button aria-label={`More for ${s.name}`} className="h-5 w-5 grid place-items-center text-text2 hover:bg-white/6 "><Dots /></Button>
          <Popover className={menuPop}>
            <Menu className="outline-none" disabledKeys={[...(i === 0 || !edit ? ["left"] : []), ...(i === t.fx.length - 1 || !edit ? ["right"] : []), ...(edit ? [] : ["remove", "group", "ungroup", "fold"]), ...(edit && shown.length ? [] : ["configure"])]}
              onAction={(k) => {
                // one place left or right; past a rack's edge it leaves the rack or joins the one next to it
                if (k === "left") model.placeUnit(t.id, s.key, i - 1);
                if (k === "right") model.placeUnit(t.id, s.key, i + 1);
                if (k === "group") act.groupFx(s.key);
                if (k === "ungroup") act.ungroupFx(s.key);
                if (k === "remove") model.removeFx(t.id, s.key);
                if (k === "configure") { setSwapping(false); setConfiguring(true); }
                if (k === "fold") model.setFxFolded(t.id, s.key, true);
                if (k === "save-preset") presets.save();
              }}>
              <MenuItem id="left" className={menuItem}>Move Left</MenuItem>
              <MenuItem id="right" className={menuItem}>Move Right</MenuItem>
              <MenuItem id="fold" className={menuItem}>Fold</MenuItem>
              <MenuItem id="configure" className={menuItem}>Configure…</MenuItem>
              <Separator className="h-px bg-white/10 my-1.5 mx-2" />
              {presets.mine.length && edit
                ? <SubmenuTrigger>
                    <MenuItem id="load-preset" textValue="Load Preset" className={menuItem}><span className="flex-1">Load Preset</span><Icon name="chevron" className="-rotate-90 text-text2 ml-4" /></MenuItem>
                    <Popover className={menuPop}>
                      <Menu className="outline-none" onAction={(k) => presets.load(String(k))}>
                        {presets.mine.map((e) => (
                          <MenuItem key={e.id} id={e.id} textValue={e.name} data-card-preset={e.name} className={menuItem}>
                            <span className="w-4 flex-none">{e.id === presets.current && <Icon name="check" />}</span>{e.name}
                          </MenuItem>
                        ))}
                      </Menu>
                    </Popover>
                  </SubmenuTrigger>
                : <MenuItem id="load-preset" className={menuItem} isDisabled>Load Preset</MenuItem>}
              <MenuItem id="save-preset" data-card-save-preset className={menuItem}>Save Preset…</MenuItem>
              <Separator className="h-px bg-white/10 my-1.5 mx-2" />
              <MenuItem id="group" className={menuItem}><span className="flex-1">{picked && st.fxSel.length > 1 ? "Group Selected" : "Group"}</span><span className="text-text3 ml-4">{keyLabel("Mod+G")}</span></MenuItem>
              {s.rack && <MenuItem id="ungroup" className={menuItem}><span className="flex-1">Ungroup</span><span className="text-text3 ml-4">{keyLabel("Mod+Shift+G")}</span></MenuItem>}
              <MenuItem id="remove" className={cx(menuItem, "text-red")}><span className="flex-1">Remove {s.name}</span><span className="text-text3 ml-4">{keyLabel("Delete")}</span></MenuItem>
            </Menu>
          </Popover>
        </MenuTrigger>
      </div>
      {badge && (
        <div data-fx-badge={s.key} className={cx("flex-none flex items-center gap-1 px-1.5 py-0.5 text-xs leading-[14px]", warn ? "bg-orange/14 text-orange" : "bg-white/6 text-text2")}
          data-info={stopped ? `${s.name} stopped working in ${BRIDGE} (${status?.error ?? "an error while processing"}). The track plays without it, in time. Reload makes it again from the project's settings.` : undefined}>
          <Icon name="info" />
          <span className="min-w-0">{badge}</span>
          {stopped && <Button data-fx-reload={s.key} aria-label={`Reload ${s.name}`} onPress={() => bridge.reload(t.id, s.key)}
            data-info={`Reload: ${BRIDGE_START} makes ${s.name} again from the project's settings`}
            className="text-xs leading-[14px] p-0 border-0 bg-transparent text-orange underline underline-offset-2 cursor-default flex-none">Reload</Button>}
        </div>
      )}
      {swapping
        ? <div className="flex-1 min-h-0 p-1.5 flex flex-col">
            <PluginPicker label={`Swap ${s.name} for`} onClose={() => setSwapping(false)} onPick={(p) => {
              const key = newId();
              model.swapFx(t.id, s.key, { key, plugin: p.id, name: p.name, vendor: p.vendor, format: p.format });
              if (picked) act.selectFx(key);
              setSwapping(false);
            }} />
          </div>
        : configuring
        ? <Configure t={t} s={s} shown={shown} auto={(auto ? null : picture(null, shown, s.name)) ?? null} autoKind={auto} current={knobs} onDone={() => setConfiguring(false)} />
        : <>
      <div className="flex-1 min-h-0 flex">
      <div className={cx("flex-1 min-w-0 px-1.5 py-1.5 overflow-y-auto", s.bypass && "opacity-55")}>
        {pic && <FxPicture pic={pic} sel={sel} onBand={setBand} live={live} />}
        {pic?.kind === "eq" && sel >= 0 && <div className="text-xs leading-[13px] text-text3 mt-1 [overflow-wrap:anywhere]"
          data-info={pic.bands.length > 1 ? "Click a dot on the curve for another band" : undefined}>{pic.bands[sel].label} · {SHAPES[pic.bands[sel].shape]}</div>}
        {shown.length ? (
          <div className={cx("grid gap-x-1 gap-y-1.5 justify-items-center", pic && "mt-1")} style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` }}>
            {knobs.map((p) => {
              const macro = macroOf.get(p.id);
              const knob = <Knob name={p.name} label={pic ? shortName(p.name) : undefined} value={p.v} steps={p.steps} def={p.def}
                midi={macro === undefined ? `param:${t.id}:${s.key}:${p.id}` : undefined}
                // a mapped parameter follows its macro, as in Live
                disabled={!edit || !params || mapN !== null || macro !== undefined}
                text={`${p.text}${p.unit && !p.text.includes(p.unit) ? ` ${p.unit}` : ""}`}
                onStart={() => fxPanel.setDragging(true)} onChange={(v) => fxPanel.setParam(t.id, s.key, p.i, v)} onEnd={(keep) => fxPanel.setDragging(false, keep)} />;
              const badge = macro !== undefined && <span className={cx("absolute top-[15px] -right-1 text-micro leading-[12px] px-0.5",
                macro === mapN ? "bg-accent text-white" : "bg-ctl text-text2")}>M{macro + 1}</span>;
              return mapN !== null && rack && edit && p.id
                ? <button key={p.id || p.i} type="button" data-map-param={p.id} aria-pressed={macro === mapN}
                    aria-label={macro === mapN ? `Unmap ${p.name} from macro ${mapN + 1}` : `Map ${p.name} to macro ${mapN + 1}`}
                    className={cx("relative p-0 border-0 bg-transparent outline-1 outline-offset-1 cursor-pointer",
                      macro === mapN ? "outline-accent outline bg-accent/15" : "outline-dashed outline-sel")}
                    onClick={() => model.mapMacro(t.id, rack.id, mapN, s.key, p.id, p.v)}>{knob}{badge}</button>
                : <span key={p.id || p.i} className="relative">{knob}{badge}</span>;
            })}
          </div>
        ) : <p className="m-0 text-xs text-text3 leading-[1.4]">{ok ? (params ? "This plug-in shows no parameters. Change its settings in the Plug-in Window." : "Loading parameters…") : s.state || s.stateHash ? `Settings saved in the project by ${s.by}.` : "No saved settings yet."}</p>}
      </div>
      {metered && <IoMeter bridge={bridge} track={t.id} slot={s.key} />}
      </div>
      <div className="h-ctl-sm flex-none flex items-center gap-1 px-1.5 border-t border-line">
        <Button data-fx-edit={s.key} isDisabled={!ok} onPress={() => bridge.openEditor(t.id, s.key)}
          className={tiny}>
          Plug-in Window
        </Button>
        <span className="flex-1" />
        {/* Its CPU while playing (Leo 2026-10-27: which plug-in costs what), as a share of one core. */}
        {/* the parameter count gives way to it, so neither is cut off on a narrow card */}
        {ok && !s.bypass && bridge.asleep.has(pk) ? <span className="text-xs text-text3 whitespace-nowrap" data-fx-cpu={s.key}>Asleep: silent</span>
        : ok && cpu !== undefined && !s.bypass ? <span className="text-xs text-text3 tabular-nums whitespace-nowrap" data-fx-cpu={s.key}>{(status?.latency ?? 0) > 0 ? `${fmtLatency(status!.latency!)} · ` : ""}CPU {(cpu * 100).toFixed(cpu < 0.1 ? 1 : 0)}%</span>
        : ok && !s.bypass && (status?.latency ?? 0) > 0 ? <span className="text-xs text-text3 tabular-nums whitespace-nowrap" data-fx-latency={s.key}>Latency {fmtLatency(status!.latency!)}</span>
        : <span className="text-xs text-text3 min-w-0 [overflow-wrap:anywhere]">{params ? (count ? `${count} param${count === 1 ? "" : "s"}` : "") : saved.length ? `Saved by ${s.by}` : s.state || s.stateHash ? "Saved settings" : ""}</span>}
      </div>
      </>}
    </div>
  );
}

/** Configure, as in Live: which picture a device gets and which of its controls are its knobs. Saved in the project. */
function Configure({ t, s, shown, auto, autoKind, current, onDone }: {
  t: Track; s: FxSlot; shown: Param[]; auto: Picture | null; autoKind: Kind | null; current: Param[]; onDone: () => void;
}) {
  const { model } = useApp();
  const detected = autoKind ?? (auto ? picKind(auto) : null);
  const ids = s.look.knobs ?? current.map((p) => p.id);
  const chosen = s.look.kind && s.look.kind in KIND_LABEL ? s.look.kind as Kind : null;
  const fits = !chosen || !!picture(chosen, shown, s.name) || chosen === "eq";
  const set = (look: { kind?: string | null; knobs?: string[] | null }) => model.setFxLook(t.id, s.key, look);
  return (
    <div className="flex-1 min-h-0 p-1.5 flex flex-col gap-1.5 text-xs" data-fx-configure={s.key}>
      <div className="flex-none flex flex-col gap-1">
        <span className="text-text2">Picture</span>
        <Select small label={`Picture for ${s.name}`} data-fx-kind={s.key} value={s.look.kind ?? ""} onChange={(v) => set({ kind: v || null })}
          options={[{ id: "", label: `Automatic (${detected ? KIND_LABEL[detected] : "no picture"})` }, { id: "none", label: "No picture" },
            ...(Object.keys(KIND_LABEL) as Kind[]).map((k) => ({ id: k, label: KIND_LABEL[k] }))]} />
        {!fits && <span className="text-orange leading-[13px]">Its controls don't fit a {KIND_LABEL[chosen!]} picture, so it shows knobs only.</span>}
      </div>
      <span className="flex-none text-text2">Knobs ({ids.length} of {MAX_KNOBS})</span>
      <div className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-1 pr-0.5">
        {shown.filter((p) => p.id).map((p) => {
          const on = ids.includes(p.id);
          return <Checkbox key={p.id} data-fx-knob={p.id} isSelected={on} isDisabled={!on && ids.length >= MAX_KNOBS}
            onChange={(v) => { const next = v ? [...ids, p.id] : ids.filter((x) => x !== p.id); set({ knobs: next.length ? next : null }); }}
            className="items-start [&>span:first-child]:mt-px"><span className="leading-[15px]">{p.name}</span></Checkbox>;
        })}
      </div>
      <div className="flex-none flex gap-1.5 justify-end">
        <Push small data-fx-look-reset={s.key} isDisabled={s.look.kind === null && s.look.knobs === null} onPress={() => set({ kind: null, knobs: null })}>Automatic</Push>
        <Push small primary data-fx-look-done={s.key} onPress={onDone}>Done</Push>
      </div>
    </div>
  );
}

function AddSlot({ t, disabled, ready }: { t: Track; disabled: boolean; ready: boolean }) {
  const { fxPanel } = useApp();
  const [open, setOpen] = useState(false);
  if (!open) {
    return (
      <Button data-fx="add" isDisabled={disabled || !ready} onPress={() => setOpen(true)}
        className="w-[180px] flex-none rounded-2 border border-dashed border-ctl text-text2 flex flex-col items-center justify-center gap-1.5 text-sm data-disabled:opacity-40 data-hovered:bg-white/6">
        <Icon name="plus" />
        Add Plug-in{!ready && <span className="text-micro text-text3">Needs {BRIDGE}</span>}
      </Button>
    );
  }
  return (
    <div className="w-[240px] flex-none rounded-2 bg-panel shadow-[inset_0_0_0_1px_var(--color-seg)] flex flex-col p-2 min-h-0">
      <PluginPicker label="Search plug-ins" onClose={() => setOpen(false)} onPick={(p) => { fxPanel.insert(p, t.id); setOpen(false); }} />
    </div>
  );
}

/**
 * Search the bridge's plug-ins and pick one: Add Plug-in, and a card's swap
 * button. With the search empty, plug-ins in a collection come first. Down
 * moves from the search into the list; there 1-5 put the plug-in in a
 * collection and 0 takes it out (as Live), and right-click lists them.
 */
export function PluginPicker({ label, onPick, onClose }: { label: string; onPick: (p: PluginInfo) => void; onClose: () => void }) {
  const { bridge, toast, act } = useApp();
  useCollections();
  const [q, setQ] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const search = useTypingFocus<HTMLInputElement>().ref;
  const query = q.trim().toLowerCase();
  const byName = (a: PluginInfo, b: PluginInfo) => a.name.localeCompare(b.name) || a.format.localeCompare(b.format);
  const kept = query ? [] : bridge.plugins.filter((p) => collectionsOf(p).length).sort(byName);
  const rest = bridge.plugins.filter((p) => (query ? `${p.name} ${p.vendor} ${p.category}`.toLowerCase().includes(query) : !collectionsOf(p).length)).slice(0, 60);
  const list = [...kept, ...rest];
  const options = () => [...(box.current?.querySelectorAll<HTMLElement>("[data-fx-insert]") ?? [])];
  const move = (from: HTMLElement, by: number) => {
    const all = options(), n = all.indexOf(from) + by;
    if (n < 0) document.getElementById("fx-search")?.focus();
    else all[Math.min(n, all.length - 1)]?.focus();
  };
  const leaving = (e: React.FocusEvent) => { if (!box.current?.contains(e.relatedTarget as Node)) onClose(); };
  const option = (p: PluginInfo) => (
    <button key={p.id} role="option" aria-selected={false} data-fx-insert={p.id} onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(p)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); move(e.currentTarget, e.key === "ArrowDown" ? 1 : -1); }
        else if (e.key === "Escape") onClose();
        else if (collectionKey(e, p, toast)) e.preventDefault();
      }}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); act.openMenu(e.clientX, e.clientY, collectionEntries(p, toast)); }}
      onBlur={leaving}
      className="text-left border-0 bg-transparent px-1.5 py-[3px] rounded-1 flex items-center gap-2 hover:bg-accent hover:text-white focus:bg-accent focus:text-white outline-none text-sm">
      <span className="flex-1 min-w-0 flex flex-col">{p.name}<small className="text-micro opacity-70">{p.vendor} · {p.category} · {p.format}</small></span>
      <CollectionDots p={p} />
    </button>
  );
  const head = (text: string) => <span role="presentation" className="px-1.5 pt-1 pb-0.5 text-micro font-medium text-text3">{text}</span>;
  return (
    <div ref={box} className="flex-1 min-h-0 flex flex-col gap-1.5">
      <input ref={search} id="fx-search" placeholder={label} aria-label={label} value={q} className={cx(fieldClass, "h-6 text-sm")}
        onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter" && list[0]) onPick(list[0]);
          if (e.key === "ArrowDown") { e.preventDefault(); options()[0]?.focus(); }
          if (e.key === "Escape") onClose();
        }} onBlur={leaving} />
      {/* Focusable, so a press on its scrollbar (Safari moves focus there) isn't a blur to outside that closes the picker (Leo 2026-10-28). */}
      <div tabIndex={-1} className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-px outline-none" role="listbox" aria-label="Plug-ins">
        {list.length ? <>
          {kept.length > 0 && head("In Collections")}
          {kept.map(option)}
          {kept.length > 0 && rest.length > 0 && head("All Plug-ins")}
          {rest.map(option)}
        </> : <p className="m-0 text-xs text-text3 px-1.5">{bridge.plugins.length ? "Nothing matches." : "No plug-ins listed."}</p>}
      </div>
      {list.length > 0 && <p className="m-0 px-1.5 text-micro leading-[1.35] text-text3">Down to pick from the list. 1-5 put a plug-in in a collection, 0 takes it out.</p>}
    </div>
  );
}
