// Shared controls in the macOS dark look: push buttons, toolbar buttons,
// segmented controls, fields, avatars and sheets. Behaviour (keyboard,
// focus, press, dismiss) comes from React Aria Components.

import type { ReactElement, ReactNode } from "react";
import {
  Button, Dialog, Modal, ModalOverlay, ToggleButton, Tooltip, TooltipTrigger,
  type ButtonProps, type ToggleButtonProps,
} from "react-aria-components";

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

const raised = "shadow-[0_0.5px_1px_rgba(0,0,0,0.4),inset_0_0.5px_0_rgba(255,255,255,0.1)]";

type PushStyle = { primary?: boolean; danger?: boolean; small?: boolean; wide?: boolean };

/** Push button classes, also for links that look like buttons. */
export function pushClass({ primary, danger, small, wide }: PushStyle = {}): string {
  return cx(
    "border-0 rounded-md whitespace-nowrap inline-flex items-center justify-center gap-2 disabled:opacity-40",
    raised,
    small ? "h-ctl-sm px-2 text-[12px]" : "h-ctl px-3",
    primary ? "bg-accent text-white" : cx("bg-ctl-raised", danger ? "text-red" : "text-text"),
    wide && "w-full",
  );
}

export function Push({ primary, danger, small, wide, className, children, ...p }: ButtonProps & PushStyle & { className?: string }) {
  return <Button {...p} className={cx(pushClass({ primary, danger, small, wide }), className)}>{lbl(children)}</Button>;
}

export const toolClass = "h-ctl min-w-8 flex-none border-0 rounded-md bg-transparent text-text px-2 inline-flex items-center justify-center gap-1 whitespace-nowrap hover:bg-white/8";

/** Borderless toolbar button. */
export function Tool({ className, children, ...p }: ButtonProps & { className?: string }) {
  return <Button {...p} className={cx(toolClass, className)}>{lbl(children)}</Button>;
}

/** Toolbar toggle: grey fill while on (aria-pressed). */
export function ToolToggle({ className, children, ...p }: ToggleButtonProps & { className?: string }) {
  return <ToggleButton {...p} className={cx(toolClass, "data-selected:bg-ctl data-selected:hover:bg-ctl", className)}>{lbl(children)}</ToggleButton>;
}

/** Segmented control frame: h-ctl, with h-seg items inside. */
export function Seg({ className, children, ...p }: { className?: string; children: ReactNode; role?: string; "aria-label"?: string; "data-group"?: string }) {
  return <div {...p} className={cx("flex gap-0.5 p-0.5 rounded-[7px] bg-seg", className)}>{children}</div>;
}
export const segItem = "h-seg border-0 rounded-[5px] text-text px-3 flex items-center justify-center";
export const segOn = "bg-sel shadow-[0_1px_1px_rgba(0,0,0,0.3)]";

// Focus shows as a lighter edge, not a blue ring (Leo 2026-10-27).
export const fieldClass = "h-ctl border-0 rounded-md bg-lane text-text px-2 min-w-0 outline-none shadow-[inset_0_0_0_1px_var(--color-seg)] "
  + "focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40";

export function Avatar({ name, color, size = 24, className, title, ring }: { name: string; color: string; size?: number; className?: string; title?: string; ring?: string }) {
  return (
    <span
      title={title}
      className={cx("avatar rounded-full inline-grid place-items-center font-semibold text-ink flex-none", className)}
      style={{ width: size, height: size, fontSize: size <= 22 ? 10 : 11, background: color, ...(ring ? { border: `2px solid ${ring}` } : {}) }}
    >{(name[0] ?? "?").toUpperCase()}</span>
  );
}

/** Centred sheet over a dimmed window (share, sign in, export). */
export function Sheet({ isOpen, onOpenChange, children, id, label, className, dismissable = true }: {
  isOpen: boolean; onOpenChange: (open: boolean) => void; children: ReactNode; id?: string; label: string; className?: string; dismissable?: boolean;
}) {
  return (
    <ModalOverlay isOpen={isOpen} onOpenChange={onOpenChange} isDismissable={dismissable}
      className="fixed inset-0 z-40 grid place-items-center bg-black/45">
      <Modal className="outline-none">
        <Dialog id={id} aria-label={label} className={cx("max-h-[86vh] overflow-auto rounded-xl bg-sheet text-text text-[13px] leading-[1.35] outline-none select-text",
          "shadow-[0_20px_60px_rgba(0,0,0,0.6),inset_0_0_0_1px_rgba(255,255,255,0.08)]", className)}>{children}</Dialog>
      </Modal>
    </ModalOverlay>
  );
}

export const sheetBody = "px-5 pt-[18px] pb-4 flex flex-col gap-3.5";
export const sheetH2 = "m-0 text-[15px] font-semibold";
export const sheetH3 = "m-0 mb-1.5 text-[11px] font-semibold text-text2";

/** Help tag shown on hover or keyboard focus (in place of a title attribute). */
export function Tip({ text, children }: { text: string; children: ReactElement }) {
  return (
    <TooltipTrigger delay={450} closeDelay={0}>
      {children}
      <Tooltip offset={6} className="z-50 max-w-64 rounded-[5px] bg-[#3a3a3c] text-text text-[11px] px-2 py-1 shadow-[0_4px_14px_rgba(0,0,0,0.5),inset_0_0_0_0.5px_rgba(255,255,255,0.12)] pointer-events-none">
        {text}
      </Tooltip>
    </TooltipTrigger>
  );
}
