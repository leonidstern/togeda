// The browser panel left of the arrangement, as in Live (PUX-21; boards
// approved by Leo 2026-10-27: https://claude.ai/artifact/YPg9Kr6bBW4WPjgqKbvX6t).
// Search on top, then the sections: Project Audio, Recordings (jams and
// takes), My Library, Plug-ins (DAW Bridge) and Places (pinned folders).
// Click previews, double-click or Return adds, drag onto a track or empty
// space. Data and preview: ../browser.ts; drops: main.tsx.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Push } from "../../ui/kit";
import {
  DRAG, addPlace, bridgeFolder, fmtLength, jamDrag, loadPlaces, matches, placeFiles, placesSupported,
  projectAudio, recordings, removePlace, when, type Entry, type Folder, type Place, type Section,
} from "../browser";
import type { BridgeClient } from "../bridge/client";
import { useApp, type MenuEntry } from "./ctx";
import { BridgeStatus } from "./TrackView";

// ---------- Rows ----------

type Icon = "wave" | "jam" | "plug" | "folder" | "person";
/** One line in a list: a group header (`group`) or an item. */
type Item = {
  key: string;
  group?: string;            // header text; nothing else applies
  count?: string;            // header's right side
  title: string; sub?: string; len?: string;
  icon?: Icon; color?: string; initial?: string;
  dim?: boolean; indent?: boolean;
  open?: boolean; toggle?: () => void; // disclosure
  type?: string; data?: string;        // DRAG type and payload: drag, preview, add
  hash?: string;                       // a file in this project: drag to the desktop, Save to Computer
  click?: () => void;                  // besides selecting (e.g. select its clips)
  menu?: MenuEntry[];
  tag?: string;                        // plug-in format
};

const ICONS: Record<Icon, ReactNode> = {
  wave: <path d="M2 7v2M5 4.5v7M8 2v12M11 5v6M14 7v2" />,
  jam: <><circle cx="5.5" cy="6" r="2.25" /><circle cx="11" cy="6" r="2.25" /><path d="M1.75 13c.4-2 1.9-3.25 3.75-3.25S8.85 11 9.25 13M8.5 10.3c.7-.4 1.5-.55 2.5-.55 1.85 0 3.35 1.25 3.75 3.25" /></>,
  plug: <path d="M6 1.5v3.5M10 1.5v3.5M3.5 5h9v3a4.5 4.5 0 0 1-9 0zM8 12.5v2" />,
  folder: <path d="M1.75 4.5c0-.7.55-1.25 1.25-1.25h3l1.5 1.5h5.5c.7 0 1.25.55 1.25 1.25v6c0 .7-.55 1.25-1.25 1.25H3c-.7 0-1.25-.55-1.25-1.25z" />,
  person: null,
};
const SECTION_ICONS: Record<Section, ReactNode> = {
  project: ICONS.wave,
  recordings: <><rect x="5.75" y="1.75" width="4.5" height="8" rx="2.25" /><path d="M3.5 8a4.5 4.5 0 0 0 9 0M8 12.5v2" /></>,
  library: <path d="M3 2.5v11M6.5 2.5v11M10 3l3 10.5" />,
  plugins: ICONS.plug,
  places: ICONS.folder,
};
const glyph = (d: ReactNode, color: string, size = 15) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke={color} strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className="flex-none">{d}</svg>
);
const chevron = (open: boolean) => (
  <svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d={open ? "M3.5 6l4.5 4.5L12.5 6" : "M6 3.5l4.5 4.5L6 12.5"} />
  </svg>
);

const WIDTH_KEY = "daw.browserWidth";
const SECTION_KEY = "daw.browserSection";
const stored = (k: string) => { try { return localStorage.getItem(k); } catch { return null; } };
const store = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* private window */ } };

// ---------- Panel ----------

