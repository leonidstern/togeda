// Links for taste profiles (Leo 2026-11-28, pick 2: "rendered, not played"; "need measures so wont be banned").
// With the person's own yt-dlp on the PATH (Unlicense; installed by them with brew, never bundled or fetched by
// Togeda), a link's audio-only stream is fetched to a temp folder, measured as a file and deleted at once; else
// the link is played silently (togeda-listen's process tap). Polite by design, as yt-dlp's own wiki advises:
// no cookies, no sign-in, no impersonation, proxies or tokens; one song at a time with 8-12 s before each
// (its "5-10 seconds between downloads"), requests 1 s apart, 2 MB/s at most, about 128 kbps audio, never video;
// each song fetched once ever (by its site's id, links.json), 50 songs a day per site, and a site that answers
// with 429 or a bot check is left alone for 24 hours (silent playback for its links meanwhile).
import { execFile, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import type { Measures } from "./taste";

const DIR = () => process.env.TOGEDA_TASTE_DIR ?? join(homedir(), ".togeda", "taste");
// In a folder of its own: a profile named "Links" would be links.json too (Mac file names ignore case).
const FILE = () => join(DIR(), "links", "links.json");
const DAY = 24 * 3600 * 1000;
export type LinkStore = {
  /** Measurements by "<extractor>:<id>": a song is fetched once ever. */
  songs: Record<string, { title: string; url: string; measures: Measures; at: string; via: string }>;
  /** Per site: today's count and a stop after a block. */
  sites: Record<string, { day: string; count: number; blockedUntil?: number; why?: string }>;
};
export const loadLinks = (): LinkStore => { try { return JSON.parse(readFileSync(FILE(), "utf8")) as LinkStore; } catch { return { songs: {}, sites: {} }; } };
export const saveLinks = (s: LinkStore) => { mkdirSync(join(DIR(), "links"), { recursive: true }); writeFileSync(FILE(), JSON.stringify(s, null, 1)); };

/** The person's yt-dlp (TOGEDA_YTDLP for tests), its version (a date) and whether YouTube can run (Deno, per its EJS page). */
export function ytdlp(): { bin: string; version: string; old: boolean; deno: boolean } | null {
  const which = (n: string) => { try { return execFileSync("/usr/bin/which", [n], { encoding: "utf8" }).trim() || null; } catch { return null; } };
  const bin = process.env.TOGEDA_YTDLP ?? which("yt-dlp");
  if (!bin || !existsSync(bin)) return null;
  let version = "";
  try { version = execFileSync(bin, ["--version"], { encoding: "utf8", timeout: 20_000 }).trim(); } catch { return null; }
  const m = /^(\d{4})\.(\d{2})\.(\d{2})/.exec(version);
  const old = m ? Date.now() - Date.UTC(+m[1], +m[2] - 1, +m[3]) > 60 * DAY : false;
  return { bin, version, old, deno: !!(process.env.TOGEDA_DENO ?? which("deno")) };
}

const run = (bin: string, args: string[], timeout: number) => new Promise<{ code: number; out: string; err: string }>((ok) => {
  execFile(bin, args, { encoding: "utf8", timeout, maxBuffer: 64 << 20 }, (e, out, err) => ok({ code: e ? (typeof (e as { code?: unknown }).code === "number" ? (e as { code: number }).code : 1) : 0, out, err }));
});
/** A block: too many requests, or a bot check. */
export const blocked = (err: string) => /HTTP Error 429|Too Many Requests|confirm you.re not a bot|rate.?limit|try again later/i.test(err);
const siteOf = (url: string) => { try { return new URL(url).hostname.replace(/^(www|m|music)\./, "").replace(/^.*\.bandcamp\.com$/, "bandcamp.com"); } catch { return "other"; } };
const today = () => new Date().toISOString().slice(0, 10);

/** What a link holds, without fetching audio: its songs (a playlist's or album's entries, else itself), each with its id. */
export async function entries(y: { bin: string }, url: string): Promise<{ site: string; list: { key: string; url: string; title: string }[]; error?: string; block?: boolean }> {
  const site = siteOf(url);
  const r = await run(y.bin, ["-J", "--flat-playlist", "--no-warnings", "--sleep-requests", "1", url], 120_000);
  if (r.code !== 0) return { site, list: [], error: (r.err.split("\n").find((l) => /ERROR/.test(l)) ?? r.err.trim().split("\n").pop() ?? "yt-dlp failed").replace(/^ERROR:\s*/, "").slice(0, 200), block: blocked(r.err) };
  const j = JSON.parse(r.out) as { _type?: string; id: string; title?: string; extractor_key?: string; ie_key?: string; webpage_url?: string; url?: string; entries?: { id: string; title?: string; ie_key?: string; url?: string; webpage_url?: string }[] };
  const ex = (j.extractor_key ?? j.ie_key ?? site).toLowerCase();
  if (j._type === "playlist" && j.entries) return { site, list: j.entries.filter((e) => e && e.id).map((e) => ({ key: `${(e.ie_key ?? ex).toLowerCase()}:${e.id}`, url: e.webpage_url ?? e.url ?? url, title: e.title ?? e.id })) };
  return { site, list: [{ key: `${ex}:${j.id}`, url: j.webpage_url ?? url, title: j.title ?? j.id }] };
}

/** A YouTube video's id from its link (watch?v=, youtu.be/, shorts/), when the link is one video and not a playlist. */
const youtubeId = (url: string) => (/youtu/.test(url) && !/[?&]list=|\/playlist/.test(url) ? /(?:[?&]v=|youtu\.be\/|\/shorts\/)([\w-]{11})/.exec(url)?.[1] ?? null : null);
/**
 * What every link holds, in one yt-dlp call (no audio): a single YouTube video by its link alone (no request at all),
 * the rest with `-J --flat-playlist` together (one start-up, requests 1 s apart).
 */
export async function entriesAll(y: { bin: string }, urls: string[]): Promise<Map<string, Awaited<ReturnType<typeof entries>>>> {
  const out = new Map<string, Awaited<ReturnType<typeof entries>>>(), ask: string[] = [];
  for (const u of urls) { const id = youtubeId(u); if (id) out.set(u, { site: siteOf(u), list: [{ key: `youtube:${id}`, url: u, title: id }] }); else ask.push(u); }
  if (!ask.length) return out;
  const r = await run(y.bin, ["-J", "--flat-playlist", "--ignore-errors", "--no-warnings", "--sleep-requests", "1", ...ask], 300_000);
  for (const line of r.out.split("\n").filter((l) => l.startsWith("{"))) {
    const j = JSON.parse(line) as { _type?: string; id: string; title?: string; extractor_key?: string; ie_key?: string; webpage_url?: string; original_url?: string; entries?: { id: string; title?: string; ie_key?: string; url?: string; webpage_url?: string }[] };
    const u = ask.find((x) => x === j.original_url) ?? ask.find((x) => !out.has(x) && (x === j.webpage_url || x.includes(j.id)));
    if (!u) continue;
    const site = siteOf(u), ex = (j.extractor_key ?? j.ie_key ?? site).toLowerCase();
    out.set(u, j._type === "playlist" && j.entries
      ? { site, list: j.entries.filter((e) => e && e.id).map((e) => ({ key: `${(e.ie_key ?? ex).toLowerCase()}:${e.id}`, url: e.webpage_url ?? e.url ?? u, title: e.title ?? e.id })) }
      : { site, list: [{ key: `${ex}:${j.id}`, url: j.webpage_url ?? u, title: j.title ?? j.id }] });
  }
  const errs = r.err.split("\n").filter((l) => /ERROR/.test(l));
  for (const u of ask) if (!out.has(u)) {
    const line = errs.find((l) => { const m = /\] ([^:]+):/.exec(l); return !!m && u.includes(m[1].split("/").pop()!); }) ?? errs[0] ?? "ERROR: nothing found";
    out.set(u, { site: siteOf(u), list: [], error: line.replace(/^ERROR:\s*/, "").slice(0, 200), block: blocked(line) });
  }
  return out;
}

