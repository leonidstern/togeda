// The browser panel left of the arrangement, as in Live (PUX-21; boards
// approved by Leo 2026-10-27: https://claude.ai/artifact/YPg9Kr6bBW4WPjgqKbvX6t).
// Search on top, then the sections: Project Audio, Tracks (show or hide
// each for me, Pro Tools' Tracks list), Recordings (jams and takes), My
// Library, Plug-ins (Togeda Bridge) and Places (pinned folders).
// Click previews, double-click or Return adds, drag onto a track or empty
// space. Right-click (or Shift+F10) gives our own menus: a row's, a
// section's, the preview bar's. Data and preview: ../browser.ts; drops: main.tsx.

import { forgetSongFolder, lockProject, showSongInFinder, songFolderBridge, songFolderShown } from "../songFolder";
import { alternativesOf, freeAltName, lookAlikes, mainName, suffixName } from "../alternatives";
import { agentLinkText } from "../../agentLink";
import { useEffect, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, nameBreaks, Push, Seg, segItemSm, segOn } from "../../ui/kit";
import { accountPins, localPins, savePins } from "../pins";
import { askConfirm, askForm, askText } from "../../ui/ask";
import { Icon, type IconName } from "../../ui/Icon";
import {
  DRAG, addPlace, bridgeFolder, fmtLength, jamDrag, loadPlaces, matches, placeFiles, placesSupported,
  projectAudio, recordings, removePlace, when, type Entry, type Folder, type Place, type Section,
} from "../browser";
import type { BridgeClient } from "../bridge/client";
import { fileDrag } from "../drags";
import { inTextField } from "../../ui/nativeMenu";
import { IMPORT_TRACKS, isMac, keyLabel } from "../keys";
import { lifted, useApp, type MenuEntry } from "./ctx";
import { TRACK } from "../../palette";
import { ago, api, ApiError, homeUrl, projectUrl, signOut } from "../../account";
import { albumCreatedReply, albumsReply, createdReply, meReply, projectsReply } from "../../replies";
import { AlbumSheet, type AlbumRow } from "../../AlbumSheet";
import { AlbumInvite } from "../../AlbumInvite";
import { setAlbumMix } from "../../albumMix";
import { addLocalProject, deleteLocalProject, isLocalProject, isLocked, localProjects, renameLocalProject, reviewOnly, setLocalProject, trashLocalProject } from "../../localProjects";
import { onOutboxSent, outboxChanged, sendOrKeep, waiting } from "../../outbox";
import { BridgeStatus } from "./TrackView";
import { COLLECTIONS, collectionName, inCollection, memberCount, pluginKey, useCollections } from "../collections";
import { askRename, collectionEntries, collectionKey, CollectionDots } from "./Collections";
import type { PluginInfo } from "../bridge/client";
import { deletePreset, presets, presetsFor, presetsLoaded, rackPresets, renamePreset, setPresetColors, usePresets, type PresetEntry } from "../presets";
import { BRIDGE, BRIDGE_START, BRIDGE_TITLE, PLUGINS_HERE } from "../bridge/name";
import { inApp } from "../../app";
import { appState } from "../../appState";

// ---------- Rows ----------

type RowIcon = "wave" | "jam" | "plug" | "folder" | "person" | "section" | "album";
/** One line in a list: a group header (`group`) or an item. */
type Item = {
  key: string;
  group?: string;            // header text; nothing else applies
  count?: string;            // header's right side
  title: string; sub?: string; len?: string;
  icon?: RowIcon; color?: string; initial?: string;
  dim?: boolean; indent?: boolean | 2; // 2: under an indented row (a plug-in's presets)
  open?: boolean; toggle?: () => void; // disclosure
  type?: string; data?: string;        // DRAG type and payload: drag, preview, add
  hash?: string;                       // a file in this project: drag to the desktop, Save to Computer
  click?: () => void;                  // besides selecting (e.g. select its clips)
  selectClips?: () => void;            // its clips in the song: the menu's Select Its Clips (files, jam players, takes)
  menu?: MenuEntry[];
  tag?: string;                        // plug-in format
  plugin?: PluginInfo;                 // a plug-in: its collection dots, menu entries and keys 1-5
  preset?: PresetEntry;                // one of the person's presets: the same, plus Rename and Delete
  go?: () => void;                     // a click goes there (another project)
  dropTo?: string | null;              // a Project Audio folder (null: the top level) that takes dropped files
  shown?: { on: boolean; set: (on: boolean) => void }; // a track in the Tracks list: shown or hidden for me
  reorder?: (from: string, after: boolean, copy: boolean) => void;    // a section in the Sections list: another one dropped before or after it
  pick?: string;                       // a project that can go to Trash: Cmd/Shift-click picks several, Delete moves them
};

const SECTION_NAMES: Record<Section, string> = { projects: "Projects", project: "Project Audio", tracks: "Tracks", sections: "Sections", recordings: "Recordings", library: "My Library", plugins: "Plug-ins", places: "Places" };
const SECTION_ICONS: Record<Section, IconName> = { projects: "projects", project: "wave", tracks: "viewArrange", sections: "section", recordings: "mic", library: "library", plugins: "plug", places: "folder" };
const glyph = (name: IconName, color: string) => <Icon name={name} style={{ color }} />;
const chevron = (open: boolean) => <Icon name="chevron" className={open ? "" : "-rotate-90"} />;
const rowHeight = (i: Item) => (i.sub && !i.group ? 40 : 28); // h-10, h-ctl; rows are 1 px apart (gap-px)

const WIDTH_KEY = "daw.browserWidth";
const SECTION_KEY = "daw.browserSection";
const COLL_KEY = "daw.browserCollection";
const COLL_FOLD_KEY = "daw.browserCollectionsFolded";
const stored = (k: string) => { try { return appState.getItem(k); } catch { return null; } };
const store = (k: string, v: string) => { try { appState.setItem(k, v); } catch { /* private window */ } };
// Opening another project loads a new page: the panel comes back as it was
// (Leo 2026-10-28, "when i open another project can this panel not reload?").
// Per tab, so a project opened in a new tab starts fresh.
const KEEP_KEY = "daw.browserKeep";
const PROJECTS_KEY = "daw.projectsList";
const kept = <T,>(k: string): T | null => { try { const v = sessionStorage.getItem(k); return v ? JSON.parse(v) as T : null; } catch { return null; } };
const keep = (k: string, v: unknown) => { try { if (v === null) sessionStorage.removeItem(k); else sessionStorage.setItem(k, JSON.stringify(v)); } catch { /* private window */ } };
type Kept = { query: string; open: string[]; sel: string | null; scroll: number };

// ---------- Panel ----------

