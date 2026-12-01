// Keyboard shortcuts (src/arrange/keys.ts and the command list in main.tsx):
// no two commands share a key on the Mac or on Windows, the Mac's Control key
// is its own key (Pro Tools' Control+E doesn't split), keypad keys are not
// the main row's, and the labels read as each platform writes them. All six key
// sets (Pro Tools, Live, Logic) are checked.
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
// The Togeda app's copy of the keys (src/arrange/appKeys.ts, native/plugin_host/Keys.h).
const appSrc = readFileSync(new URL("../src/arrange/appKeys.ts", import.meta.url), "utf8");
const appKeys = await (async () => {
  const { code: c } = await transformWithEsbuild(appSrc, "appKeys.ts", { loader: "ts", format: "esm" });
  const tmp = new URL("./.keys-test-app.mjs", import.meta.url);
  writeFileSync(tmp, c);
  try { return await import(tmp.href); } finally { rmSync(tmp); }
})();
ok("App: modifiers in the app's order", appKeys.appCombos("Shift+Alt+Mod+L")[0] === "Mod+Alt+Shift+L", appKeys.appCombos("Shift+Alt+Mod+L")[0]);
ok("App: ? is Shift+/", appKeys.appCombos("?")[0] === "Shift+/");
ok("App: = with or without Shift", appKeys.appCombos("Mod+=").join(" ") === "Mod+= Mod+Shift+=");
ok("App: an App Shortcuts key wins", appKeys.withUserKeys(["Space", "Num0"], "play", { play: "F5" }).join() === "F5"
  && appKeys.withUserKeys(["F5", "Mod+F5"], "other", { play: "F5" }).join() === "Mod+F5");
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

// Keys named in keys.ts (QoL packages 1 and 2, Leo 2026-10-29).
ok("Mac: Go to Next Comment is Control+Option+.", mac.matches(ev("Period", { ctrl: true, alt: true }), mac.COMMENT_NEXT));
ok("Windows: Go to Next Comment is Ctrl+Alt+.", win.matches(ev("Period", { ctrl: true, alt: true }), win.COMMENT_NEXT));
ok("Mac: Import Tracks is Option+Shift+I (Pro Tools' Import Session Data)", mac.matches(ev("KeyI", { alt: true, shift: true }), mac.IMPORT_TRACKS));
ok("Windows: Import Tracks is Alt+Shift+I", win.matches(ev("KeyI", { alt: true, shift: true }), win.IMPORT_TRACKS));