/** The audio as a file togeda-render reads (WAV, FLAC, MP3): an AAC/M4A through the Mac's afconvert, else ffmpeg when here. */
export function readable(file: string): string {
  if (/\.(wav|flac|mp3|aiff?)$/i.test(file)) return file;
  const out = file.replace(/\.[^.]+$/, "") + ".dec.wav";
  try { execFileSync("/usr/bin/afconvert", ["-f", "WAVE", "-d", "LEI16", file, out], { stdio: "ignore" }); return out; } catch { /* not a format the Mac reads */ }
  try { execFileSync("ffmpeg", ["-v", "error", "-y", "-i", file, "-ac", "2", out], { stdio: "ignore" }); return out; } catch { /* no ffmpeg */ }
  throw new Error(`can't read ${file.split(".").pop()} audio here (install ffmpeg, or the site gives another format)`);
}

/**
 * A site's songs in one yt-dlp run (its start-up and cache once; its own sleeps between songs): the smallest
 * audio-only stream (YouTube's 48 kbps AAC, Bandcamp's 128 kbps MP3: tempo, key, energy and chords match the
 * full stream; bands over 8 kHz and brightness are rough), into a private temp folder; `use` gets each file as
 * yt-dlp finishes it, then it's deleted. All of it goes at the end (also on an error or Ctrl+C). Stops at a block.
 */
