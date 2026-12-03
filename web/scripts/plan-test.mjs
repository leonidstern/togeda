// The Plan (Leo 2026-11-30, the Plan row and "do recs" on teaching words), on project folders made here, no browser
// or server: plan.ts's pure parts (the Notes' Words list, examples, locks, misses), `togeda plan` reading and
// writing, a run that changes locked bars refused (clips into them, clips crossing in, automation inside) while
// edits around them save, and `check`'s heard on the plan's scale (planHeard). About 5 s.
//
//   node web/scripts/plan-test.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { transformWithEsbuild } from "vite";
import { readFileSync } from "node:fs";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-plan-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const env = { ...process.env, TOGEDA_AGENT: "test", TOGEDA_AUTOSERVE: "0", TOGEDA_TASTE_DIR: join(tmp, "taste") };
const togeda = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env, stdio: ["ignore", "pipe", "pipe"] }).trim();
const fails = (...args) => { try { togeda(...args); return null; } catch (e) { return String(e.stderr || e.message); } };

// plan.ts's pure parts.
const src = readFileSync(new URL("../src/arrange/plan.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "plan.ts", { loader: "ts", format: "esm" });
const mod = join(HERE, ".plan-test.mjs");
writeFileSync(mod, code);
const P = await import(mod);
rmSync(mod);
const w = P.notesWords("Lyrics\nla la\n\nWords:\n- Dark: low end up, nothing over 8 kHz\nlifts: hats in, wider\n\nTo do\nmix: later");
ok(w.length === 2 && w[0].word === "dark" && w[0].means.startsWith("low end") && w[1].word === "lifts", "the Words list: from its line to the next blank one, words lower case");
ok(P.notesWords("no list here\ndark: not a list").length === 0, "no Words line, no list");
ok(P.notesWords("## Words\n\n\ndark: x").length === 1, "a heading and blank lines before the first word");
const ex = P.readExtra({ examples: [{ word: " Dark ", from: 1, to: 8 }, { word: "", from: 1, to: 2 }, { word: "x", from: 5, to: 2 }] }).examples;
ok(ex.length === 1 && ex[0].word === "dark", "examples: kept trimmed and lower case, bad ones left out");
ok(P.addExample(ex, "DARK", 1, 8).length === 1 && P.addExample(ex, "dark", 9, 16).length === 2, "the same bars again replace an example");
ok(!P.planEmpty({ examples: [{ word: "dark", from: 1, to: 8 }] }), "a plan with only an example isn't empty");
ok(JSON.stringify(P.setLock([{ from: 1, to: 8 }], 9, 16, true)) === '[{"from":1,"to":16}]', "touching locks join");
ok(JSON.stringify(P.setLock([{ from: 1, to: 16 }], 5, 8, false)) === '[{"from":1,"to":4},{"from":9,"to":16}]', "unlocking the middle splits a lock");

// togeda plan.
const p = join(tmp, "P");
togeda("new", p);
ok(/no plan yet/.test(togeda("plan", p)), "an empty plan says so");
togeda("section", p, "1", "Intro"); togeda("section", p, "9", "Verse");
togeda("plan", p, "--tension", "1=2 9=4 17-24=build 25=8");
togeda("plan", p, "--vibe", "verse=lifts, wider");
togeda("plan", p, "--mark", "9=hats in");
togeda("plan", p, "--phrase", "8");
togeda("plan", p, "--means", "Dark=1-8");
const text = togeda("plan", p);
ok(/phrases of 8 bars/.test(text) && /Verse \(bars 9-\d+\): lifts, wider · tension/.test(text) && /bar 9: hats in/.test(text) && /"dark" 1-8/.test(text), "plan writes and reads: phrase, vibe by section name, mark, example");
ok(/no section "Chorus"/.test(fails("plan", p, "--vibe", "Chorus=big") ?? ""), "a vibe for a section that isn't there is refused");
ok(/--phrase/.test(fails("plan", p, "--phrase", "12") ?? ""), "a phrase outside 4/8/16/32 is refused");
togeda("plan", p, "--mark", "9=");
ok(!/hats in/.test(togeda("plan", p)), "an empty mark deletes it");
const j = JSON.parse(togeda("plan", p, "--json"));
ok(j.ok !== false && (j.result ?? j).phrase === 8, "plan --json");

// Locked bars.
togeda("midi-track", p, "Bass");
togeda("plan", p, "--lock", "9-16");
ok(/locked from Claude: bars 9-16/.test(togeda("plan", p)), "plan --lock shows");
const note = '[{"pitch":"C2","at":0,"length":1}]';
ok(/locked from Claude/.test(fails("midi", p, "Bass", "--at", "9", "--bars", "4", "--notes", note) ?? ""), "a clip inside locked bars is refused");
ok(/locked from Claude/.test(fails("midi", p, "Bass", "--at", "7", "--bars", "4", "--notes", note) ?? ""), "a clip crossing into them is refused");
ok(/locked from Claude/.test(fails("auto", p, "Bass", "vol", "10=-6") ?? ""), "automation inside them is refused");
ok(/MIDI clip/.test(togeda("midi", p, "Bass", "--at", "17", "--bars", "4", "--notes", note)), "a clip after them saves");
ok(/MIDI clip/.test(togeda("midi", p, "Bass", "--at", "1", "--bars", "4", "--notes", note)), "a clip before them saves");
ok(fails("auto", p, "Bass", "vol", "2=-6") === null, "automation outside them saves");

// check's heard on the plan's scale (planHeard, through the headless model).
const req = createRequire(import.meta.url), esb = req(req.resolve("esbuild", { paths: [dirname(req.resolve("vite"))] }));
const built = await esb.build({ entryPoints: [join(HERE, "headless", "plan.ts")], bundle: true, platform: "node", format: "esm", write: false, logLevel: "silent" });
const tmpMod = join(HERE, ".plan-heard-test.mjs");
writeFileSync(tmpMod, built.outputFiles[0].text);
const { planHeard } = await import(tmpMod);
rmSync(tmpMod);
const marks = [{ bar: 3, text: "in" }, { bar: 5, text: "nothing" }];
const fake = { meta: { get: () => ({ energy: [{ from: 1, level: 2 }, { from: 3, level: 8 }], marks }) } };
const h = planHeard(fake, [-20, -20, -10, -10, -10, -10].map((db) => ({ db, hits: 2, bright: 10 })));

ok(h.tension[0] === 2 && h.tension[2] === 8, "heard tension: the quietest bar at the plan's lowest level, the fullest at its highest");
ok(h.marks["3"] === true && h.marks["5"] === false, "a mark is heard where its bar changes, not where nothing does");

rmSync(tmp, { recursive: true, force: true });
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
