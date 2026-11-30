// One Omnisphere host at a time (Leo 2026-11-29, "recs" on the headless speed outline, option 3). Two plug-in
// hosts with a Spectrasonics plug-in each clash on its STEAM check file (a "STEAM folder does not have write
// permission" dialog on the person's screen) and aren't faster, so every togeda on this computer takes turns
// with the host that loads one. Files in ~/.togeda, the sound map's own (PR 341) kept as they are:
// - host-wanted/<pid>: a song's togeda wants the host or has it. The sound map yields to these (it closes its
//   host after its current patch and waits).
// - host-map.busy: the sound map's pid while it has the host; a song's togeda waits for it to go.
// - host.busy: the pid of the song's togeda whose host has a Spectrasonics plug-in now (one at a time).
// Plug-ins from other makers don't take turns: Apple's and others' hosts still run side by side.
import { closeSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const KEEP = join(homedir(), ".togeda");
const WANTED = join(KEEP, "host-wanted"), MAP_BUSY = join(KEEP, "host-map.busy"), BUSY = join(KEEP, "host.busy");

/** Plug-ins that take turns: Spectrasonics' (Omnisphere, Keyscape, Trilian, Stylus RMX). */
export const takesTurns = (s: { plugin?: string; name?: string; vendor?: string }) =>
  /spectrasonics/i.test(s.vendor ?? "") || /omnisphere|keyscape|trilian|stylus ?rmx/i.test(`${s.name ?? ""} ${s.plugin ?? ""}`);

const alive = (pid: number) => { if (!pid) return false; try { process.kill(pid, 0); return true; } catch (e) { return (e as { code?: string }).code === "EPERM"; } };
const pidIn = (file: string) => { try { return Number(readFileSync(file, "utf8").trim()) || 0; } catch { return 0; } };
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

let held = false;
/** This process has the turn (its host may load Spectrasonics plug-ins). */
export const hasTurn = () => held;

/** Other live processes that want the host (songs' togeda), this one left out. */
export function othersWant(): number[] {
  try { return readdirSync(WANTED).map(Number).filter((p) => p && p !== process.pid && alive(p)); } catch { return []; }
}

/** Who has the turn now, in words, or null when nobody else does. */
function holder(): string | null {
  const map = pidIn(MAP_BUSY);
  if (map && map !== process.pid && alive(map)) return `the sound map (pid ${map})`;
  const other = pidIn(BUSY);
  if (other && other !== process.pid && alive(other)) return `another togeda (pid ${other})`;
  return null;
}

/**
 * Takes the turn before a host loads a Spectrasonics plug-in: says it wants it (the sound map yields after its
 * current patch, a serve with an idle host closes it), waits for whoever has it, then holds it until `releaseTurn`.
 * `wait: false` gives up at once when someone else has it (warm-ups never queue). Says once on stderr what it
 * waits for; past `maxMs` (15 minutes) it fails naming who has it.
 */
export async function takeTurn(opts: { wait?: boolean; maxMs?: number; say?: (w: string) => void } = {}): Promise<boolean> {
  if (held) return true;
  const say = opts.say ?? ((w) => process.stderr.write(`${w}\n`));
  mkdirSync(WANTED, { recursive: true });
  const mine = join(WANTED, String(process.pid));
  writeFileSync(mine, "");
  const until = Date.now() + (opts.maxMs ?? 15 * 60_000);
  let told = "";
  for (;;) {
    const who = holder();
    if (!who) {
      // host.busy is free or stale: take it (wx, so two who saw it free at once don't both).
      if (existsSync(BUSY) && !alive(pidIn(BUSY))) rmSync(BUSY, { force: true });
      try {
        const fd = openSync(BUSY, "wx");
        writeFileSync(fd, String(process.pid));
        closeSync(fd);
        held = true;
        if (told) say("the plug-in host is free: going on");
        return true;
      } catch { /* someone took it just now: wait for them */ }
    } else {
      if (opts.wait === false) { rmSync(mine, { force: true }); return false; }
      if (who !== told) { say(`waiting for the plug-in host: ${who} has Omnisphere (one at a time)`); told = who; }
      if (Date.now() > until) { rmSync(mine, { force: true }); throw new Error(`the plug-in host is still taken by ${who}: try again later`); }
    }
    await sleep(200);
  }
}

/** Gives the turn back (the host with the Spectrasonics plug-in has closed). */
export function releaseTurn() {
  if (pidIn(BUSY) === process.pid) rmSync(BUSY, { force: true });
  rmSync(join(WANTED, String(process.pid)), { force: true });
  held = false;
}

// A process that ends any way gives its turn back (a stale pid is passed over anyway).
process.once("exit", () => { if (held) releaseTurn(); });
