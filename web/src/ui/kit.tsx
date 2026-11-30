// Shared controls in the macOS dark look: push buttons, toolbar buttons,
// segmented controls, fields, avatars and sheets. Behaviour (keyboard,
// focus, press, dismiss) comes from React Aria Components.

import { useEffect, useRef, useState, type ReactElement, type ReactNode } from "react";
import {
  Button, Checkbox as AriaCheckbox, Dialog, ListBox, ListBoxItem, Modal, ModalOverlay, Popover, Radio as AriaRadio, RadioGroup,
  Select as AriaSelect, SelectValue, ToggleButton,
  type ButtonProps, type CheckboxProps, type RadioGroupProps, type RadioProps, type ToggleButtonProps,
} from "react-aria-components";
import { Icon } from "./Icon";
import { trace } from "../traced";

// Focus rings show only after Tab or an arrow key, until the next click or
// tap (theme.css, html[data-kbd]).
if (typeof document !== "undefined") {
  const root = document.documentElement;
  addEventListener("keydown", (e) => { if (e.key === "Tab" || e.key.startsWith("Arrow")) root.dataset.kbd = ""; }, true);
  addEventListener("pointerdown", () => { delete root.dataset.kbd; }, true);

  // Text that can't be trimmed to its capitals (an input's, a select's) sits
  // a little high: its box is centred on the font's ascent and descent, not
  // on the capitals, and the browser rounds those per size (1.2 px high at
  // 13 px, 0.2 px at 15 px in Chrome). Measured at the body's 13 px on a
  // hidden probe once the fonts are in; .cap moves such text down by that
  // much (theme.css).
  const capShift = () => {
    if (!CSS.supports("text-box", "trim-both cap alphabetic")) return;
    const probe = document.createElement("div");
    probe.style.cssText = "position:absolute;left:0;top:0;visibility:hidden;display:flex;align-items:center;height:40px";
    probe.innerHTML = '<span class="lbl">H</span><span>H<i style="display:inline-block;width:0;height:0"></i></span>';
    document.body.append(probe);
    const cap = probe.children[0].getBoundingClientRect();
    const baseline = probe.children[1].children[0].getBoundingClientRect().bottom;
    root.style.setProperty("--cap-shift", `${(cap.top - (baseline - cap.height)).toFixed(2)}px`);
    probe.remove();
  };
  void document.fonts.ready.then(capShift);
  document.fonts.addEventListener("loadingdone", capShift);
}

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");

/** Wraps plain text children in a label trimmed to its capital letters
    (.lbl in theme.css), so they sit in the middle of the control. */
export function lbl<T>(children: T): T | ReactElement {
  return typeof children === "string" || typeof children === "number" ? <span className="lbl">{children}</span> : children;
}

/** Sizes: small 22 px, regular 28, large 32 (sign-in, connect), touch 44 (phones). Flat, as Live's. */
type PushStyle = { primary?: boolean; danger?: boolean; small?: boolean; large?: boolean; touch?: boolean; wide?: boolean };

/** Push button classes, also for links that look like buttons. */
export function pushClass({ primary, danger, small, large, touch, wide }: PushStyle = {}): string {
  return cx(
    "border-0 rounded-2 whitespace-nowrap inline-flex items-center justify-center gap-2 disabled:opacity-40",
    touch ? "h-11 px-3" : large ? "h-ctl-lg px-3" : small ? "h-ctl-sm px-2 text-sm" : "h-ctl px-3",
    primary ? "bg-accent text-white" : cx("bg-ctl", danger ? "text-red" : "text-text"),
    wide && "w-full",
  );
}

export function Push({ primary, danger, small, large, touch, wide, className, children, ...p }: ButtonProps & PushStyle & { className?: string }) {
  return <Button {...p} className={cx(pushClass({ primary, danger, small, large, touch, wide }), className)}>{lbl(children)}</Button>;
}

const toolBase = "flex-none border-0 rounded-2 bg-transparent px-2 max-[1359px]:px-1.5 inline-flex items-center justify-center gap-1 whitespace-nowrap hover:bg-white/6";
export const toolClass = cx(toolBase, "h-ctl min-w-8 text-text");

/** Borderless toolbar button; dim for secondary ones (grey text), small for the 24 px ones in panel heads. */
export function Tool({ dim, small, className, children, ...p }: ButtonProps & { dim?: boolean; small?: boolean; className?: string }) {
  return <Button {...p} className={cx(toolBase, small ? "h-6 min-w-6" : "h-ctl min-w-8", dim ? "text-text2" : "text-text", className)}>{lbl(children)}</Button>;
}