export function Browser() {
  const app = useApp();
  const { ui, st, model, media, bridge, browse, canEdit, trackColor, personColor } = app;
  useSignal(ui);
  useCollections();
  usePresets();
  const [section, setSectionState] = useState<Section>(() => (stored(SECTION_KEY) as Section | null) ?? "project");
  /** A collection on show instead of the section (as Live's Collections, under the sections). */
  const [coll, setCollState] = useState<number | null>(() => { const v = stored(COLL_KEY); return v !== null && /^[0-4]$/.test(v) ? Number(v) : null; });
  const [was] = useState(() => { const k = kept<Kept>(KEEP_KEY); keep(KEEP_KEY, null); return k; });
  const [query, setQuery] = useState(was?.query ?? "");
  const [sel, setSel] = useState<string | null>(was?.sel ?? null);
  const [unusedOnly, setUnusedOnly] = useState(false);
  const [recFilter, setRecFilter] = useState<"all" | "jams" | "takes">("all");
  const [open, setOpen] = useState<Set<string>>(() => new Set(was?.open));
  const [width, setWidth] = useState(() => Math.max(220, Math.min(420, Number(stored(WIDTH_KEY)) || 280)));
  const [dropping, setDropping] = useState(false);
  const places = usePlaces(bridge);
  /** Projects Cmd or Shift-clicked (row keys), for Move to Trash on several; a plain click clears them. */
  const [picked, setPicked] = useState<string[]>([]);
  const projects = useProjects(app.projectId(), app.act.openProject, picked.map((k) => k.slice(2)));
  // File › New Album… in the Mac menu bar.
  // Share's Review tab sends an album this project is on (Leo 2026-11-09, A1), and ‹ Back to the album opens it (A2).
  useEffect(() => {
    Object.assign(lifted, { newAlbum: projects.newAlbum, albums: () => projects.albums, openAlbum: projects.openAlbum });
    return () => { lifted.newAlbum = undefined; lifted.albums = undefined; lifted.openAlbum = undefined; };
  });
  const list = useRef<HTMLDivElement>(null);
  const importer = useRef<HTMLInputElement>(null);
  const setSection = (s: Section) => { setSectionState(s); setCollState(null); setQuery(""); setSel(null); store(SECTION_KEY, s); store(COLL_KEY, ""); };
  // Folded until a plug-in is in one, unless the user opened or folded it.
  const [collFold, setCollFold] = useState(() => stored(COLL_FOLD_KEY));
  const collFolded = collFold === "1" || (collFold !== "0" && COLLECTIONS.every((_, i) => !memberCount(i)) && !presets().some((e) => e.colors));
  /** The section on show, or null for a collection. */
  const here: Section | null = coll === null ? section : null;
  const setColl = (i: number) => { setCollState(i); setQuery(""); setSel(null); store(COLL_KEY, String(i)); };
  const toggle = (k: string) => setOpen((o) => { const n = new Set(o); n.has(k) ? n.delete(k) : n.add(k); return n; });
  const isOpen = (k: string, byDefault: boolean) => open.has(k) !== byDefault;
  const expand = (k: string) => setOpen((o) => new Set(o).add(k)); // Places folders are closed by default

  useEffect(() => { if (section === "library" || query) { if (!browse.library().files && !browse.library().loading) browse.loadLibrary(); } }, [section, query]);

  // ----- what each section lists -----
  const files = projectAudio(model, media);
  const rec = recordings(model);
  const lib = browse.library();
  const colorOf = (hash: string) => {
    const c = model.clips().find((x) => x.blob === hash);
    const t = c && model.track(c.span.t);
    return t ? trackColor(t) : "var(--color-text3)";
  };

  const fileItem = (f: (typeof files)[number]): Item => ({
    key: `p:${f.hash}`, title: f.name, icon: "wave", color: f.clips.length ? colorOf(f.hash) : "var(--color-text3)", dim: !f.clips.length,
    sub: [f.clips.length ? `${f.clips.length} clip${f.clips.length === 1 ? "" : "s"}` : "Unused", f.status].filter(Boolean).join(" · "),
    len: fmtLength(f.frames), type: DRAG.blob, data: f.hash, hash: f.hash,
    click: () => { if (f.clips.length) browse.selectClips(f.clips); },
    selectClips: () => browse.selectClips(f.clips),
  });
  // Project Audio folders, shared by everyone in the project (Leo 2026-10-27: one level, none to start).
  const folders = model.folders();
  const fileTo = (hashes: string[], folder: string | null) => {
    if (!canEdit()) return;
    for (const h of hashes) {
      const f = files.find((x) => x.hash === h);
      if (f && !model.files().some((x) => x.hash === h && !x.deleted)) model.addFile(h, f.name, f.frames, null, false); // older projects: list it first
    }
    model.moveFiles(hashes, folder);
  };
  const newFolder = async () => {
    const name = (await askText({ title: "New Folder", label: "Name", value: "", ok: "Create" }))?.trim();
    if (name) { const id = model.addFolder(name); setOpen((o) => new Set(o).add(`fd:${id}`)); }
  };
  const fileMenu = (f: (typeof files)[number]): MenuEntry[] => !canEdit() ? [] : [
    ...(f.folder ? [{ id: "b-move-top", label: "Move Out of Folder", run: () => fileTo([f.hash], null) }] : []),
    ...folders.filter((d) => d.id !== f.folder).map((d) => ({ id: `b-move-${d.id}`, label: `Move to ${d.name}`, run: () => fileTo([f.hash], d.id) })),
    ...(!f.clips.length ? [{ id: "b-del-file", label: "Delete from Project", run: () => model.deleteFiles([f.hash]) }] : []),
  ];
  const projectItems = (): Item[] => {
    const shown = files.filter((f) => !unusedOnly || !f.clips.length);
    const known = new Set(folders.map((d) => d.id));
    const item = (f: (typeof files)[number], indent: boolean): Item => { const m = fileMenu(f); return { ...fileItem(f), indent, menu: m.length ? m : undefined }; };
    return [
      ...folders.flatMap((d): Item[] => {
        const k = `fd:${d.id}`, o = isOpen(k, false), inside = shown.filter((f) => f.folder === d.id);
        return [
          { key: k, title: d.name, icon: "folder", count: String(inside.length), open: o, toggle: () => toggle(k), dropTo: d.id,
            menu: !canEdit() ? undefined : [
              { id: "b-rename-folder", label: "Rename Folder…", run: () => void askText({ title: "Rename Folder", label: "Name", value: d.name, ok: "Rename" }).then((n) => { if (n?.trim()) model.renameFolder(d.id, n.trim()); }) },
              { id: "b-del-folder", label: "Delete Folder", run: () => model.deleteFolder(d.id) },
            ] },
          ...(o ? inside.map((f) => item(f, true)) : []),
        ];
      }),
      ...shown.filter((f) => !f.folder || !known.has(f.folder)).map((f) => ({ ...item(f, false), dropTo: null })),
    ];
  };

  // Pro Tools' Tracks list: every track, ticked while I see it; a click selects it and scrolls to it.
  const trackItems = (): Item[] => [...model.tracks(), ...model.returns()].map((t) => {
    const hidden = st.hidden.has(t.id), folded = !hidden && app.inClosedGroup(t);
    return {
      key: `tr:${t.id}`, title: t.name, icon: "wave", color: trackColor(t), dim: hidden || folded, indent: !!t.parent,
      sub: hidden ? "Hidden for you" : folded ? "In a closed group" : undefined,
      shown: { on: !hidden, set: (on) => app.act.hideTracks([t.id], !on) },
      click: () => { if (!hidden && !folded) app.act.showTrack(t.id); },
      menu: [
        { id: "b-track-show", label: hidden ? "Show Track" : "Hide Track", run: () => app.act.hideTracks([t.id], !hidden) },
        { id: "b-track-only", label: "Show Only This Track", run: () => { app.act.hideTracks(model.tracks().map((x) => x.id).filter((x) => x !== t.id && x !== t.parent), true); app.act.hideTracks([t.id, ...(t.parent ? [t.parent] : [])], false); } },
        { id: "b-track-all", label: "Show All Tracks", disabled: !st.hidden.size, run: () => app.act.hideTracks([...st.hidden], false) },
      ],
    };
  });
  // Ardour's Sections list (Leo 2026-10-29): the song's sections in order; drag one to move its time, every track with it.
  const sectionItems = (): Item[] => {
    const map = model.tempoMap(), end = model.songEndTick();
    return model.sections().filter((x) => x.key !== "all" && x.key !== "start").map((x) => {
      const m = model.markers().find((k) => k.id === x.key);
      const bar = Math.floor(map.barAt(x.start) + 1e-9) + 1;
      const e = Number.isFinite(x.end) ? x.end : Math.max(end, x.start);
      const bars = Math.round((map.barAt(e) - map.barAt(x.start)) * 4) / 4;
      return {
        key: `sec:${x.key}`, title: x.name, icon: "section" as RowIcon, color: m?.color !== undefined ? TRACK[m.color] : "var(--color-text2)",
        sub: `Bar ${bar}${bars > 0 ? ` · ${bars} bar${bars === 1 ? "" : "s"}` : ""}${Number.isFinite(x.end) ? "" : " · to the end"}`,
        click: () => app.act.section(x.key, "go"),
        reorder: canEdit() ? (from, after, copy) => app.act.moveSection(from, x.key, after, copy) : undefined,
        menu: [
          { id: "b-sec-go", label: "Go to Section", run: () => app.act.section(x.key, "go") },
          { id: "b-sec-dup", label: "Duplicate Section", disabled: !canEdit(), run: () => app.act.section(x.key, "duplicate") },
          { id: "b-sec-del", label: "Delete Section and Its Time", danger: true, disabled: !canEdit(), run: () => app.act.section(x.key, "delete-time") },
        ],
      };
    });
  };
  const jamItems = (all: boolean): Item[] => rec.jams.flatMap((j) => {
    const k = `j:${j.key}`, o = all || isOpen(k, rec.jams[0] === j);
    const date = new Date(j.started);
    return [
      { key: k, title: `${date.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" })}, ${date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`,
        sub: `${j.players.length} player${j.players.length === 1 ? "" : "s"} · ${fmtLength(j.frames)}`, icon: "jam" as RowIcon, color: "var(--color-accent)",
        open: o, toggle: () => toggle(k), type: DRAG.jam, data: JSON.stringify(jamDrag(j)) },
      ...(o ? j.players.map((p): Item => ({
        key: `jp:${p.clip}`, title: p.name, len: fmtLength(p.frames), icon: "person", color: personColor(p.name),
        initial: p.name, indent: true, type: DRAG.jam, data: JSON.stringify(jamDrag(j, p.clip)), hash: p.hash,
        click: () => browse.selectClips([p.clip]), selectClips: () => browse.selectClips([p.clip]),
      })) : []),
    ];
  });
  const takeItems = (): Item[] => rec.takes.map((t) => ({
    key: `t:${t.key}`, title: t.name, sub: [t.by, when(t.at)].filter(Boolean).join(" · "), len: fmtLength(t.frames),
    icon: "person", color: personColor(t.by || "?"), initial: t.by || "?", type: t.hash ? DRAG.blob : undefined, data: t.hash ?? undefined,
    hash: t.hash ?? undefined, click: () => browse.selectClips(t.clips), selectClips: () => browse.selectClips(t.clips),
  }));
  const recordingItems = (): Item[] => {
    const out: Item[] = [];
    if (recFilter !== "takes" && rec.jams.length) out.push({ key: "g:jams", group: "Jams", title: "" }, ...jamItems(false));
    if (recFilter !== "jams" && rec.takes.length) out.push({ key: "g:takes", group: "Takes", title: "" }, ...takeItems());
    return out;
  };

  const libraryItems = (): Item[] => (lib.files ?? []).map((f) => ({
    key: `l:${f.hash}`, title: f.name.replace(/\.[^.]+$/, ""), sub: f.projectName ? `From ${f.projectName}` : when(f.added),
    len: f.seconds ? fmtLength(f.seconds * 48000) : "", icon: "wave", color: "var(--color-text3)",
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
        ...(o ? list.sort((a, b) => a.name.localeCompare(b.name)).flatMap((p): Item[] => {
          // Your presets for it sit under it, folded until opened.
          const mine = presetsFor(p).here, pk = `pp:${p.id}`, po = all || isOpen(pk, false);
          return [
            { key: `x:${p.id}`, title: p.name, tag: p.format, indent: true, type: DRAG.plugin, data: p.id, plugin: p,
              ...(mine.length ? { count: String(mine.length), open: po, toggle: () => toggle(pk) } : {}) },
            ...(mine.length && po ? mine.map((e) => presetItem(e, 2)) : []),
          ];
        }) : []),
      ];
    });
  };

  /** A preset's row: drag or double-click it onto a track, as a plug-in. */
  const presetItem = (e: PresetEntry, indent: boolean | 2): Item => {
    const missing = bridge.state === "ready"
      ? e.plugins.filter((x) => !bridge.plugins.some((p) => p.format === x.format && pluginKey(p) === pluginKey(x))).length : 0;
    return {
      key: `r:${e.id}`, title: e.name, indent, type: DRAG.preset, data: e.id, preset: e,
      sub: e.kind === "rack" ? [e.plugins.map((x) => x.name).join(" · "), missing ? `${missing} not installed` : ""].filter(Boolean).join(" · ")
        : indent === 2 ? undefined : [e.plugins[0]?.name, e.plugins[0]?.format, missing ? "not installed" : ""].filter(Boolean).join(" · "),
      dim: missing > 0,
    };
  };
  /** Rack presets on top of the plug-ins (Live's browser keeps racks with their devices). */
  const rackItems = (): Item[] => {
    if (!presetsLoaded()) return [];
    const racks = rackPresets(), k = "rk", o = isOpen(k, true);
    return [
      { key: k, title: "Racks", count: String(racks.length), open: o, toggle: () => toggle(k) },
      ...(!o ? [] : racks.length ? racks.map((e) => presetItem(e, true))
        : [{ key: "rk:none", title: "No rack presets yet. Group plug-ins into a rack (Cmd+G), then save it with the arrow at the right of its preset line.", indent: true, dim: true } as Item]),
    ];
  };

  // ----- search: every section at once, grouped -----
  const results: [string, Item[]][] | null = !query.trim() ? null : [
      ["Project Audio", files.map(fileItem).filter((i) => matches(query, i.title))],
      ["Recordings", [...jamItems(true).filter((i) => i.indent), ...takeItems()]
        .filter((i) => matches(query, i.title, i.sub ?? ""))],
      ["My Library", libraryItems().filter((i) => matches(query, i.title, i.sub ?? ""))],
      ["Plug-ins", bridge.plugins.filter((p) => matches(query, p.name, p.vendor, p.category))
        .map((p): Item => ({ key: `x:${p.id}`, title: p.name, sub: p.vendor, tag: p.format, type: DRAG.plugin, data: p.id, plugin: p }))],
      ["Presets", presets().filter((e) => matches(query, e.name, ...e.plugins.map((x) => x.name))).map((e) => presetItem(e, false))],
  ];
  const counts = results ? Object.fromEntries(results.map(([g, l]) => [g, l.length])) : null;

  // ----- the list on show -----
  let items: Item[];
  let empty = "";
  if (results) {
    items = results.flatMap(([g, l]) => (l.length ? [{ key: `g:${g}`, group: g, title: "", count: String(l.length) } as Item, ...l] : []));
    empty = `Nothing matches “${query.trim()}”.`;
  } else if (coll !== null) {
    items = [
      ...(bridge.state === "ready" ? bridge.plugins.filter((p) => inCollection(p, coll)).sort((a, b) => a.name.localeCompare(b.name) || a.format.localeCompare(b.format))
        .map((p): Item => ({ key: `x:${p.id}`, title: p.name, sub: p.vendor, tag: p.format, type: DRAG.plugin, data: p.id, plugin: p })) : []),
      ...presets().filter((e) => e.colors & (1 << coll)).map((e) => presetItem(e, false)),
    ];
    empty = bridge.state !== "ready" && memberCount(coll) ? (PLUGINS_HERE ? `Connect to ${BRIDGE} to see the plug-ins in this collection.` : "Plug-ins are in the Togeda app.")
      : memberCount(coll) ? "None of these plug-ins are on this computer."
      : `Nothing in ${collectionName(coll)} yet. Right-click a plug-in or a preset, or select it and press ${coll + 1}, to add it here.`;
  } else if (section === "projects") {
    items = projects.items(isOpen("pt:trash", false), () => toggle("pt:trash"), (k, byDefault = false) => isOpen(k, byDefault), toggle);
    empty = projects.message;
  } else if (section === "project") {
    items = projectItems();
    empty = unusedOnly ? "Every file is used." : "No audio yet. Drop audio files, a .dawproject or an .aaf here, or onto a track.";
  } else if (section === "tracks") {
    items = trackItems();
    empty = "No tracks yet.";
  } else if (section === "sections") {
    items = sectionItems();
    empty = "No sections yet. Add one with Add Section at Playhead (keypad Enter) or by right-clicking the ruler.";
  } else if (section === "recordings") {
    items = recordingItems();
    empty = "Jams recorded in a room on iPhone or iPad, and takes recorded here, show up here.";
  } else if (section === "library") {
    items = libraryItems();
    empty = lib.error || (lib.loading || !lib.files ? "Loading…" : "Audio you add to any of your projects shows up here.");
  } else if (section === "plugins") {
    items = [...rackItems(), ...(bridge.state === "ready" ? pluginItems(false) : [])];
    empty = bridge.state === "ready" ? `${BRIDGE_START} lists no plug-ins.` : "";
  } else {
    items = places.items(isOpen, toggle);
    empty = places.message;
  }

  const head = results ? `${items.filter((i) => !i.group).length} result${items.filter((i) => !i.group).length === 1 ? "" : "s"} for “${query.trim()}”`
    : coll !== null ? collectionName(coll) : SECTION_NAMES[section];
  const hint = results ? "Up and Down move through results, Return adds to the selected track."
    : here === "recordings" ? "Drag a jam to add every player as a track, lined up. Drag one player for just that track."
    : here === "library" ? "Audio you uploaded to any of your projects. Dragging it into this one reuses the stored file, so nothing uploads again."
    : coll !== null || here === "plugins" ? (bridge.state === "ready" && bridge.plugins.length ? "Drag a plug-in or a preset onto a track, or double-click to add it to the selected track. Keys 1-5 put the selected one in a collection, 0 takes it out." : "")
    : here === "places" ? places.hint
    : here === "projects" ? ""
    : here === "tracks" ? "Untick a track to hide it: only you stop seeing it, everyone else keeps it. Click a track to go to it."
    : here === "sections" ? `Click a section to go there. Drag one above or below another to move it in the project, with every track's clips and automation; ${isMac ? "Option" : "Alt"}-drag to copy it.`
    : "Drag onto a track, or onto empty space for a new track.";

  const rows = useRows(list, items);
  // Kept for the next page in this tab: search, open folders, selection, scroll.
  const now = useRef<Kept>({ query, open: [], sel, scroll: 0 });
  now.current = { query, open: [...open], sel, scroll: list.current?.scrollTop ?? 0 };
  useEffect(() => {
    const save = () => keep(KEEP_KEY, { ...now.current, scroll: list.current?.scrollTop ?? now.current.scroll });
    window.addEventListener("pagehide", save);
    return () => window.removeEventListener("pagehide", save);
  }, []);
  // Back to the old scroll once its rows are there (a list that loads later waits for them).
  const scrollTo = useRef(was?.scroll ?? 0);
  useEffect(() => {
    const el = list.current;
    if (!scrollTo.current || !el || !items.length) return;
    el.scrollTop = scrollTo.current;
    if (el.scrollTop >= scrollTo.current - 1 || el.scrollHeight - el.clientHeight <= el.scrollTop + 1) scrollTo.current = 0;
  });

  // ----- selection and keys -----
  const selectable = items.filter((i) => !i.group);
  const current = selectable.find((i) => i.key === sel) ?? null;
  const choose = (i: Item, viaKeys = false) => {
    setPicked([]);
    setSel(i.key);
    if (!viaKeys) i.go?.(); // arrow keys move past a project or New Album…: Enter opens it
    i.click?.();
    if (previewable(i) && browse.previewOn() && (i.type !== DRAG.jam || i.indent || viaKeys)) browse.play(i.key, i.type!, i.data!, i.title);
    if (i.hash) browse.prepareOut(i.hash);
  };
  /** Cmd-click adds or takes out a project, Shift-click picks every one from the selected project (Finder): neither opens it. */
  const pick = (i: Item, e: React.MouseEvent): boolean => {
    const mod = isMac ? e.metaKey : e.ctrlKey;
    if (!i.pick || (!mod && !e.shiftKey)) return false;
    const was = picked.length ? picked : current?.pick ? [current.key] : [];
    if (mod) setPicked(was.includes(i.key) ? was.filter((k) => k !== i.key) : [...was, i.key]);
    else {
      const rows = selectable.filter((x) => x.pick);
      const a = rows.findIndex((x) => x.key === sel), b = rows.findIndex((x) => x.key === i.key);
      setPicked(a < 0 ? [i.key] : rows.slice(Math.min(a, b), Math.max(a, b) + 1).map((x) => x.key));
      if (a >= 0) return true; // the range keeps its start
    }
    setSel(i.key);
    return true;
  };
  const add = (i: Item) => { if (i.type && i.data && canEdit()) browse.add(i.type, i.data); };
  /** Double-click: a folder opens or closes (Leo 2026-10-27), anything else goes into the project. */
  const open2 = (i: Item) => { if (i.toggle && !(i.type && i.data)) i.toggle(); else add(i); };
  const onKey = (e: React.KeyboardEvent) => {
    const at = current ? selectable.indexOf(current) : -1;
    const go = (n: number) => { const i = selectable[Math.max(0, Math.min(selectable.length - 1, n))]; if (i) { choose(i, true); rows.reveal(items.indexOf(i)); } };
    if (e.key === "ArrowDown") { e.preventDefault(); go(at + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); go(at < 0 ? 0 : at - 1); }
    else if (e.key === "ArrowRight" && current?.toggle && !current.open) { e.preventDefault(); current.toggle(); }
    else if (e.key === "ArrowLeft" && current?.toggle && current.open) { e.preventDefault(); current.toggle(); }
    else if (e.key === "Enter" && current) { e.preventDefault(); if (current.go) current.go(); else add(current); }
    // Delete (or Cmd+Delete, as in Finder) moves the picked or selected projects to Trash.
    else if ((e.key === "Delete" || e.key === "Backspace") && !e.altKey && !e.shiftKey && (picked.length || current?.pick)) {
      e.preventDefault();
      projects.trashMany(picked.length ? picked.map((k) => k.slice(2)) : [current!.pick!]);
      setPicked([]);
    }
    else if (collectionKey(e, current?.plugin ?? null, app.toast)) e.preventDefault();
    else if (current?.preset && presetKey(e, current.preset)) e.preventDefault();
    else if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
      e.preventDefault();
      const r = (current && document.getElementById(`b-${current.key}`) || e.currentTarget).getBoundingClientRect();
      if (current) rowMenu(current, r.left + 16, r.top + Math.min(r.height, 24), true);
      else app.act.openMenu(r.left + 16, r.top + 8, results ? panelMenu() : hereMenu(), true);
    }
  };

  // ----- right-click menus -----
  const connectBridge: MenuEntry = { id: "b-bridge", label: inApp ? "Connect Plug-ins" : `Open ${BRIDGE_TITLE}`, disabled: bridge.state === "connecting" || bridge.state === "pairing", run: () => void (inApp ? bridge.connect() : bridge.open()) };
  const sectionMenu = (s: Section): MenuEntry[] => {
    const own: MenuEntry[] =
      s === "projects" ? [
        { id: "b-new-project", label: "New Project", disabled: !projects.allowed && !inApp, run: () => void projects.create() },
        { id: "b-new-album", label: "New Album…", run: () => void projects.newAlbum() },
        { id: "b-reload-projects", label: "Reload Projects", run: () => void projects.load() },
        "-",
        { id: "b-sign-out", label: "Sign Out", run: () => void projects.signOut() },
      ]
      : s === "project" ? [
        { id: "b-import", label: "Import Audio…", disabled: !canEdit(), gesture: true, run: () => importer.current?.click() },
        { id: "b-new-folder", label: "New Folder…", disabled: !canEdit(), run: () => void newFolder() },
        { id: "b-unused", label: "Show Unused Only", checked: unusedOnly, run: () => setUnusedOnly(!unusedOnly) },
        ...(canEdit() && model.clips().length === 0 ? [{ id: "b-demo", label: "Load Demo Song", run: app.act.loadDemo }] : []),
      ]
      : s === "recordings" ? ([["all", "All Recordings"], ["jams", "Jams Only"], ["takes", "Takes Only"]] as const)
        .map(([v, label]) => ({ id: `b-rec-${v}`, label, checked: recFilter === v, run: () => setRecFilter(v) }))
      : s === "library" ? [{ id: "b-reload", label: "Reload Library", disabled: lib.loading, run: browse.loadLibrary }]
      : s === "plugins" ? (bridge.state === "ready" ? [{ id: "b-rescan", label: "Rescan Plug-ins", run: () => bridge.rescan() }] : PLUGINS_HERE ? [connectBridge] : [])
      : places.canAdd ? [{ id: "b-add-place", label: "Add Folder…", disabled: !canEdit(), gesture: true, run: () => void places.add(expand) }]
      : !places.available && PLUGINS_HERE ? [connectBridge] : [];
    return [...own, ...(own.length ? ["-" as const] : []), ...panelMenu()];
  };
  const collMenu = (i: number): MenuEntry[] => [{ id: "b-rename-coll", label: "Rename Collection…", run: () => void askRename(i) }, "-", ...panelMenu()];
  const hereMenu = () => (coll !== null ? collMenu(coll) : sectionMenu(section));
  const panelMenu = (): MenuEntry[] => [
    query ? { id: "b-clear", label: "Clear Search", run: () => setQuery("") }
      : { id: "b-search", label: "Search", run: () => document.getElementById("browser-search")?.focus() },
    { id: "b-hide", label: "Hide Browser", run: app.act.toggleSidebar },
  ];
  const rowMenu = (i: Item, x: number, y: number, keyboard = false) => {
    const items = rowEntries(app, i, add);
    app.act.openMenu(x, y, items.length ? items : results ? panelMenu() : hereMenu(), keyboard);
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
    projects: projects.count ? String(projects.count) : "",
    project: String(files.length),
    tracks: st.hidden.size ? `${st.hidden.size} hidden` : String(model.tracks().length + model.returns().length),
    sections: model.markers().length ? String(model.markers().length) : "",
    recordings: rec.jams.length || rec.takes.length
      ? [rec.jams.length && `${rec.jams.length} jam${rec.jams.length === 1 ? "" : "s"}`, rec.takes.length && `${rec.takes.length} take${rec.takes.length === 1 ? "" : "s"}`].filter(Boolean).join(" · ")
      : "",
    library: lib.files ? String(lib.files.length) : "",
    plugins: bridge.state === "ready" ? String(bridge.plugins.length) : "",
    places: places.list.length ? String(places.list.length) : "",
  };
  const searchCount: Partial<Record<Section, number>> = counts
    ? { projects: 0, project: counts["Project Audio"], tracks: 0, sections: 0, recordings: counts["Recordings"], library: counts["My Library"], plugins: counts["Plug-ins"], places: 0 }
    : {};

  return (
    <aside id="browser" aria-label="Browser" hidden={!st.sidebar}
      // A size container: a short panel (a short window, or the Detail View open) puts the sections two to a row.
      className={cx("relative flex-none bg-side border-r border-line flex flex-col min-h-0 [container-type:size] max-[699px]:hidden",
        // Files from the desktop: a 1 px frame drawn over the search bar and rows, which would hide an inset shadow.
        dropping && "after:absolute after:inset-0 after:z-20 after:pointer-events-none after:shadow-[inset_0_0_0_1px_var(--color-accent)]")}
      style={{ width }}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("Files") && canEdit()) { e.preventDefault(); setDropping(true); }
        else if (e.dataTransfer.types.includes(DRAG.blob) && here === "project" && !results && canEdit()) e.preventDefault();
      }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setDropping(false); }}
      onDrop={(e) => {
        setDropping(false);
        if (e.dataTransfer.files.length) { e.preventDefault(); browse.importOnly(Array.from(e.dataTransfer.files)); return; }
        const h = e.dataTransfer.getData(DRAG.blob);
        if (h && here === "project" && !results) { e.preventDefault(); fileTo([h], null); }
      }}
      onContextMenu={(e) => {
        // Rows, sections and the preview bar open their own; anywhere else is the section on show.
        if (inTextField(e.target)) return;
        e.preventDefault();
        app.act.openMenu(e.clientX, e.clientY, results ? panelMenu() : hereMenu());
      }}>
      <input ref={importer} type="file" accept="audio/*,.wav,.aif,.aiff,.flac,.mp3,.ogg,.m4a" multiple hidden
        onChange={(e) => { browse.importOnly(Array.from(e.target.files ?? [])); e.target.value = ""; }} />
      <div className="h-ruler flex-none flex items-center px-2.5 bg-panel border-b border-line">
        <label className="flex-1 h-ctl flex items-center gap-1 pl-1.5 pr-1 rounded-2 bg-lane text-text3 shadow-[inset_0_0_0_1px_var(--color-seg)] focus-within:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]">
          <Icon name="search" />
          <input id="browser-search" aria-label="Search the browser" placeholder="Search" value={query} spellCheck={false}
            className="flex-1 min-w-0 border-0 outline-none bg-transparent text-text text-sm p-0 placeholder:text-text3"
            onChange={(e) => { setQuery(e.target.value); setSel(null); }}
            onKeyDown={(e) => {
              if (e.key === "Escape") { setQuery(""); (e.target as HTMLInputElement).blur(); }
              if (e.key === "ArrowDown") { e.preventDefault(); document.getElementById("browser-list")?.focus(); if (selectable[0]) choose(selectable[0], true); }
            }} />
          {query && <Button aria-label="Clear search" onPress={() => setQuery("")}
            className="size-5 flex-none border-0 p-0 rounded-1 bg-sel text-ink grid place-items-center">
            <Icon name="clear" />
          </Button>}
        </label>
      </div>

      {/* On a short panel the sections sit two to a row, so the list below keeps room for more than one row (U5). */}
      <nav aria-label="Browser sections" className="flex-none flex flex-col gap-px px-2 py-1.5 [@container(max-height:680px)]:grid [@container(max-height:680px)]:grid-cols-2 [@container(max-height:680px)]:gap-x-1 [@container(max-height:680px)]:px-1.5">
        {(["projects", "project", "tracks", "sections", "recordings", "library", "plugins", "places"] as Section[]).map((s) => {
          const on = !results && here === s;
          const n = searchCount[s];
          const none = results && !n;
          return (
            <button key={s} data-section={s} aria-current={on || undefined} onClick={() => setSection(s)}
              onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); if (!on) setSection(s); app.act.openMenu(e.clientX, e.clientY, sectionMenu(s)); }}
              className={cx("h-ctl flex items-center gap-2 px-2 [@container(max-height:680px)]:gap-1.5 [@container(max-height:680px)]:px-1.5 border-0 rounded-2 text-left text-sm", on ? "bg-ctl text-white font-medium" : "bg-transparent text-text hover:bg-white/6", none && "text-text2")}>
              {glyph(SECTION_ICONS[s], none ? "var(--color-sel)" : "var(--color-accent)")}
              <span className="lbl flex-1 whitespace-nowrap">{SECTION_NAMES[s]}</span>
              <span className={cx("text-xs whitespace-nowrap", results ? (n ? "font-medium text-text" : "text-text3") : on ? "text-text2" : "text-text3")}>
                {results ? n ?? 0 : s === "recordings" && sectionCount[s]
                  // Two to a row there is no room for "2 jams · 3 takes": the total stands in.
                  ? <><span className="[@container(max-height:680px)]:hidden">{sectionCount[s]}</span><span className="hidden [@container(max-height:680px)]:inline">{rec.jams.length + rec.takes.length}</span></>
                  : sectionCount[s]}
              </span>
            </button>
          );
        })}
      </nav>
      {/* Collections, as Live's: five colors, renamable, plug-ins for now (../collections.ts). */}
      <nav aria-label="Collections" className="flex-none flex flex-col gap-px px-2 pb-1.5 [@container(max-height:680px)]:grid [@container(max-height:680px)]:grid-cols-2 [@container(max-height:680px)]:gap-x-1 [@container(max-height:680px)]:px-1.5">
        {/* Folds away, so a short window keeps room for the list below. */}
        <button aria-expanded={!collFolded} onClick={() => { const v = collFolded ? "0" : "1"; setCollFold(v); store(COLL_FOLD_KEY, v); }}
          className="h-6 flex items-center gap-1 px-1 border-0 bg-transparent text-left text-xs font-medium text-text3 hover:text-text [@container(max-height:680px)]:col-span-2">
          {chevron(!collFolded)}Collections
        </button>
        {!collFolded && COLLECTIONS.map((c, i) => {
          const on = !results && coll === i;
          const n = memberCount(i) + presets().filter((e) => e.colors & (1 << i)).length;
          return (
            <button key={i} data-collection={i} aria-current={on || undefined} onClick={() => setColl(i)}
              onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); if (!on) setColl(i); app.act.openMenu(e.clientX, e.clientY, collMenu(i)); }}
              onDoubleClick={() => void askRename(i)}
              className={cx("min-h-ctl py-1 flex items-center gap-2 px-2 [@container(max-height:680px)]:gap-1.5 [@container(max-height:680px)]:px-1.5 border-0 rounded-2 text-left text-sm", on ? "bg-ctl text-white font-medium" : "bg-transparent text-text hover:bg-white/6")}>
              <span className="size-4 flex-none grid place-items-center"><span className="size-2 rounded-1" style={{ background: c.color }} /></span>
              <span className="lbl flex-1 break-words">{collectionName(i)}</span>
              <span className={cx("text-xs", on ? "text-text2" : "text-text3")}>{n || ""}</span>
            </button>
          );
        })}
      </nav>
      <div className="h-px flex-none bg-line" />

      <div className="h-9 flex-none flex items-center gap-2 px-3">
        <span className="flex-1 min-w-0 text-xs font-medium text-text2 break-words">{head}</span>
        {!results && here === "project" && (
          <Segs value={unusedOnly ? "unused" : "all"} onChange={(v) => setUnusedOnly(v === "unused")}
            options={[["all", "All"], ["unused", `Unused ${files.filter((f) => !f.clips.length).length}`]]} />
        )}
        {!results && here === "recordings" && (
          <Segs value={recFilter} onChange={(v) => setRecFilter(v as typeof recFilter)} options={[["all", "All"], ["jams", "Jams"], ["takes", "Takes"]]} />
        )}
        {!results && here === "library" && (
          <Button aria-label="Reload library" onPress={browse.loadLibrary} isDisabled={lib.loading}
            className="lbl h-5 px-2 border-0 rounded-1 bg-seg text-text text-xs disabled:opacity-40">Reload</Button>
        )}
        {!results && here === "projects" && (
          <span className="flex gap-1">
            {(projects.allowed || inApp) && (
              <Button onPress={() => void projects.create()} className="lbl h-5 px-2 border-0 rounded-1 bg-seg text-text text-xs">New Project</Button>
            )}
            <Button id="sign-out" onPress={() => void projects.signOut()} className="lbl h-5 px-2 border-0 rounded-1 bg-seg text-text text-xs">Sign Out</Button>
          </span>
        )}
        {!results && here === "tracks" && (
          <span className="flex gap-1">
            <Button id="tracks-show-all" isDisabled={!st.hidden.size} onPress={() => app.act.hideTracks([...st.hidden], false)}
              className="lbl h-5 px-2 border-0 rounded-1 bg-seg text-text text-xs disabled:opacity-40">Show All</Button>
            <Button id="tracks-show-sel" isDisabled={!app.selectedTracks().length} data-info="Hide every track but the selected ones (for you only)"
              onPress={() => { const keep = new Set(app.selectedTracks().flatMap((x) => [x, model.track(x)?.parent ?? x])); app.act.hideTracks(model.tracks().map((x) => x.id).filter((x) => !keep.has(x)), true); app.act.hideTracks([...keep], false); }}
              className="lbl h-5 px-2 border-0 rounded-1 bg-seg text-text text-xs disabled:opacity-40">Only Selected</Button>
          </span>
        )}
        {!results && here === "places" && places.canAdd && canEdit() && (
          <Button onPress={() => void places.add(expand)} className="lbl h-5 px-2 border-0 rounded-1 bg-seg text-text text-xs">Add Folder…</Button>
        )}
      </div>

      {!results && here === "plugins" && (
        <div className="flex-none px-3 pb-1.5">
          {bridge.state === "ready"
            ? <span className="flex items-center gap-2 text-xs text-text2"><span className="size-2 rounded-full bg-green" />{BRIDGE_START} connected · {bridge.plugins.length} plug-ins{bridge.scanning ? ", looking for more…" : ""}</span>
            : <div className="flex flex-col gap-2 text-sm"><BridgeStatus stacked /></div>}
        </div>
      )}

      <div ref={list} id="browser-list" role="listbox" aria-label={head} aria-multiselectable={here === "projects" || undefined} tabIndex={0} onKeyDown={onKey} data-plugin-row={current?.plugin ? "" : undefined}
        data-project-row={picked.length || current?.pick ? "" : undefined}
        aria-activedescendant={current ? `b-${current.key}` : undefined}
        className="flex-1 min-h-0 overflow-y-auto outline-none flex flex-col gap-px px-2 pb-1">
        {items.length > 0 && (
          <div role="presentation" className="flex-none flex flex-col gap-px" style={{ paddingTop: rows.before, paddingBottom: rows.after }}>
            {items.slice(rows.first, rows.last + 1).map((i) => i.group
              ? <div key={i.key} role="presentation" className="flex-none h-ctl flex items-center px-2 pt-2.5 pb-1 text-xs font-medium text-text3"><span className="flex-1">{i.group}</span>{i.count}</div>
              : <Row key={i.key} item={i} measure={rows.measure} selected={i.key === sel || picked.includes(i.key)} playing={browse.preview.key === i.key}
                  onSelect={(e) => { if (!pick(i, e)) choose(i); }} onAdd={() => open2(i)}
                  onDropFiles={i.dropTo !== undefined && canEdit() ? (fs, hash) => { setDropping(false); if (fs.length) browse.importOnly(fs, i.dropTo); else if (hash) fileTo([hash], i.dropTo!); } : undefined}
                  onMenu={(x, y) => { if (!picked.includes(i.key)) setPicked([]); setSel(i.key); if (i.hash) browse.prepareOut(i.hash); rowMenu(i, x, y); }} />)}
          </div>
        )}
        {!items.length && empty && <p className="m-0 px-2 py-2 text-xs leading-[1.4] text-text3">{empty}</p>}
        {!results && here === "project" && canEdit() && (
          <Button id="new-folder" onPress={() => void newFolder()}
            className="h-ctl flex-none flex items-center gap-2 pl-2 border-0 rounded-2 bg-transparent text-text2 text-sm text-left hover:bg-white/6">
            <Icon name="plus" />New Folder…
          </Button>
        )}
        {!results && here === "project" && canEdit() && model.clips().length === 0 && <div className="px-1 py-1"><Push id="demo" wide onPress={app.act.loadDemo}>Load Demo Song</Push></div>}
        {!results && here === "places" && !places.available && <PlacesUnsupported />}
        <span className="flex-1" />
        {hint && <p className="m-0 px-1 py-2 text-xs leading-[1.4] text-text3">{hint}</p>}
      </div>

      <PreviewBar current={current} />
      {projects.sheet && <AlbumSheet album={projects.sheet} isOpen onOpenChange={(o) => { if (!o) projects.closeSheet(); }}
        onChange={() => void projects.load()} sendMix={(id) => { setAlbumMix({ album: projects.sheet!.id, name: projects.sheet!.name, project: id }); app.act.sendAlbumMix(id); }} />}
      {projects.inviting && <AlbumInvite album={projects.inviting} isOpen onOpenChange={(o) => { if (!o) projects.closeInvite(); }} />}

      <div role="separator" aria-orientation="vertical" aria-label="Resize the browser" aria-valuenow={width} aria-valuemin={220} aria-valuemax={420}
        className="absolute top-0 bottom-0 -right-[3px] w-[6px] cursor-col-resize z-10" onPointerDown={resize}
        onDoubleClick={() => { setWidth(280); store(WIDTH_KEY, "280"); }} />
    </aside>
  );
}

