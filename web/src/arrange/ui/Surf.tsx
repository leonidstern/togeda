// A plug-in card's sound line (Leo 2026-11-30, preset surfing; ../surf.ts): ‹ name ▾ › under the card's title.
// ‹ and › play the previous and next sound, the name opens the list (Library, Its Presets, Mine, and Before
// surfing on top) with a search field. Every step plays only for you; Keep puts the sound in the project and
// Back plays what was there. Sounds an agent offered (`togeda offer`, ../offers.ts) are the first source, Claude, with
// a few words on each. In the list ↑ ↓ play the next sound, Return keeps it, Esc goes back, and a click
// outside keeps it.

import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Button, Dialog, Popover } from "react-aria-components";
import { cx, fieldClass, popPanel } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { useSignal } from "../../ui/store";
import { usePresets } from "../presets";
import {
  back, isPlaying, keep, listOf, play, shownName, sourcesOf, stepFrom, surfChanged, surfOf, wasItem,
  type SurfHost, type SurfItem, type SurfSource,
} from "../surf";
import type { FxSlot, Track } from "../model";
import { useApp } from "./ctx";

const arrow = "h-5 w-5 grid place-items-center flex-none text-text2 hover:bg-white/6 data-disabled:opacity-40";
const tiny = "h-ctl-xs px-1.5 text-xs leading-none whitespace-nowrap flex-none border-0 rounded-1 bg-ctl text-text data-disabled:opacity-40";
const SOURCE: Record<SurfSource, string> = { claude: "Claude", lib: "Library", own: "Its Presets", mine: "Mine" };
const MAX_ROWS = 400;

/** The source ‹ and › step through, per slot (the one last opened in its list), for this page. */
const lastSource = new Map<string, SurfSource>();

function useSurfHost(): SurfHost {
  const { model, bridge, projectId, canEdit, toast, undo } = useApp();
  return { model, bridge, project: projectId, user: () => model.user, canEdit, toast, undo };
}

/** The folder shown as words: "Core Library › Keys › Electric Piano". */
const folderWords = (f: string) => f.split("/").filter(Boolean).join(" › ");

export function SurfLine({ t, s }: { t: Track; s: FxSlot }) {
  const h = useSurfHost();
  const { bridge, canEdit } = useApp();
  useSignal(surfChanged);
  usePresets();
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const sf = surfOf(t.id, s.key);
  const name = shownName(t.id, s);
  const edit = canEdit();
  const ready = bridge.state === "ready" && bridge.chains.get(t.id)?.slots.find((x) => x.key === s.key)?.status === "ok";
  const sources = sourcesOf(h, s);
  const src = lastSource.get(`${t.id}|${s.key}`) ?? sources[0];

  // Track View shows another track, or the card goes: what plays is kept, as a click away keeps it.
  const latest = useRef({ h, t, s });
  latest.current = { h, t, s };
  useEffect(() => () => { const l = latest.current; if (surfOf(l.t.id, l.s.key)) void keep(l.h, l.t, l.s); }, []);

  const step = async (dir: 1 | -1) => {
    const list = await listOf(h, t, s, src).catch(() => []);
    // Within the playing (or kept) sound's folder, as a browser's arrows go.
    const folder = sf?.playing?.item.folder ?? s.preset?.folder;
    const near = folder !== undefined && list.some((x) => x.folder === folder) ? list.filter((x) => x.folder === folder) : list;
    const next = stepFrom(t.id, s, near, dir);
    if (next) void play(h, t, s, next);
    else h.toast(`${s.name} has no ${SOURCE[src].toLowerCase() === "mine" ? "presets of yours" : SOURCE[src].toLowerCase()} to step through.`);
  };

  return (
    <div data-surf-line={s.key} className="flex-none flex flex-wrap items-center gap-x-0.5 pr-0.5 min-h-5 bg-white/4 border-b border-line"
      data-info={sf ? "Surfing: only you hear these sounds. Keep puts the one playing in the project as one Undo step; Back plays the sound from before."
        : `${s.name}'s sounds: ‹ and › play the previous and next one at once, the name lists them (${sources.map((x) => SOURCE[x]).join(", ")}).`}>
      <span className="flex-1 basis-[120px] min-h-5 flex items-center gap-0.5 min-w-0">
        <Button aria-label={`Previous sound for ${s.name}`} isDisabled={!edit || !ready} onPress={() => void step(-1)} className={arrow}>
          <Icon name="chevron" className="rotate-90" />
        </Button>
        <Button ref={trigger} data-surf-menu={s.key} aria-label={`Sounds for ${s.name}: ${name ?? "no preset"}`} isDisabled={!ready}
          onPress={() => setOpen(true)}
          className={cx("flex-1 min-w-0 min-h-5 flex items-center gap-1 px-1 py-px text-left text-xs leading-[13px] hover:bg-white/6 data-disabled:opacity-60", (open || sf) && "bg-white/8")}>
          <span className={cx("flex-1 min-w-0 break-words", !name && "text-text3")} data-surf-name={s.key}>{sf?.busy && !sf.playing ? "Loading…" : name ?? "No preset"}</span>
          <Icon name="chevron" className="text-text2 flex-none" />
        </Button>
        <Button aria-label={`Next sound for ${s.name}`} isDisabled={!edit || !ready} onPress={() => void step(1)} className={arrow}>
          <Icon name="chevron" className="-rotate-90" />
        </Button>
      </span>
      {sf && <span className="ml-auto min-h-5 flex-none flex items-center gap-0.5">
        <Button data-surf-keep={s.key} isDisabled={!sf.playing} onPress={() => void keep(h, t, s)} className={tiny}
          data-info="Keep: the sound playing goes into the project, for everyone, as one Undo step">Keep</Button>
        <Button data-surf-back={s.key} onPress={() => void back(h, t, s)} className={tiny}
          data-info={`Back: ${sf.start.name ?? "the sound from before"} plays again; the project didn't change`}>Back</Button>
      </span>}
      {open && <SurfList t={t} s={s} h={h} trigger={trigger} sources={sources} src={src}
        onSource={(x) => lastSource.set(`${t.id}|${s.key}`, x)} onClose={() => setOpen(false)} />}
    </div>
  );
}