/** Toolbar toggle: grey fill while on (aria-pressed). */
export function ToolToggle({ className, children, ...p }: ToggleButtonProps & { className?: string }) {
  return <ToggleButton {...p} className={cx(toolClass, "data-selected:bg-ctl data-selected:hover:bg-ctl", className)}>{lbl(children)}</ToggleButton>;
}

/** Segmented control frame, in two sizes by its items: h-ctl with segItem (24 px)
    inside, or h-ctl-sm with segItemSm (18 px). The chosen item adds segOn. */
export function Seg({ className, children, ...p }: { className?: string; children: ReactNode; role?: string; "aria-label"?: string; "data-group"?: string }) {
  return <div {...p} className={cx("flex gap-0.5 p-0.5 rounded-2 bg-seg", className)}>{children}</div>;
}
export const segItem = "h-seg px-3 border-0 rounded-1 bg-transparent text-text2 inline-flex items-center justify-center whitespace-nowrap disabled:opacity-40";
export const segItemSm = "h-ctl-xs px-2 border-0 rounded-1 bg-transparent text-sm text-text2 inline-flex items-center justify-center whitespace-nowrap disabled:opacity-40";
export const segOn = "!bg-sel !text-text shadow-seg";

// Focus shows as a lighter edge, not a blue ring (Leo 2026-10-27).
export const fieldClass = "h-ctl border-0 rounded-2 bg-lane text-text px-2 min-w-0 outline-none shadow-[inset_0_0_0_1px_var(--color-seg)] "
  + "focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40";

export function Avatar({ name, color, size = 24, className, title, ring }: { name: string; color: string; size?: number; className?: string; title?: string; ring?: string }) {
  return (
    <span
      data-info={title}
      className={cx("avatar rounded-full inline-grid place-items-center font-medium text-ink flex-none", className)}
      style={{ width: size, height: size, fontSize: size <= 22 ? 10 : 11, background: color, ...(ring ? { border: `2px solid ${ring}` } : {}) }}
    >{(name[0] ?? "?").toUpperCase()}</span>
  );
}

/** Who reacted, as their avatar icons overlapping (Telegram-style); past `max`, "+N". */
export function Faces({ people, max = 3, size = 16, ring = "var(--color-ctl)" }: { people: { name: string; color: string }[]; max?: number; size?: number; ring?: string }) {
  const shown = people.slice(0, max);
  return (
    <span className="faces inline-flex items-center">
      {shown.map((p, i) => <Avatar key={i} name={p.name} color={p.color} size={size} ring={ring} className={i ? "-ml-1.5" : ""} />)}
      {people.length > max && <span className="ml-1 text-xs tabular-nums">+{people.length - max}</span>}
    </span>
  );
}

/** Centred sheet over a dimmed window (share, sign in, export). */
export function Sheet({ isOpen, onOpenChange, children, id, label, className, dismissable = true, side }: {
  isOpen: boolean; onOpenChange: (open: boolean) => void; children: ReactNode; id?: string; label: string; className?: string; dismissable?: boolean;
  /** At the bottom right with the page undimmed, for a sheet whose result shows on the timeline (Quantize Audio's preview). */
  side?: boolean;
}) {
  // Dialogs opening and closing go in the feedback trace (../traced.ts), by id.
  const was = useRef(false);
  useEffect(() => {
    if (isOpen === was.current) return;
    was.current = isOpen;
    trace.event("sheet", { id: id ?? label, open: isOpen });
  }, [isOpen, id, label]);
  // A side sheet isn't modal: the timeline beside it takes clicks and keys (Quantize Audio's hits fixed by hand,
  // Find Loop's Listen), as Strip Silence's panel does. Esc still closes it, unless a field or menu has it.
  useEffect(() => {
    if (!side || !isOpen || !dismissable) return;
    const esc = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (e.key !== "Escape" || t?.closest?.("input, textarea, [role=menu], [role=listbox]")) return;
      e.preventDefault(); e.stopPropagation(); onOpenChange(false);
    };
    addEventListener("keydown", esc, true);
    return () => removeEventListener("keydown", esc, true);
  }, [side, isOpen, dismissable, onOpenChange]);
  if (side) return isOpen ? (
    <div className="fixed bottom-12 right-3 z-40">
      <Dialog id={id} aria-label={label} className={cx("max-h-[86vh] overflow-auto rounded-2 bg-panel text-text text-base leading-[1.35] outline-none select-text",
        "shadow-sheet", className)}>{children}</Dialog>
    </div>
  ) : null;
  return (
    <ModalOverlay isOpen={isOpen} onOpenChange={onOpenChange} isDismissable={dismissable}
      className="fixed inset-0 z-40 grid place-items-center bg-black/45">
      <Modal className="outline-none">
        <Dialog id={id} aria-label={label} className={cx("max-h-[86vh] overflow-auto rounded-2 bg-panel text-text text-base leading-[1.35] outline-none select-text",
          "shadow-sheet", className)}>{children}</Dialog>
      </Modal>
    </ModalOverlay>
  );
}

