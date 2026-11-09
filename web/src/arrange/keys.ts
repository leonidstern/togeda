// Key combos for the arrangement's commands (PUX section 14): one string per
// combo, such as "Mod+E", "Alt+1" or "Shift+ArrowLeft". Mod is Cmd on a Mac
// and Ctrl elsewhere; Ctl is the Mac's Control key, its own key as in Pro
// Tools (Ctl+E zooms, it doesn't split). Letters and digits match by physical
// key, so Alt+1 still matches on a Mac, where it types "¡". The keypad has
// its own names (Num0, NumEnter, NumAdd), as in Pro Tools' Transport mode.

export const isMac = /Mac|iPhone|iPad/.test(navigator.platform);
/** Go to Next / Previous Comment (Leo 2026-10-29): Control+Option on a Mac, Ctrl+Alt on Windows. */
export const COMMENT_NEXT = isMac ? "Ctl+Alt+." : "Mod+Alt+.";
/** Import Tracks… (Pro Tools' Import Session Data, Option+Shift+I): tracks from another project. */
export const IMPORT_TRACKS = "Alt+Shift+I";
export const COMMENT_PREV = isMac ? "Ctl+Alt+," : "Mod+Alt+,";

export type Command = {
  id: string;
  label: string;
  group: "Transport" | "Edit" | "Tracks" | "View";
  keys: string[];
  run: () => void;
  enabled?: () => boolean;
  /** How the shortcut sheet writes the keys, when listing them all is too long ("1 to 9"). */
  keyText?: string;
  /** Also runs while the user can only view (zoom, transport, selection). */
  viewer?: boolean;
  /** What Undo calls the step the command makes, when the label won't do ("Paste at Playhead": "Paste"). */
  step?: string;
  /** The label in menus, when `label` names a choice ("Snap On or Off" is "Snap to Grid"); a function when it flips (Show/Hide). */
  menuLabel?: string | (() => string);
  /** A setting's state, for a check mark in menus (property words and one-of-N picks; never a verb). */
  checked?: () => boolean;
};
/** A command's words in a menu. */
export const menuLabel = (c: Command): string => (typeof c.menuLabel === "function" ? c.menuLabel() : c.menuLabel) ?? c.label;

const CODES: Record<string, string[]> = {
  Delete: ["Delete", "Backspace"], Return: ["Enter"], Space: ["Space"],
  ",": ["Comma"], ".": ["Period"], "/": ["Slash"], "'": ["Quote"], "=": ["Equal"], "-": ["Minus"], "[": ["BracketLeft"], "]": ["BracketRight"], ";": ["Semicolon"],
  NumEnter: ["NumpadEnter"], NumAdd: ["NumpadAdd"], NumSub: ["NumpadSubtract"], NumDiv: ["NumpadDivide"], NumMul: ["NumpadMultiply"], NumEq: ["NumpadEqual"],
};

function code(key: string): string[] {
  if (CODES[key]) return CODES[key];
  if (/^[A-Z]$/.test(key)) return [`Key${key}`];
  if (/^[0-9]$/.test(key)) return [`Digit${key}`];
  if (/^Num[0-9]$/.test(key)) return [`Numpad${key[3]}`];
  return [key]; // Home, Escape, ArrowLeft, F9 ...
}

export function matches(ev: KeyboardEvent, combo: string): boolean {
  const parts = combo.split("+");
  const key = parts.pop() || "+";
  const mod = parts.includes("Mod"), ctl = parts.includes("Ctl"), alt = parts.includes("Alt"), shift = parts.includes("Shift");
  if (isMac ? ev.metaKey !== mod || ev.ctrlKey !== ctl : ev.ctrlKey !== mod || ev.metaKey || ctl) return false;
  if (ev.altKey !== alt) return false;
  if (key === "?") return ev.key === "?"; // wherever the layout puts it
  if (ev.shiftKey !== shift && key !== "=") return false; // Cmd+= and Cmd++ are one key
  return code(key).includes(ev.code);
}

const NAMES: Record<string, string> = {
  ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Delete: isMac ? "⌫" : "Delete",
  Return: isMac ? "↩" : "Enter", Escape: "Esc", Space: "Space", NumEnter: "Keypad Enter", NumAdd: "Keypad +", NumSub: "Keypad −", NumDiv: "Keypad /",
  NumMul: "Keypad *", NumEq: "Keypad =", PageUp: "Page Up", PageDown: "Page Down",
};
// The Keyboard Shortcuts sheet spells out punctuation, which is easy to miss
// on its own ("Back One Bar  ,"); with a modifier only the apostrophe ("⌥'").
const WORDS: Record<string, string> = {
  ",": "Comma", ".": "Period", "/": "Slash", "'": "Apostrophe", ";": "Semicolon", "=": "Equals", "-": "Minus",
  "[": "Left Bracket", "]": "Right Bracket", "\\": "Backslash", "`": "Backtick",
};

/** The modifier's name in prose: "Option-drag" on a Mac, "Alt-drag" elsewhere. */
export const ALT = isMac ? "Option" : "Alt";
/** How to open a context menu, in prose. */
export const RIGHT_CLICK = isMac ? "Control-click" : "right-click";

/** How a combo is shown in menus and the shortcut sheet: ⌘⇧E on a Mac, Ctrl+Shift+E elsewhere.
 *  words spells out punctuation, for the sheet. */
export function keyLabel(combo: string, words = false): string {
  const parts = combo.split("+");
  const key = parts.pop() || "+";
  const name = (words && (!parts.length || key === "'") && WORDS[key]) || (NAMES[key] ?? (/^Num[0-9]$/.test(key) ? `Keypad ${key[3]}` : key));
  if (isMac) return `${parts.includes("Ctl") ? "⌃" : ""}${parts.includes("Alt") ? "⌥" : ""}${parts.includes("Shift") ? "⇧" : ""}${parts.includes("Mod") ? "⌘" : ""}${name}`;
  // Windows order: Ctrl, Alt, Shift, then the key.
  return [parts.includes("Mod") && "Ctrl", parts.includes("Alt") && "Alt", parts.includes("Shift") && "Shift", name].filter(Boolean).join("+");
}

/** A command's first key as the menus write it, in the key set in use ("" when it has none). */
export const keyOf = (commands: Command[], id: string) => {
  const k = commands.find((c) => c.id === id)?.keys[0];
  return k ? keyLabel(k) : "";
};
