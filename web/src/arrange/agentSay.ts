// What an agent's edit did, in a few words (Leo 2026-11-30, "no need to say each detail"): an edit's name is the
// `togeda` command lines it ran ("batch of 7: fx Whoosh param 2 1000 0; …"), which a person shouldn't have to read.
// sayEdit turns them into one short line ("Whoosh AUFilter: Cutoff, Resonance", "Whoosh volume −9 dB")
// with names from the project as it is now; the lines themselves stay behind the card's Show Steps.

import type { Model, Track } from "./model";

/** An edit's short line, the command lines behind it (one per step, "…" when the name was cut) and how many it ran. */
/** `phrases`: every thing changed, one each (a chat entry lists them for several runs, ui/Collab.tsx EditGroup). */
export type Said = { say: string; steps: string[]; n: number; phrases: string[] };

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const db = (v: string) => { const n = Number(v); return Number.isFinite(n) ? `${n > 0 ? "+" : n < 0 ? "−" : ""}${Math.abs(n)} dB` : v; };
const list = (xs: string[], most = 3) => (xs.length <= most ? xs.join(", ") : `${xs.slice(0, most - 1).join(", ")} and ${xs.length - most + 1} more`);

/** "a b 'c d' --x 1" as words, quotes kept together. */
function words(line: string): string[] {
  return [...line.matchAll(/'([^']*)'|"([^"]*)"|(\S+)/g)].map((m) => m[1] ?? m[2] ?? m[3]);
}

/** Positional words and --flags (a flag's value is the next word unless that is a flag too). */
function parse(args: string[]): { pos: string[]; flags: Map<string, string> } {
  const pos: string[] = [], flags = new Map<string, string>();
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (!a.startsWith("--")) { pos.push(a); continue; }
    const v = args[i + 1];
    if (v !== undefined && !v.startsWith("--")) { flags.set(a.slice(2), v); i++; } else flags.set(a.slice(2), "");
  }
  return { pos, flags };
}

/** Verbs for commands whose line is just "<verb> <what they worked on>". */
const VERB: Record<string, string> = {
  split: "Split", trim: "Trimmed", fade: "Faded", move: "Moved", copy: "Copied", reverse: "Reversed", normalize: "Normalized",
  consolidate: "Consolidated", heal: "Healed", cut: "Cut", strip: "Stripped silence on", kit: "Made a drum kit from",
  "quantize-audio": "Quantized", commit: "Committed", process: "Processed", vary: "Varied", alias: "Linked",
  "copy-bars": "Copied bars on", bars: "Wrote bars on", cc: "Drew controllers on", transform: "Changed notes on",
  "midi-import": "Imported MIDI", import: "Imported", pattern: "Wrote a pattern", score: "Wrote the score",
  "match-groove": "Matched the groove", scale: "Set the scale", role: "Set the role of", loop: "Made a loop from",
  group: "Grouped", vca: "Made a VCA", "mix-group": "Made a mix group", conform: "Conformed to a new cut", scene: "Changed scenes",
};

/**
 * One short line for an edit's name (its `what`: one command line, or "batch of N: line; line; …"), and its steps.
 * The model names clips (#id), tracks given by number, plug-ins by slot and their parameters.
 */