export function Browser() {
  const app = useApp();
  const { ui, st, model, media, bridge, browse, canEdit, trackColor, personColor } = app;
  useSignal(ui);
  const [section, setSectionState] = useState<Section>(() => (stored(SECTION_KEY) as Section | null) ?? "project");
  const [query, setQuery] = useState("");
  const [sel, setSel] = useState<string | null>(null);
  const [unusedOnly, setUnusedOnly] = useState(false);
  const [recFilter, setRecFilter] = useState<"all" | "jams" | "takes">("all");
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  const [width, setWidth] = useState(() => Math.max(220, Math.min(420, Number(stored(WIDTH_KEY)) || 280)));
  const [dropping, setDropping] = useState(false);
  const places = usePlaces(bridge);
  const setSection = (s: Section) => { setSectionState(s); setQuery(""); setSel(null); store(SECTION_KEY, s); };
  const toggle = (k: string) => setOpen((o) => { const n = new Set(o); n.has(k) ? n.delete(k) : n.add(k); return n; });
  const isOpen = (k: string, byDefault: boolean) => open.has(k) !== byDefault;

  useEffect(() => { if (section === "library" || query) { if (!browse.library().files && !browse.library().loading) browse.loadLibrary(); } }, [section, query]);

  // ----- what each section lists -----
  const files = projectAudio(model, media);
  const rec = recordings(model);
  const lib = browse.library();
  const colorOf = (hash: string) => {
    const c = model.clips().find((x) => x.blob === hash);
    const t = c && model.track(c.span.t);
    return t ? trackColor(t) : "#8e8e93";
  };

  const fileItem = (f: (typeof files)[number]): Item => ({
    key: `p:${f.hash}`, title: f.name, icon: "wave", color: f.clips.length ? colorOf(f.hash) : "#8e8e93", dim: !f.clips.length,
    sub: [f.clips.length ? `${f.clips.length} clip${f.clips.length === 1 ? "" : "s"}` : "Unused", f.status].filter(Boolean).join(" · "),
    len: fmtLength(f.frames), type: DRAG.blob, data: f.hash, hash: f.hash,
    click: () => { if (f.clips.length) browse.selectClips(f.clips); },
  });
  const projectItems = (): Item[] => files.filter((f) => !unusedOnly || !f.clips.length).map(fileItem);

  const jamItems = (all: boolean): Item[] => rec.jams.flatMap((j) => {
    const k = `j:${j.key}`, o = all || isOpen(k, rec.jams[0] === j);
    const date = new Date(j.started);
    return [
      { key: k, title: `${date.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" })}, ${date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`,
        sub: `${j.players.length} player${j.players.length === 1 ? "" : "s"} · ${fmtLength(j.frames)}`, icon: "jam" as Icon, color: "#0a84ff",
        open: o, toggle: () => toggle(k), type: DRAG.jam, data: JSON.stringify(jamDrag(j)) },
      ...(o ? j.players.map((p): Item => ({
        key: `jp:${p.clip}`, title: p.name, len: fmtLength(p.frames), icon: "person", color: personColor(p.name),
        initial: p.name, indent: true, type: DRAG.jam, data: JSON.stringify(jamDrag(j, p.clip)), hash: p.hash,
        click: () => browse.selectClips([p.clip]),
      })) : []),
    ];
  });
  const takeItems = (): Item[] => rec.takes.map((t) => ({
    key: `t:${t.key}`, title: t.name, sub: [t.by, when(t.at)].filter(Boolean).join(" · "), len: fmtLength(t.frames),
    icon: "person", color: personColor(t.by || "?"), initial: t.by || "?", type: t.hash ? DRAG.blob : undefined, data: t.hash ?? undefined,
    hash: t.hash ?? undefined, click: () => browse.selectClips(t.clips),
  }));
  const recordingItems = (): Item[] => {
    const out: Item[] = [];
    if (recFilter !== "takes" && rec.jams.length) out.push({ key: "g:jams", group: "Jams", title: "" }, ...jamItems(false));
    if (recFilter !== "jams" && rec.takes.length) out.push({ key: "g:takes", group: "Takes", title: "" }, ...takeItems());
    return out;
  };

  const libraryItems = (): Item[] => (lib.files ?? []).map((f) => ({
    key: `l:${f.hash}`, title: f.name.replace(/\.[^.]+$/, ""), sub: f.projectName ? `From ${f.projectName}` : when(f.added),
    len: f.seconds ? fmtLength(f.seconds * 48000) : "", icon: "wave", color: "#8e8e93",
    type: DRAG.library, data: JSON.stringify(f), hash: media.get(f.hash) ? f.hash : undefined,
  }));

  const pluginItems = (all: boolean): Item[] => {
    const byMaker = new Map<string, typeof bridge.plugins>();
    for (const p of bridge.plugins) {
      const m = p.vendor || "Other";
      byMaker.set(m, [...(byMaker.get(m) ?? []), p]);
    }
    return [...byMaker.entries()].sort((a, b) => a[0].localeCompare(b[0])).flatMap(([maker, list]) => {
      const k = `m:${maker}`, o = all || isOpen(k, byMaker.size <= 3);
      return [
        { key: k, title: maker, count: String(list.length), open: o, toggle: () => toggle(k) },
        ...(o ? list.sort((a, b) => a.name.localeCompare(b.name)).map((p): Item => ({
          key: `x:${p.id}`, title: p.name, tag: p.format, indent: true, type: DRAG.plugin, data: p.id,
        })) : []),
      ];
    });
  };

  // ----- search: every section at once, grouped -----
  const results: [string, Item[]][] | null = !query.trim() ? null : [
      ["Project Audio", files.map(fileItem).filter((i) => matches(query, i.title))],
      ["Recordings", [...jamItems(true).filter((i) => i.indent), ...takeItems()]
        .filter((i) => matches(query, i.title, i.sub ?? ""))],
      ["My Library", libraryItems().filter((i) => matches(query, i.title, i.sub ?? ""))],
      ["Plug-ins", bridge.plugins.filter((p) => matches(query, p.name, p.vendor, p.category))
        .map((p): Item => ({ key: `x:${p.id}`, title: p.name, sub: p.vendor, tag: p.format, type: DRAG.plugin, data: p.id }))],
  ];
  const counts = results ? Object.fromEntries(results.map(([g, l]) => [g, l.length])) : null;

  // ----- the list on show -----
  let items: Item[];
  let empty = "";
  if (results) {
    items = results.flatMap(([g, l]) => (l.length ? [{ key: `g:${g}`, group: g, title: "", count: String(l.length) } as Item, ...l] : []));
    empty = `Nothing matches “${query.trim()}”.`;
  } else if (section === "project") {
    items = projectItems();
    empty = unusedOnly ? "Every file is used." : "No audio yet. Drop files here or onto a track.";
  } else if (section === "recordings") {
    items = recordingItems();
    empty = "Jams from Session rooms and takes recorded here show up here.";
  } else if (section === "library") {
    items = libraryItems();
    empty = lib.error || (lib.loading || !lib.files ? "Loading…" : "Audio you add to any of your projects shows up here.");
  } else if (section === "plugins") {
    items = bridge.state === "ready" ? pluginItems(false) : [];
    empty = bridge.state === "ready" ? "DAW Bridge lists no plug-ins." : "";
  } else {
    items = places.items(isOpen, toggle);
    empty = places.message;
  }

  const head = results ? `${items.filter((i) => !i.group).length} result${items.filter((i) => !i.group).length === 1 ? "" : "s"} for “${query.trim()}”`
    : { project: "Project Audio", recordings: "Recordings", library: "My Library", plugins: "Plug-ins", places: "Places" }[section];
  const hint = results ? "Up and Down move through results, Space previews, Return adds to the selected track."
    : section === "recordings" ? "Drag a jam to add every player as a track, lined up. Drag one player for just that track."
    : section === "library" ? "Audio you uploaded to any of your projects. Dragging it into this one reuses the stored file, so nothing uploads again."
    : section === "plugins" ? "Drag onto a track to add it to that track’s chain. Double-click adds it to the selected track."
    : section === "places" ? places.hint
    : "Drag onto a track, or onto empty space for a new track.";

  // ----- selection and keys -----
  const selectable = items.filter((i) => !i.group);
  const current = selectable.find((i) => i.key === sel) ?? null;
  const choose = (i: Item, viaKeys = false) => {
    setSel(i.key);
    i.click?.();
    if (i.type && i.data && browse.previewOn() && i.type !== DRAG.plugin && (i.type !== DRAG.jam || i.indent || viaKeys)) browse.play(i.key, i.type, i.data, i.title);
    if (i.hash) browse.prepareOut(i.hash);
  };
  const add = (i: Item) => { if (i.type && i.data && canEdit()) browse.add(i.type, i.data); };
  const onKey = (e: React.KeyboardEvent) => {
    const at = current ? selectable.indexOf(current) : -1;
    const go = (n: number) => { const i = selectable[Math.max(0, Math.min(selectable.length - 1, n))]; if (i) { choose(i, true); document.getElementById(`b-${i.key}`)?.scrollIntoView({ block: "nearest" }); } };
    if (e.key === "ArrowDown") { e.preventDefault(); go(at + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); go(at < 0 ? 0 : at - 1); }
    else if (e.key === "ArrowRight" && current?.toggle && !current.open) { e.preventDefault(); current.toggle(); }
    else if (e.key === "ArrowLeft" && current?.toggle && current.open) { e.preventDefault(); current.toggle(); }
    else if (e.key === "Enter" && current) { e.preventDefault(); add(current); }
    else if (e.code === "Space" && current?.type && current.data && current.type !== DRAG.plugin) { e.preventDefault(); browse.play(current.key, current.type, current.data, current.title); }
  };

  // ----- width (drag the right edge, as Live's browser) -----
  const resize = (e: React.PointerEvent) => {
    const x0 = e.clientX, w0 = width;
    const move = (ev: PointerEvent) => setWidth(Math.round(Math.max(220, Math.min(420, w0 + ev.clientX - x0))));
    const up = (ev: PointerEvent) => {
      removeEventListener("pointermove", move); removeEventListener("pointerup", up);
      document.body.style.cursor = "";
      store(WIDTH_KEY, String(Math.round(Math.max(220, Math.min(420, w0 + ev.clientX - x0)))));
    };
    document.body.style.cursor = "col-resize";
    addEventListener("pointermove", move); addEventListener("pointerup", up);
  };

  const sectionCount: Record<Section, string> = {
    project: String(files.length),
    recordings: rec.jams.length || rec.takes.length
      ? [rec.jams.length && `${rec.jams.length} jam${rec.jams.length === 1 ? "" : "s"}`, rec.takes.length && `${rec.takes.length} take${rec.takes.length === 1 ? "" : "s"}`].filter(Boolean).join(" · ")
      : "",
    library: lib.files ? String(lib.files.length) : "",
    plugins: bridge.state === "ready" ? String(bridge.plugins.length) : "",
    places: places.list.length ? String(places.list.length) : "",
  };
  const searchCount: Partial<Record<Section, number>> = counts
    ? { project: counts["Project Audio"], recordings: counts["Recordings"], library: counts["My Library"], plugins: counts["Plug-ins"], places: 0 }
    : {};

  return (
    <aside id="browser" aria-label="Browser" hidden={!st.sidebar}
      className={cx("relative flex-none bg-side border-r border-line flex flex-col min-h-0", dropping && "shadow-[inset_0_0_0_2px_var(--color-accent)]")}
      style={{ width }}
      onDragOver={(e) => { if (e.dataTransfer.types.includes("Files") && canEdit()) { e.preventDefault(); setDropping(true); } }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setDropping(false); }}
      onDrop={(e) => { setDropping(false); if (e.dataTransfer.files.length) { e.preventDefault(); browse.importOnly(Array.from(e.dataTransfer.files)); } }}>
      <div className="h-10 flex-none flex items-center px-2.5 bg-head border-b border-line">
        <label className="flex-1 h-[26px] flex items-center gap-1.5 pl-2 pr-1 rounded-md bg-lane text-text3 shadow-[inset_0_0_0_1px_var(--color-seg)] focus-within:shadow-[inset_0_0_0_2px_var(--color-accent)]">
          <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true"><circle cx="7" cy="7" r="4.75" /><path d="M10.5 10.5 14 14" /></svg>
          <input id="browser-search" aria-label="Search the browser" placeholder="Search" value={query} spellCheck={false}
            className="flex-1 min-w-0 border-0 outline-none bg-transparent text-text text-[12px] p-0 placeholder:text-text3"
            onChange={(e) => { setQuery(e.target.value); setSel(null); }}
            onKeyDown={(e) => {
              if (e.key === "Escape") { setQuery(""); (e.target as HTMLInputElement).blur(); }
              if (e.key === "ArrowDown") { e.preventDefault(); document.getElementById("browser-list")?.focus(); if (selectable[0]) choose(selectable[0], true); }
            }} />
          {query && <Button aria-label="Clear search" onPress={() => setQuery("")}
            className="size-[18px] flex-none border-0 p-0 rounded-full bg-sel text-ink grid place-items-center">
            <svg width="8" height="8" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><path d="M2 2l6 6M8 2l-6 6" /></svg>
          </Button>}
        </label>
      </div>

      <nav aria-label="Browser sections" className="flex-none flex flex-col gap-px px-2 py-1.5">
        {(["project", "recordings", "library", "plugins", "places"] as Section[]).map((s) => {
          const on = !results && section === s;
          const n = searchCount[s];
          const none = results && !n;
          return (
            <button key={s} data-section={s} aria-current={on || undefined} onClick={() => setSection(s)}
              className={cx("h-[26px] flex items-center gap-2 px-2 border-0 rounded-md text-left text-[12px]", on ? "bg-ctl text-white font-medium" : "bg-transparent text-text hover:bg-white/5", none && "text-text2")}>
              {glyph(SECTION_ICONS[s], none ? "var(--color-sel)" : "var(--color-accent)")}
              <span className="flex-1">{{ project: "Project Audio", recordings: "Recordings", library: "My Library", plugins: "Plug-ins", places: "Places" }[s]}</span>
              <span className={cx("text-[11px]", results ? (n ? "font-semibold text-text" : "text-text3") : on ? "text-text2" : "text-text3")}>
                {results ? n ?? 0 : sectionCount[s]}
              </span>
            </button>
          );
        })}
      </nav>
      <div className="h-px flex-none bg-line" />

      <div className="h-9 flex-none flex items-center gap-2 px-3">
        <span className="flex-1 min-w-0 text-[11px] font-semibold text-text2 whitespace-nowrap overflow-hidden text-ellipsis">{head}</span>
        {!results && section === "project" && (
          <Segs value={unusedOnly ? "unused" : "all"} onChange={(v) => setUnusedOnly(v === "unused")}
            options={[["all", "All"], ["unused", `Unused ${files.filter((f) => !f.clips.length).length}`]]} />
        )}
        {!results && section === "recordings" && (
          <Segs value={recFilter} onChange={(v) => setRecFilter(v as typeof recFilter)} options={[["all", "All"], ["jams", "Jams"], ["takes", "Takes"]]} />
        )}
        {!results && section === "library" && (
          <Button aria-label="Reload library" onPress={browse.loadLibrary} isDisabled={lib.loading}
            className="h-5 px-2 border-0 rounded bg-seg text-text text-[11px] disabled:opacity-40">Reload</Button>
        )}
        {!results && section === "places" && places.canAdd && canEdit() && (
          <Button onPress={() => void places.add()} className="h-5 px-2 border-0 rounded bg-seg text-text text-[11px]">Add Folder…</Button>
        )}
      </div>

      {!results && section === "plugins" && (
        <div className="flex-none px-3 pb-1.5">
          {bridge.state === "ready"
            ? <span className="flex items-center gap-[7px] text-[11px] text-text2"><span className="size-[7px] rounded-full bg-green" />DAW Bridge connected · {bridge.plugins.length} plug-ins</span>
            : <div className="flex flex-col gap-2 text-[12px]"><BridgeStatus /></div>}
        </div>
      )}

      <div id="browser-list" role="listbox" aria-label={head} tabIndex={0} onKeyDown={onKey}
        aria-activedescendant={current ? `b-${current.key}` : undefined}
        className="flex-1 min-h-0 overflow-y-auto outline-none flex flex-col gap-px px-2 pb-1">
        {items.map((i) => i.group
          ? <div key={i.key} role="presentation" className="flex items-center px-2 pt-2.5 pb-1 text-[11px] font-semibold text-text3"><span className="flex-1">{i.group}</span>{i.count}</div>
          : <Row key={i.key} item={i} selected={i.key === sel} playing={browse.preview.key === i.key}
              onSelect={() => choose(i)} onAdd={() => add(i)}
              onMenu={(x, y) => openRowMenu(app, i, x, y, add)} />)}
        {!items.length && empty && <p className="m-0 px-2 py-2 text-[11px] leading-[1.4] text-text3">{empty}</p>}
        {!results && section === "project" && canEdit() && model.clips().length === 0 && <div className="px-1 py-1"><Push id="demo" wide onPress={app.act.loadDemo}>Load Demo Song</Push></div>}
        {!results && section === "places" && !places.available && <PlacesUnsupported />}
        <span className="flex-1" />
        {hint && <p className="m-0 px-1 py-2 text-[11px] leading-[1.4] text-text3">{hint}</p>}
      </div>

      <PreviewBar current={current} />

      <div role="separator" aria-orientation="vertical" aria-label="Resize the browser" aria-valuenow={width} aria-valuemin={220} aria-valuemax={420}
        className="absolute top-0 bottom-0 -right-[3px] w-[6px] cursor-col-resize z-10" onPointerDown={resize}
        onDoubleClick={() => { setWidth(280); store(WIDTH_KEY, "280"); }} />
    </aside>
  );
}

