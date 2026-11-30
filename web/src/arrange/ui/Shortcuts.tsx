// Shortcut sheet (PUX-167, Cmd+/): every command with its keys, and the
// mouse gestures, from the same list the keyboard and menus use.

import { Fragment, useEffect, useRef, useState } from "react";
import { Button, Keyboard } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Push, Seg, segItem, segOn, Sheet, sheetH3 } from "../../ui/kit";
import { isMac, keyLabel } from "../keys";
import { commentKey } from "../keySet";
import { useApp } from "./ctx";
import { inTabs } from "../../app";

const mod = isMac ? "⌘" : "Ctrl+", alt = isMac ? "⌥" : "Alt+", shift = isMac ? "⇧" : "Shift+";
// The same list as the guide's Mouse table (docs/guide/11-shortcuts.md).
const GESTURES: [string, string][] = [
  ["Grab the timeline", `Hold Space and drag, middle-drag or ${isMac ? `${alt}${mod}` : `${mod}${alt}`}drag`],
  ["Select time (a range)", "Drag in a clip below its name bar, or on empty space"],
  ["Extend the time selection", `${shift}click, or drag its edge or its flag on the bar numbers`],
  ["Move a clip", "Drag its name bar"],
  ["Add or remove a clip", `${shift}click or ${mod}click`],
  ["Copy while dragging", `${alt}drag`],
  ["Drag without snapping", `${shift}drag`],
  ["Roll the edit where two clips meet", `${alt}drag the edge`],
  ["Slide the audio inside a clip", isMac ? "⌃⌘drag in the clip" : "Ctrl+Shift+drag in the clip"],
  ["Stretch a clip (TCE Trim)", isMac ? "⌃⌘drag its edge" : "Ctrl+Shift+drag its edge"],
  ["Zoom", `${mod}scroll, ${alt}scroll or pinch`],
  ["Scroll sideways", `${shift}scroll`],
  ["Zoom the waveforms", `${alt}${shift}scroll`],
  ["Taller or shorter rows (piano roll)", `${alt}scroll, or drag sideways on the keys`],
  ["Select a pitch's notes (piano roll)", `Click its key (${shift}click adds); drag down the keys for a range`],
  ["Set the loop", "Hold on the play strip, then drag"],
  ["Reorder tracks", "Drag a track header"],
  ["Resize the selected tracks", `${alt}${shift}drag a track's bottom edge`],
  ["Mute or solo every track", `${alt}click M or S`],
  ["Solo Safe (other solos never mute it)", `${mod}click S`],
  ["Add or rename a section", "Double-click the section strip"],
  ["Move or delete a section", `Drag it, or ${alt}click it`],
  ["Move a section with its music", "Drag it in the browser's Sections list"],
  ["Copy a section with its music", `${alt}drag it in the browser's Sections list`],
  ["Pick several projects", `${mod}click or ${shift}click them in Projects`],
  ["Move picked projects to Trash", "Delete in Projects"],
  ["Draw automation freehand", `${alt}drag on a lane`],
  ["Show a clip in Clip View", "Double-click the clip"],
  ["Rename the project", "Double-click its name in the toolbar"],
  // Project tabs in the Togeda window (Leo 2026-11-30): the Mac's menu bar keys, or the tab row's on Windows.
  ...(inTabs ? [
    ["Next or previous project tab", isMac ? "⌃Tab / ⌃⇧Tab, or ⌘1 to ⌘8 for a tab's place" : "Ctrl+Tab / Ctrl+Shift+Tab, or Ctrl+1 to Ctrl+8 for a tab's place"],
    ["Close a project tab, or bring one back", isMac ? "⌘W (⌘⇧W closes the window), ⌘⇧T reopens; or middle-click a tab" : "Ctrl+W, Ctrl+Shift+T reopens; or middle-click a tab"],
    ["Reorder project tabs", "Drag a tab along the row"],
  ] as [string, string][] : []),
  ["Surf a plug-in's sounds", "Click its sound line's name, then ↑ ↓ play, Return keeps, Esc goes back"],
  ["Change a knob, fader or box", `Drag up or down (${isMac ? "⇧ or ⌘" : "Shift or Ctrl"}: fine), or scroll over it`],
  ["Reset a knob, fader or box", `Double-click or ${alt}click it`],
  ["More actions", isMac ? "Right-click or Control-click" : "Right-click"],
];
const SETS = [
  { id: "pt", name: "Pro Tools", note: `Tab or ${mod}= switches Arrangement and Session, ${alt}→ goes to the next hit.` },
  { id: "live", name: "Live", note: `Tab switches Arrangement and Session, ${shift}Tab Clip and Track View.` },
  { id: "logic", name: "Logic", note: `C is Cycle, ${alt}V or X switches Arrangement and Session, ← → select clips.` },
] as const;

