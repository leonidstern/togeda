// Project Conventions (Leo 2026-11-28, option 23 of the routines page;
// ../src/arrange/conventions.ts): the annoyance round as checks. A project
// only on this computer (no stack: the page's api and relay are cut off), so
// it runs anywhere the built app is served. Checks, by scenario:
//   (9)  no conventions: nothing shows anywhere (no toast, no Export line)
//   (1)  40 tracks added in a burst: one Undo step and one toast, not 40
//   (2)  typing a name: nothing until the name commits (Enter)
//   (3)  a color or Output set by hand is never filled, and a filled track isn't filled again on a rename
//   (4, 11) a collaborator's or an agent's tracks coming in: not filled here, no toast
//   (5)  two rules match: the first wins and the toast names it
//   (6)  editing or removing a rule changes no track; Apply to Existing Tracks does, in one step
//   (7)  Undo on the toast takes the convention back and keeps the track
//   (8)  "DXtra" and "Mixdown" don't match DX or MX
//   (10) Export shows the target and doesn't block; the miss line's words
//   (12) Session View, Protect Track
// With a shots folder, the guide's project-conventions.png, convention-toast.png
// project-settings.png (the tabs) and export-stem-tracks.png. And the headless `togeda conventions` command line (list, add, --check, track and rename filling).
//
// Usage: node scripts/conventions-e2e.mjs http://localhost:4173/ [shots dir]
import { randomUUID } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3] ?? null;
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: conventions-e2e.mjs <app url> [shots dir]");

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const SKY = 7, GRAY = 11, PURPLE = 9;