/**
 * Draws only the rows in view, plus a margin. A pinned folder can hold
 * thousands of files, and the panel redraws on every change in the app
 * (playback, edits, others' cursors): drawing them all froze the page.
 */
function useRows(list: React.RefObject<HTMLDivElement | null>, items: Item[]) {
  const [view, setView] = useState({ top: 0, height: 1000 });
  // Long names wrap, so a row can be taller than its one-line height: rows in
  // view report theirs, the rest count as one line until drawn.
  const sizes = useRef(new Map<string, number>());
  const [, remeasured] = useState(0);
  const [ro] = useState(() => new ResizeObserver((es) => {
    let changed = false;
    for (const e of es) {
      const el = e.target as HTMLElement, k = el.dataset.item, h = el.offsetHeight;
      if (k && h && sizes.current.get(k) !== h) { sizes.current.set(k, h); changed = true; }
    }
    if (changed) remeasured((n) => n + 1);
  }));
  useEffect(() => () => ro.disconnect(), []);
  const height = (i: Item) => sizes.current.get(i.key) ?? rowHeight(i);
  useEffect(() => {
    const el = list.current;
    if (!el) return;
    const read = () => setView((v) => (v.top === el.scrollTop && v.height === el.clientHeight ? v : { top: el.scrollTop, height: el.clientHeight }));
    read();
    el.addEventListener("scroll", read, { passive: true });
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => { el.removeEventListener("scroll", read); ro.disconnect(); };
  }, []);
  const MARGIN = 600;
  const tops: number[] = [];
  let y = 0, first = -1, last = -1;
  for (const [n, i] of items.entries()) {
    tops.push(y);
    const h = height(i);
    if (y + h >= view.top - MARGIN && y <= view.top + view.height + MARGIN) { if (first < 0) first = n; last = n; }
    y += h + 1;
  }
  const total = Math.max(0, y - 1);
  if (first < 0) first = last = Math.max(0, items.length - 1); // scrolled past a list that just got shorter
  return {
    first, last,
    before: tops[first] ?? 0,
    after: items.length ? total - tops[last] - height(items[last]) : 0,
    /** A row's ref: watches its height. */
    measure: (el: HTMLDivElement | null) => { if (el) ro.observe(el); },
    /** Scrolls row n into view (keyboard moves). */
    reveal(n: number) {
      const el = list.current;
      if (!el || n < 0 || n >= items.length) return;
      const t = tops[n], b = t + height(items[n]);
      if (t < el.scrollTop) el.scrollTop = t;
      else if (b > el.scrollTop + el.clientHeight) el.scrollTop = b - el.clientHeight;
    },
  };
}