export const sheetBody = "px-5 pt-[18px] pb-4 flex flex-col gap-3.5";
export const sheetH2 = "m-0 text-title font-medium";
export const sheetH3 = "m-0 mb-1.5 text-xs font-medium text-text2";

/** Words for the info bar about the control inside (arrange/info.ts). No tooltip: Leo wants full text, not hovers (2026-10-27). */
export function Tip({ text, children }: { text: string; children: ReactElement }) {
  return <span className="contents" data-info={text}>{children}</span>;
}

// ---------- Menus, pop-up buttons, check boxes (Leo 2026-10-27: our own
// controls only, never the browser's) ----------

/** A menu row's check column: the check by the current choice, else the same room. */
export const MenuCheck = ({ on, small }: { on?: boolean; small?: boolean }) =>
  <span className={cx(small ? "w-2.5 [&_svg]:size-2.5" : "w-4", "flex-none inline-flex")} aria-hidden="true">{on && <Icon name="check" />}</span>;

/**
 * A text field that opens for typing keeps the keyboard: it takes focus on
 * mount and again over the next frames, because a menu or dialog closing
 * around it puts focus back where it was, and the typed name then ran as
 * shortcuts (scenario run, 2026-10-28). `early()` is true while that can
 * happen, so a blur then isn't the user leaving the field. A key or pointer
 * press ends the hold.
 */
export function useTypingFocus<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const born = useRef(0);
  useEffect(() => {
    born.current = performance.now();
    let n = 0, raf = 0;
    // Once the user presses a key or the pointer, focus is theirs: Down from
    // a plug-in search into its list stays in the list.
    const mine = () => { n = 4; cancelAnimationFrame(raf); };
    const hold = () => {
      const el = ref.current;
      if (el && document.activeElement !== el) el.focus();
      if (++n < 4) raf = requestAnimationFrame(hold);
    };
    hold();
    addEventListener("keydown", mine, true);
    addEventListener("pointerdown", mine, true);
    return () => { mine(); removeEventListener("keydown", mine, true); removeEventListener("pointerdown", mine, true); };
  }, []);
  const early = () => performance.now() - born.current < 300;
  return { ref, early };
}

/**
 * A name that may wrap onto a second line breaks where a word would: between
 * camel-case parts and after - _ . / (AUMatrix|Reverb, Pro-|Q 4), and only
 * mid-word when one part alone is wider than the line (Leo 2026-10-28).
 */
export function nameBreaks(name: string): ReactNode {
  const parts = name.split(/(?<=[a-z\d])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z]{2})|(?<=[-_./])(?=\S)/);
  return parts.length < 2 ? name : parts.flatMap((p, i) => (i ? [<wbr key={i} />, p] : [p]));
}

/** A menu's panel and its rows, as in the right-click menus (ContextMenu.tsx). */
/** Anything that pops up over the page: menus, pop-overs, the Picture window, toasts. */
export const popPanel = "rounded-2 bg-panel text-text outline-none shadow-pop";
export const menuPop = cx("min-w-[220px] p-[5px]", popPanel);
const selectPop = cx("min-w-(--trigger-width)", popPanel);
// Lit under the pointer or by the arrow keys, never just because the menu put focus on a row: a click outside
// (on the ••• that opened it, say) moves focus into the menu as it closes (Leo 2026-10-28).
export const menuItemLit = "data-hovered:bg-accent data-hovered:text-white data-focus-visible:bg-accent data-focus-visible:text-white data-open:bg-accent data-open:text-white";
export const menuItem = "group flex items-center gap-2 text-text text-base pl-1.5 pr-2.5 py-[3px] rounded-1 outline-none cursor-default "
  + menuItemLit + " data-disabled:text-text3";
/** A small pop-up's choices, in its 10 px type. */
const smallItem = "group flex items-center gap-1 text-text text-micro leading-[14px] pl-0.5 pr-1.5 rounded-1 outline-none cursor-default "
  + "data-focused:bg-accent data-focused:text-white data-disabled:text-text3";

export type SelectOption = { id: string; label: string; disabled?: boolean };
// React Aria keys can't be empty; "" (Master, Mic, no choice) travels as this.
const NONE = "\u0000";

