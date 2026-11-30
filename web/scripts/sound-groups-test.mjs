// Grouping similar sounds (Leo 2026-11-30, "do recs" 1, 2 and 4 on the sound groups page), on a project made here
// like the "most" score: four whooshes, a sub, a wheel rise (long notes) and five short UI sounds.
//
// 1. a score file's `group:` puts parts in a closed group track; with none asked, a score of 8 or more tracks
//    groups by name family by itself and leaves one-shots loose for a kit (--no-tidy doesn't);
// 2. `kit --tracks`: the tracks' prints cut at their notes into one AUSampler kit, pads named by track, the sources
//    kept in a closed, inactive "<kit> Sources" group; `kit <kit> --pad` levels; `kit <kit> --update` prints the
//    sources again into the same pads (needs togeda-render built: skipped without it);
// 4. `tidy --dry` says the plan and writes nothing; `tidy` makes the kit and the groups.
//
//   node web/scripts/sound-groups-test.mjs
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-groups-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const env = { ...process.env, TOGEDA_AGENT: "test", TOGEDA_NO_WINDOW: "1", TOGEDA_AUTOSERVE: "0" };
const togeda = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env, stdio: ["ignore", "pipe", "pipe"] }).trim();
const tracks = (P) => JSON.parse(togeda("json", P)).tracks;
const named = (P, n) => tracks(P).find((t) => t.name === n);
const render = ["build-bridge", "build"].map((d) => join(ROOT, d, "togeda-render")).find((p) => existsSync(p));

const long = (pitch) => ({ bars: "1-4", pattern: { at: [0], pitch, length: 4 } });
const short = (at, pitch) => ({ bars: "1-4", pattern: { at, pitch, length: 0.25 } });
const parts = {
  "Whoosh A": long("C3"), "Whoosh B": long("D3"), "Whoosh C": long("E3"), "Whoosh D": long("F3"),
  Sub: { ...long("C1"), role: "bass" }, "Wheel Rise": long("G3"),
  Tick: short([0, 1, 2, 3], "C5"), "UI Tap": short([1], "E5"), "UI Row": short([2], "G5"), "UI Chime": short([3], "C6"),
  "Wheel Pulse": short([0, 2], "A4"),
};
const score = (name, file) => { const f = join(tmp, `${name}.json`); writeFileSync(f, JSON.stringify(file)); return f; };
const make = (name, file, ...flags) => { const P = join(tmp, name); togeda("new", P, "--name", name); return { P, out: togeda("score", P, "--file", score(name, file), ...flags) }; };

try {
  // ---------- 1. Groups from a score ----------
  {
    const { P } = make("Asked", { parts: { "Rain A": { ...long("C3"), group: "Rain" }, "Rain B": { ...long("D3"), group: "Rain" }, Hit: short([0], "C5") } });
    const g = named(P, "Rain");
    ok(g?.group && g.closed, "a part's group: makes a closed group track");
    ok(named(P, "Rain A")?.in === "Rain" && named(P, "Rain B")?.in === "Rain" && !named(P, "Hit")?.in, "its parts go in, the rest stay where they are");
  }
  {
    const { P, out } = make("Most", { parts });
    ok(named(P, "Whooshes")?.group && named(P, "Whooshes").closed, "at 8+ tracks a score groups Whoosh A-D into Whooshes, closed");
    ok(["Whoosh A", "Whoosh B", "Whoosh C", "Whoosh D"].every((n) => named(P, n)?.in === "Whooshes"), "all four whooshes are in it");
    ok(!named(P, "Tick")?.in && !named(P, "UI Tap")?.in, "one-shots stay loose for a kit");
    ok(/sound like one-shots: togeda tidy/.test(out), "and the score says tidy makes them a kit");
    const { P: Q } = make("Untidy", { parts }, "--no-tidy");
    ok(!tracks(Q).some((t) => t.group), "--no-tidy leaves the tracks as they are");

    // ---------- 4. tidy ----------
    const before = togeda("json", Q);
    const dry = togeda("tidy", Q, "--dry");
    ok(togeda("json", Q) === before, "tidy --dry writes nothing");
    ok(/UI Kit/.test(dry) && /Tick/.test(dry) && /Whooshes/.test(dry), `tidy --dry names the kit and the groups (${dry.split("\n")[0]})`);

    if (!render) console.log("skip kit, tidy and update: togeda-render isn't built");
    else {
      const said = togeda("tidy", Q);
      ok(/tidy: \d+ tracks → \d+/.test(said), `tidy says how many tracks it left (${said.split("\n")[0]})`);
      const kit = named(Q, "UI Kit");
      ok(kit?.midi && kit.plugins.some((p) => /AUSampler/.test(p.name)), "tidy makes UI Kit, an AUSampler kit on a MIDI track");
      ok(named(Q, "UI Kit Sources")?.group && named(Q, "UI Kit Sources").inactive && named(Q, "UI Kit Sources").closed, "the sources are kept in a closed, inactive group");
      ok(["Tick", "UI Tap", "UI Row", "UI Chime", "Wheel Pulse"].every((n) => named(Q, n)?.in === "UI Kit Sources" && named(Q, n).inactive), "the five one-shots are in it, inactive");
      ok(named(Q, "Whooshes")?.group && !named(Q, "Sub")?.in, "the whooshes are grouped, the sub left alone");
      const pads = togeda("kit", Q, "UI Kit");
      const padNames = pads.split("\n").slice(1).map((l) => l.trim().split(/ {2}/)[1]);
      ok(["Tick", "Tap", "Row", "Chime", "Wheel Pulse"].every((n) => padNames.includes(n)), `pads are named by track, without the family word (${padNames.join(", ")})`);
      ok(/UI Kit {2}36 notes/.test(togeda("info", Q)), "the kit plays every hit: (4 + 1 + 1 + 1 + 2) a bar for 4 bars");
      ok(/Tap {2}from UI Tap {2}-3 dB/.test(togeda("kit", Q, "UI Kit", "--pad", "Tap=-3")), "--pad sets a pad's level");
      const mu = togeda("kit", Q, "UI Kit", "--mute", "Tap", "--solo", "Row,Tick");
      ok(/Tap .*muted/.test(mu) && /Row .*soloed/.test(mu) && /Tick .*soloed/.test(mu), "--mute and --solo set pads' M and S");
      ok(!/muted|soloed/.test(togeda("kit", Q, "UI Kit", "--unmute", "Tap", "--unsolo", "Row,Tick")), "--unmute and --unsolo take them off");
      const upd = togeda("kit", Q, "UI Kit", "--update");
      ok(/5 pads printed again/.test(upd), `--update prints the sources again (${upd.split("\n")[0]})`);
      ok(/Tap {2}from UI Tap {2}-3 dB/.test(togeda("kit", Q, "UI Kit")), "and keeps the pad levels");
      ok(named(Q, "Tick")?.inactive && named(Q, "UI Kit Sources")?.inactive, "the sources are inactive again after");

      // kit --tracks by hand
      const { P: R } = make("ByHand", { parts }, "--no-tidy");
      const by = togeda("kit", R, "--tracks", "UI Tap,UI Row", "--name", "Taps");
      ok(/Taps \(kit, 2 pads/.test(by) && named(R, "Taps Sources")?.inactive, `kit --tracks makes a kit of the named tracks (${by.split("\n")[0]})`);
    }
  }
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
