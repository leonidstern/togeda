// Keyboard shortcuts (src/arrange/keys.ts and the command list in main.tsx):
// no two commands share a key on the Mac or on Windows, the Mac's Control key
// is its own key (Pro Tools' Control+E doesn't split), keypad keys are not
// the main row's, and the labels read as each platform writes them.
// Usage: node web/scripts/keys-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

let failed = 0;
const ok = (name, pass, detail = "") => { console.log(`${pass ? "ok  " : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`); if (!pass) failed++; };

const src = readFileSync(new URL("../src/arrange/keys.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "keys.ts", { loader: "ts", format: "esm" });
const load = async (mac) => {
  const tmp = new URL(`./.keys-test-${mac ? "mac" : "win"}.mjs`, import.meta.url);
  writeFileSync(tmp, code.replace("/Mac|iPhone|iPad/.test(navigator.platform)", String(mac)));
  try { return await import(tmp.href); } finally { rmSync(tmp); }
};
const mac = await load(true), win = await load(false);
const ev = (code, m = {}) => ({ code, key: m.key ?? "", metaKey: !!m.meta, ctrlKey: !!m.ctrl, altKey: !!m.alt, shiftKey: !!m.shift });

// Modifiers
ok("Mac: Cmd+E is Mod+E", mac.matches(ev("KeyE", { meta: true }), "Mod+E"));
ok("Mac: Control+E is not Mod+E (Pro Tools' Zoom Toggle)", !mac.matches(ev("KeyE", { ctrl: true }), "Mod+E"));
ok("Mac: Control+E is Ctl+E", mac.matches(ev("KeyE", { ctrl: true }), "Ctl+E"));
ok("Mac: Control+Cmd+] is Ctl+Mod+]", mac.matches(ev("BracketRight", { ctrl: true, meta: true }), "Ctl+Mod+]"));
ok("Windows: Ctrl+E is Mod+E", win.matches(ev("KeyE", { ctrl: true }), "Mod+E"));
ok("Windows: the Windows key + E is not Mod+E", !win.matches(ev("KeyE", { meta: true }), "Mod+E"));
ok("Shift is exact: Shift+S is not S", !mac.matches(ev("KeyS", { shift: true }), "S") && mac.matches(ev("KeyS", { shift: true }), "Shift+S"));
ok("Cmd+= also takes Cmd+Shift+= (one key)", mac.matches(ev("Equal", { meta: true, shift: true }), "Mod+="));

// Physical keys
ok("Letters by physical key: Option+D on a Mac types ∂", mac.matches(ev("KeyD", { alt: true, key: "∂" }), "Alt+D"));
ok("Keypad Enter is not Return", !mac.matches(ev("NumpadEnter"), "Return") && mac.matches(ev("NumpadEnter"), "NumEnter"));
ok("Keypad + is not =", !mac.matches(ev("NumpadAdd"), "=") && mac.matches(ev("NumpadAdd"), "NumAdd"));
ok("Keypad 0 is Num0, not 0", mac.matches(ev("Numpad0"), "Num0") && !mac.matches(ev("Numpad0"), "0"));
ok("Tab and Shift+Tab", mac.matches(ev("Tab"), "Tab") && mac.matches(ev("Tab", { shift: true }), "Shift+Tab") && !mac.matches(ev("Tab", { shift: true }), "Tab"));

// Labels
const labels = [[mac, "Ctl+Shift+ArrowUp", "⌃⇧↑"], [mac, "Ctl+Mod+]", "⌃⌘]"], [mac, "Mod+Alt+B", "⌥⌘B"], [mac, "Mod+=", "⌘="], [mac, "NumEnter", "Keypad Enter"],
  [win, "Mod+Alt+B", "Ctrl+Alt+B"], [win, "Mod+Shift+ArrowUp", "Ctrl+Shift+↑"], [win, "Num4", "Keypad 4"], [win, "Alt+Shift+D", "Alt+Shift+D"]];
for (const [k, combo, want] of labels) ok(`${k === mac ? "Mac" : "Windows"} label ${combo}`, k.keyLabel(combo) === want, k.keyLabel(combo));

// The command list: every combo belongs to one command, on each platform.
const main = readFileSync(new URL("../src/arrange/main.tsx", import.meta.url), "utf8");
const block = main.slice(main.indexOf("commands.push("), main.indexOf("// ---------- Keyboard ----------"));
const strings = (s) => [...s.matchAll(/"([^"]*)"/g)].map((m) => m[1]);
/** The keys of one command line for a platform: keys: [..], keys: isMac ? [..] : [..], [isMac ? "a" : "b", ..]. */
function keysOf(line, isMac) {
  const m = line.match(/keys: (isMac \? (\[[^\]]*\]) : (\[[^\]]*\])|\[((?:[^\]"]|"[^"]*")*)\])/);
  if (!m) return null;
  if (m[2]) return strings(isMac ? m[2] : m[3]);
  const body = m[4].replace(/isMac \? "([^"]*)" : "([^"]*)"/g, (_, a, b) => `"${isMac ? a : b}"`);
  return strings(body);
}
for (const isMac of [true, false]) {
  const owner = new Map();
  let n = 0;
  for (const line of block.split("\n")) {
    const id = line.match(/id: "([^"]+)"/)?.[1];
    if (!id) continue;
    if (/^\s*\.\.\.\(isMac \?/.test(line) && !isMac) continue; // Mac-only commands
    const keys = keysOf(line, isMac);
    if (!keys) continue;
    for (const k of keys) {
      n++;
      const norm = k.split("+").length > 1 ? [...k.split("+").slice(0, -1).sort(), k.split("+").pop()].join("+") : k;
      if (owner.has(norm)) ok(`${isMac ? "Mac" : "Windows"}: ${k} belongs to one command`, false, `${owner.get(norm)} and ${id}`);
      owner.set(norm, id);
    }
  }
  ok(`${isMac ? "Mac" : "Windows"}: ${n} keys, no clashes`, n > 60);
  // Keys a web page never gets, or that Windows itself takes.
  const reserved = isMac ? ["Mod+N", "Mod+T", "Mod+W", "Mod+Q", "Mod+H", "Mod+M", "Mod+Space", "Mod+Tab", "Mod+Shift+N", "Mod+Shift+T"]
    : ["Mod+N", "Mod+T", "Mod+W", "Mod+Tab", "Alt+Tab", "Mod+Shift+N", "Mod+Shift+T", "Alt+F4", "Shift+Alt+Tab", "Alt+Shift+Tab"];
  const taken = reserved.filter((k) => owner.has([...k.split("+").slice(0, -1).sort(), k.split("+").pop()].join("+")));
  ok(`${isMac ? "Mac" : "Windows"}: no key the browser or the system keeps`, !taken.length, taken.join(", "));
}

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all keys checks passed");