export function sayEdit(what: string, model?: Model): Said {
  const b = /^batch of (\d+): ([^]*)$/.exec(what);
  const more = b ? / ?; …$/.test(b[2]) : false;
  const steps = b ? b[2].replace(/ ?; …$/, "").split("; ").filter(Boolean) : [what];
  const n = b ? Math.max(Number(b[1]), steps.length) : 1;
  const all = [...(model?.tracks() ?? []), ...(model?.returns() ?? [])];
  const trackOf = (ref: string): Track | undefined => {
    if (ref.toLowerCase() === "main") return model?.masterTrack() ?? undefined;
    return all.find((t) => t.id === ref) ?? all.find((t) => t.name === ref) ?? (/^\d+$/.test(ref) ? model?.tracks()[Number(ref) - 1] : undefined);
  };
  const name = (ref: string) => {
    if (ref.startsWith("#")) { const c = model?.clip(ref.slice(1))?.get("name"); return typeof c === "string" && c ? c : "a clip"; }
    if (ref.toLowerCase() === "main") return "Main";
    return trackOf(ref)?.name ?? ref;
  };
  const slotOf = (t: Track | undefined, ref: string) => (!t ? undefined : /^\d+$/.test(ref) ? t.fx[Number(ref) - 1] : t.fx.find((f) => f.key === ref || f.name.toLowerCase() === ref.toLowerCase()));

  // One phrase per thing changed: lines on the same thing (a plug-in's settings, a track's volume) merge.
  const said = new Map<string, () => string>();
  const params = new Map<string, Set<string>>(), mixes = new Map<string, Map<string, string>>();
  const put = (key: string, f: () => string) => { said.delete(key); said.set(key, f); }; // the last line on a thing says it
  for (const step of steps) {
    const [cmd, ...rest] = words(step);
    const { pos, flags } = parse(rest);
    const t = pos[0] ?? "", tn = name(t);
    if (cmd === "mix") {
      // A track's volume, pan and mute as one phrase ("Whoosh volume −9 dB, pan 30% left"), the last value each.
      const m = mixes.get(tn) ?? new Map<string, string>();
      mixes.set(tn, m);
      if (flags.has("volume")) m.set("volume", `volume ${db(flags.get("volume")!)}`);
      if (flags.has("pan")) {
        const p = Number(flags.get("pan"));
        m.set("pan", `pan ${!Number.isFinite(p) ? flags.get("pan") : p === 0 ? "center" : `${Math.round(Math.abs(p) * 100)}% ${p < 0 ? "left" : "right"}`}`);
      }
      if (flags.has("mute")) m.set("mute", flags.get("mute") === "off" ? "unmuted" : "muted");
      put(`mix:${tn}`, () => `${tn} ${[...m.values()].join(", ")}`);
    } else if (cmd === "fx") {
      const act = pos[1] ?? "", tr = trackOf(t), s = slotOf(tr, pos[2] ?? "");
      const plug = s?.name ?? (pos[2] && !/^\d+$/.test(pos[2]) ? pos[2] : "a plug-in"), on = s ? `${tn} ${s.name}` : tn;
      if (act === "param") {
        const key = `fx:${tn}:${pos[2]}`;
        const set = params.get(key) ?? new Set<string>();
        set.add(s?.info?.find((p) => p.id === pos[3] || p.name.toLowerCase() === (pos[3] ?? "").toLowerCase())?.name ?? "");
        params.set(key, set);
        put(key, () => { const ns = [...set].filter(Boolean); return `${on}: ${ns.length && ns.length <= 3 && ns.length === set.size ? ns.join(", ") : `${set.size} setting${set.size === 1 ? "" : "s"}`}`; });
      } else if (act === "add") put(`fxadd:${tn}:${step}`, () => `Added ${pos.slice(2).join(" ") || "a plug-in"} on ${tn}`);
      else if (act === "remove") put(`fxrm:${tn}:${pos[2]}`, () => `Removed ${/^\d+$/.test(pos[2] ?? "") ? "a plug-in" : plug} from ${tn}`);
      else if (act === "bypass") put(`fxby:${tn}:${pos[2]}`, () => `${pos[3] === "off" ? "Turned on" : "Bypassed"} ${plug} on ${tn}`);
      else if (act === "move") put(`fxmv:${tn}:${pos[2]}`, () => `Moved ${plug} on ${tn}`);
      else if (["preset", "patch", "fxrack", "effect"].includes(act)) put(`fxp:${tn}:${pos[2]}`, () => `${on}: ${pos.slice(3).join(" ") || act}`);
      else if (act === "rack") put(`rack:${tn}`, () => `Made a rack on ${tn}`);
      else if (act === "macro") put(`macro:${tn}`, () => `${tn} macros`);
      else put(`fx:${tn}:${act}`, () => `${tn} plug-ins`);
    } else if (cmd === "auto") {
      const what = pos[1] && !pos[1].includes("=") ? pos[1] : "vol";
      const [pl, pa] = what.split("/");
      const lane = what === "vol" ? "volume" : what === "pan" ? "pan" : `${pl}${pa ? ` ${slotOf(trackOf(t), pl)?.info?.find((p) => p.id === pa || p.name.toLowerCase() === pa.toLowerCase())?.name ?? pa}` : ""}`;
      put(`auto:${tn}:${what}`, () => `${flags.has("clear") ? "Cleared " : ""}${tn} ${lane} automation`);
    } else if (cmd === "notes") {
      const add = /(\d+) notes?/.exec(step);
      put(`notes:${tn}:${step}`, () => flags.has("clear") ? `Cleared the notes in ${tn}` : flags.has("remove") ? `Removed notes from ${tn}` : `${add ? `Added ${add[1]} note${add[1] === "1" ? "" : "s"}` : "Changed notes"} in ${tn}`);
    } else if (cmd === "midi") put(`midi:${step}`, () => `New MIDI clip on ${tn}${flags.has("at") ? ` at bar ${flags.get("at")}` : ""}`);
    else if (cmd === "track" || cmd === "midi-track") put(`track:${step}`, () => `New ${cmd === "midi-track" ? "MIDI " : ""}track ${pos.join(" ")}`);
    else if (cmd === "return") put(`return:${step}`, () => "New return track");
    else if (cmd === "rename") put(`rename:${t}`, () => `Renamed ${t.startsWith("#") ? tn : t} to ${pos.slice(1).join(" ")}`);
    else if (cmd === "delete") put(`delete:${step}`, () => `Deleted ${list(pos.map((x) => (x.startsWith("#") ? "a clip" : name(x))))}`);
    else if (cmd === "gain") put(`gain:${step}`, () => `${pos.length > 2 ? `${pos.length - 1} clips` : tn} gain ${db(pos[pos.length - 1])}`);
    else if (cmd === "warp") put(`warp:${step}`, () => `Warp ${pos.includes("off") ? "off" : "on"} for ${tn}`);
    else if (cmd === "tempo") put("tempo", () => (/^\d+(\.\d+)?$/.test(t) && pos.length === 1 ? `Tempo ${t} BPM` : "Changed the tempo map"));
    else if (cmd === "section") {
      const act = pos[1];
      put(`section:${step}`, () => /^\d/.test(t) && act ? `Section ${pos.slice(1).join(" ")} at bar ${t}`
        : act === "duplicate" ? `Duplicated section ${t}` : act === "delete" ? `Deleted section ${t}` : act === "move" || act === "copy" ? `${act === "move" ? "Moved" : "Copied"} section ${t}` : "Changed sections");
    } else if (cmd === "offer") {
      // Sounds offered to try (offers.ts): "Hat Loop: 4 sounds to try", or what was kept or cleared.
      const where = t.startsWith("#") ? tn : t.replace("/", " ");
      const n = pos.length - 1 + rest.filter((x) => x === "--patch" || x === "--preset" || x === "--state" || x === "--cut").length;
      put(`offer:${t}`, () => flags.has("keep") ? `${where}: kept ${flags.get("keep")}` : flags.has("clear") ? `Cleared the sounds to try on ${where}`
        : `${where}: ${n} sound${n === 1 ? "" : "s"} to try`);
    } else if (cmd === "send") put(`send:${tn}:${pos[1]}`, () => `${tn} send to ${pos[1] ?? "a return"} ${pos[2] === "off" ? "off" : db(pos[2] ?? "")}`);
    else if (cmd === "route") put(`route:${tn}`, () => `${tn} output to ${flags.get("output") || "Main"}`);
    else if (cmd === "time") put(`time:${step}`, () => (t === "delete" ? `Deleted bars ${flags.get("from")}–${flags.get("to")}` : `Inserted time at bar ${flags.get("at")}`));
    else if (VERB[cmd]) {
      const on = pos.filter((x) => !/^\d+(\.\d+)?$/.test(x)).map((x) => (x.startsWith("#") ? "#" : name(x)));
      const clips = on.filter((x) => x === "#").length, named = [...new Set(on.filter((x) => x !== "#"))];
      const what2 = ["import", "midi-import", "pattern", "score", "match-groove", "scale", "conform", "scene", "group", "vca", "mix-group"].includes(cmd) ? []
        : clips > 1 ? [`${clips} clips`, ...named] : clips === 1 ? [name(pos.find((x) => x.startsWith("#"))!), ...named] : named;
      put(`${cmd}:${step}`, () => `${VERB[cmd]}${what2.length ? ` ${list(what2)}` : ""}`);
    } else put(`line:${step}`, () => step);
  }
  const phrases = [...said.values()].map((f) => cap(f()));
  const shown = phrases.length <= 2 ? phrases.join(", ") : `${phrases.slice(0, 2).join(", ")} and ${phrases.length - 2 + (more ? 1 : 0)} more`;
  // No count: Show Steps has it (Leo 2026-11-30, "no need to say each detail").
  return { say: shown, steps: more ? [...steps, "…"] : steps, n, phrases };
}
