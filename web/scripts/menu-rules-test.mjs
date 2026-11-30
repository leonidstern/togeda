// The rules every right-click and ··· menu keeps (src/arrange/menuRules.ts):
// no separator first, last or doubled; a command's entry shows the key set's
// key; no label that names a choice ("Mute or Unmute"); one label per id
// across menus. And a scan of the menu builders for keys typed by hand
// (REAPER's S is Split: a Solo item that shows "S" is wrong there).
// Usage: node web/scripts/menu-rules-test.mjs

import assert from "node:assert/strict";
import { readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/menuRules.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "menuRules.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.menu-rules-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { tidy, menuProblems } = await import(tmp.href);
rmSync(tmp);

let n = 0;
const test = (name, f) => { f(); n++; console.log(`PASS ${name}`); };
const item = (id, label, more = {}) => ({ id, label, ...more });

test("tidy: no separator first, last or next to another, in submenus too", () => {
  const out = tidy(["-", item("a", "A"), "-", "-", { id: "s", label: "S", items: ["-", item("b", "B"), "-"] }, "-"]);
  assert.deepEqual(out.map((e) => (e === "-" ? "-" : e.id)), ["a", "-", "s"]);
  assert.deepEqual(out[2].items.map((e) => e.id), ["b"]);
  assert.deepEqual(tidy(["-", "-"]), []);
});

test("a command's entry shows the key set's key, no other", () => {
  const keyOf = (id) => ({ solo: "⇧S" })[id];
  const isCommand = (id) => id === "solo";
  assert.deepEqual(menuProblems([item("solo", "Solo", { keys: "⇧S" })], { keyOf, isCommand }), []);
  assert.equal(menuProblems([item("solo", "Solo", { keys: "S" })], { keyOf, isCommand }).length, 1);
  assert.equal(menuProblems([item("solo", "Solo")], { keyOf, isCommand }).length, 1, "a missing key too");
  assert.deepEqual(menuProblems([item("here", "Paste Here")], { keyOf, isCommand }), [], "not a command: no key needed");
});

test("labels: no choice-naming words, a real ellipsis, clicks as glyphs", () => {
  const commandLabel = (id) => ({ "clip-mute": "Mute or Unmute Clips" })[id];
  assert.equal(menuProblems([item("clip-mute", "Mute or Unmute Clips")], { commandLabel }).length, 1, "a command's own label shown as it is");
  assert.equal(menuProblems([item("clip-mute", "Mute Clip")], { commandLabel }).length, 0);
  assert.equal(menuProblems([item("csv", "As Markers for Pro Tools, Cubase or Logic (.mid)")]).length, 0, "an or that isn't a choice");
  assert.equal(menuProblems([item("l", "Loop Selection / Loop On or Off")]).length, 1);
  assert.equal(menuProblems([item("p", "Play from “Verse / Chorus”")]).length, 0, "a quoted name may say anything");
  assert.equal(menuProblems([item("r", "Rename...")]).length, 1);
  assert.equal(menuProblems([item("s", "Solo Safe", { keys: "Cmd-click S" })]).length, 1);
  assert.equal(menuProblems([item("x", "X"), item("x", "X again")]).length, 1, "an id twice in one menu");
  assert.equal(menuProblems([item("a", "A"), "-", item("h", "Heading", { header: true })]).length, 1, "a heading with nothing under it");
});

test("one label per id across menus", () => {
  const labels = new Map();
  assert.deepEqual(menuProblems([item("rename-track", "Rename Track…")], { labels }), []);
  assert.deepEqual(menuProblems([item("rename-track", "Rename Track…")], { labels }), []);
  assert.equal(menuProblems([item("rename-track", "Rename…")], { labels }).length, 1);
});

test("menu builders take keys from the key set, never typed by hand", () => {
  const dir = new URL("../src/arrange/", import.meta.url);
  const files = [...readdirSync(dir).map((f) => new URL(f, dir)), ...readdirSync(new URL("ui/", dir)).map((f) => new URL(`ui/${f}`, dir))]
    .filter((u) => /\.tsx?$/.test(u.pathname));
  // Keys that aren't a command's (the same in every key set): the History panel's Option+H, Projects' Delete (Move to Trash).
  const allowed = new Set(["Alt+H", "Delete"]);
  const bad = [];
  for (const u of files) {
    readFileSync(u, "utf8").split("\n").forEach((line, i) => {
      for (const m of line.matchAll(/keys: keyLabel\("([^"]+)"\)/g)) if (!allowed.has(m[1])) bad.push(`${u.pathname.split("/src/")[1]}:${i + 1} ${m[1]}`);
      if (/keys: `[^`]*-click/.test(line)) bad.push(`${u.pathname.split("/src/")[1]}:${i + 1} a click in the key column`);
    });
  }
  assert.deepEqual(bad, [], `hand-typed menu keys:\n${bad.join("\n")}`);
});

console.log(`${n} passed`);
