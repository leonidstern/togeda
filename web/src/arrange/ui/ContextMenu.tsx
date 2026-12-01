// Right-click menus for clips, empty lanes, the ruler, track headers and the browser panel.
// main.ts builds the entries (they share the commands' shortcuts); this
// draws them at the pointer as a macOS menu.

import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Header, Keyboard, Menu, MenuItem, MenuTrigger, Popover, Separator, SubmenuTrigger, type PopoverProps } from "react-aria-components";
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
          <MenuList items={m.items} label={m.label ?? "Actions"} done={act.closeMenu} autoFocus={m.keyboard ? "first" : true} onMount={measure} />
        </Popover>
      )}
    </>
  );
}

/**
 * A ··· or pop-up button's menu: the same rows, keys and check column as the right-click menus, placed by
 * React Aria (it flips above the button when there's no room below, and focus goes back to the button).
 */
export function ButtonMenu({ label, items, children, placement, className, data }: {
  label: string; items: MenuEntry[]; children: ReactNode;
  placement?: PopoverProps["placement"]; className?: string; data?: Record<string, string>;
}) {
  return (
    <MenuTrigger>
      {children}
      <Popover placement={placement} offset={4} className={cx(pop, className)}>
        {/* At once, as React Aria's menus ran their actions (a test reads the state right after the click). */}
        <MenuList items={items} label={label} data={data} now />
      </Popover>
    </MenuTrigger>
  );
}

/** The rows of a menu, from its entries. */
export function MenuList({ items, label, done, autoFocus, onMount, data, now }: {
  items: MenuEntry[]; label: string; done?: () => void; autoFocus?: boolean | "first";
  /** Runs an item at once instead of after focus has gone back (a button's menu: focus goes back to the button). */
  now?: boolean;
  /** The list is in the page: the menu measures it to fit the window. */
  onMount?: (list: HTMLElement) => void;
  /** data-* attributes on the menu, for tests. */
  data?: Record<string, string>;
}) {
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = list.current;
    if (!el || !onMount) return;
    const ro = new ResizeObserver(() => { if (el.scrollHeight > 0) { ro.disconnect(); onMount(el); } });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const attrs = (d?: Record<string, string>) => Object.fromEntries(Object.entries(d ?? {}).map(([k, v]) => [`data-${k}`, v]));
  return (
    <Menu ref={list} aria-label={label} autoFocus={autoFocus} {...attrs(data)} className="flex flex-col outline-none max-h-[inherit] overflow-auto">
      {tidy(items).map((e, i) => {
        if (e === "-") return <Separator key={`sep-${i}`} className="h-px bg-white/10 my-1.5 mx-2" />;
        if ("items" in e) {
          return (
            <SubmenuTrigger key={e.id}>
              <MenuItem id={e.id} textValue={e.label} className={item}>
                <MenuCheck /><span className="flex-1">{e.label}</span>
                {/* Its point lines up with the shortcuts' right edge, as on a Mac (the glyph sits mid-box). */}
                <Icon name="chevron" className="-rotate-90 -mr-[5px]" />
              </MenuItem>
              <Popover className={cx(pop, "min-w-[160px]")} offset={-4}><MenuList items={e.items} label={e.label} done={done} now={now} /></Popover>
            </SubmenuTrigger>
          );
        }
        if (e.header) return <Header key={e.id} className="px-2 pt-0.5 pb-1 text-xs text-fg-2">{e.label}</Header>;
        return (
          <MenuItem key={e.id} id={e.id} data-menu={e.id} {...attrs(e.data)} textValue={e.label} isDisabled={e.disabled}
            onAction={() => { done?.(); if (e.gesture || now) e.run(); else afterFocusReturns(e.run); }} className={cx(item, e.danger && "text-danger")}>
            <MenuCheck on={e.checked} />
            {e.swatch && <span className="size-2.5 rounded-1 flex-none shadow-[inset_0_0_0_1px_rgba(0,0,0,0.25)]" style={{ background: e.swatch }} />}
            <span className="flex-1 whitespace-nowrap">{e.label}</span>
            {e.hint && <span className="text-xs opacity-70 ml-4 whitespace-nowrap">{e.hint}</span>}
            {e.keys && <Keyboard className="font-sans text-fg-3 text-sm ml-4 group-data-hovered:text-white/85 group-data-focus-visible:text-white/85 group-data-open:text-white/85 tracking-[0.04em]">{e.keys}</Keyboard>}
          </MenuItem>
        );
      })}
    </Menu>
  );
}
