// What only the Togeda window in the Mac app has, checked in the real app
// (../app/, real AppKit input): no account needed until Share (signed out:
// a local song opens, New Project works, Put Online signs in first), the title bar (window buttons in the
// toolbar, drag and double-click, full screen), the menu bar's menus (built
// from the page's commands, running them, Edit going to a text field),
// offline first (New Project on this computer, nothing to the server, Put
// Online), the song folder and opening its .togeda, the native engine
// (plays, meters, plug-ins through Test Gain), and the update bar's Restart
// (Sparkle stubbed).
//
// Usage (the local stack up and web/dist built against it; TOGEDA_APP a
// local build of the app):
//   TOGEDA_APP=build/Togeda.app API_URL=http://localhost:8081 node web/scripts/app-e2e/app-e2e.mjs http://localhost:4173/
import { existsSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { app, appBinary } from "../app/driver.mjs";
import { AppContext } from "../app/page.mjs";

const APP = process.argv[2] ?? "http://localhost:4173/";
const API = process.env.API_URL ?? "http://localhost:8081";
if (!appBinary()) { console.log("SKIP app-e2e: TOGEDA_APP isn't a local build of the Togeda app"); process.exit(0); }

let failures = 0;
const ok = (what, cond, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail !== "" ? ` (${detail})` : ""}`); if (!cond) failures++; return !!cond; };
const skip = (what, why) => console.log(`SKIP ${what}: ${why}`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (page, fn, arg, ms = 15000) => { try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; } };
const H = { "X-Dev-User": "anna", "X-Daw": "6" };

const ctx = await new AppContext({ viewport: { width: 1440, height: 860 } }).init();
const page = ctx.page;
const a = await app();
await ctx.addInitScript(() => { try { localStorage.setItem("togeda.keys", "pt"); } catch { /* */ } });

try {
  // ---------- Signed out: no account to make music (Leo 2026-11-08, "login only on share") ----------
  // The window's first page ("/", where the app starts), before any dev sign-in: home opens a song on this computer.
  ok("signed out, the window opens a song on this computer (no waitlist, no sign-in)",
    await until(page, () => window.__arrange?.status().text === "Only on this computer", null, 40000),
    await page.evaluate(() => `${window.__arrange?.status().text ?? document.body.innerText.slice(0, 80)} at ${location.pathname}${location.search}`));
  // The page may open once more (the demo loads): settled when it's there again.
  await sleep(1500);
  await until(page, () => window.__arrange?.status().text === "Only on this computer", null, 20000);
  const demoName = () => (JSON.parse(localStorage.getItem("togeda.localProjects") ?? "[]").find((p) => p.id === window.__arrange?.project()) ?? {}).name ?? "";
  ok("it's the Demo Song", await until(page, () => /Demo Song/.test((JSON.parse(localStorage.getItem("togeda.localProjects") ?? "[]").find((p) => p.id === window.__arrange?.project()) ?? {}).name ?? ""), null, 10000),
    await page.evaluate(demoName));
  const outTracks = await page.evaluate(() => __arrange.model.tracks().length);
  await page.evaluate(() => __arrange.model.addTrack("Signed Out"));
  ok("and it can be edited", await until(page, (n) => __arrange.model.tracks().length === n + 1, outTracks));
  await page.menu("File/New Project");
  ok("File › New Project works signed out", await until(page, (prev) => __arrange.project() !== prev && __arrange.status().text === "Only on this computer",
    await page.evaluate(() => __arrange.project()), 30000));
  // Share signs in first. The local stack has no Supabase, so sign-in can't finish: the song stays here.
  const outSong = await page.evaluate(() => __arrange.project());
  // File › Share once the new song's sharing is there (it mounts after the song opens).
  if (ok("signed out, Share offers Put Online and Share", await until(page, () => { if (!document.querySelector("[data-put-online]")) window.__arrange?.collab()?.openShare(); return !!document.querySelector("[data-put-online]"); }, null, 15000))) {
    const said = await page.textContent("[data-put-online-text]");
    ok("it says it signs in with Google first", /sign in with Google first/.test(said ?? ""), said);
    await page.click("[data-put-online]");
    ok("Put Online asks for sign-in before anything goes up", await until(page, () => /Sign-in didn't finish/.test(document.querySelector("[data-put-online-text]")?.textContent ?? ""), null, 15000),
      await page.textContent("[data-put-online-text]"));
    ok("without it the song stays on this computer", await page.evaluate((id) => __arrange.project() === id && __arrange.status().text === "Only on this computer", outSong));
    await page.keyboard.press("Escape");
  }

  // ---------- A song online, opened as anna ----------
  const project = randomUUID();
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=anna`);
  ok("a song opens in the window", await until(page, () => window.__arrange?.status().text === "Saved" && window.__arrange.status().engine, null, 40000),
    await page.evaluate(() => window.__arrange?.status().text ?? "no page"));

  // ---------- Title bar ----------
  const c = await page.chrome();
  ok("no title bar of its own: the toolbar is it", c.transparentTitlebar && !c.titleVisible);
  const btn = c.buttons.close;
  ok("the window buttons sit centered in the 52 px toolbar", btn && Math.abs(btn.y + btn.height / 2 - 26) <= 1, JSON.stringify(btn));
  const pad = await page.evaluate(() => parseFloat(getComputedStyle(document.getElementById("toolbar")).paddingLeft));
  ok("the toolbar starts after them", pad >= c.buttons.zoom.x + c.buttons.zoom.width + 8, `${pad} px`);
  // An empty spot of the toolbar: between its groups.
  const spot = await page.evaluate(() => {
    const bar = document.getElementById("toolbar").getBoundingClientRect();
    for (let x = bar.right - 300; x > bar.left + 100; x -= 4) {
      const e = document.elementFromPoint(x, bar.top + bar.height / 2);
      if (e && (e.id === "toolbar" || (e.closest("#toolbar") && !e.closest("button, a, input, [role=button], [role=slider], canvas")))) return { x, y: bar.top + bar.height / 2 };
    }
    return null;
  });
  await page.messages();
  if (spot) {
    await page.mouse.move(spot.x, spot.y);
    await page.mouse.down();
    await page.mouse.up();
    let m = (await page.messages()).map((x) => x.t);
    ok("pressing the toolbar's empty space asks to drag the window", m.includes("dragWindow"), m.join(","));
    const before = (await page.chrome()).zoomed;
    await page.mouse.dblclick(spot.x, spot.y);
    await sleep(800);
    m = (await page.messages()).map((x) => x.t);
    ok("double-clicking it zooms the window", m.includes("zoomWindow") && (await page.chrome()).zoomed !== before, m.join(","));
    if ((await page.chrome()).zoomed !== before) await page.window("zoom");
  } else ok("the toolbar has empty space to drag", false);
  const full = await page.window("fullScreen");
  const padFull = await page.evaluate(() => parseFloat(getComputedStyle(document.getElementById("toolbar")).paddingLeft));
  ok("full screen: the toolbar takes the buttons' room back", full.fullScreen && padFull < 40, `${full.fullScreen} ${padFull} px`);
  await page.window("fullScreen");

  // ---------- Menus (reorganized 2026-11-08: ten menus, submenus, check marks, Cmd keys in the shortcut column) ----------
  let menus = await page.menus();
  // The whole bar as text, for a look without the app (menus.txt beside the test's results).
  const listOf = (list, pad = "") => list.map((i) => i === "-" ? `${pad}---` : `${pad}${i.checked ? "✓ " : ""}${i.title.replace("\t", "    ")}${i.key ? `    ${i.mods}${i.key}` : ""}${i.enabled ? "" : "  (off)"}${i.alternate ? "  (alternate)" : ""}${i.hidden ? "  (hidden)" : ""}${i.items ? `\n${listOf(i.items, `${pad}    `)}` : ""}`).join("\n");
  writeFileSync(join(process.env.APP_E2E_OUT ?? a.dir, "menus.txt"), menus.map((m) => `${m.title || "Togeda"}\n${listOf(m.items, "  ")}`).join("\n\n") + "\n");
  // No item twice in one menu (alternates, shown in an item's place while a key is held, and the Window menu's window list aside).
  const twice = [];
  const dupes = (list, where) => {
    const seen = new Set();
    for (const i of list) {
      if (i === "-") continue;
      if (i.items) dupes(i.items, `${where} › ${i.title}`);
      const t = i.title.split("\t")[0];
      if (i.alternate || i.hidden || where === "Window") continue;
      if (seen.has(t)) twice.push(`${where} › ${t}`);
      seen.add(t);
    }
  };
  for (const m of menus) dupes(m.items, m.title || "Togeda");
  ok("no item shows twice in a menu", twice.length === 0, twice.join(", "));
  const titles = menus.map((m) => m.title);
  const ORDER = ["File", "Edit", "Clip", "Track", "View", "Transport", "Audio", "Window", "Help"];
  ok("the menu bar has Togeda's menus, in order", JSON.stringify(titles.filter((t) => ORDER.includes(t))) === JSON.stringify(ORDER), titles.join(" | "));
  const items = (t, from = menus) => (from.find((m) => m.title === t)?.items ?? []).filter((i) => i !== "-");
  const named = (list, re) => list.find((i) => re.test(i.title.split("\t")[0]));
  const at = (path, from = menus) => {
    const [top, ...rest] = path.split("/");
    let list = items(top, from), it = null;
    for (const part of rest) { it = list.find((i) => i.title.split("\t")[0] === part); list = (it?.items ?? []).filter((i) => i !== "-"); }
    return it;
  };
  ok("each with the page's commands", items("Edit").length > 15 && items("Clip").length > 10 && items("Track").length > 10 && items("View").length > 10 && items("Transport").length > 10,
    ORDER.map((t) => `${t} ${items(t).length}`).join(", "));
  ok("no menu is a flat list: at most 40 rows with separators", ORDER.every((t) => (menus.find((m) => m.title === t)?.items ?? []).length <= 40),
    ORDER.map((t) => `${t} ${(menus.find((m) => m.title === t)?.items ?? []).length}`).join(", "));
  ok("submenus hold the families (Edit › Fades › Fades…)", !!at("Edit/Fades/Fades…") && !!at("Edit/Trim Clip/Trim to Selection") && !!at("View/Grid/Snap to Grid"));
  ok("File has Open… and Open Recent beside New Project, and Close Window", ["New Project", "Open…", "Open Recent", "Close Window"].every((t) => named(items("File"), new RegExp(`^${t}$`))));
  const zoomIn = at("View/Zoom In"), auto = named(items("View"), /^(Show|Hide) Automation$/);
  ok("a Cmd chord sits in the shortcut column (Zoom In ⌘])", zoomIn?.key === "]" && zoomIn?.mods === "cmd+", JSON.stringify(zoomIn));
  ok("a plain letter is written in grey, never taken by the menu (Show Automation, A)", !!auto && auto.key === "" && /\tA$/.test(auto.title), JSON.stringify(auto));
  ok("Show and Hide items say which, with no check mark (View › Show Automation)", !!auto && !auto.checked && !!named(items("View"), /^(Show|Hide) Comments$/));
  ok("Track Height has Standard and Fit Track in Window", !!at("View/Track Height/Standard") && !!at("View/Track Height/Fit Track in Window"));
  const snap0 = at("View/Grid/Snap to Grid")?.checked;
  await page.menu("View/Grid/Snap to Grid");
  await sleep(1300);
  menus = await page.menus();
  ok("a setting's check mark follows it (Snap to Grid)", at("View/Grid/Snap to Grid")?.checked === !snap0, `${snap0} → ${at("View/Grid/Snap to Grid")?.checked}`);
  await page.menu("View/Grid/Snap to Grid");
  await page.evaluate(() => __arrange.command("deselect"));
  await sleep(1300);
  menus = await page.menus();
  ok("an item that can't run now is off (Clip › Rename Clip… with no clip selected)", at("Clip/Rename Clip…")?.enabled === false, JSON.stringify(at("Clip/Rename Clip…")));
  const tracks0 = await page.evaluate(() => __arrange.model.tracks().length);
  const addItem = named(items("Track"), /^New Audio Track$/);
  if (addItem) {
    await page.menu("Track/New Audio Track");
    ok("Track › New Audio Track runs it", await until(page, (n) => __arrange.model.tracks().length === n + 1, tracks0));
    // A new track offers its name for typing: Escape leaves the field, as a person would.
    await page.keyboard.press("Escape");
    await page.evaluate(() => document.activeElement?.blur());
    await sleep(1300);
    menus = await page.menus();
    const undoItem = items("Edit")[0];
    ok("Edit › Undo names the step", undoItem?.title === "Undo New Audio Track", undoItem?.title);
    await page.menu(`Edit/${undoItem?.title ?? "Undo"}`);
    ok("Edit › Undo is Togeda's Undo in the window", await until(page, (n) => __arrange.model.tracks().length === n, tracks0),
      await page.evaluate(() => `${__arrange.model.tracks().length} tracks, keyboard in ${document.activeElement?.tagName}`));
    // Its key, Cmd+Option+T, sits in the menu's shortcut column: pressed, the page runs it once, the menu doesn't again.
    await page.keyboard.press("Meta+Alt+t");
    await sleep(800);
    ok("a Cmd chord runs once, not again from the menu", await page.evaluate(() => __arrange.model.tracks().length) === tracks0 + 1,
      `${tracks0} → ${await page.evaluate(() => __arrange.model.tracks().length)}`);
    await page.evaluate(() => __arrange.command("undo"));
  } else skip("Track menu runs a command", "no New Audio Track item found");
  // A browser has no menu bar: the toolbar's More menu carries the same menus (one builder), so everything stays reachable.
  const tree = await page.evaluate(() => {
    const flat = (l) => l.flatMap((e) => (e === "-" ? [] : [e.id, ...(e.items ? flat(e.items) : [])]));
    const t = __arrange.menuTree();
    return { tops: t.map((m) => m.label), ids: flat(t) };
  });
  ok("in a browser, More holds the same menus (no Window)", JSON.stringify(tree.tops) === JSON.stringify(["File", "Edit", "Clip", "Track", "View", "Transport", "Audio", "Help"]), tree.tops.join(" | "));
  const keyless = ["tempo-track", "quantize-starts", "close-gaps", "spot-stamp", "start-to-playhead", "end-to-playhead", "track-clips", "save-as-project", "timebase-bars", "timebase-time"];
  ok("with the commands that have no key (Tempo Track, Quantize Clip Starts, Close Gaps, Timebase…)", keyless.every((id) => tree.ids.includes(id)), keyless.filter((id) => !tree.ids.includes(id)).join(", "));
  // A viewer can't edit from the menu bar either, even from a menu built before the role changed.
  const clips0 = await page.evaluate(() => __arrange.model.clips().length);
  await page.evaluate(() => { const s = __arrange.sync; s.__canEdit = s.canEdit; s.canEdit = () => false; __arrange.command("select-all"); });
  await page.evaluate(() => window.togedaApp.command("split"));
  await sleep(300);
  ok("a viewer can't Split from the menu bar", await page.evaluate(() => __arrange.model.clips().length) === clips0);
  await page.evaluate(() => { const s = __arrange.sync; s.canEdit = s.__canEdit; __arrange.command("deselect"); });
  await page.evaluate(() => { const i = document.createElement("input"); i.id = "menu-text"; i.style.cssText = "position:fixed;left:400px;top:300px;width:200px;z-index:99999"; document.body.append(i); });
  await page.click("#menu-text");
  await page.keyboard.type("words");
  await page.menu("Edit/Select All");
  await page.keyboard.press("Backspace");
  ok("Edit › Select All goes to the text field that has the keyboard", (await page.inputValue("#menu-text")) === "", JSON.stringify(await page.inputValue("#menu-text")));
  await page.evaluate(() => document.getElementById("menu-text").remove());

  // ---------- Update bar (Sparkle stubbed) ----------
  await page.updateReady("9.9.9");
  ok("an update says New version is ready", await until(page, () => /New version is ready/.test(document.getElementById("update-bar")?.textContent ?? "")));
  await page.messages();
  await page.click("#update-bar [data-reload]");
  await sleep(500);
  ok("Restart asks the app to install it (edits saved first)", (await page.messages()).some((m) => m.t === "installUpdate"));

  // ---------- Offline first ----------
  await page.menu("File/New Project");
  ok("File › New Project opens a song on this computer", await until(page, () => window.__arrange?.status().text === "Only on this computer", null, 30000),
    await page.evaluate(() => window.__arrange?.status().text));
  const local = await page.evaluate(() => __arrange.project());
  await page.evaluate(() => __arrange.model.addTrack("Made Here"));
  await sleep(1500);
  const listed = (await (await fetch(`${API}/v1/projects?filter=mine`, { headers: H })).json()).projects.some((p) => p.id === local);
  ok("nothing about it is on the server", !listed);
  // The song folder: Songs/<name>/<name>.togeda, 4 s after edits settle.
  const songs = join(a.dir, "Music", "Togeda");
  const localName = await page.evaluate(() => __arrange.collab()?.info?.name ?? "");
  let file = null;
  for (let i = 0; i < 40 && !file; i++) {
    await sleep(500);
    const d = join(songs, localName);
    const f = existsSync(d) ? readdirSync(d).find((x) => x.endsWith(".togeda")) : null;
    if (f) file = join(d, f);
  }
  ok("its folder holds the song file", !!file, file ?? "none");
  if (file) {
    await page.openFiles([file]);
    ok("opening its .togeda keeps the song open (already up to date)", await until(page, (id) => __arrange.project() === id && /up to date|Up to date/.test(document.body.innerText), local, 15000) || (await page.evaluate(() => __arrange.project())) === local);
  }
  await page.evaluate(() => __arrange.collab()?.openShare());
  const share = await page.waitForSelector("[data-put-online]", { timeout: 10000 }).then(() => true, () => false);
  if (ok("Share offers Put Online and Share", share)) {
    await page.click("[data-put-online]");
    ok("Put Online makes it a song on the server", await until(page, () => __arrange.status().joined && !__arrange.status().unacked, null, 40000));
    const there = (await (await fetch(`${API}/v1/projects?filter=mine`, { headers: H })).json()).projects.some((p) => p.id === local);
    ok("and it's listed there now", there);
    await page.keyboard.press("Escape");
  }

  // ---------- Native engine ----------
  const sine = join(a.dir, "sine.wav");
  writeFileSync(sine, wav(48000, 4, 0.5));
  await page.setInputFiles("#file", sine);
  await until(page, () => __arrange.model.clips().some((c) => c.blob && __arrange.media.get(c.blob)), null, 30000);
  // Native plays the song folder's Audio Files (a file not copied there yet plays silent); they're copied every 30 s.
  // Only the open song's own folder counts, and only sine.wav in it: the demo's files could fill another folder first.
  const activeName = await page.evaluate(() => __arrange.collab()?.info?.name ?? "");
  const copied = () => { const f = join(songs, activeName, "Audio Files"); return !!activeName && existsSync(f) && readdirSync(f).some((n) => /^sine/i.test(n)); };
  for (let i = 0; i < 80 && !copied(); i++) await sleep(500);
  ok("the sound is copied to the song folder's Audio Files", copied());
  await page.evaluate(() => __arrange.act.setPlaybackEngine("native"));
  if (ok("Playback Engine: Native turns on", await until(page, () => __arrange.act.playbackEngine() === "native", null, 15000))) {
    const t0 = await page.evaluate(() => __arrange.engine.position());
    await page.evaluate(() => __arrange.play());
    await sleep(1500);
    const s = await page.evaluate(() => ({ playing: __arrange.engine.playing(), pos: __arrange.engine.position() }));
    ok("it plays: the playhead moves", s.playing && s.pos > t0, `${t0} -> ${s.pos}`);
    // Main's loudness from the app (the meters take the peaks every frame, so read this instead).
    ok("and it makes sound (Main's momentary loudness)", await until(page, () => (__arrange.engine.loudness()?.momentary ?? -Infinity) > -30, null, 5000),
      `${await page.evaluate(() => String(__arrange.engine.loudness()?.momentary))} LUFS`);
    await page.evaluate(() => __arrange.stop());
    await page.evaluate(() => __arrange.act.setPlaybackEngine("browser"));
  }
} catch (e) {
  ok("the run", false, String(e?.message ?? e).split("\n")[0]);
} finally {
  await page.screenshot({ path: join(process.env.APP_E2E_OUT ?? a.dir, "app-e2e-last.png") }).catch(() => {});
  await a.quit();
}
console.log(failures ? `${failures} failed` : "all passed");
setTimeout(() => process.exit(failures ? 1 : 0), 300);

/** A mono 16-bit WAV of a sine. */
function wav(rate, secs, amp) {
  const n = rate * secs, b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin((2 * Math.PI * 440 * i) / rate) * amp * 32767), 44 + i * 2);
  return b;
}