// The command list: every combo belongs to one command, on each platform.
const main = readFileSync(new URL("../src/arrange/main.tsx", import.meta.url), "utf8");
const block = main.slice(main.indexOf("commands.push("), main.indexOf("// ---------- Keyboard ----------"));
const strings = (s) => [...s.matchAll(/"([^"]*)"/g)].map((m) => m[1]);
/** The keys of one command line for a platform: keys: [..], keys: isMac ? [..] : [..], [isMac ? "a" : "b", ..]. */
function keysOf(line, isMac) {
  // A key named in keys.ts (keys: [COMMENT_NEXT]) is read as its combo on that platform.
  const consts = isMac ? mac : win;
  line = line.replace(/keys: \[([A-Z][A-Z_]*(?:, [A-Z][A-Z_]*)*)\]/, (all, names) =>
    names.split(", ").every((n) => typeof consts[n] === "string") ? `keys: [${names.split(", ").map((n) => JSON.stringify(consts[n])).join(", ")}]` : all);
  const list = String.raw`\[(?:[^\]"]|"[^"]*")*\]`; // a "]" inside quotes (Cmd+]) doesn't end it
  const m = line.match(new RegExp(String.raw`keys: (isMac \? (${list}) : (${list})|\[((?:[^\]"]|"[^"]*")*)\])`));
  if (!m) return null;
  if (m[2]) return strings(isMac ? m[2] : m[3]);
  const body = m[4].replace(/isMac \? "([^"]*)" : "([^"]*)"/g, (_, a, b) => `"${isMac ? a : b}"`);
  return strings(body);
}
// The other key sets: LIVE_KEYS and LOGIC_KEYS in main.tsx, "id": [..] or "id": isMac ? [..] : [..] per line, over the Pro Tools keys.
const setMap = (name, isMac) => {
  const from = main.indexOf(`const ${name}`);
  const text = main.slice(from, main.indexOf("\n};", from));
  return new Map(text.split("\n").map((l) => [l.match(/^\s*"([\w-]+)": /)?.[1], keysOf(l.replace(/^(\s*"[\w-]+"): /, "keys: "), isMac)]).filter(([id, k]) => id && k));
};
ok("the Live set moves the view to Tab", setMap("LIVE_KEYS", true).get("view")?.[0] === "Tab");
ok("the Logic set puts the loop on C and Session View on Option+V", setMap("LOGIC_KEYS", true).get("loop")?.[0] === "C" && setMap("LOGIC_KEYS", false).get("view")?.[0] === "Alt+V");
const norm = (k) => k.split("+").length > 1 ? [...k.split("+").slice(0, -1).sort(), k.split("+").pop()].join("+") : k;
for (const isMac of [true, false]) {
  const os = isMac ? "Mac" : "Windows";
  const pt = new Map();
  for (const line of block.split("\n")) {
    const id = line.match(/id: "([^"]+)"/)?.[1];
    if (!id) continue;
    if (/^\s*\.\.\.\(isMac \?/.test(line) && !isMac) continue; // Mac-only commands
    const keys = keysOf(line, isMac);
    if (keys) pt.set(id, keys);
    else if (line.includes("keys:")) ok(`${os}: the keys of ${id} can be read`, false, line.trim());
  }
  const sets = [["Pro Tools", pt]];
  for (const [set, name] of [["Live", "LIVE_KEYS"], ["Logic", "LOGIC_KEYS"]]) {
    const over = setMap(name, isMac);
    for (const id of over.keys()) if (!pt.has(id)) ok(`${set} set: ${id} is a command`, false);
    sets.push([set, new Map([...pt].map(([id, k]) => [id, over.get(id) ?? k]))]);
  }
  for (const [set, keysById] of sets) {
    const owner = new Map();
    let n = 0;
    for (const [id, keys] of keysById) {
      for (const k of keys) {
        n++;
        if (owner.has(norm(k))) ok(`${os} ${set}: ${k} belongs to one command`, false, `${owner.get(norm(k))} and ${id}`);
        owner.set(norm(k), id);
      }
    }
    if (isMac) {
      // The app's key map: each key a command's, and the key as the page would see it pressed matches it.
      const appOwner = new Map();
      for (const [id, keys] of keysById)
        for (const k of keys) {
          if (k === "?") continue; // wherever the layout puts it
          if (!mac.matches(appKeys.fakeKey(k), k)) ok(`App ${set}: ${k} pressed matches itself`, false, id);
          for (const a of appKeys.appCombos(k)) {
            if (appOwner.has(a) && appOwner.get(a) !== id) ok(`App ${set}: ${a} belongs to one command`, false, `${appOwner.get(a)} and ${id}`);
            appOwner.set(a, id);
          }
        }
      ok(`App ${set}: ${appOwner.size} keys in the app's words`, true);
    }
    // Add Comment (collab.ts) and History are keys too: C, or Shift+C in the Logic set.
    for (const [k, id] of [[set === "Logic" ? "Shift+C" : "C", "add-comment"], ["Alt+H", "history"]]) {
      if (owner.has(norm(k))) ok(`${os} ${set}: ${k} belongs to one command`, false, `${owner.get(norm(k))} and ${id}`);
    }
    ok(`${os} ${set}: ${n} keys, no clashes`, n > 60);
    // Keys a web page never gets, or that Windows itself takes.
    const reserved = isMac ? ["Mod+N", "Mod+T", "Mod+W", "Mod+Q", "Mod+H", "Mod+M", "Mod+Space", "Mod+Tab", "Mod+Shift+N", "Mod+Shift+T"]
      : ["Mod+N", "Mod+T", "Mod+W", "Mod+Tab", "Alt+Tab", "Mod+Shift+N", "Mod+Shift+T", "Alt+F4", "Shift+Alt+Tab", "Alt+Shift+Tab", "Mod+PageUp", "Mod+PageDown", "F5", "Mod+R", "Mod+Shift+R"];
    const taken = reserved.filter((k) => owner.has(norm(k)));
    ok(`${os} ${set}: no key the browser or the system keeps`, !taken.length, taken.join(", "));
    // The Togeda window's project tabs on a Mac (native/old_app/mac/App.mm, Leo 2026-11-30): its menu bar runs these.
    if (isMac) {
      const tabKeys = ["Mod+Shift+W", "Ctl+Tab", "Ctl+Shift+Tab", ...[1, 2, 3, 4, 5, 6, 7, 8].map((n) => `Mod+${n}`)];
      const tabTaken = tabKeys.filter((k) => owner.has(norm(k)));
      ok(`${os} ${set}: no key the window's tabs take`, !tabTaken.length, tabTaken.join(", "));
    }
  }
}

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all keys checks passed");