function Segs({ value, onChange, options }: { value: string; onChange: (v: string) => void; options: [string, string][] }) {
  return (
    <Seg role="group">
      {options.map(([v, label]) => (
        <button key={v} aria-pressed={value === v} onClick={() => onChange(v)}
          className={cx("lbl", segItemSm, value === v && segOn)}>{label}</button>
      ))}
    </Seg>
  );
}

function Row({ item: i, measure, selected, playing, onSelect, onAdd, onMenu, onDropFiles }: {
  item: Item; measure: (el: HTMLDivElement | null) => void; selected: boolean; playing: boolean; onSelect: (e: React.MouseEvent) => void; onAdd: () => void; onMenu: (x: number, y: number) => void;
  /** A folder (or a top-level file) takes files from the desktop, or a file from the list, dropped on it. */
  onDropFiles?: (files: File[], hash: string | null) => void;
}) {
  const { browse } = useApp();
  const [over, setOver] = useState(false);
  const [mark, setMark] = useState<"before" | "after" | null>(null); // a section dragged over: where it would land
  const takes = (e: React.DragEvent) => !!onDropFiles && (e.dataTransfer.types.includes("Files") || e.dataTransfer.types.includes(DRAG.blob));
  const sectionOver = (e: React.DragEvent) => !!i.reorder && e.dataTransfer.types.includes(DRAG.section);
  const half = (e: React.DragEvent) => (e.clientY - e.currentTarget.getBoundingClientRect().top > e.currentTarget.getBoundingClientRect().height / 2 ? "after" : "before");
  const tall = !!i.sub;
  return (
    <div ref={measure} id={`b-${i.key}`} role="option" aria-selected={selected} aria-expanded={i.toggle ? !!i.open : undefined}
      data-item={i.key} draggable={!!i.type || !!i.reorder}
      // What a click, double-click or drag does with this row, in the info bar (I4).
      data-info={[i.title, i.sub, i.len].filter(Boolean).join(" · ") + (i.go ? ". Click to open this project."
        : i.reorder ? `. Click to go there; drag it above or below another section to move it in the project, ${isMac ? "Option" : "Alt"}-drag to copy it.`
        : i.toggle && !i.type ? ". Click the arrow to open or close it."
        : i.type ? ". Drag it onto a track, or double-click to add it to the selected track." : "")}
      className={cx("flex-none flex items-center gap-2 rounded-2 pr-2 py-1 cursor-default select-none", tall ? "min-h-10" : "min-h-ctl",
        i.indent === 2 ? "pl-[46px]" : i.indent ? (i.toggle ? "pl-[6px]" : "pl-[30px]") : i.toggle ? "pl-1" : "pl-2", selected ? "bg-accent text-white" : "hover:bg-white/6",
        over && i.dropTo !== null && "shadow-[inset_0_0_0_1px_var(--color-accent)]",
        mark === "before" && "shadow-[inset_0_1px_0_0_var(--color-accent)]", mark === "after" && "shadow-[inset_0_-1px_0_0_var(--color-accent)]")}
      onClick={onSelect} onDoubleClick={onAdd}
      onDragOver={(e) => {
        if (sectionOver(e)) { e.preventDefault(); e.stopPropagation(); e.dataTransfer.dropEffect = e.altKey ? "copy" : "move"; setMark(half(e)); return; }
        if (!takes(e)) return; e.preventDefault(); e.stopPropagation(); if (i.dropTo !== null) setOver(true);
      }}
      onDragLeave={() => { setOver(false); setMark(null); }}
      onDrop={(e) => {
        if (sectionOver(e)) {
          e.preventDefault(); e.stopPropagation(); setMark(null);
          const from = e.dataTransfer.getData(DRAG.section);
          // Option (Alt) copies, onto itself too (a copy right after it); a plain drag moves.
          if (from && (e.altKey || `sec:${from}` !== i.key)) i.reorder!(from, half(e) === "after", e.altKey);
          return;
        }
        if (!takes(e)) return;
        e.preventDefault(); e.stopPropagation(); setOver(false);
        onDropFiles!(Array.from(e.dataTransfer.files), e.dataTransfer.getData(DRAG.blob) || null);
      }}
      onPointerEnter={() => { if (i.hash) browse.prepareOut(i.hash); }}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); onMenu(e.clientX, e.clientY); }}
      onDragStart={(e) => {
        if (i.reorder) { e.dataTransfer.effectAllowed = "copyMove"; e.dataTransfer.setData(DRAG.section, i.key.slice(4)); e.dataTransfer.setData("text/plain", i.title); return; }
        if (!i.type || !i.data) return;
        e.dataTransfer.effectAllowed = "copy";
        e.dataTransfer.setData(i.type, i.data);
        e.dataTransfer.setData("text/plain", i.title);
        const out = i.hash ? browse.out(i.hash) : null;
        if (out) e.dataTransfer.setData("DownloadURL", out); // Chrome and Edge: drop on the desktop saves the file
        if (i.type === DRAG.blob) fileDrag.blob = i.data; // the timeline draws its clip-length ghost (C3)
      }}
      onDragEnd={() => { fileDrag.blob = null; }}>
      {i.toggle && (
        <button aria-label={`${i.open ? "Collapse" : "Expand"} ${i.title}`} tabIndex={-1}
          onClick={(e) => { e.stopPropagation(); i.toggle!(); }} onDoubleClick={(e) => e.stopPropagation()}
          className={cx("size-4 flex-none border-0 p-0 bg-transparent grid place-items-center", selected ? "text-white" : "text-text2")}>{chevron(!!i.open)}</button>
      )}
      {i.shown && (
        <span className="flex-none flex" onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
          <Checkbox aria-label={`Show ${i.title}`} isSelected={i.shown.on} onChange={i.shown.set} />
        </span>
      )}
      {i.icon === "person"
        ? <span className="size-ctl-xs flex-none rounded-full grid place-items-center text-micro font-medium text-ink" style={{ background: i.color }}>{(i.initial?.[0] ?? "?").toUpperCase()}</span>
        : i.icon ? glyph(i.icon, selected ? "var(--color-white)" : i.color ?? "var(--color-accent)") : null}
      <span className="flex-1 min-w-0 flex flex-col gap-px">
        <span className={cx("text-sm break-words", !selected && i.dim && "text-text2", i.toggle && !i.indent && !i.icon && "font-medium")}>
          {playing && <span className="sr-only">Playing: </span>}{nameBreaks(i.title)}
        </span>
        {i.sub && <span className={cx("text-xs break-words", selected ? "text-white/85" : "text-text3")}>{i.sub}</span>}
      </span>
      {playing && <Icon name="bars" />}
      {i.plugin && <CollectionDots p={i.plugin} />}
      {i.preset && <PresetDots colors={i.preset.colors} />}
      {i.count && <span className={cx("text-xs", selected ? "text-white/85" : "text-text3")}>{i.count}</span>}
      {i.tag && <span className={cx("text-micro font-medium px-[5px] py-px rounded-1", selected ? "text-white shadow-[inset_0_0_0_1px_rgba(255,255,255,0.6)]" : "text-text2 shadow-[inset_0_0_0_1px_var(--color-ctl)]")}>{i.tag}</span>}
      {i.len && <span className={cx("text-xs tabular-nums", selected ? "text-white/85" : "text-text3")}>{i.len}</span>}
    </div>
  );
}

