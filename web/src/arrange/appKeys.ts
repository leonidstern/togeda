// Keys in the Togeda app (Leo 2026-11-30, "make shortcuts desktop native as well", recs 1, 2, 3 and 5 of the
// native keys page). The page keeps its keys; the app gets a copy so it can act without waiting for the page:
// the key map of the key set in use (combo: command id), which of Play's keys the page leaves to it right now,
// and where Play would start. The app plays and stops Native itself on Play's keys (then tells the page), runs
// Togeda's keys pressed in plug-in windows, and hands back keys set in System Settings › Keyboard › App Shortcuts
// for Togeda's menu items (native/old_app/mac/App.mm "Keys in the app", Keys.h).

import type { Command } from "./keys";

/**
 * A combo in the app's words (native/plugin_host/Keys.h): the modifiers always in the order Mod, Ctl, Alt, Shift.
 * "?" is Shift+/ (a US keyboard's place); "=" matches with or without Shift, as on the page.
 */
export function appCombos(combo: string): string[] {
  const parts = combo.split("+");
  let key = parts.pop() || "+";
  let shift = parts.includes("Shift");
  if (key === "?") { key = "/"; shift = true; }
  const one = (s: boolean) => [...(["Mod", "Ctl", "Alt"] as const).filter((p) => parts.includes(p)), ...(s ? ["Shift"] : []), key].join("+");
  return key === "=" ? [one(false), one(true)] : [one(shift)];
}

/** Every key of every command, as [combo, command id] in the app's words; the first command with a key keeps it, as on the page. */
export function keyMapOf(commands: Command[]): [string, string][] {
  const seen = new Set<string>(), out: [string, string][] = [];
  for (const c of commands)
    for (const k of c.keys)
      for (const a of appCombos(k)) if (!seen.has(a)) { seen.add(a); out.push([a, c.id]); }
  return out;
}

const KEY_OF: Record<string, [string, string]> = {
  Space: [" ", "Space"], Return: ["Enter", "Enter"], Delete: ["Backspace", "Backspace"], Escape: ["Escape", "Escape"], Tab: ["Tab", "Tab"],
  NumEnter: ["Enter", "NumpadEnter"], NumAdd: ["+", "NumpadAdd"], NumSub: ["-", "NumpadSubtract"], NumMul: ["*", "NumpadMultiply"],
  NumDiv: ["/", "NumpadDivide"], NumEq: ["=", "NumpadEqual"],
  ",": [",", "Comma"], ".": [".", "Period"], "/": ["/", "Slash"], "'": ["'", "Quote"], "=": ["=", "Equal"], "-": ["-", "Minus"],
  "[": ["[", "BracketLeft"], "]": ["]", "BracketRight"], ";": [";", "Semicolon"],
};
/** A key press as a KeyboardEvent would carry it, for asking the page's checks (keysTaken) whether a key is free now. */
export function fakeKey(combo: string): Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"> {
  const parts = combo.split("+");
  const name = parts.pop() || "+";
  let [key, code] = KEY_OF[name] ?? [name, name];
  if (/^[A-Z]$/.test(name)) [key, code] = [name.toLowerCase(), `Key${name}`];
  else if (/^[0-9]$/.test(name)) [key, code] = [name, `Digit${name}`];
  else if (/^Num[0-9]$/.test(name)) [key, code] = [name[3], `Numpad${name[3]}`];
  return { key, code, metaKey: parts.includes("Mod"), ctrlKey: parts.includes("Ctl"), altKey: parts.includes("Alt"), shiftKey: parts.includes("Shift") };
}

/**
 * The key set's keys with App Shortcuts' on top: a command the person gave a key there has only that key (as a
 * Mac menu item does), and no other command keeps it.
 */
export function withUserKeys(keys: string[], id: string, user: Record<string, string>): string[] {
  if (user[id]) return [user[id]];
  const taken = new Set(Object.values(user));
  return taken.size ? keys.filter((k) => !appCombos(k).some((a) => taken.has(a))) : keys;
}
