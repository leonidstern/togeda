// Right-click menus for clips, empty lanes, the ruler, track headers and the browser panel.
// main.ts builds the entries (they share the commands' shortcuts); this
// draws them at the pointer as a macOS menu.

import { useLayoutEffect, useRef, useState } from "react";
import { Keyboard, Menu, MenuItem, Popover, Separator, SubmenuTrigger } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, MenuCheck, menuItem as item, menuPop as pop } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { tidy, useApp, type MenuEntry } from "./ctx";

/** Runs once the closing menu has handed focus back, so a name field it opens keeps the focus. */
const afterFocusReturns = (f: () => void) => requestAnimationFrame(() => requestAnimationFrame(f));
/** Room kept between a menu and the window's edge. */
const EDGE = 8;

export function ContextMenu() {
  const { ui, st, act } = useApp();
  useSignal(ui);
  const anchor = useRef<HTMLDivElement>(null);
  const m = st.menu;
  // As on a Mac (Leo 2026-11-08, a take lane's menu cut off with a scroll bar): a menu that doesn't fit
  // below the pointer moves up until it does, whole, instead of flipping above it and scrolling.
  // It scrolls only when it is taller than the window.
  const [fit, setFit] = useState<{ menu: typeof m; top: number } | null>(null);
  const top = fit && fit.menu === m ? fit.top : null;
  // Measured once its items are laid out (they come a moment after the popover); until then it's
  // see-through, so it never shows in one place and then jumps.
  const measure = (list: HTMLElement) => {
    const p = list.parentElement;
    if (!m || top !== null || !p) return;
    const height = list.scrollHeight + (p.offsetHeight - list.clientHeight);
    setFit({ menu: m, top: Math.max(EDGE, Math.min(m.y, innerHeight - EDGE - height - 2)) });
  };
  const moved = top !== null && top !== m?.y;
  return (
    <>
      <div ref={anchor} className="fixed size-0 pointer-events-none" style={{ left: m?.x ?? 0, top: top ?? m?.y ?? 0 }} />
      {m && (
        <Popover key={moved ? top : "pointer"} triggerRef={anchor} isOpen placement="bottom start" offset={2} containerPadding={EDGE}
          shouldFlip={!moved} onOpenChange={(open) => { if (!open) act.closeMenu(); }} className={cx(pop, top === null && "opacity-0")}>
          {/* The menu takes the keyboard as it opens (C4); from the keyboard its first item is lit. */}
          <Entries items={m.items} done={act.closeMenu} autoFocus={m.keyboard ? "first" : true} onMount={measure} />
        </Popover>
      )}
    </>
  );
}

function Entries({ items, done, autoFocus, onMount }: {
  items: MenuEntry[]; done: () => void; autoFocus?: boolean | "first";
  /** The list is in the page: the menu measures it to fit the window. */
  onMount?: (list: HTMLElement) => void;
}) {
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = list.current;
    if (!el || !onMount) return;
    const ro = new ResizeObserver(() => { if (el.scrollHeight > 0) { ro.disconnect(); onMount(el); } });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return (
    <Menu ref={list} aria-label="Actions" autoFocus={autoFocus} className="flex flex-col outline-none max-h-[inherit] overflow-auto">
      {tidy(items).map((e, i) => {
        if (e === "-") return <Separator key={`sep-${i}`} className="h-px bg-white/10 my-1.5 mx-2" />;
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
            {e.swatch && <span className="size-2.5 rounded-1 flex-none shadow-[inset_0_0_0_1px_rgba(0,0,0,0.25)]" style={{ background: e.swatch }} />}
            <span className="flex-1 whitespace-nowrap">{e.label}</span>
            {e.keys && <Keyboard className="font-sans text-text3 text-sm ml-4 group-data-hovered:text-white/85 group-data-focus-visible:text-white/85 group-data-open:text-white/85 tracking-[0.04em]">{e.keys}</Keyboard>}
          </MenuItem>
        );
      })}
    </Menu>
  );
}