type Row = { kind: "item"; item: SurfItem } | { kind: "folder"; folder: string; count: number };

function SurfList({ t, s, h, trigger, sources, src: first, onSource, onClose }: {
  t: Track; s: FxSlot; h: SurfHost; trigger: React.RefObject<HTMLButtonElement | null>; sources: SurfSource[]; src: SurfSource;
  onSource: (x: SurfSource) => void; onClose: () => void;
}) {
  useSignal(surfChanged);
  const [src, setSrc] = useState<SurfSource>(first);
  const [items, setItems] = useState<SurfItem[] | null>(null);
  const [failed, setFailed] = useState("");
  const [q, setQ] = useState("");
  const kept = surfOf(t.id, s.key)?.playing?.item ?? null;
  const [folder, setFolder] = useState<string | null>(null);
  const [sel, setSelNow] = useState(-1);
  // Read by keys pressed faster than React draws: the newest selection.
  const selRef = useRef(-1);
  const setSel = (n: number) => { selRef.current = n; setSelNow(n); };
  // The list closes: what plays is kept (Return, a click outside) or the sound from before plays again (Esc).
  const finish = (how: "keep" | "back") => {
    onClose();
    if (surfOf(t.id, s.key)) void (how === "back" ? back(h, t, s) : keep(h, t, s));
  };
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let live = true;
    setItems(null);
    setFailed("");
    listOf(h, t, s, src).then((l) => {
      if (!live) return;
      setItems(l);
      // Open at the folder of what plays (or was kept), as a browser does.
      const at = kept?.src === src ? kept.folder : s.preset?.factory || src === "mine" ? s.preset?.folder ?? null : null;
      const folders = new Set(l.map((x) => x.folder));
      setFolder(folders.size > 1 && at !== null && folders.has(at) ? at : folders.size > 1 ? null : [...folders][0] ?? "");
    }, (e: unknown) => { if (live) setFailed(e instanceof Error ? e.message : String(e)); });
    return () => { live = false; };
  }, [src]);

  const was = wasItem(t.id, s);
  const rows: Row[] = useMemo(() => {
    if (!items) return [];
    const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length) {
      return items.filter((x) => { const hay = `${x.name} ${x.folder}`.toLowerCase(); return words.every((w) => hay.includes(w)); })
        .slice(0, MAX_ROWS).map((item) => ({ kind: "item" as const, item }));
    }
    if (folder === null) {
      const count = new Map<string, number>();
      for (const x of items) count.set(x.folder, (count.get(x.folder) ?? 0) + 1);
      return [...count].map(([f, n]) => ({ kind: "folder" as const, folder: f, count: n }));
    }
    return items.filter((x) => x.folder === folder).slice(0, 4000).map((item) => ({ kind: "item" as const, item }));
  }, [items, q, folder]);
  const all: Row[] = useMemo(() => [...(was ? [{ kind: "item" as const, item: was }] : []), ...rows], [was, rows]);
  const multiFolder = !!items && new Set(items.map((x) => x.folder)).size > 1;

  // The playing sound selected and in view when the list opens or changes.
  useEffect(() => {
    const at = all.findIndex((r) => r.kind === "item" && isPlaying(t.id, s, r.item));
    if (at < 0) return; // nothing playing in this list: the selection stays where the keys put it
    setSel(at);
    requestAnimationFrame(() => listRef.current?.querySelector(`[data-row="${at}"]`)?.scrollIntoView({ block: "nearest" }));
  }, [all]);

  const pick = (n: number) => {
    const r = all[n];
    if (!r) return;
    setSel(n);
    listRef.current?.querySelector(`[data-row="${n}"]`)?.scrollIntoView({ block: "nearest" });
    if (r.kind === "folder") return;
    void play(h, t, s, r.item);
  };
  const enter = (n: number) => {
    const r = all[n];
    if (r?.kind === "folder") { setFolder(r.folder); setQ(""); return; }
    finish("keep");
  };
  const onKey = (e: KeyboardEvent) => {
    e.stopPropagation(); // the arrangement's keys stay out of the list
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      pick(Math.max(0, Math.min(all.length - 1, selRef.current + (e.key === "ArrowDown" ? 1 : -1))));
    } else if (e.key === "Enter") { e.preventDefault(); enter(selRef.current); }
    else if (e.key === "Escape") { e.preventDefault(); finish("back"); }
    else if (e.key === "ArrowLeft" && e.currentTarget.tagName === "DIV" && folder !== null && multiFolder) { e.preventDefault(); setFolder(null); }
  };

  return (
    <Popover triggerRef={trigger} isOpen placement="bottom start" offset={2} containerPadding={8}
      onOpenChange={(o) => { if (!o) finish("keep"); }}
      className={cx("w-[max(180px,var(--trigger-width))] max-h-[min(400px,var(--visible-height))] flex flex-col text-xs", popPanel)}>
      <Dialog aria-label={`Sounds for ${s.name}`} className="outline-none flex flex-col min-h-0 p-1 gap-1" data-surf-list={s.key}>
        <input autoFocus aria-label={`Search ${s.name}`} placeholder={`Search ${s.name}`} value={q} className={cx(fieldClass, "h-ctl-xs px-1 text-xs")}
          onChange={(e) => { setQ(e.target.value); }} onKeyDown={onKey} />
        {sources.length > 1 && <div role="radiogroup" aria-label="Sounds from" className="flex p-px rounded-2 bg-lane">
          {sources.map((x) => (
            <button key={x} type="button" role="radio" aria-checked={x === src} data-surf-source={x}
              onClick={() => { setSrc(x); onSource(x); setQ(""); }}
              className={cx("flex-1 h-ctl-xs border-0 rounded-1 bg-transparent text-xs text-text2 whitespace-nowrap", x === src && "!bg-sel !text-text")}>{SOURCE[x]}</button>
          ))}
        </div>}
        {!q.trim() && multiFolder && folder !== null && (
          <button type="button" onClick={() => setFolder(null)} data-surf-up
            className="text-left border-0 bg-transparent px-1 py-0 text-xs text-text3 hover:text-text2 flex gap-1 items-center">
            <Icon name="chevron" className="rotate-90 flex-none" /><span className="min-w-0 break-words">{folderWords(folder) || "Presets"} · {rows.length}</span>
          </button>
        )}
        <div ref={listRef} tabIndex={0} role="listbox" aria-label={`${SOURCE[src]} sounds`} onKeyDown={onKey}
          className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-px outline-none">
          {all.map((r, n) => r.kind === "folder"
            ? <button key={`f:${r.folder}`} type="button" role="option" aria-selected={n === sel} data-row={n} tabIndex={-1}
                onClick={() => { setFolder(r.folder); setQ(""); }}
                className={cx("text-left border-0 bg-transparent px-1 py-px leading-[15px] rounded-1 flex items-center gap-1.5 hover:bg-white/6", n === sel && "bg-white/8")}>
                <span className="flex-1 min-w-0 break-words">{folderWords(r.folder) || "Presets"}</span>
                <span className="text-text3 tabular-nums">{r.count}</span>
                <Icon name="chevron" className="-rotate-90 text-text3 flex-none" />
              </button>
            : <button key={`${r.item.src}:${r.item.folder}|${r.item.name}`} type="button" role="option" aria-selected={n === sel} data-row={n} tabIndex={-1}
                data-surf-item={r.item.name} onClick={() => pick(n)} onDoubleClick={() => enter(n)}
                className={cx("text-left border-0 px-1 py-px leading-[15px] rounded-1 flex items-center gap-1.5",
                  isPlaying(t.id, s, r.item) ? "bg-accent text-white" : n === sel ? "bg-white/8" : "bg-transparent hover:bg-white/6",
                  r.item.src === "was" && "mb-0.5 shadow-[0_1px_0_var(--color-line)]")}>
                <span className="flex-1 min-w-0 break-words">{r.item.name}{r.item.src === "claude" && r.item.why &&
                  <span className="block text-micro opacity-70" data-offer-why>{r.item.why}</span>}</span>
                {r.item.src === "was" && r.item.folder && <span className="text-text3 min-w-0 break-words text-right">{r.item.folder}</span>}
                {isPlaying(t.id, s, r.item) && <span className="flex-none">{surfOf(t.id, s.key) ? "playing" : "kept"}</span>}
                {q.trim() && r.item.folder && r.item.src !== "was" && <span className="text-micro opacity-70 min-w-0 break-words text-right">{folderWords(r.item.folder)}</span>}
              </button>)}
          {!items && !failed && <p className="m-0 px-1 py-0.5 text-xs text-text3">Reading {SOURCE[src].toLowerCase()}…</p>}
          {failed && <p className="m-0 px-1 py-0.5 text-xs text-orange">{failed}</p>}
          {items && !rows.length && <p className="m-0 px-1 py-0.5 text-xs text-text3">{q.trim() ? "Nothing matches." : src === "mine" ? "No presets of yours for it yet." : "It lists none."}</p>}
        </div>
      </Dialog>
    </Popover>
  );
}
