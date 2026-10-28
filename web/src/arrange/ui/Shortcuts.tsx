// Shortcut sheet (PUX-167, Cmd+/): every command with its keys, and the
// mouse gestures, from the same list the keyboard and menus use.

import { Fragment, useEffect, useRef, useState } from "react";
import { Button, Keyboard } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Push, Seg, segItem, segOn, Sheet, sheetH3 } from "../../ui/kit";
import { isMac, keyLabel } from "../keys";
import { commentKey } from "../keySet";
import { useApp } from "./ctx";

const mod = isMac ? "⌘" : "Ctrl+", alt = isMac ? "⌥" : "Alt+", shift = isMac ? "⇧" : "Shift+";
// The same list as the guide's Mouse table (docs/guide/11-shortcuts.md).
const GESTURES: [string, string][] = [
  ["Grab the timeline", `Hold Space and drag, middle-drag or ${isMac ? `${alt}${mod}` : `${mod}${alt}`}drag`],
  ["Select time (a range)", "Drag in a clip's top half, or on empty space"],
  ["Move a clip", "Drag its bottom half"],
  ["Add or remove a clip", `${shift}click or ${mod}click`],
  ["Copy while dragging", `${alt}drag`],
  ["Drag without snapping", `${shift}drag`],
  ["Zoom", `${mod}scroll, ${alt}scroll or pinch`],
  ["Scroll sideways", `${shift}scroll`],
  ["Set the loop", "Drag on the bar numbers"],
  ["Reorder tracks", "Drag a track header"],
  ["Add or rename a section", "Double-click the section strip"],
  ["Show a clip in Clip View", "Double-click the clip"],
  ["Rename the project", "Double-click its name in the toolbar"],
  ["Change a knob, fader or box", `Drag up or down (${shift}fine), or scroll over it`],
  ["Reset a knob, fader or box", `Double-click or ${alt}click it`],
  ["More actions", isMac ? "Right-click or Control-click" : "Right-click"],
];
const SETS = [
  { id: "pt", name: "Pro Tools", note: `Tab goes to the next hit, ${mod}= switches Arrangement and Session.` },
  { id: "live", name: "Live", note: `Tab switches Arrangement and Session, ${shift}Tab Clip and Track View.` },
  { id: "logic", name: "Logic", note: `C is Cycle, ${alt}V or X switches Arrangement and Session, ← → select clips.` },
  { id: "cubase", name: "Cubase", note: `${alt}X splits, F3 switches Arrangement and Session, H and G zoom, P loops the selection.` },
  { id: "s1", name: "Studio One", note: `${alt}X splits, F3 switches Arrangement and Session, E and W zoom, D duplicates.` },
  { id: "reaper", name: "REAPER", note: `S splits, R loops, Tab and ${shift}Tab go to the next and previous hit, M adds a section.` },
] as const;

export function Shortcuts() {
  const { ui, st, act, commands, keySet } = useApp();
  useSignal(ui);
  const groups = ["Transport", "Edit", "Tracks", "View"] as const;
  // Several keys wrap between combos ("⌘F or F or ⌥⌘F"), never inside one.
  const row = (label: string, keys: string | string[], left = false) => (
    <Fragment key={label}>
      <span className="text-text2 whitespace-nowrap">{label}</span>
      <Keyboard className={left ? "font-sans text-text" : "font-sans text-text text-right"}>
        {typeof keys === "string" ? keys : keys.map((k, i) => <Fragment key={k}>{i > 0 && <span className="text-text3"> or </span>}<span className="whitespace-nowrap">{k}</span></Fragment>)}
      </Keyboard>
    </Fragment>
  );
  // Three columns where they fit; on a short window the list scrolls between
  // the title and Done, and says so (U5).
  const list = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState(false);
  const check = () => { const el = list.current; setMore(!!el && el.scrollTop + el.clientHeight < el.scrollHeight - 2); };
  useEffect(() => { if (!st.shortcuts) return; const t = setTimeout(check, 0); addEventListener("resize", check); return () => { clearTimeout(t); removeEventListener("resize", check); }; }, [st.shortcuts]);
  return (
    <Sheet isOpen={st.shortcuts} onOpenChange={act.setShortcuts} id="shortcuts" label="Keyboard Shortcuts" className="w-[min(1080px,calc(100vw-32px))] !overflow-hidden flex flex-col pt-[18px] pb-4">
      <h2 className="m-0 mb-3 px-5 text-[15px] font-medium text-center">Keyboard Shortcuts</h2>
      {/* The key set follows the account to any browser (../keySet.ts). */}
      <div className="flex flex-wrap items-center justify-center gap-x-3 gap-y-1 mb-3 px-5 text-[12px]">
        <span className="text-text2">Keys</span>
        <Seg role="group" aria-label="Key set">
          {SETS.map((k) => (
            <Button key={k.id} data-keys={k.id} aria-pressed={keySet() === k.id} className={cx(segItem, keySet() === k.id && segOn)}
              onPress={() => act.setKeySet(k.id)}>{k.name}</Button>
          ))}
        </Seg>
        <span className="text-text2">{SETS.find((k) => k.id === keySet())!.note}</span>
      </div>
      <div ref={list} onScroll={check} className="min-h-0 overflow-auto px-5 grid grid-cols-[repeat(auto-fit,minmax(320px,1fr))] gap-x-8 gap-y-4 text-[12px]">
        {groups.map((g) => (
          <section key={g}>
            <h3 className={sheetH3}>{g}</h3>
            <div className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1">
              {commands.filter((c) => c.group === g && c.keys.length).map((c) => row(c.label, c.keyText ?? c.keys.map(keyLabel)))}
              {g === "View" && [row("Add Comment", keyLabel(commentKey(keySet()))), row("Version History", `${alt}H`)]}
            </div>
          </section>
        ))}
        <section className="col-span-full">
          <h3 className={sheetH3}>Mouse</h3>
          <div className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-1">{GESTURES.map(([l, k]) => row(l, k, true))}</div>
        </section>
      </div>
      <div className={cx("flex items-center justify-end gap-3 mt-3 pt-3 px-5", more && "border-t border-line")}>
        {more && <span className="flex-1 text-[12px] text-text2">Scroll for more shortcuts</span>}
        <Push primary onPress={() => act.setShortcuts(false)}>Done</Push>
      </div>
    </Sheet>
  );
}