/** A row a click or the preview bar can play: audio, not a plug-in or a preset. */
const previewable = (i: Item) => !!i.type && !!i.data && i.type !== DRAG.plugin && i.type !== DRAG.preset;

/** A row's own entries; none means the section's menu stands in. Right-click selects the row without previewing it. */
function rowEntries(app: ReturnType<typeof useApp>, i: Item, add: (i: Item) => void): MenuEntry[] {
  const { browse, canEdit } = app;
  const items: MenuEntry[] = [];
  if (i.toggle) items.push({ id: "b-toggle", label: i.open ? "Collapse" : "Expand", run: i.toggle });
  if (i.type && i.data) {
    if (previewable(i)) items.push({ id: "b-preview", label: browse.preview.key === i.key ? "Stop Preview" : "Preview", run: () => browse.play(i.key, i.type!, i.data!, i.title) });
    // A plug-in or preset goes into the selected track's chain, not at the playhead.
    const chain = i.type === DRAG.plugin || i.type === DRAG.preset;
    items.push({ id: "b-add", label: chain ? "Add to Selected Track" : "Add to Selected Track at Playhead", disabled: !canEdit(), run: () => add(i) });
  }
  if (i.selectClips) items.push({ id: "b-clips", label: "Select Its Clips", run: i.selectClips });
  if (i.hash) items.push("-", { id: "b-save", label: "Save to Computer…", run: () => browse.save(i.hash!) });
  if (i.plugin) items.push("-", ...collectionEntries(i.plugin, app.toast));
  if (i.preset) items.push("-", ...presetEntries(i.preset));
  if (i.menu) items.push("-", ...i.menu);
  return items[0] === "-" ? items.slice(1) : items;
}

