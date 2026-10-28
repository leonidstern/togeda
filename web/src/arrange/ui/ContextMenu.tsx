// Right-click menus for clips, empty lanes, the ruler, track headers and the browser panel.
// main.ts builds the entries (they share the commands' shortcuts); this
// draws them at the pointer as a macOS menu.

import { useRef } from "react";
import { Keyboard, Menu, MenuItem, Popover, Separator, SubmenuTrigger } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, MenuCheck, menuItem as item, menuPop as pop } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { useApp, type MenuEntry } from "./ctx";

/** Runs once the closing menu has handed focus back, so a name field it opens keeps the focus. */
const afterFocusReturns = (f: () => void) => requestAnimationFrame(() => requestAnimationFrame(f));

export function ContextMenu() {
  const { ui, st, act } = useApp();
  useSignal(ui);
  const anchor = useRef<HTMLDivElement>(null);
  const m = st.menu;
  return (
    <>
      <div ref={anchor} className="fixed size-0 pointer-events-none" style={{ left: m?.x ?? 0, top: m?.y ?? 0 }} />
      {m && (
        <Popover triggerRef={anchor} isOpen placement="bottom start" offset={2} containerPadding={8}
          onOpenChange={(open) => { if (!open) act.closeMenu(); }} className={pop}>
          {/* The menu takes the keyboard as it opens (C4); from the keyboard its first item is lit. */}
          <Entries items={m.items} done={act.closeMenu} autoFocus={m.keyboard ? "first" : true} />
        </Popover>
      )}
    </>
  );
}

function Entries({ items, done, autoFocus }: { items: MenuEntry[]; done: () => void; autoFocus?: boolean | "first" }) {
  return (
    <Menu aria-label="Actions" autoFocus={autoFocus} className="flex flex-col outline-none max-h-[inherit] overflow-auto">
      {items.map((e, i) => {
        if (e === "-") return <Separator key={`sep-${i}`} className="h-px bg-white/10 my-[5px] mx-2" />;
        if ("items" in e) {
          return (
            <SubmenuTrigger key={e.id}>
              <MenuItem id={e.id} textValue={e.label} className={item}>
                <MenuCheck /><span className="flex-1">{e.label}</span><Icon name="chevron" className="-rotate-90" />
              </MenuItem>
              <Popover className={cx(pop, "min-w-[160px]")} offset={-4}><Entries items={e.items} done={done} /></Popover>
            </SubmenuTrigger>
          );
        }
        return (
          <MenuItem key={e.id} id={e.id} data-menu={e.id} textValue={e.label} isDisabled={e.disabled}
            onAction={() => { done(); if (e.gesture) e.run(); else afterFocusReturns(e.run); }} className={cx(item, e.danger && "text-red")}>
            <MenuCheck on={e.checked} />
            {e.swatch && <span className="size-2.5 rounded-[1px] flex-none shadow-[inset_0_0_0_1px_rgba(0,0,0,0.25)]" style={{ background: e.swatch }} />}
            <span className="flex-1 whitespace-nowrap">{e.label}</span>
            {e.keys && <Keyboard className="font-sans text-text3 text-[12px] ml-4 group-data-hovered:text-white/80 group-data-focus-visible:text-white/80 group-data-open:text-white/80 tracking-[0.04em]">{e.keys}</Keyboard>}
          </MenuItem>
        );
      })}
    </Menu>
  );
}