function Segs({ value, onChange, options }: { value: string; onChange: (v: string) => void; options: [string, string][] }) {
  return (
    <div role="group" className="flex gap-0.5 p-0.5 rounded-md bg-seg">
      {options.map(([v, label]) => (
        <button key={v} aria-pressed={value === v} onClick={() => onChange(v)}
          className={cx("h-5 px-2 border-0 rounded text-[11px] font-medium whitespace-nowrap", value === v ? "bg-sel text-white shadow-[0_1px_1px_rgba(0,0,0,0.3)]" : "bg-transparent text-text")}>{label}</button>
      ))}
    </div>
  );
}

function Row({ item: i, selected, playing, onSelect, onAdd, onMenu }: {
  item: Item; selected: boolean; playing: boolean; onSelect: () => void; onAdd: () => void; onMenu: (x: number, y: number) => void;
}) {
  const { browse } = useApp();
  const tall = !!i.sub;
  return (
    <div id={`b-${i.key}`} role="option" aria-selected={selected} aria-expanded={i.toggle ? !!i.open : undefined}
      data-item={i.key} draggable={!!i.type}
      className={cx("flex-none flex items-center gap-2 rounded-md pr-2 cursor-default select-none", tall ? "h-[38px]" : "h-[26px]",
        i.indent ? "pl-[30px]" : i.toggle ? "pl-1" : "pl-2", selected ? "bg-accent text-white" : "hover:bg-white/5")}
      onClick={onSelect} onDoubleClick={onAdd}
      onPointerEnter={() => { if (i.hash) browse.prepareOut(i.hash); }}
      onContextMenu={(e) => { e.preventDefault(); onSelect(); onMenu(e.clientX, e.clientY); }}
      onDragStart={(e) => {
        if (!i.type || !i.data) return;
        e.dataTransfer.effectAllowed = "copy";
        e.dataTransfer.setData(i.type, i.data);
        e.dataTransfer.setData("text/plain", i.title);
        const out = i.hash ? browse.out(i.hash) : null;
        if (out) e.dataTransfer.setData("DownloadURL", out); // Chrome and Edge: drop on the desktop saves the file
      }}>
      {i.toggle && (
        <button aria-label={`${i.open ? "Collapse" : "Expand"} ${i.title}`} tabIndex={-1}
          onClick={(e) => { e.stopPropagation(); i.toggle!(); }} onDoubleClick={(e) => e.stopPropagation()}
          className={cx("size-4 flex-none border-0 p-0 bg-transparent grid place-items-center", selected ? "text-white" : "text-text2")}>{chevron(!!i.open)}</button>
      )}
      {i.icon === "person"
        ? <span className="size-[18px] flex-none rounded-full grid place-items-center text-[10px] font-bold text-ink" style={{ background: i.color }}>{(i.initial?.[0] ?? "?").toUpperCase()}</span>
        : i.icon ? glyph(ICONS[i.icon], selected ? "#ffffff" : i.color ?? "var(--color-accent)", i.icon === "wave" ? 17 : 16) : null}
      <span className="flex-1 min-w-0 flex flex-col gap-px">
        <span className={cx("text-[12px] whitespace-nowrap overflow-hidden text-ellipsis", !selected && i.dim && "text-text2", i.toggle && !i.indent && !i.icon && "font-semibold")}>
          {playing && <span className="sr-only">Playing: </span>}{i.title}
        </span>
        {i.sub && <span className={cx("text-[11px] whitespace-nowrap overflow-hidden text-ellipsis", selected ? "text-white/85" : "text-text3")}>{i.sub}</span>}
      </span>
      {playing && <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true" className="flex-none" fill="currentColor"><path d="M2 6h2v4H2zM6 3h2v10H6zM10 5h2v6h-2z" /></svg>}
      {i.count && <span className={cx("text-[11px]", selected ? "text-white/85" : "text-text3")}>{i.count}</span>}
      {i.tag && <span className={cx("text-[10px] font-semibold px-[5px] py-px rounded", selected ? "text-white shadow-[inset_0_0_0_1px_rgba(255,255,255,0.6)]" : "text-text2 shadow-[inset_0_0_0_1px_var(--color-ctl)]")}>{i.tag}</span>}
      {i.len && <span className={cx("text-[11px] tabular-nums", selected ? "text-white/85" : "text-text3")}>{i.len}</span>}
    </div>
  );
}

function openRowMenu(app: ReturnType<typeof useApp>, i: Item, x: number, y: number, add: (i: Item) => void) {
  const { browse, canEdit } = app;
  const items: MenuEntry[] = [];
  if (i.type && i.data) {
    if (i.type !== DRAG.plugin) items.push({ id: "b-preview", label: browse.preview.key === i.key ? "Stop Preview" : "Preview", run: () => browse.play(i.key, i.type!, i.data!, i.title) });
    items.push({ id: "b-add", label: i.type === DRAG.plugin ? "Add to Selected Track" : "Add to Selected Track at Playhead", disabled: !canEdit(), run: () => add(i) });
  }
  if (i.click && i.type !== DRAG.plugin) items.push({ id: "b-clips", label: "Select Its Clips", run: i.click });
  if (i.hash) items.push("-", { id: "b-save", label: "Save to Computer…", run: () => browse.save(i.hash!) });
  if (i.menu) items.push("-", ...i.menu);
  if (items.length) { app.st.menu = { x, y, items }; app.ui.bump(); }
}

function PreviewBar({ current }: { current: Item | null }) {
  const { browse } = useApp();
  const p = browse.preview;
  const [, tick] = useState(0);
  useEffect(() => {
    if (!p.key) return;
    let raf = requestAnimationFrame(function f() { tick((n) => n + 1); raf = requestAnimationFrame(f); });
    return () => cancelAnimationFrame(raf);
  }, [p.key]);
  const on = browse.previewOn();
  const target = current?.type && current.type !== DRAG.plugin && current.data ? current : null;
  const playing = !!p.key;
  return (
    <div className="h-11 flex-none flex items-center gap-2 px-2.5 bg-head border-t border-line">
      <button aria-label="Preview on click" aria-pressed={on} onClick={() => browse.setPreviewOn(!on)}
        title={on ? "Preview on click is on" : "Preview on click is off"}
        className={cx("w-7 h-[26px] flex-none border-0 rounded-md grid place-items-center", on ? "bg-accent/20 text-accent" : "bg-transparent text-text2 hover:bg-white/5")}>
        <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true"><path d="M2.5 10V8a5.5 5.5 0 0 1 11 0v2" /><rect x="1.75" y="9.5" width="3" height="4.75" rx="1" /><rect x="11.25" y="9.5" width="3" height="4.75" rx="1" /></svg>
      </button>
      <button aria-label={playing ? "Stop preview" : "Play preview"} disabled={!playing && !target}
        onClick={() => { if (playing) browse.preview.stop(); else if (target) browse.play(target.key, target.type!, target.data!, target.title); }}
        className="w-7 h-[26px] flex-none border-0 rounded-md bg-seg text-text grid place-items-center disabled:opacity-40">
        {playing
          ? <svg width="9" height="9" viewBox="0 0 10 10" fill="currentColor" aria-hidden="true"><rect width="10" height="10" rx="1.5" /></svg>
          : <svg width="11" height="11" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M4 2.5v11l9-5.5z" /></svg>}
      </button>
      <div className="flex-1 min-w-0 flex flex-col gap-[3px]">
        <span className="text-[11px] whitespace-nowrap overflow-hidden text-ellipsis">
          {playing ? p.title : target?.title ?? (on ? "Click a file to hear it" : "Preview is off")}
          {playing && p.onBeat && <span className="text-text3"> · on the beat</span>}
        </span>
        <div className="h-[3px] rounded-full bg-seg overflow-hidden" aria-hidden="true">
          <div className="h-full bg-text" style={{ width: `${p.progress() * 100}%` }} />
        </div>
      </div>
    </div>
  );
}

// ---------- Places ----------

function PlacesUnsupported() {
  return (
    <div className="flex flex-col gap-2 px-2 py-2 text-[12px]">
      <p className="m-0 text-[11px] leading-[1.4] text-text3">
        This browser can’t open folders on your computer. Connect DAW Bridge and add folders there, or use Chrome or Edge. You can still drag files from Finder or Explorer onto a track or this panel.
      </p>
      <BridgeStatus />
    </div>
  );
}

/** Pinned folders and what is open in them: this browser's own (File
 *  System Access), or else the ones picked in DAW Bridge. */
function usePlaces(bridge: BridgeClient) {
  const own = placesSupported();
  const viaBridge = !own && bridge.state === "ready";
  const [mine, setMine] = useState<Place[]>([]);
  const [entries, setEntries] = useState<Map<string, Entry[] | "locked">>(new Map());
  const loaded = useRef(false);
  useEffect(() => {
    if (!own || loaded.current) return;
    loaded.current = true;
    void loadPlaces().then(setMine);
  }, [own]);
  const list: Place[] = own ? mine : viaBridge ? bridge.places.map((p) => ({ id: p.id, name: p.name, folder: bridgeFolder(bridge, p.id) })) : [];

  const openDir = async (key: string, dir: Folder, ask: boolean) => {
    const e = await dir.list(ask).catch(() => [] as Entry[]);
    setEntries((m) => new Map(m).set(key, e));
  };
  const remove = (id: string) => {
    if (own) void removePlace(id).then(() => setMine((l) => l.filter((x) => x.id !== id)));
    else bridge.removePlace(id);
  };

  const items = (isOpen: (k: string, d: boolean) => boolean, toggle: (k: string) => void): Item[] => {
    const out: Item[] = [];
    const walk = (key: string, e: Entry[] | "locked" | undefined, depth: number) => {
      if (e === "locked") { out.push({ key: `${key}/~locked`, title: "Click to allow access", sub: "The browser asks again after a restart", indent: true, click: () => void reopen(key) }); return; }
      for (const x of e ?? []) {
        const k = `${key}/${x.name}`;
        if (x.dir) {
          const o = isOpen(k, false);
          out.push({ key: k, title: x.name, icon: "folder", color: "var(--color-accent)", indent: depth > 0, open: o,
            toggle: () => { toggle(k); if (!o && !entries.has(k)) void openDir(k, x.dir!, false); } });
          if (o) walk(k, entries.get(k), depth + 1);
        } else if (x.file) {
          placeFiles.set(k, x.file);
          out.push({ key: k, title: x.name.replace(/\.[^.]+$/, ""), sub: x.name.split(".").pop()?.toUpperCase(), icon: "wave", color: "#8e8e93",
            indent: true, type: DRAG.place, data: k });
        }
      }
    };
    const folders = new Map<string, Folder>();
    const reopen = (key: string) => { const f = folders.get(key); if (f) return openDir(key, f, true); };
    for (const p of list) {
      const k = `pl:${p.id}`;
      folders.set(k, p.folder);
      const o = isOpen(k, false);
      out.push({ key: k, title: p.name, icon: "folder", color: "var(--color-accent)", open: o,
        toggle: () => { toggle(k); if (!o) void openDir(k, p.folder, true); },
        menu: [{ id: "b-unpin", label: "Remove from Places", run: () => remove(p.id) }] });
      if (o) walk(k, entries.get(k), 1);
    }
    return out;
  };

  return {
    available: own || viaBridge, list, items,
    canAdd: own || (viaBridge && bridge.canAddPlace),
    hint: own ? "Folders on this computer, kept in this browser only." : viaBridge ? "Folders you added through DAW Bridge, read by it for this page." : "",
    message: (own || viaBridge) && !list.length ? "Pin a folder of samples or stems to drag from it." : "",
    async add() {
      if (own) {
        const p = await addPlace();
        if (p) { setMine((l) => [...l, p].sort((a, b) => a.name.localeCompare(b.name))); void openDir(`pl:${p.id}`, p.folder, true); }
        return;
      }
      const id = await bridge.addPlace();
      if (id) void openDir(`pl:${id}`, bridgeFolder(bridge, id), false);
    },
  };
}