function PreviewBar({ current }: { current: Item | null }) {
  const { browse, act } = useApp();
  const p = browse.preview;
  const [, tick] = useState(0);
  useEffect(() => {
    if (!p.key) return;
    let raf = requestAnimationFrame(function f() { tick((n) => n + 1); raf = requestAnimationFrame(f); });
    return () => cancelAnimationFrame(raf);
  }, [p.key]);
  const on = browse.previewOn();
  const target = current && previewable(current) ? current : null;
  const playing = !!p.key;
  return (
    <div className="h-11 flex-none flex items-center gap-2 px-2.5 bg-panel border-t border-line"
      onContextMenu={(e) => {
        e.preventDefault(); e.stopPropagation();
        act.openMenu(e.clientX, e.clientY, [
          playing ? { id: "b-stop", label: "Stop Preview", run: () => browse.preview.stop() }
            : { id: "b-play", label: "Play Preview", disabled: !target, run: () => { if (target) browse.play(target.key, target.type!, target.data!, target.title); } },
          "-",
          { id: "b-preview-on", label: "Preview on Click", checked: on, run: () => browse.setPreviewOn(!on) },
        ]);
      }}>
      <button aria-label="Preview on click" aria-pressed={on} onClick={() => browse.setPreviewOn(!on)}
        data-info={on ? "Preview on click is on" : "Preview on click is off"}
        className={cx("size-ctl flex-none border-0 rounded-2 grid place-items-center", on ? "bg-accent/15 text-accent" : "bg-transparent text-text2 hover:bg-white/6")}>
        <Icon name="headphones" />
      </button>
      <button aria-label={playing ? "Stop preview" : "Play preview"} disabled={!playing && !target}
        onClick={() => { if (playing) browse.preview.stop(); else if (target) browse.play(target.key, target.type!, target.data!, target.title); }}
        className="size-ctl flex-none border-0 rounded-2 bg-seg text-text grid place-items-center disabled:opacity-40">
        {playing
          ? <Icon name="stopSm" />
          : <Icon name="playSm" />}
      </button>
      <div className="flex-1 min-w-0 flex flex-col gap-1">
        <span className="text-xs whitespace-nowrap overflow-hidden text-ellipsis">
          {playing ? p.title : target?.title ?? (on ? "Click a file to hear it" : "Preview is off")}
          {playing && p.onBeat && <span className="text-text3"> · on the beat</span>}
        </span>
        <div className="h-[3px] rounded-1 bg-seg overflow-hidden" aria-hidden="true">
          <div className="h-full bg-text" style={{ width: `${p.progress() * 100}%` }} />
        </div>
      </div>
    </div>
  );
}

// ---------- Projects (Leo 2026-10-27: open another project from here) ----------
// There is no projects page any more (Leo 2026-10-27): this section is where
// projects are made, renamed, trashed, restored and left.

type ProjectRow = { id: string; name: string; editedAt: number; trashedAt: number | null; owner: string; role: string };
type ProjectLists = { mine: ProjectRow[]; shared: ProjectRow[]; trash: ProjectRow[] };

/** The lists with the moves to and from Trash that wait for the network. */
function withWaiting(l: ProjectLists | null): ProjectLists | null {
  if (!l) return l;
  const moves = new Map<string, boolean>();
  for (const i of waiting("trash")) moves.set(i.path.split("/").pop()!, (i.body as { trashed: boolean }).trashed);
  if (!moves.size) return l;
  const all = [...l.mine, ...l.trash];
  const inTrash = (p: ProjectRow) => moves.get(p.id) ?? l.trash.includes(p);
  return {
    mine: all.filter((p) => !inTrash(p)).map((p) => (moves.has(p.id) ? { ...p, trashedAt: null } : p)),
    shared: l.shared,
    trash: all.filter(inTrash).map((p) => (moves.has(p.id) && !l.trash.includes(p) ? { ...p, trashedAt: Date.now() } : p)),
  };
}

/** " · in “labit demo score (X square)”" when a project's folder isn't named as the project (Leo 2026-11-28: ten rows all "labit demo score"). */
const inFolder = (p: { id: string; name: string }) => {
  const f = localProjects().find((x) => x.id === p.id)?.folder;
  return f && f !== p.name ? ` · in “${f}”` : "";
};

/** Songs made on this computer that aren't on the server yet (../../localProjects.ts), as rows of My Projects or Trash. */
// An alternative (../alternatives.ts) shows under its Main, not as a project of its own; in Trash as "Main › Alternative".
const localRows = (mine: ProjectRow[], trashed = false): ProjectRow[] => localProjects()
  .filter((p) => !mine.some((m) => m.id === p.id) && !!p.trashed === trashed && (trashed || !p.altOf))
  .map((p) => ({ id: p.id, name: p.altOf ? `${mainName(p.altOf)} › ${p.name}` : p.name, editedAt: p.at, trashedAt: p.trashed ?? null, owner: "", role: "owner" }));

