// No browser menu on the app's own surfaces, as in a desktop app (C4): our
// own right-click menus stand in for it. Text fields keep theirs for copy
// and paste; Inspect Element stays in the browser's menu bar.

const TEXT = "textarea, [contenteditable=true], input:not([type=range]):not([type=checkbox]):not([type=color]):not([type=button])";

export function blockNativeMenu() {
  addEventListener("contextmenu", (ev) => {
    if (!(ev.target as HTMLElement).closest?.(TEXT)) ev.preventDefault();
  });
}

/** True for a text field, where the browser's own menu stays. */
export const inTextField = (el: EventTarget | null) => !!(el as HTMLElement | null)?.closest?.(TEXT);
