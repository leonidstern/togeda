// What a headless agent can do with Togeda (./togeda-agent.mjs): the Mac app
// with no window on screen (DAW_HEADLESS), driven through its test driver
// (bridge/src/mac/TestControl.mm, ../app/). Every op takes plain fields and
// answers text or JSON, the same for the CLI, its HTTP server and MCP.
import { copyFileSync, mkdirSync } from "node:fs";
import { basename, dirname, resolve } from "node:path";
import { AppContext } from "../app/page.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let ctx = null;
const page = async () => (ctx ??= await new AppContext().init()).page;

/** The page's own text view (web/src/traced.ts togedaAgent). */
const hook = async (fn) => {
  const p = await page();
  // The project page fills in project() once its song is open.
  await p.waitForFunction(`!!window.togedaAgent && (${fn !== "project"} || !!window.togedaAgent.project())`, undefined, { timeout: 20000 }).catch(() => {});
  return p.evaluate(`window.togedaAgent.${fn}()`);
};

/** A CSS selector as written, else the first visible element with that label or those words (buttons first). */
async function target(p, t) {
  if (/^[.#[]|^[a-z]+\[|^text=|:has-text\(/.test(t)) return t;
  const q = JSON.stringify(t);
  const tries = [`[aria-label=${q}]`, `[title=${q}]`, `button:has-text(${q})`, `[role=button]:has-text(${q})`, `[role=menuitem]:has-text(${q})`, `[role=option]:has-text(${q})`, `text=${q}`];
  const end = Date.now() + 10000;
  for (;;) {
    for (const sel of tries) if ((await p.locator(sel).count().catch(() => 0)) && (await p.locator(sel).first().isVisible().catch(() => false))) return sel;
    if (Date.now() > end) throw new Error(`nothing visible called ${q}: see \`text\` or \`screen\``);
    await sleep(250);
  }
}

/** The menu bar as "File/Export…" paths, each item that can run now (all: the ones that are off too). */
async function menuPaths(all) {
  const out = [];
  const walk = (items, pre) => {
    for (const i of items) {
      if (i === "-" || i.hidden || i.alternate) continue;
      const path = `${pre}/${i.title.split("\t")[0].trim()}`;
      if (i.items) walk(i.items, path);
      else if (i.enabled || all) out.push(path + (i.enabled ? "" : "  (off now)") + (i.checked ? "  ✓" : ""));
    }
  };
  for (const m of await (await page()).menus()) if (m.title) walk(m.items, m.title);
  return out.filter((p) => !/^Edit\/(Writing Tools|AutoFill)\//.test(p)).join("\n");
}

async function status() {
  const p = await page();
  await p.waitForFunction("!!window.togedaAgent?.project()", undefined, { timeout: 15000 }).catch(() => {});
  return p.evaluate(() => ({
    page: location.pathname, project: window.togedaAgent?.project()?.name ?? null,
    playing: window.togedaAgent?.project()?.playing ?? null, dialog: document.querySelector("[role=dialog]")?.getAttribute("aria-label") ?? (document.querySelector("[role=dialog]") ? "open" : null),
  }));
}

/** Waits until the page is on a project (or the given path changes) and its hook answers. */
async function settled(from) {
  const p = await page();
  const end = Date.now() + 30000;
  while (Date.now() < end) {
    const s = await p.evaluate(() => ({ path: location.pathname, ready: !!window.togedaAgent?.project() })).catch(() => null);
    if (s && s.path !== from && s.ready) return status();
    await sleep(250);
  }
  return status();
}

export const OPS = {
  status: { help: "the page, the project's name, whether it plays, an open dialog", run: () => status() },
  menus: { help: "every menu command that can run now, as a path for `do` (all: the ones that are off too)", args: ["all?"], run: ({ all }) => menuPaths(!!all) },
  do: { help: "runs a menu command by its path, as `menus` lists it", args: ["path"], run: async ({ path }) => { await (await page()).menu(path); await sleep(300); return status(); } },
  click: { help: "clicks a button or anything by its label, its words or a CSS selector", args: ["target"], run: async ({ target: t, double }) => { const p = await page(); const sel = await target(p, t); await (double ? p.dblclick(sel, { timeout: 10000 }) : p.click(sel, { timeout: 10000 })); await sleep(200); return status(); } },
  type: { help: "types text where the focus is, key by key", args: ["text"], run: async ({ text }) => { await (await page()).keyboard.type(text); return "typed"; } },
  key: { help: "presses a key or combo, Playwright style: Space, Enter, Escape, Meta+z, Alt+Shift+i", args: ["combo"], run: async ({ combo }) => { await (await page()).keyboard.press(combo); await sleep(150); return status(); } },
  play: { help: "starts playback from the insert line", run: async () => { const s = await status(); if (!s.playing) await (await page()).keyboard.press("Space"); await sleep(400); return status(); } },
  stop: { help: "stops playback", run: async () => { const s = await status(); if (s.playing) await (await page()).keyboard.press("Space"); await sleep(400); return status(); } },
  screen: { help: "what the window shows, as text: regions, words, controls and what the timeline draws", run: () => hook("screen") },
  text: { help: "the words on the page (an open dialog's first), as a person reads them", run: async () => (await page()).evaluate(() => {
    const d = [...document.querySelectorAll("[role=dialog],[role=alertdialog],[role=menu]")].map((e) => `[${e.getAttribute("role")}] ${e.innerText}`);
    return [...d, document.body.innerText].join("\n\n").replace(/\n{3,}/g, "\n\n");
  }) },
  project: { help: "the open project as JSON: tracks, clips, plug-ins, playhead, loop, selection", run: () => hook("project") },
  state: { help: "where things are: view, selection, playhead, counts, the Bridge and the engine", run: () => hook("state") },
  events: { help: "what happened lately, as short lines (the feedback trace)", run: async () => (await hook("events")).join("\n") },
  open: { help: "opens a project folder or .togeda file", args: ["path"], run: async ({ path }) => { const p = await page(); const from = await p.evaluate(() => location.pathname); await p.openFiles([resolve(path)]); return settled(from); } },
  new: { help: "makes a new empty project and opens it", run: async () => { const p = await page(); const from = await p.evaluate(() => location.pathname); await p.menu("File/New Project"); return settled(from); } },
  import: {
    help: "imports audio files (or a .dawproject / AAF) into the open project",
    args: ["files..."],
    run: async ({ files }) => {
      const p = await page();
      const list = (Array.isArray(files) ? files : [files]).map((f) => resolve(f));
      const chooser = p.waitForEvent("filechooser", { timeout: 15000 });
      await p.menu("File/Import/Audio, DAWproject or AAF…");
      await (await chooser).setFiles(list);
      const before = (await hook("project"))?.tracks?.reduce((n, t) => n + t.clips.length, 0) ?? 0;
      for (let i = 0; i < 120; i++) {
        await sleep(500);
        const now = (await hook("project"))?.tracks?.reduce((n, t) => n + t.clips.length, 0) ?? 0;
        if (now > before) return { clips: now, added: now - before };
      }
      return { clips: before, added: 0, note: "nothing new on the timeline after 60 s: see `screen` (a dialog may ask something)" };
    },
  },
  bounce: {
    help: "exports the mix (or stems) of the whole project and says its loudness; out: where to put the file",
    args: ["out?"],
    run: async ({ out, kind = "mix" }) => {
      const p = await page();
      await p.menu("File/Export…");
      await p.click(`[data-group=kind] [data-v=${kind}]`, { timeout: 10000 });
      const got = p.waitForEvent("download", { timeout: 15 * 60000 });
      await p.click("[data-act=go]", { timeout: 10000 });
      const file = await (await got).path();
      await sleep(500);
      const report = await p.evaluate(() => [...document.querySelectorAll("[role=dialog] b")].map((b) => b.parentElement?.innerText ?? "").join("\n").trim());
      let saved = file;
      if (out) { const to = resolve(out.endsWith("/") ? out + basename(file) : out); mkdirSync(dirname(to), { recursive: true }); copyFileSync(file, to); saved = to; }
      await p.keyboard.press("Escape");
      return { file: saved, report };
    },
  },
  shot: { help: "saves a PNG of the window (only when a picture is needed)", args: ["path"], run: async ({ path }) => { await (await page()).call("shot", { path: resolve(path) }); return resolve(path); } },
  eval: { help: "runs JavaScript in the page (an expression or a function body's value) and returns it", args: ["js"], run: async ({ js }) => (await page()).evaluate(`(async () => { return (${js}); })()`) },
};

/** Runs an op by name with its fields. */
export async function run(op, fields = {}) {
  const o = OPS[op];
  if (!o) throw new Error(`no op "${op}"; ops: ${Object.keys(OPS).join(", ")}`);
  return o.run(fields);
}