/** `picked`: the projects Cmd or Shift-clicked in the list, for Move to Trash on several. */
function useProjects(current: string, openHere: (id: string) => void, picked: string[]) {
  const { act, copy, canEdit, toast, projectId } = useApp();
  // The last list in this tab shows at once, then the fresh one replaces it.
  const [cached] = useState(() => kept<ProjectLists & { allowed: boolean }>(PROJECTS_KEY));
  const [raw, setList] = useState<ProjectLists | null>(cached);
  const list = raw;
  // A move to or from Trash that waits for the network shows at once (../../outbox.ts).
  useSignal(outboxChanged);
  useEffect(() => onOutboxSent((i) => { if (i.kind === "trash") void load(); }), []);
  const [pins, setPins] = useState<string[]>(localPins);
  useEffect(() => { void accountPins().then((p) => { if (p) { setPins(p); savePins(p); } }); }, []);
  const pin = (id: string, on: boolean) => { const next = on ? [id, ...pins.filter((x) => x !== id)] : pins.filter((x) => x !== id); setPins(next); savePins(next); };
  const [message, setMessage] = useState("Loading…");
  // Albums (Leo 2026-11-08, album reviews): the person's own groups of projects, in order.
  const [albums, setAlbums] = useState<AlbumRow[]>([]);
  const [sheetId, setSheetId] = useState<string | null>(null);
  const [inviteId, setInviteId] = useState<string | null>(null);
  // Waitlist (services/api/src/waitlist.rs): who may make projects.
  const [allowed, setAllowed] = useState(cached?.allowed ?? true);
  const load = async () => {
    try {
      const get = async (f: string) => (await api(`/v1/projects?filter=${f}`, { schema: projectsReply })).projects;
      const [mine, shared, trash, me, al] = await Promise.all([get("mine"), get("shared"), get("trash"), api("/v1/me", { schema: meReply }),
        api("/v1/albums", { schema: albumsReply }).then((r) => r.albums, () => null)]);
      if (al) setAlbums(al);
      setList({ mine, shared, trash });
      setAllowed(me.allowed);
      keep(PROJECTS_KEY, { mine, shared, trash, allowed: me.allowed });
      setMessage(me.allowed ? "No other projects yet." : "You're on the waitlist, so you can't make projects yet. Projects shared with you show here.");
    } catch (e) {
      // Not signed in: in the Togeda window the songs on this computer still show (no account needed until Share).
      if (e instanceof ApiError && e.status === 401) { setList(inApp ? { mine: [], shared: [], trash: [] } : null); keep(PROJECTS_KEY, null); }
      // Offline with nothing kept: songs made on this computer still show.
      else setList((l) => l ?? { mine: [], shared: [], trash: [] });
      setMessage(e instanceof ApiError && e.status === 401 ? (inApp ? "Projects shared with you show here once you sign in (Share signs you in)." : "Sign in to see your projects.") : "Couldn't load your projects.");
    }
  };
  useEffect(() => {
    void load();
    // A rename in the toolbar: the list must not keep the old name until a reload (Mac test 2026-10-28).
    const again = () => void load();
    window.addEventListener("togeda:projects", again);
    return () => window.removeEventListener("togeda:projects", again);
  }, []);
  // In this page, with the panel staying as it is (main.tsx switchProject).
  const open = (id: string, tab = false) => { if (tab) window.open(projectUrl(id), "_blank"); else openHere(id); };
  const run = (what: () => Promise<unknown>) => async () => {
    try { await what(); } catch (e) { setMessage(`That did not work: ${String(e)}`); }
    await load();
  };
  const patch = (id: string, body: Record<string, unknown>) => api(`/v1/projects/${id}`, { method: "PATCH", body });
  // Move to Trash and Restore work with no network too (../../outbox.ts, plan item 11 pick 2): the list moves the song at once.
  // A project only on this computer moves in this computer's list (../../localProjects.ts).
  const moveOne = async (p: ProjectRow, on: boolean) => {
    if (isLocalProject(p.id)) trashLocalProject(p.id, on);
    else await sendOrKeep({ kind: "trash", method: "PATCH", path: `/v1/projects/${p.id}`, body: { trashed: on }, what: on ? `Move “${p.name}” to Trash` : `Restore “${p.name}”` });
  };
  const trash = (p: ProjectRow, on: boolean) => run(() => moveOne(p, on));
  /** Yours, online or only here: shared ones are left instead. */
  const canTrash = (p: ProjectRow) => p.role === "owner" || isLocalProject(p.id);
  /** Move to Trash for one or several (Leo 2026-11-30): the open one too, then the newest other project opens. */
  const trashMany = (ids: string[]) => run(async () => {
    const l = withWaiting(raw);
    const mine = l ? mineHere(l.mine) : localRows([]), shared = l?.shared ?? [];
    const rows = [...mine, ...shared].filter((p) => ids.includes(p.id) && canTrash(p));
    if (!rows.length) return;
    for (const p of rows) await moveOne(p, true);
    toast(rows.length === 1 ? `Moved “${rows[0].name}” to Trash.` : `Moved ${rows.length} projects to Trash.`);
    if (!rows.some((p) => p.id === current)) return;
    // Your own newest first, else one shared with you, else a new one.
    const next = byEdit(mine.filter((p) => !ids.includes(p.id)))[0] ?? byEdit(shared)[0];
    if (next) act.replaceProject(next.id); else await create();
  });
  /** Delete Immediately and Empty Trash: asked once, can't be undone. */
  const deleteNow = (rows: ProjectRow[]) => run(async () => {
    if (!rows.length) return;
    const ok = await askConfirm({
      title: rows.length === 1 ? `Delete “${rows[0].name}” now?` : `Delete ${rows.length} projects now?`,
      message: "You can't undo this. A project only on this computer keeps its folder in Music › Togeda.", ok: "Delete", danger: true });
    if (!ok) return;
    for (const p of rows) {
      if (isLocalProject(p.id)) { if (localProjects().find((x) => x.id === p.id)?.altOf) await forgetSongFolder(p.id); deleteLocalProject(p.id); }
      else await api(`/v1/projects/${p.id}`, { method: "PATCH", body: { deleted: true } });
    }
  });
  const rename = (p: ProjectRow) => run(async () => {
    const name = (await askText({ title: "Rename Project", label: "Project name", value: p.name, ok: "Rename" }))?.trim();
    if (!name || name === p.name) return;
    if (isLocalProject(p.id)) renameLocalProject(p.id, name); // goes up with this name
    else await patch(p.id, { name });
    if (p.id === current) window.dispatchEvent(new Event("togeda:renamed")); // the toolbar, the folder and the plug-in host take the new name (main.tsx), no reload
  });
  const leave = (p: ProjectRow) => run(async () => {
    if (!(await askConfirm({ title: `Leave “${p.name}”?`, message: "You lose access until someone shares it again.", ok: "Leave", danger: true }))) return;
    const me = await api("/v1/me", { schema: meReply });
    await api(`/v1/projects/${p.id}/members/${me.id}`, { method: "DELETE", project: p.id });
  });
  // Lock to This Mac (cloud upload pick 8): a project only here never goes online.
  const lock = (p: ProjectRow, on: boolean) => run(async () => {
    const ok = await askConfirm(on
      ? { title: `Lock “${p.name}” to This Mac?`, message: "Togeda won't put it online or upload any of its audio until you unlock it. Send for Review still sends only the mix. Locking doesn't stop copies of its files made in Finder.", ok: "Lock" }
      : { title: `Unlock “${p.name}”?`, message: "Share can put it online again.", ok: "Unlock" });
    if (ok) await lockProject(p.id, on);
  });
  const manage = (p: ProjectRow): MenuEntry[] => [
    pins.includes(p.id) ? { id: "b-unpin-project", label: "Unpin", run: () => pin(p.id, false) } : { id: "b-pin-project", label: "Pin to Top", run: () => pin(p.id, true) },
    ...(p.id === current ? [{ id: "b-project-settings", label: "Project Settings…", run: () => act.projectSettings(true) }] : []),
    // The Togeda window: the song's folder in ~/Music/Togeda (../songFolder.ts).
    ...(p.id === current && songFolderShown(p.id) ? [{ id: "b-show-in-finder", label: "Show in Finder", run: () => showSongInFinder(p.id) }] : []),
    // Copy Link for Agent (Leo 2026-11-28): any project; an agent on this computer finds its folder by it.
    { id: "b-copy-agent-link", label: "Copy Link for Agent", run: () => void navigator.clipboard?.writeText(agentLinkText(p.id, p.name, songFolderShown(p.id) || (inApp && isLocalProject(p.id)))).then(() => toast("Copied the link for agents."), () => {}) },
    ...(p.role === "owner" || p.role === "editor" ? [{ id: "b-rename-project", label: "Rename Project…", run: () => void rename(p)() }] : []),
    ...(inApp && isLocalProject(p.id) ? [isLocked(p.id)
      ? { id: "b-unlock-project", label: "Unlock…", run: () => void lock(p, false)() }
      : { id: "b-lock-project", label: "Lock to This Mac…", run: () => void lock(p, true)() }] : []),
    // Several projects on this computer picked: one project with alternatives (rec 5).
    ...(picked.length > 1 && picked.includes(p.id) && picked.every((id) => isLocalProject(id) && !localProjects().find((x) => x.id === id)?.altOf)
      ? [{ id: "b-combine-projects", label: `Combine ${picked.length} into One Project…`, run: () => void combine(picked)() }] : []),
    "-",
    ...(canTrash(p)
      // Several picked (Cmd or Shift-click): all of them.
      ? [picked.length > 1 && picked.includes(p.id)
        ? { id: "b-trash-project", label: `Move ${picked.length} Projects to Trash`, keys: keyLabel("Delete"), danger: true, run: () => void trashMany(picked)() }
        : { id: "b-trash-project", label: "Move to Trash", keys: keyLabel("Delete"), danger: true, run: () => void trashMany([p.id])() }]
      : [{ id: "b-leave-project", label: "Leave Project", danger: true, run: () => void leave(p)() }]),
  ];
  /** The album's songs with one moved by `by` places. */
  const moved = (ids: string[], i: number, by: number) => { const out = ids.filter((_, j) => j !== i); out.splice(i + by, 0, ids[i]); return out; };
  // A song that stays on this computer goes on an album as a review-only song (cloud upload pick 2): only its mixes go up.
  const onServer = async (songs: string[]) => { for (const id of songs) if (isLocalProject(id)) await reviewOnly(id); };
  const albumPatch = async (a: AlbumRow, body: { name?: string; songs?: string[] }) => {
    if (body.songs) await onServer(body.songs);
    return api(`/v1/albums/${a.id}`, { method: "PATCH", body });
  };
  const toAlbum = (p: ProjectRow): MenuEntry[] => albums.filter((a) => !a.songs.some((s) => s.id === p.id))
    .map((a) => ({ id: `b-album-add-${a.id}`, label: `Add to ${a.name}`, run: () => void run(() => albumPatch(a, { songs: [...a.songs.map((s) => s.id), p.id] }))() }));
  const row = (p: ProjectRow, shared: boolean): Item => p.id === current
    ? { key: `p:${p.id}`, title: p.name, sub: `${isLocked(p.id) ? "Open now · Locked to this Mac" : "Open now"}${inFolder(p)}`, dim: true, pick: canTrash(p) ? p.id : undefined, menu: [...toAlbum(p), ...(toAlbum(p).length ? ["-" as const] : []), ...manage(p)] }
    : {
      key: `p:${p.id}`, title: p.name, sub: `${isLocalProject(p.id) ? (isLocked(p.id) ? "Locked to this Mac" : "Only on this computer") : `Edited ${ago(p.editedAt)}${shared ? ` · ${p.owner}` : ""}`}${inFolder(p)}`, go: () => open(p.id), pick: canTrash(p) ? p.id : undefined,
      // No new tab in the Mac app's window: it has none.
      menu: [{ id: "b-open", label: "Open", run: () => open(p.id) }, ...(inApp ? [] : [{ id: "b-open-tab", label: "Open in New Tab", run: () => open(p.id, true) }]),
        // Tracks from it into the song open here (../trackCopy.ts).
        ...(canEdit() ? [{ id: "b-import-tracks", label: "Import Tracks…", keys: keyLabel(IMPORT_TRACKS), run: () => copy.importFrom(p.id, p.name) }] : []),
        ...(toAlbum(p).length ? ["-" as const, ...toAlbum(p)] : []), "-", ...manage(p)],
    };
  const trashed = (p: ProjectRow): Item => ({
    key: `t:${p.id}`, title: p.name, sub: `Trashed ${ago(p.trashedAt ?? 0)}, kept for 30 days`, dim: true,
    menu: [{ id: "b-restore-project", label: "Restore", run: () => void trash(p, false)() },
      { id: "b-delete-project", label: "Delete Immediately…", danger: true, run: () => void deleteNow([p])() }],
  });
  /** My projects as the list shows them: the ones only on this computer too, so pinning one doesn't make it vanish. */
  const mineHere = (mine: ProjectRow[]) => [...localRows(mine), ...mine];
  const byEdit = (rows: ProjectRow[]) => [...rows].sort((a, b) => b.editedAt - a.editedAt);
  const group = (name: string, rows: ProjectRow[], make: (p: ProjectRow) => Item | Item[]): Item[] =>
    rows.length ? [{ key: `g:${name}`, group: name, title: "", count: String(rows.length) }, ...rows.flatMap(make)] : [];
  /** A project with its alternatives folded under it (Leo 2026-11-30, rec 1): its arrow shows them, closed to start. */
  const family = (p: ProjectRow, shared: boolean, isOpen: (k: string, byDefault?: boolean) => boolean, toggle: (k: string) => void): Item[] => {
    const alts = isLocalProject(p.id) ? alternativesOf(p.id) : [];
    if (!alts.length) return [row(p, shared)];
    const k = `fam:${p.id}`, o = isOpen(k, alts.some((a) => a.id === current));
    return [
      { ...row(p, shared), open: o, toggle: () => toggle(k), count: String(alts.length + 1) },
      ...(o ? alts.map((a): Item => {
        const r = row({ id: a.id, name: a.name, editedAt: a.at, trashedAt: null, owner: "", role: "owner" }, false);
        return { ...r, indent: true, sub: a.id === current ? "Alternative · Open now" : "Alternative" };
      }) : []),
    ];
  };
  /**
   * Combine into One Project… (rec 5): projects picked in the list become alternatives of one of them, each with its
   * history, comments and audio; the app moves their folders into the Main's and the old folders go to the Trash.
   */
  const combine = (ids: string[]) => run(async () => {
    const rows = localProjects().filter((p) => ids.includes(p.id) && !p.altOf && !p.trashed && !p.online);
    if (rows.length < 2) { toast("Pick two or more projects on this computer to combine."); return; }
    const fam = lookAlikes(rows)[0];
    const main = fam && fam.others.length + 1 === rows.length ? fam.main : [...rows].sort((a, b) => a.at - b.at)[0];
    const a = await askForm({
      title: "Combine into One Project",
      message: "The others become alternatives of the Main, with their history, comments and audio. Their old folders go to the Trash.",
      choice: { label: "Main", options: rows.map((r) => ({ id: r.id, label: r.name })), value: main.id },
      fields: rows.map((r) => ({ id: r.id, label: `${r.name} as an alternative`, value: suffixName(r.name, main.name, fam?.family ?? "") || r.name })),
      ok: "Combine",
    });
    if (!a?.choice) return;
    const into = a.choice, others = rows.filter((r) => r.id !== into);
    // The window writes the open project's folder: the Main opens first, so none of them is being written.
    if (others.some((r) => r.id === projectId())) {
      open(into);
      for (let i = 0; i < 150 && others.some((r) => r.id === projectId()); i++) await new Promise((r) => setTimeout(r, 100));
      if (others.some((r) => r.id === projectId())) { toast("Open another project first, then combine."); return; }
    }
    const b = songFolderBridge();
    let done = 0;
    const failed: string[] = [];
    for (const r of others) {
      const name = freeAltName(into, (a.fields[r.id] ?? "").trim() || r.name);
      try {
        if (b) await b.songFold(r.id, into, name);
        // Its own alternatives go along: now the Main's.
        for (const x of alternativesOf(r.id)) setLocalProject(x.id, { altOf: into });
        setLocalProject(r.id, { altOf: into, name });
        done++;
      } catch (e) { failed.push(`${r.name}: ${e instanceof Error ? e.message : String(e)}`); }
    }
    window.dispatchEvent(new Event("togeda:projects"));
    toast(`${done === 1 ? "1 project is" : `${done} projects are`} now alternatives of “${rows.find((r) => r.id === into)?.name}”.`
      + (failed.length ? ` Couldn't combine ${failed.join("; ")}.` : ""));
  });
  const newAlbum = async () => {
    const name = (await askText({ title: "New Album", label: "Album name", value: "", ok: "Create" }))?.trim();
    if (!name) return;
    // The project open here goes in first: an album is usually started from one of its songs.
    const songs = current ? [current] : [];
    await run(async () => { await onServer(songs); return api("/v1/albums", { method: "POST", body: { name, songs }, schema: albumCreatedReply }); })();
  };
  // An album: a folder of its songs in order; its menu sends it for review.
  const albumItems = (isOpen: (k: string) => boolean, toggle: (k: string) => void): Item[] => [
    { key: "g:Albums", group: "Albums", title: "", count: albums.length ? String(albums.length) : "" },
    ...albums.flatMap((a): Item[] => {
      const k = `al:${a.id}`, o = isOpen(k);
      const ids = a.songs.map((s) => s.id);
      return [
        { key: k, title: a.name, sub: `${a.songs.length} project${a.songs.length === 1 ? "" : "s"}`, icon: "album", color: "var(--color-accent)", open: o, toggle: () => toggle(k),
          menu: [
            { id: "b-album-send", label: "Send Album for Review…", run: () => setSheetId(a.id) },
            // A5 (Leo 2026-11-09): one invite to every project on the album.
            { id: "b-album-invite", label: "Invite People…", disabled: !a.songs.length, run: () => setInviteId(a.id) },
            ...(ids.includes(current) ? [] : [{ id: "b-album-add-here", label: "Add This Project", run: () => void run(() => albumPatch(a, { songs: [...ids, current] }))() }]),
            "-",
            { id: "b-album-rename", label: "Rename Album…", run: () => void run(async () => {
              const name = (await askText({ title: "Rename Album", label: "Album name", value: a.name, ok: "Rename" }))?.trim();
              if (name && name !== a.name) await albumPatch(a, { name });
            })() },
            { id: "b-album-delete", label: "Delete Album…", danger: true, run: () => void run(async () => {
              if (await askConfirm({ title: `Delete “${a.name}”?`, message: "The projects stay as they are. Links sent for this album stop working.", ok: "Delete", danger: true })) {
                await api(`/v1/albums/${a.id}`, { method: "DELETE" });
              }
            })() },
          ] },
        ...(o ? a.songs.map((s, i): Item => ({
          key: `als:${a.id}:${s.id}`, title: `${i + 1}. ${s.name}`, indent: true, dim: s.id === current, go: s.id === current ? undefined : () => open(s.id),
          menu: [
            ...(s.id === current ? [] : [{ id: "b-album-open", label: "Open", run: () => open(s.id) }]),
            { id: "b-album-up", label: "Move Up", disabled: i === 0, run: () => void run(() => albumPatch(a, { songs: moved(ids, i, -1) }))() },
            { id: "b-album-down", label: "Move Down", disabled: i === ids.length - 1, run: () => void run(() => albumPatch(a, { songs: moved(ids, i, 1) }))() },
            { id: "b-album-remove", label: "Remove from Album", run: () => void run(() => albumPatch(a, { songs: ids.filter((x) => x !== s.id) }))() },
          ],
        })) : []),
      ];
    }),
    // Always there, so albums can be found: the song open here goes in first.
    { key: "al:new", title: "New Album…", dim: true, go: () => void newAlbum() },
  ];
  return {
    load,
    message,
    sheet: albums.find((a) => a.id === sheetId) ?? null,
    closeSheet: () => setSheetId(null),
    albums,
    openAlbum: (id: string) => setSheetId(id),
    inviting: albums.find((a) => a.id === inviteId) ?? null,
    closeInvite: () => setInviteId(null),
    newAlbum,
    count: list ? list.mine.length + list.shared.length : 0,
    allowed,
    /** Trash opens and closes like a folder, closed to start (Leo 2026-10-28). */
    trashMany: (ids: string[]) => void trashMany(ids)(),
    items: (trashOpen: boolean, toggleTrash: () => void, isOpen: (k: string, byDefault?: boolean) => boolean, toggle: (k: string) => void): Item[] => { const list = withWaiting(raw); if (!list) return [];
      const bin = [...localRows(list.mine, true), ...list.trash].sort((a, b) => (b.trashedAt ?? 0) - (a.trashedAt ?? 0));
      return [
      ...albumItems(isOpen, toggle),
      // Pinned on top, in the order they were pinned (newest first); they leave the groups below.
      ...group("Pinned", pins.flatMap((id) => [...mineHere(list.mine), ...list.shared].filter((p) => p.id === id)), (p) => family(p, list.shared.includes(p), isOpen, toggle)),
      ...group("My Projects", byEdit(mineHere(list.mine).filter((p) => !pins.includes(p.id))), (p) => family(p, false, isOpen, toggle)),
      ...group("Shared with Me", byEdit(list.shared.filter((p) => !pins.includes(p.id))), (p) => row(p, true)),
      ...(bin.length ? [
        { key: "pt:trash", title: "Trash", icon: "folder" as const, color: "var(--color-text3)", count: String(bin.length), open: trashOpen, toggle: toggleTrash,
          menu: [{ id: "b-empty-trash", label: "Empty Trash…", danger: true, run: () => void deleteNow(bin)() }] },
        ...(trashOpen ? bin.map((p) => ({ ...trashed(p), indent: true })) : []),
        // In sight under what's in Trash, as New Album… is under the albums (Leo 2026-11-30, "also add empty trash").
        ...(trashOpen ? [{ key: "pt:empty", title: "Empty Trash…", indent: true, dim: true, go: () => void deleteNow(bin)() }] : []),
      ] : []),
    ]; },
    create,
    async signOut() { keep(PROJECTS_KEY, null); keep(KEEP_KEY, null); await signOut(); location.assign(homeUrl()); },
  };
  async function create() {
    // Numbered, so new projects can be told apart in the list (I6).
    const names = new Set(list ? list.mine.map((p) => p.name) : []);
    let name = "Untitled project";
    for (let n = 2; names.has(name); n++) name = `Untitled project ${n}`;
    // The Togeda window: every new song starts on this computer and goes online only when shared (../../localProjects.ts).
    if (inApp) { open(addLocalProject(name).id); return; }
    try { open((await api("/v1/projects", { method: "POST", body: { name }, schema: createdReply })).id); }
    catch (e) {
      setMessage(e instanceof ApiError && e.message === "waitlist"
        ? "You're on the waitlist, so you can't make projects yet. Projects shared with you show here."
        : "Couldn't make a project. Check your connection and try again.");
    }
  }
}