/** A pop-up button with our own menu, as on the Mac: the value with up-down
    arrows, the choices in a menu with a check by the current one. `small` is
    the 18 px mixer size. Extra data-* props go on the button. */
export function Select({ value, options, onChange, label, prefix, small, invalid, isDisabled, lazy, className, ...rest }: {
  value: string; options: SelectOption[]; onChange: (v: string) => void; label: string;
  prefix?: ReactNode; small?: boolean; invalid?: boolean; isDisabled?: boolean; className?: string;
  /** Builds the list only while open (many pop-ups on screen, as in the Session mixer); closed, arrow keys don't step it. */
  lazy?: boolean;
  id?: string; name?: string; [data: `data-${string}`]: string | undefined;
}) {
  const key = (v: string) => v || NONE;
  const [open, setOpen] = useState(false);
  if (lazy && !open) options = options.filter((o) => o.id === value);
  return (
    <AriaSelect aria-label={label} selectedKey={key(value)} isDisabled={isDisabled} className={cx("min-w-0", className)}
      onOpenChange={setOpen}
      disabledKeys={options.filter((o) => o.disabled).map((o) => key(o.id))}
      onSelectionChange={(k) => { const v = k === NONE ? "" : String(k); if (v !== value) onChange(v); }}>
      <Button {...rest} className={cx("popup w-full min-w-0 border-0 inline-flex items-center text-left disabled:opacity-40",
        small ? "h-ctl-xs rounded-1 gap-1 pl-1 pr-0.5 bg-ctl text-micro" : "h-ctl rounded-2 gap-1.5 pl-2 pr-1 bg-ctl",
        invalid ? "text-red shadow-[inset_0_0_0_1px_var(--color-red)]" : "text-text")}>
        {prefix}
        {/* Clipped across only: the trimmed text box ends at the baseline, and descenders hang below it. */}
        <SelectValue className={cx("lbl flex-1 whitespace-nowrap", small ? "min-w-0 overflow-x-clip" : "font-medium")} />
        <Icon name="updown" className={cx("flex-none text-text2", small && "scale-75")} />
      </Button>
      {/* As wide as the pop-up button (wider only for a long name) and in its type size (Leo 2026-10-28). */}
      <Popover offset={4} className={cx(selectPop, small ? "p-0.5" : "p-[5px]")}>
        <ListBox className="flex flex-col outline-none max-h-[inherit] overflow-auto">
          {options.map((o) => (
            <ListBoxItem key={key(o.id)} id={key(o.id)} textValue={o.label} className={small ? smallItem : menuItem}>
              {({ isSelected }) => <>
                <MenuCheck on={isSelected} small={small} />
                <span className="flex-1 whitespace-nowrap">{o.label}</span>
              </>}
            </ListBoxItem>
          ))}
        </ListBox>
      </Popover>
    </AriaSelect>
  );
}

const box = "size-3.5 flex-none rounded-2 grid place-items-center shadow-[inset_0_0_0_1px_rgba(255,255,255,0.18)] bg-ctl "
  + "group-data-selected:bg-accent group-data-selected:shadow-none group-data-disabled:opacity-40";

/** Check box with its label, as on the Mac. */
export function Checkbox({ className, children, ...p }: Omit<CheckboxProps, "children" | "className"> & { className?: string; children?: ReactNode;
  [data: `data-${string}`]: string | undefined }) {
  return (
    <AriaCheckbox {...p} className={cx("group inline-flex items-center gap-1.5 cursor-default data-disabled:text-text3", className)}>
      <span className={box} aria-hidden="true">
        <svg viewBox="0 0 10 10" className="icon size-2.5 stroke hidden group-data-selected:block text-white"><path d="M2 5.2 4.2 7.4 8 2.8" /></svg>
      </span>
      {children}
    </AriaCheckbox>
  );
}

export { RadioGroup };
/** Radio button for a RadioGroup; the whole row is the target. */
export function Radio({ className, children, ...p }: Omit<RadioProps, "children" | "className"> & { className?: string; children?: ReactNode;
  [data: `data-${string}`]: string | undefined }) {
  return (
    <AriaRadio {...p} className={cx("group cursor-default", className)}>
      <span className="size-3.5 flex-none rounded-full grid place-items-center bg-ctl shadow-[inset_0_0_0_1px_rgba(255,255,255,0.18)] group-data-selected:bg-accent group-data-selected:shadow-none" aria-hidden="true">
        <span className="size-1.5 rounded-full bg-white hidden group-data-selected:block" />
      </span>
      {children}
    </AriaRadio>
  );
}
export type { RadioGroupProps };