export async function renderBatch(y: { bin: string }, songs: { key: string; url: string; title: string }[], use: (song: { key: string; url: string; title: string }, file: string) => Promise<void>, say: (w: string) => void):
  Promise<{ done: string[]; failed: { key: string; error: string }[]; block: string | null }> {
  const dir = mkdtempSync(join(tmpdir(), "togeda-link-"));
  const clean = () => rmSync(dir, { recursive: true, force: true });
  const onInt = () => { clean(); process.exit(130); };
  process.once("SIGINT", onInt);
  // Matched back by the URL given (a flat playlist's id can differ from the song's own once fully read).
  const byUrl = new Map(songs.map((x) => [x.url, x])), byId = new Map(songs.map((x) => [x.key.split(":").slice(1).join(":"), x]));
  const times = process.env.TOGEDA_LINK_TIMES ? (w: string) => say(`[${((Date.now() - t0) / 1000).toFixed(1)} s] ${w}`) : () => {};
  const t0 = Date.now();
  const done: string[] = [], failed: { key: string; error: string }[] = [];
  let block: string | null = null, bytes = 0;
  try {
    writeFileSync(join(dir, "list.txt"), songs.map((x) => x.url).join("\n") + "\n");
    await new Promise<void>((ok) => {
      const p = spawn(y.bin, ["-a", join(dir, "list.txt"), "--no-playlist", "-f", "worstaudio[ext=m4a]/worstaudio[ext=mp3]/bestaudio[ext=m4a]/bestaudio[ext=mp3]/worstaudio",
        "-o", join(dir, "%(id)s.%(ext)s"), "--print", "after_move:%(original_url)s\t%(filepath)s\t%(title)s", "--ignore-errors",
        "--sleep-requests", "1", "--sleep-interval", "8", "--max-sleep-interval", "12", "--limit-rate", "2M", "--no-part", "--no-mtime", "--no-warnings", "--no-progress"], { stdio: ["ignore", "pipe", "pipe"] });
      let buf = "", queue = Promise.resolve();
      p.stdout.on("data", (d) => {
        buf += d;
        let i;
        while ((i = buf.indexOf("\n")) >= 0) {
          const [orig, file, title] = buf.slice(0, i).split("\t");
          buf = buf.slice(i + 1);
          const song = byUrl.get(orig) ?? byId.get(orig);
          if (!song || !file) continue;
          if (title && title !== "NA") song.title = title;
          times(`fetched ${song.title} (${(statSync(file).size / 1e6).toFixed(2)} MB)`);
          bytes += statSync(file).size;
          // Measured while yt-dlp waits before the next song (its sleep runs on regardless).
          queue = queue.then(async () => {
            let dec = "";
            try {
              const c0 = Date.now();
              dec = readable(file);
              const c1 = Date.now();
              await use(song, dec);
              times(`measured ${song.title}: convert ${((c1 - c0) / 1000).toFixed(1)} s, analysis ${((Date.now() - c1) / 1000).toFixed(1)} s`);
              done.push(song.key);
            } catch (e) { failed.push({ key: song.key, error: (e as Error).message }); }
            for (const f of [file, dec]) if (f) rmSync(f, { force: true });
          });
        }
      });
      p.stderr.on("data", (d) => {
        for (const line of String(d).split("\n").filter((l) => /ERROR/.test(l))) {
          const id = /\[\w+\] ([\w-]+):/.exec(line)?.[1];
          const song = id ? byId.get(id) ?? songs.find((x) => x.url.includes(id)) : undefined;
          const err = line.replace(/^ERROR:\s*/, "").slice(0, 200);
          if (blocked(line)) { block = err; p.kill(); }
          failed.push({ key: song?.key ?? "?", error: err });
          say(`yt-dlp: ${err}`);
        }
      });
      p.on("close", () => { queue.then(() => ok()); });
    });
  } finally { clean(); process.removeListener("SIGINT", onInt); }
  times(`batch done: ${done.length} songs, ${(bytes / 1e6).toFixed(1)} MB fetched`);
  return { done, failed, block };
}

/** A site's state today: blocked (until when), or over the day's cap; counts a song when `take`. */
export function siteGate(store: LinkStore, site: string, cap: number): string | null {
  const s = (store.sites[site] ??= { day: today(), count: 0 });
  if (s.day !== today()) s.day = today(), s.count = 0;
  if (s.blockedUntil && s.blockedUntil > Date.now()) return `${site} asked to slow down (${s.why ?? "429"}): left alone until ${new Date(s.blockedUntil).toISOString().slice(0, 16).replace("T", " ")} UTC`;
  if (s.count >= cap) return `${cap} songs from ${site} today (the day's cap; --limit changes it): it continues tomorrow`;
  return null;
}
export function block(store: LinkStore, site: string, why: string) { const s = (store.sites[site] ??= { day: today(), count: 0 }); s.blockedUntil = Date.now() + DAY; s.why = why.slice(0, 120); }
