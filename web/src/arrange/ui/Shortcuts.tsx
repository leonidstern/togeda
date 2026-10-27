// Shortcut sheet (PUX-167, Cmd+/): every command with its keys, and the
// mouse gestures, from the same list the keyboard and menus use.

import { Fragment } from "react";
import { Keyboard } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Push, Sheet, sheetH3 } from "../../ui/kit";
import { isMac, keyLabel } from "../keys";
import { useApp } from "./ctx";

const mod = isMac ? "⌘" : "Ctrl+", alt = isMac ? "⌥" : "Alt+", shift = isMac ? "⇧" : "Shift+";
const GESTURES: [string, string][] = [
  ["Grab the timeline", `Hold Space and drag, middle-drag or ${alt}${mod}drag`],
  ["Select several clips", "Drag on empty space"],
  ["Add or remove a clip", `${shift}click or ${mod}click`],
  ["Copy while dragging", `${alt}drag`],
  ["Drag without snapping", `${shift}drag`],
  ["Zoom", `${mod}scroll, ${alt}scroll or pinch`],
  ["Scroll sideways", `${shift}scroll`],
  ["Set the loop", "Drag on the bar numbers"],
  ["Reorder tracks", "Drag a track header"],
  ["Add or rename a section", "Double-click the section strip"],
  ["More actions", isMac ? "Right-click or Control-click" : "Right-click"],
];
const OTHER: [string, string][] = [["Comment tool", "C"], ["Version History", `${alt}H`]];

export function Shortcuts() {
  const { ui, st, act, commands } = useApp();
  useSignal(ui);
  const groups = ["Transport", "Edit", "Tracks", "View"] as const;
  const row = (label: string, keys: string, left = false) => (
    <Fragment key={label}>
      <span className="text-text2 whitespace-nowrap">{label}</span>
      <Keyboard className={left ? "font-sans text-text" : "font-sans text-text text-right whitespace-nowrap"}>{keys}</Keyboard>
    </Fragment>
  );
  return (
    <Sheet isOpen={st.shortcuts} onOpenChange={act.setShortcuts} id="shortcuts" label="Keyboard Shortcuts" className="w-[min(760px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      <h2 className="m-0 mb-3 text-[15px] font-medium text-center">Keyboard Shortcuts</h2>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(320px,1fr))] gap-x-8 gap-y-4 text-[12px]">
        {groups.map((g) => (
          <section key={g}>
            <h3 className={sheetH3}>{g}</h3>
            <div className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1">
              {commands.filter((c) => c.group === g && c.keys.length).map((c) => row(c.label, c.keyText ?? c.keys.map(keyLabel).join("  or  ")))}
              {g === "View" && OTHER.map(([l, k]) => row(l, k))}
            </div>
          </section>
        ))}
        <section className="col-span-full">
          <h3 className={sheetH3}>Mouse</h3>
          <div className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-1">{GESTURES.map(([l, k]) => row(l, k, true))}</div>
        </section>
      </div>
      <div className="flex justify-end mt-4"><Push primary onPress={() => act.setShortcuts(false)}>Done</Push></div>
    </Sheet>
  );
}