// Columns by length so none runs far past the others: Transport with Tracks
// (a little wider for the longest keys), Edit, View. Mouse runs across the bottom.
const COLUMNS = [["Transport", "Tracks"], ["Edit"], ["View"]] as const;
const h3 = cx(sheetH3, "text-text pb-1 mb-2 border-b border-line");
// Inter draws ⌃ as a small caret ("^"); the system face draws the real key.
const glyphs = (k: string) => k.split(/(⌃)/).map((p, i) => p === "⌃" ? <span key={i} className="font-[system-ui]">⌃</span> : p);

export function Shortcuts() {
  const { ui, st, act, commands, keySet } = useApp();
  useSignal(ui);
  // Names wrap, key lists don't: several keys break between combos
  // ("⌘F or F"), never inside one.
  const row = (label: string, keys: string | string[], left = false) => (
    <Fragment key={label}>
      <span className="text-text">{label}</span>
      <Keyboard className={left ? "font-sans text-text2" : "font-sans text-text2 text-right whitespace-nowrap"}>
        {typeof keys === "string" ? glyphs(keys) : keys.map((k, i) => <Fragment key={k}>{i > 0 && <span className="text-text3"> or </span>}{glyphs(k)}</Fragment>)}
      </Keyboard>
    </Fragment>
  );
  const group = (g: string) => (
    <section key={g}>
      <h3 className={h3}>{g}</h3>
      <div className="grid grid-cols-[1fr_auto] items-baseline gap-x-4 gap-y-1">
        {commands.filter((c) => c.group === g && c.keys.length).map((c) => row(c.label, c.keyText ?? c.keys.map((k) => keyLabel(k, true))))}
        {g === "View" && [row("Add Comment", keyLabel(commentKey(keySet()), true)), row("History", `${alt}H`)]}
      </div>
    </section>
  );
  // On a short window the list scrolls between the title and Done, fades at
  // the bottom and says what is below (U5).
  const list = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState(false);
  const check = () => { const el = list.current; setMore(!!el && el.scrollTop + el.clientHeight < el.scrollHeight - 2); };
  useEffect(() => { if (!st.shortcuts) return; const t = setTimeout(check, 0); addEventListener("resize", check); return () => { clearTimeout(t); removeEventListener("resize", check); }; }, [st.shortcuts]);
  return (
    <Sheet isOpen={st.shortcuts} onOpenChange={act.setShortcuts} id="shortcuts" label="Keyboard Shortcuts" className="w-[min(1180px,calc(100vw-32px))] !overflow-hidden flex flex-col pt-[18px] pb-4">
      <h2 className="m-0 mb-3 px-5 text-title font-medium text-center">Keyboard Shortcuts</h2>
      {/* The key set follows the account to any browser (../keySet.ts). Its
          note sits on its own line so the switch never moves. */}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 mb-1.5 px-5 text-sm">
        <span className="text-text2">Key set</span>
        <Seg role="group" aria-label="Key set">
          {SETS.map((k) => (
            <Button key={k.id} data-keys={k.id} aria-pressed={keySet() === k.id} className={cx(segItem, keySet() === k.id && segOn)}
              onPress={() => act.setKeySet(k.id)}>{k.name}</Button>
          ))}
        </Seg>
      </div>
      <p className="m-0 mb-4 px-5 text-sm text-text2">{glyphs(SETS.find((k) => k.id === keySet())!.note)}</p>
      <div ref={list} onScroll={check} className={cx("min-h-0 overflow-auto px-5 text-sm", more && "[mask-image:linear-gradient(to_bottom,black_calc(100%_-_24px),transparent)]")}>
        <div className="grid grid-cols-[1.3fr_1fr_1fr] max-[900px]:grid-cols-2 gap-x-8 gap-y-5">
          {COLUMNS.map((col) => <div key={col[0]} className="flex flex-col gap-5">{col.map(group)}</div>)}
          <section className="col-span-full">
            <h3 className={h3}>Mouse</h3>
            <div className="grid grid-cols-[max-content_1fr] items-baseline gap-x-6 gap-y-1">{GESTURES.map(([l, k]) => row(l, k, true))}</div>
          </section>
        </div>
      </div>
      <div className={cx("flex items-center justify-end gap-3 mt-3 pt-3 px-5", more && "border-t border-line")}>
        {more && <span className="flex-1 text-sm text-text2">Scroll for more shortcuts and the mouse gestures</span>}
        <Push primary onPress={() => act.setShortcuts(false)}>Done</Push>
      </div>
    </Sheet>
  );
}