// ---------- Places ----------

function PlacesUnsupported() {
  return (
    <div className="flex flex-col gap-2 px-2 py-2 text-sm">
      <p className="m-0 text-xs leading-[1.4] text-text3">
        This browser can’t open folders on your computer. {PLUGINS_HERE ? <>Connect {BRIDGE} and add folders there, or use Chrome or Edge.</> : "Use Chrome or Edge, or the Togeda app."} You can still drag files from Finder or Explorer onto a track or this panel.
      </p>
      <BridgeStatus stacked />
    </div>
  );
}

/** Pinned folders and what is open in them: this browser's own (File
 *  System Access), or else the ones picked in Togeda Bridge. */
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
      if (e === "locked") { out.push({ key: `${key}/~locked`, title: "Click to allow access", sub: "The browser asks again after a restart", indent: true, click: () => void reopen(key),
        menu: [{ id: "b-allow", label: "Allow Access", run: () => void reopen(key) }] }); return; }
      for (const x of e ?? []) {
        const k = `${key}/${x.name}`;
        if (x.dir) {
          const o = isOpen(k, false);
          out.push({ key: k, title: x.name, icon: "folder", color: "var(--color-accent)", indent: depth > 0, open: o,
            toggle: () => { toggle(k); if (!o && !entries.has(k)) void openDir(k, x.dir!, false); } });
          if (o) walk(k, entries.get(k), depth + 1);
        } else if (x.file) {
          placeFiles.set(k, x.file);
          out.push({ key: k, title: x.name.replace(/\.[^.]+$/, ""), sub: x.name.split(".").pop()?.toUpperCase(), icon: "wave", color: "var(--color-text3)",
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
    hint: own || viaBridge ? `${own ? "Folders on this computer" : `Folders you added in ${BRIDGE}`}. Only you see them. Files you drag into the project are uploaded and shared with everyone in it.` : "",
    message: (own || viaBridge) && !list.length ? "Pin a folder of samples or stems to drag from it." : "",
    /** Asks for a folder, pins it and opens it (`expand` marks its row open). */
    async add(expand: (key: string) => void) {
      if (own) {
        const p = await addPlace();
        if (p) { setMine((l) => [...l, p].sort((a, b) => a.name.localeCompare(b.name))); expand(`pl:${p.id}`); void openDir(`pl:${p.id}`, p.folder, true); }
        return;
      }
      const id = await bridge.addPlace();
      if (id) { expand(`pl:${id}`); void openDir(`pl:${id}`, bridgeFolder(bridge, id), false); }
    },
  };
}

// ---------- Presets ----------

const presetBit = (e: PresetEntry, i: number) => !!(e.colors & (1 << i));
const recolor = (e: PresetEntry, colors: number) => void setPresetColors(e, colors).catch(() => undefined);

/** A preset's collection dots, as a plug-in's. */
function PresetDots({ colors }: { colors: number }) {
  const on = COLLECTIONS.map((_, i) => i).filter((i) => colors & (1 << i));
  if (!on.length) return null;
  return (
    <span className="flex-none flex items-center gap-1">
      <span className="sr-only">In {on.map(collectionName).join(", ")}</span>
      {on.map((i) => <span key={i} aria-hidden className="size-2 rounded-1" style={{ background: COLLECTIONS[i].color }} />)}
    </span>
  );
}

/** A preset's right-click entries: collections (as a plug-in's), Rename and Delete. */
function presetEntries(e: PresetEntry): MenuEntry[] {
  return [
    ...COLLECTIONS.map((c, i): MenuEntry => ({
      id: `pcoll-${i}`, label: collectionName(i), swatch: c.color, checked: presetBit(e, i), keys: String(i + 1),
      run: () => recolor(e, e.colors ^ (1 << i)),
    })),
    ...(e.colors ? [{ id: "pcoll-none", label: "Remove from Collections", keys: "0", run: () => recolor(e, 0) } as MenuEntry] : []),
    "-",
    { id: "p-rename", label: "Rename Preset…", run: () => void (async () => {
      const name = await askText({ title: "Rename Preset", label: "Name", value: e.name, ok: "Rename" });
      if (name?.trim()) await renamePreset(e, name);
    })() },
    { id: "p-delete", label: "Delete Preset…", run: () => void (async () => {
      if (await askConfirm({ title: `Delete "${e.name}"?`, message: "It goes from your presets. Racks and plug-ins already loaded with it keep their settings.", ok: "Delete", danger: true })) await deletePreset(e);
    })() },
  ];
}

/** Keys 1-5 and 0 on a preset row, as on a plug-in's. */
function presetKey(k: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean }, e: PresetEntry): boolean {
  if (k.metaKey || k.ctrlKey || k.altKey || !/^[0-5]$/.test(k.key)) return false;
  const n = Number(k.key);
  recolor(e, n ? e.colors ^ (1 << (n - 1)) : 0);
  return true;
}