const id = randomUUID();
const browser = await chromium.launch();
try {
  const a = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  await a.addInitScript(([pid]) => {
    Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" });
    if (!sessionStorage.getItem("seeded")) {
      sessionStorage.setItem("seeded", "1");
      localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "EP104 Reel 2", at: Date.now() }]));
    }
    // Every toast's text, in order.
    window.__toasts = [];
    new MutationObserver(() => {
      const t = document.querySelector("#toast.show");
      const text = t?.querySelector("span")?.textContent ?? t?.textContent;
      if (text && window.__lastToast !== text) window.__toasts.push(text);
      window.__lastToast = text;
    }).observe(document, { subtree: true, childList: true, characterData: true });
  }, [id]);
  await a.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await a.routeWebSocket(/\/v1/, (ws) => ws.close());
  const A = await a.newPage();
  A.on("pageerror", (e) => console.log("page error", e.message));
  await A.goto(`${APP}p/${id}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  const ev = (f, arg) => A.evaluate(f, arg);
  const toasts = () => ev(() => window.__toasts.filter((t) => /convention/i.test(t)));
  const steps = () => ev(() => window.__arrange.undo.steps().undo.map((s) => s.name));
  const track = (name) => ev((n) => { const m = window.__arrange.model, t = m.tracks().find((x) => x.name === n); return t && { id: t.id, color: t.color, out: t.out, tb: t.timebase, conv: m.conventionOf(t.id) }; }, name);
  const add = (name) => ev((n) => window.__arrange.model.addTrack(n), name);
  const settle = () => wait(700); // the watcher's batch (400 ms after the last new track)

  // Project Settings' General tab, with its two tabs (the guide's project-settings.png, as bwf-e2e takes it).
  await ev(() => window.__arrange.command("project-settings"));
  await A.waitForSelector("#start-tc");
  await A.fill("#start-tc", "01:00:00:00");
  if (SHOTS) { await wait(300); await A.locator("#project-settings").screenshot({ path: join(SHOTS, "project-settings.png") }); }
  await A.click("#project-settings [data-cancel]");

  // (9) No conventions: a new track gets nothing, and no toast or Export line says anything.
  await add("DX 0");
  await settle();
  ok((await toasts()).length === 0, "(9) no conventions: no toast", (await toasts()).join(" | "));
  ok(await ev(() => window.__arrange.model.meta.get("conventions") === undefined), "(9) no conventions: nothing written to the project");
  await ev(() => window.__arrange.act.exportDialog());
  await A.waitForSelector("#export-dialog");
  ok(await A.locator("[data-conventions]").count() === 0, "(9) no conventions: no line in the Export window");
  await A.keyboard.press("Escape");
  await ev(() => window.__arrange.act.closeExport());

  // The Output tracks, then the rules, written in Project Settings › Conventions.
  const dxStem = await add("DX Stem"), mxStem = await add("MX Stem");
  await ev(() => window.__arrange.act.projectSettings(true, "conventions"));
  await A.waitForSelector("#conventions");
  ok(await A.locator("#conventions").getByText("No track conventions yet.").count() === 1, "the empty tab says there are none");
  await A.click("#conv-add");
  const row = A.locator("[data-rule]").first();
  await row.locator("input").fill("DX, Dialog");
  const pick = async (n, label, option) => {
    await A.locator("#conventions").getByRole("button", { name: label }).nth(n).click();
    await A.getByRole("option", { name: option, exact: true }).click();
  };
  await pick(0, "Color", "Sky");
  await pick(0, "Output", "DX Stem");
  await pick(0, "Timebase", "Time");
  await A.click("#conv-add");
  await A.locator("[data-rule]").nth(1).locator("input").fill("MX");
  await pick(1, "Color", "Purple");
  await pick(1, "Output", "MX Stem");
  await A.click("#conv-add-new");
  await pick(2, "Color", "Gray");
  await A.fill("#conv-stems", "EP104_<stem>_v<version>.wav");
  await A.fill("#conv-version", "3");
  await A.fill("#conv-lufs", "-24");
  await A.fill("#conv-peak", "-2");
  await A.locator("#conventions").getByText("Save Version before export").click();
  if (SHOTS) await A.locator("#project-settings").screenshot({ path: join(SHOTS, "project-conventions.png") });
  await A.click("#conventions-ok");
  const conv = await ev(() => window.__arrange.model.meta.get("conventions"));
  ok(conv?.tracks?.length === 3 && conv.tracks[0].match.join() === "DX,Dialog" && conv.tracks[0].set.color === SKY && conv.tracks[0].set.out === "DX Stem"
    && conv.tracks[0].set.tb === "time" && conv.tracks[2].all === true && conv.stemNames === "EP104_<stem>_v<version>.wav" && conv.version === 3
    && conv.lufs === -24 && conv.truePeak === -2 && conv.saveVersion === true, "the tab writes the rules and delivery", JSON.stringify(conv));
  ok((await steps()).at(-1) === "Edit Conventions", "saving the tab is one Undo step", (await steps()).at(-1));
  ok((await track("DX 0")).color !== SKY && (await track("DX 0")).out === null, "(6) writing a rule changes no existing track");
  ok((await track("DX Stem")).out === null && (await track("DX Stem")).conv === null, "a rule's own Output track isn't routed by it");

  // A new DX track: filled, one step, one toast with Undo and Show Conventions.
  await ev(() => { window.__toasts.length = 0; });
  await add("DX 1");
  await settle();
  let t = await track("DX 1");
  ok(t.color === SKY && t.out === dxStem && t.tb === "time", "a new DX track gets Sky, Output DX Stem, Time", JSON.stringify(t));
  ok((await steps()).at(-1) === "Convention: DX", "one Undo step named Convention: DX", (await steps()).at(-1));
  ok((await toasts()).length === 1 && (await toasts())[0] === "DX 1: Colored Sky, Output DX Stem, Time (DX convention).", "the toast says what it did", (await toasts()).join(" | "));
  ok(await A.locator("[data-toast-act='Undo']").count() === 1 && await A.locator("[data-toast-act='Show Conventions']").count() === 1, "the toast has Undo and Show Conventions");
  if (SHOTS) await A.locator("#toast").screenshot({ path: join(SHOTS, "convention-toast.png") });

  // (7) Undo on the toast: the convention goes, the track stays.
  const before = (await steps()).length;
  await A.click("[data-toast-act='Undo']");
  t = await track("DX 1");
  ok(!!t && t.color !== SKY && t.out === null && t.conv === null, "(7) Undo takes the convention back and keeps the track", JSON.stringify(t));
  ok((await steps()).length === before - 1, "(7) Undo took one step");
  await settle();
  ok((await track("DX 1")).conv === null, "(7) Undo isn't an edit: the convention isn't applied again");

  // Show Conventions opens the tab.
  await ev(() => { window.__toasts.length = 0; });
  await add("Dialog 2");
  await settle();
  await A.click("[data-toast-act='Show Conventions']");
  ok(await A.locator("#conventions").count() === 1, "Show Conventions opens Project Settings › Conventions");
  await A.click("#project-settings [data-cancel]");

  // (1) 40 tracks in a burst (a drop of 40 files): one step, one toast.
  await ev(() => { window.__toasts.length = 0; });
  const stepsBefore = (await steps()).length;
  await ev(async () => {
    const m = window.__arrange.model;
    for (let i = 0; i < 40; i++) { m.addTrack(i % 2 ? `MX ${i}` : `DX_${i}`); await new Promise((r) => setTimeout(r, 25)); }
  });
  await settle();
  const st = await steps();
  const conventionSteps = st.slice(stepsBefore).filter((x) => /^Convention/.test(x));
  ok(conventionSteps.join() === "Conventions: DX, MX", "(1) 40 tracks: one Undo step for the conventions", conventionSteps.join(", "));
  ok((await toasts()).length === 1 && /^Conventions on 40 tracks: DX on 20, MX on 20\./.test((await toasts())[0]), "(1) 40 tracks: one toast", (await toasts()).join(" | "));
  ok((await track("MX 1")).color === PURPLE && (await track("MX 1")).out === mxStem, "(1) MX tracks got MX's values");

  // (8) Whole words: DXtra and Mixdown aren't DX or MX tracks (the New Tracks rule fills them instead).
  await add("DXtra"); await add("Mixdown"); await add("dx2");
  await settle();
  ok((await track("DXtra")).out === null && (await track("DXtra")).color === GRAY, "(8) DXtra isn't a DX track", JSON.stringify(await track("DXtra")));
  ok((await track("Mixdown")).out === null, "(8) Mixdown isn't an MX track");
  ok((await track("dx2")).out === dxStem, "(8) dx2 is a DX track (any case, a digit after it)");

  // (5) Two rules match a new DX track (DX and New Tracks): the first wins, the toast names it.
  ok((await track("DX_0")).color === SKY && (await track("DX_0")).conv === conv.tracks[0].id, "(5) the first matching rule wins");

  // (2) Typing a name: nothing until Enter.
  const audio = await add("Audio 9");
  await settle();
  await ev(() => { window.__toasts.length = 0; });
  ok((await track("Audio 9")).color === GRAY, "a plain new track gets the New Tracks rule");
  await ev((tid) => window.__arrange.revealTrack(tid), audio);
  await A.dblclick(`[data-rename="${audio}"]`);
  await A.keyboard.press("Meta+A");
  await A.keyboard.type("DX 9", { delay: 60 });
  await settle();
  ok((await track("Audio 9"))?.out === null && (await toasts()).length === 0, "(2) nothing applies while the name is typed", `${JSON.stringify(await track("Audio 9"))} ${(await toasts()).join(" | ")}`);
  await A.keyboard.press("Enter");
  await settle();
  t = await track("DX 9");
  ok(t?.color === SKY && t.out === dxStem && (await toasts()).length === 1, "(2) the committed name gets the DX rule (over the New Tracks fill)", `${JSON.stringify(t)} ${(await toasts()).join(" | ")}`);

  // (3) Set by hand: never filled. A track filled once isn't filled again by a rename.
  const hand = await add("Audio 10");
  await settle();
  await ev((tid) => { const m = window.__arrange.model; window.__arrange.undo.step("Track Color", () => m.setTrack(tid, { color: 2 })); m.setAudioTo(tid, null); }, hand);
  await ev((tid) => window.__arrange.act.rename(tid, "DX 10"), hand);
  await settle();
  t = await track("DX 10");
  ok(t.color === 2, "(3) a color set by hand stays on a rename", JSON.stringify(t));
  ok(t.out === null, "(3) an Output set by hand (even to Main) stays", JSON.stringify(t));
  await ev(() => { const m = window.__arrange.model, x = m.tracks().find((y) => y.name === "DX 1"); m.setTrack(x.id, { name: "DX 1" }); });
  const dx9 = (await track("DX 9")).id;
  await ev((tid) => window.__arrange.model.setAudioTo(tid, null), dx9);
  await ev((tid) => window.__arrange.act.rename(tid, "MX 99"), dx9);
  await settle();
  ok((await track("MX 99")).color === SKY && (await track("MX 99")).out === null, "(3) a filled track isn't filled again when renamed to another rule's name", JSON.stringify(await track("MX 99")));

  // (4, 11) A collaborator's (or an agent's) 20 new DX tracks come in: not filled here, no toast.
  await ev(() => { window.__toasts.length = 0; });
  const came = await ev(() => {
    const doc = window.__arrange.sync.doc, other = doc.fork();
    const tree = other.getTree("structure");
    for (let i = 0; i < 20; i++) { const n = tree.createNode(); n.data.set("kind", "audio"); n.data.set("name", `DX peer ${i}`); n.data.set("color", 0); n.data.set("volumeDb", 0); n.data.set("pan", 0); n.data.set("mute", false); }
    other.commit({ message: "Claude: track" });
    doc.import(other.export({ mode: "update", from: doc.oplogVersion() }));
    return window.__arrange.model.tracks().filter((t) => t.name.startsWith("DX peer")).length;
  });
  await settle();
  const peer = await track("DX peer 3");
  ok(came === 20 && peer.color === 0 && peer.out === null && peer.conv === null, "(4, 11) tracks that come in aren't filled here", JSON.stringify(peer));
  ok((await toasts()).length === 0, "(4, 11) no toast for tracks that come in", (await toasts()).join(" | "));

  // (6) Editing a rule changes no track; Apply to Existing Tracks does, in one step.
  await ev(() => window.__arrange.act.projectSettings(true, "conventions"));
  await A.waitForSelector("#conventions");
  await pick(0, "Color", "Lilac");
  await A.click("#conventions-ok");
  ok((await track("dx2")).color === SKY && (await track("DX_0")).color === SKY, "(6) changing a rule's color changes no track");
  await ev(() => window.__arrange.act.projectSettings(true, "conventions"));
  await A.waitForSelector("#conventions");
  const n0 = (await steps()).length;
  await A.click("#conv-apply");
  const last = await steps();
  ok((await track("dx2")).color === 10 && (await track("DX peer 3")).out === dxStem, "(6) Apply to Existing Tracks fills the matching tracks");
  ok((await track("DX 10")).color === 2 && (await track("DX 10")).out === null, "(6) Apply to Existing Tracks keeps what was set by hand");
  ok(last.length - n0 === 1 && /^Conventions?: /.test(last.at(-1)), "(6) Apply to Existing Tracks is one Undo step", last.slice(n0).join(", "));
  await A.click("#project-settings [data-cancel]");
  await ev(() => window.__arrange.act.projectSettings(true, "conventions"));
  await A.waitForSelector("#conventions");
  await A.locator("[data-remove-rule]").nth(1).click();
  await A.click("#conventions-ok");
  ok((await track("MX 1")).color === PURPLE && (await track("MX 1")).out === mxStem, "(6) removing a rule leaves its tracks as they are");

  // (12) Session View: a track added there gets its convention too.
  await ev(() => window.__arrange.act.setView("session"));
  await add("Dialog 5");
  await settle();
  ok((await track("Dialog 5")).out === dxStem, "(12) Session View: filled too");
  await ev(() => window.__arrange.act.setView("arrange"));
  // (12) Protect Track: the name and color are free, the Output stays; no "protected" toast.
  const prot = await add("Audio 11");
  await settle();
  await ev((tid) => window.__arrange.model.setProtected([tid], true, "Anna"), prot);
  await ev(() => { window.__toasts.length = 0; });
  await ev((tid) => window.__arrange.act.rename(tid, "DX 11"), prot);
  await settle();
  t = await track("DX 11");
  ok(t.color === 10 && t.out === null && t.tb !== "time", "(12) a protected track gets only its color", JSON.stringify(t));
  ok(!(await ev(() => window.__toasts.some((x) => /protected/i.test(x)))), "(12) no 'protected' message for it");

  // Stems: only the stem tracks (Leo 2026-11-28, "do it"): MX back, the box ticked in the tab.
  await ev(() => window.__arrange.act.projectSettings(true, "conventions"));
  await A.waitForSelector("#conventions");
  await A.click("#conv-add");
  await A.locator("[data-rule]").last().locator("input").fill("MX");
  await pick(await A.locator("[data-rule]").count() - 1, "Output", "MX Stem");
  await A.locator("#conventions").getByText(/^Stems: only the stem tracks/).click();
  ok(/\(DX Stem, MX Stem\)/.test(await A.locator("#conventions").getByText(/^Stems: only the stem tracks/).textContent()), "the box names the stem tracks");
  await A.click("#conventions-ok");
  ok(await ev(() => window.__arrange.model.meta.get("conventions").stemsOnly === true), "Stems: only the stem tracks is kept in the project");

  // (10) Export: the target, the stem tracks and the version save are named; nothing blocks.
  await ev(() => window.__arrange.act.exportDialog());
  await A.waitForSelector("#export-dialog [data-conventions]");
  const line = await A.locator("[data-conventions]").textContent();
  ok(/EP104_<stem>_v3\.wav/.test(line) && /−24 LUFS, true peak −2 dBTP/.test(line), "(10) the Export window names the conventions", line);
  ok(/only the stem tracks \(DX Stem, MX Stem\), as heard/.test(line), "the Export window says only the stem tracks", line);
  const shown = await ev(() => document.querySelector("#export-dialog .files")?.textContent ?? "");
  ok(/^2 of \d+ tracks/.test(shown.trim()) && /EP104_DX Stem_v3\.wav/.test(shown) && /EP104_MX Stem_v3\.wav/.test(shown), "stems start as the 2 stem tracks", shown.slice(0, 80));
  ok(/!bg-sel/.test(await A.locator("#export-dialog button", { hasText: "As Heard" }).first().getAttribute("class") ?? ""), "stems start As Heard (a stem track's file is what plays into it)");
  await A.locator("#export-dialog [data-act='all']").click();
  ok(!/^2 of/.test((await ev(() => document.querySelector("#export-dialog .files")?.textContent ?? "")).trim()), "All still ticks every track");
  await A.locator("#export-dialog [data-act='stem-tracks']").click();
  ok(/^2 of/.test((await ev(() => document.querySelector("#export-dialog .files")?.textContent ?? "")).trim()), "Stem Tracks ticks the stem tracks again");
  ok(await A.locator("#export-dialog [data-act='go']").isEnabled(), "(10) the target never blocks the export");
  if (SHOTS) await A.locator("#export-dialog").screenshot({ path: join(SHOTS, "export-stem-tracks.png") });
} finally {
  await browser.close();
}

// The headless command line, on a project folder of its own.
// TOGEDA_NO_PLUGINS: its projects have no plug-ins, and nothing here may open or scan a real one.
const T = (...args) => execFileSync("node", [fileURLToPath(new URL("./headless/togeda.mjs", import.meta.url)), ...args], { encoding: "utf8", env: { ...process.env, TOGEDA_NO_PLUGINS: "1" } }).trim();
const dir = mkdtempSync(join(tmpdir(), "togeda-conventions-"));
try {
  const p = join(dir, "Reel");
  T("new", p);
  T("track", p, "DX Stem");
  T("conventions", p, "add", "DX", "--color", "Sky", "--output", "DX Stem", "--agent", "Claude");
  const list = JSON.parse(T("conventions", p, "--json")).result;
  ok(list.tracks[0].by === "Claude" && list.tracks[0].output === "DX Stem", "togeda conventions: add and list (--json)", JSON.stringify(list.tracks));
  ok(/DX convention/.test(T("track", p, "DX 1")), "togeda track: fills a new track and says so");
  ok(/DX convention/.test(T("rename", p, "Audio 1", "DX 2")), "togeda rename: fills a renamed track");
  ok(!/convention/.test(T("track", p, "DXtra")), "togeda track: DXtra isn't a DX track");
  T("rename", p, "DX 1", "DX 1b"); // filled once: a rename leaves it
  const check0 = JSON.parse(T("conventions", p, "--check", "--json")).result;
  ok(check0.ok === true, "togeda conventions --check: all follow", JSON.stringify(check0));
  T("conventions", p, "add", "MX", "--color", "Purple");
  T("track", p, "MX 1", "--agent", "Claude");
  T("conventions", p, "remove", "MX");
  T("conventions", p, "add", "MX", "--color", "Lilac");
  const check1 = JSON.parse(T("conventions", p, "--check", "--json")).result;
  ok(check1.ok === false && check1.problems.some((x) => /^MX 1 \(MX convention\): color Purple, not Lilac/.test(x)), "togeda conventions --check lists what doesn't follow", JSON.stringify(check1));
  // (10) The mix against the target (needs togeda-render, local-tests builds it): a note, never an error.
  if (existsSync(fileURLToPath(new URL("../../build-bridge/togeda-render", import.meta.url)))) {
    const wav = join(dir, "DX line.wav"), rate = 48000, n = rate * 2, b = Buffer.alloc(44 + n * 4);
    b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
    b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
    for (let i = 0; i < n; i++) { const v = Math.round(Math.sin((i * 2 * Math.PI * 440) / rate) * 8000); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
    writeFileSync(wav, b);
    T("import", p, wav);
    T("conventions", p, "loudness", "-24", "--true-peak", "-2");
    T("conventions", p, "stems", "EP104_<stem>_v<version>.wav", "--version", "3");
    const mix = JSON.parse(T("bounce", p, "--json")).result;
    ok(mix.notes?.some((x) => /^Project Conventions: [\d.]+ LU louder than the project's −24 LUFS/.test(x)), "(10) bounce: a mix that misses the target says so", JSON.stringify(mix.notes));
    const stems = JSON.parse(T("bounce", p, "--stems", "--json")).result;
    ok(stems.files.some((f) => /EP104_DX 2_v3\.wav$/.test(f.file)), "togeda bounce --stems: stems named by the convention", stems.files.map((f) => f.file.split("/").pop()).join(", "));
    // Stems: only the stem tracks: one file per stem track, as heard (with what plays into it); --check flags the others.
    T("conventions", p, "stems-only", "on");
    const only = JSON.parse(T("bounce", p, "--stems", "--json")).result;
    const onlyFiles = (only.files ?? [only]).map((f) => f.file.split("/").pop());
    ok(onlyFiles.join() === "EP104_DX Stem_v3.wav" && (only.files?.[0] ?? only).lufs !== null, "togeda bounce --stems: only the stem track, with its tracks in it", JSON.stringify(only).slice(0, 200));
    ok(JSON.parse(T("conventions", p, "--check", "--json")).result.problems.some((x) => /not a stem track/.test(x)), "--check: the earlier every-track stems aren't stem tracks");
    T("conventions", p, "stems-only", "off");
    const check2 = JSON.parse(T("conventions", p, "--check", "--json")).result;
    ok(check2.problems.some((x) => /LUFS, the target is −24/.test(x)) && check2.checked.some((x) => /^stems in/.test(x)), "togeda conventions --check: the mix's loudness and the stems' names", JSON.stringify(check2));
  } else console.log("skip (10) bounce checks: no build-bridge/togeda-render");
} finally { rmSync(dir, { recursive: true, force: true }); }

console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
