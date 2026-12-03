// Shared pieces of the scenario tests (../scenarios-e2e.mjs): opening a
// project as a persona, importing fixtures, exporting and measuring audio in
// the page, the persona's habit keys, and the result each scenario reports.
//
// A scenario's checks are Pass or Fail; a check for something Togeda doesn't
// do yet is Missing (it doesn't fail the run). Habit keys (what a Pro Tools
// or Logic user presses without thinking) are logged, never failed.

import { inflateRawSync } from "node:zlib";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export const RATE = 48000;

/** One scenario's result: its checks, the habit keys it pressed, and its pictures. */
export class Result {
  constructor(id, title, out) {
    Object.assign(this, { id, title, out, checks: [], habits: [], shots: [], notes: [], ms: 0, error: null });
  }
  ok(name, cond, detail = "") {
    this.checks.push({ name, status: cond ? "pass" : "fail", detail: String(detail ?? "") });
    console.log(`  ${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
    return !!cond;
  }
  /** Something the scenario needs that Togeda doesn't have (yet). */
  missing(name, detail = "") {
    this.checks.push({ name, status: "missing", detail });
    console.log(`  MISSING ${name}${detail ? `: ${detail}` : ""}`);
  }
  /** A check this run couldn't make (a browser or service it doesn't have): reported, not counted. */
  skip(name, why = "") {
    this.checks.push({ name, status: "skipped", detail: why });
    console.log(`  SKIP ${name}${why ? `: ${why}` : ""}`);
  }
  note(text) { this.notes.push(text); console.log(`  note: ${text}`); }
  async shot(page, name, clip) {
    if (!this.out) return;
    const file = `${this.id}-${name}.png`;
    await page.screenshot({ path: join(this.out, file), clip }).catch(() => {});
    this.shots.push(file);
  }
  get verdict() {
    if (this.skipped && !this.error) return "Skip";
    if (this.error || this.checks.some((c) => c.status === "fail")) return "Fail";
    if (this.checks.some((c) => c.status === "missing")) return "Gaps";
    return this.checks.some((c) => c.status === "pass") ? "Pass" : "Fail";
  }
  /** The summary line's detail: the first failure, else the first gap, else the headline check. */
  get line() {
    if (this.error) return `error: ${this.error}`;
    const c = this.checks.find((x) => x.status === "fail") ?? this.checks.find((x) => x.status === "missing") ?? this.checks.find((x) => x.detail) ?? this.checks[0];
    return c ? `${c.name}${c.detail ? ` (${c.detail})` : ""}` : "no checks ran";
  }
  toJSON() {
    const { id, title, checks, habits, shots, notes, ms, error } = this;
    return { id, title, verdict: this.verdict, line: this.line, checks, habits, shots, notes, ms, error };
  }
}

/**
 * A fresh project for a persona: Anna (or another dev user) on arrange.html,
 * Mac keys, the persona's key set ("pt" or "logic"), saved and ready.
 */
export async function open(env, { user = "anna", keys = "pt", project = randomUUID(), viewport = { width: 1440, height: 860 }, mobile = false, extra = "" } = {}) {
  const ctx = await env.browser.newContext({ viewport, deviceScaleFactor: mobile ? 3 : 2, isMobile: mobile, hasTouch: mobile, acceptDownloads: true });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; delete window.showSaveFilePicker; });
  if (!mobile) await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
  await ctx.addInitScript((k) => { try { localStorage.setItem("togeda.keys", k); } catch { /* */ } }, keys);
  await ctx.addInitScript(installAnalysis);
  const page = await ctx.newPage();
  page.errors = [];
  page.on("pageerror", (e) => { page.errors.push(e.message); console.log("  page error", e.message); });
  env.contexts.push(ctx);
  await page.goto(`${env.app}arrange.html?project=${project}&dev_user=${user}&relay=${env.relay}${extra}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved" && window.__arrange.status().engine, null, { timeout: 30000 });
  return { ctx, page, project };
}

// The page's protocol (src/protocol.ts): an older X-Daw gets 426 from the api.
const PROTOCOL = readFileSync(new URL("../../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
/** The api as a dev user (needs env.api): the reply's JSON, or null. */
export const api = (env, user, path, method = "GET", body) => fetch(`${env.api}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, "X-Dev-User": user }, body: body ? JSON.stringify(body) : undefined,
}).then((r) => r.json().catch(() => null));
/** A named project on the server (as Projects' New Project makes it), for what needs one: versions, Import Tracks, Save as New Project. */
export const project = async (env, name, user = "anna") => {
  const id = (await api(env, user, "/v1/projects", "POST", { name }))?.id;
  if (!id) throw new Error(`the api made no project "${name}"`);
  return id;
};
/** Until everything is on the server (Saved, nothing waiting for the relay's ack). */
export const saved = (page, ms = 60000) => until(page, () => __arrange.status().text === "Saved" && !__arrange.status().unacked, null, ms);

/** The Demo Song (F5 stands in for it): five tracks, sections, vocal takes, rendered audio in the page. */
export async function demo(page) {
  await page.click("#demo");
  await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 40000 });
  await settle(page);
  return ids(page);
}

/** Track ids by name. */
export const ids = (page) => page.evaluate(() => Object.fromEntries(__arrange.model.allTracks().map((t) => [t.name, t.id])));

/** Waits until two exports of the mix in a row match (the demo's better audio copies arrive for a while). */
export async function settle(page) {
  let last = null;
  for (let i = 0; i < 8; i++) {
    const r = await page.evaluate(async () => { const f = await __sc.export({ kind: "mix" }, "settle"); return __sc.rms("settle:mix"); });
    if (last !== null && Math.abs(r - last) < 1e-3) return;
    last = r;
    await sleep(1200);
  }
}

/** Imports files as the Import button does (each on a new track), waiting until they are decoded. */
export async function importFiles(page, files, { timeout = 60000 } = {}) {
  const before = await page.evaluate(() => __arrange.model.clips().length);
  await page.setInputFiles("#file", files);
  await page.waitForFunction(({ n }) => {
    const a = __arrange, cs = a.model.clips();
    return cs.length >= n && cs.every((c) => !c.blob || a.media.get(c.blob));
  }, { n: before + files.length }, { timeout });
  await sleep(300);
}

/** Clips, sorted by track order then start: id, track name, start tick, start/offset/length in frames. */
export const clips = (page, track) => page.evaluate((track) => {
  const m = __arrange.model, order = m.allTracks().map((t) => t.id);
  return m.clips().filter((c) => !c.lane && (!track || m.track(c.span.t)?.name === track))
    .map((c) => ({ id: c.id, name: c.name, track: m.track(c.span.t)?.name, t: c.span.t, s: c.span.s, o: c.span.o, n: c.span.n, gain: c.gainDb ?? 0, muted: !!c.muted }))
    .sort((a, b) => order.indexOf(a.t) - order.indexOf(b.t) || a.s - b.s);
}, track ?? null);

/** Runs a command by id, as its menu item does. */
export const command = (page, id) => page.evaluate((id) => __arrange.command(id), id);

/** Selects clips by id (as clicks would). */
export const select = (page, list) => page.evaluate((list) => { __arrange.st.range = null; __arrange.st.selection = list; __arrange.act.invalidate(); }, list);

/** Selects a time range on tracks (by id), as a drag would. */
export const range = (page, s, e, tracks) => page.evaluate(({ s, e, tracks }) => __arrange.act.selectRange({ s, e, tracks }), { s, e, tracks });

/** Waits for a page condition; false when it doesn't come. */
export async function until(page, fn, arg, ms = 8000) {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
}

/** Types into a field as a person does: click, select all, type, Enter. */
export async function typeInto(page, sel, text) {
  await page.click(sel);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type(String(text));
  await page.keyboard.press("Enter");
  await sleep(200);
}

/** Screen point of a tick on a row (by row key or track id), f of the way down it. */
export const at = (page, tick, row, f = 0.5) => page.evaluate(({ tick, row, f }) => {
  const a = __arrange, st = a.st, r = a.rows().find((x) => x.key === row || (x.trackId === row && x.kind === "track"));
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + a.rulerH + r.y - st.scrollY + r.h * f };
}, { tick, row, f });

/** Drags with the mouse from one tick to another on a row (a range, or a take lane's selection). */
export async function drag(page, row, s, e, f = 0.6) {
  const a = await at(page, s, row, f), b = await at(page, e, row, f);
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move((a.x + b.x) / 2, a.y, { steps: 4 });
  await page.mouse.move(b.x, b.y, { steps: 4 });
  await page.mouse.up();
  await sleep(250);
}

/**
 * Selects tracks as a person does: a click on the first header, Cmd-click on
 * the rest. Tries again when a click landed while the headers were moving
 * (right after an import or an undo).
 */
export async function heads(page, list) {
  for (let tries = 0; tries < 3; tries++) {
    for (const [i, id] of list.entries()) {
      await page.evaluate((id) => __arrange.revealTrack(id), id);
      const b = await page.locator(`#headers .th[data-track="${id}"]`).boundingBox();
      if (i) await page.keyboard.down("Meta");
      await page.mouse.click(b.x + b.width - 12, b.y + 6);
      if (i) await page.keyboard.up("Meta");
    }
    await sleep(150);
    const ok = await page.evaluate((ids) => { const st = __arrange.st; return ids.length === 1 ? st.selectedTrack === ids[0] : ids.every((x) => st.trackSel.includes(x)) && st.trackSel.length === ids.length; }, list);
    if (ok) return;
    await sleep(300);
  }
}

/**
 * A comment through New Comment… in the Comments panel, on the selection
 * (a range on tracks, ticks) or at the playhead. Returns the thread's id.
 */
export async function comment(page, { s, e = null, tracks = [], body }) {
  if (!(await page.locator("#comments-tab-pins").count())) await page.click("#comments-toggle");
  await page.click("#comments-tab-pins");
  if (e !== null) await range(page, s, e, tracks);
  else { await page.evaluate(() => __arrange.act.selectRange(null)); await locate(page, s); }
  await page.click("[data-new-comment]");
  await page.waitForSelector("#new-comment");
  await page.click("#new-comment [data-where]");
  await page.getByRole("option", { name: e !== null ? /^Selection:/ : /^Playhead:/ }).first().click();
  await page.fill("#new-comment-body", body);
  await page.click("[data-post-new]");
  await page.waitForFunction((b) => __arrange.collab()?.threads().some((t) => t.body === b), body, { timeout: 15000 });
  return page.evaluate((b) => __arrange.collab().threads().find((t) => t.body === b).id, body);
}

/** Seconds of the song to ticks, and back (tempo map included). */
export const sec2tick = (page, sec) => page.evaluate((s) => Math.round(__arrange.model.framesToTicks(s * __arrange.model.rate())), sec);
export const tick2sec = (page, t) => page.evaluate((t) => __arrange.model.ticksToFrames(t) / __arrange.model.rate(), t);

/** Moves the playhead to a tick. */
export const locate = (page, tick) => page.evaluate((t) => __arrange.locate(t), tick);

/** Focuses the timeline, so keys go to the arrangement. */
export async function focusTimeline(page) {
  await page.evaluate(() => { document.activeElement?.blur?.(); });
  await page.locator("#canvas").focus().catch(() => {});
}

/** A quick look at what a key changed, to name it in the habit log. */
const look = (page) => page.evaluate(() => {
  const a = __arrange, st = a.st;
  return {
    clips: a.model.clips().map((c) => `${c.id}:${c.span.t}:${c.span.s}:${c.span.o}:${c.span.n}:${c.gainDb ?? 0}:${c.muted ? 1 : 0}`).sort().join("|"),
    tracks: a.model.allTracks().map((t) => `${t.id}:${t.name}:${t.volumeDb}:${t.mute}`).join("|"),
    markers: a.model.markers().length,
    zoom: st.pxPerTick, scroll: st.scrollTick,
    playing: a.engine.playing(), loop: `${st.loop.s}-${st.loop.e}`, view: document.querySelector("#session:not([hidden])") ? "session" : "arrange",
    dialog: document.querySelector("[role=dialog] h2, [role=dialog] [slot=title], [role=dialog]")?.textContent?.trim().slice(0, 40) ?? "",
    toast: document.querySelector("#toast")?.textContent?.trim().slice(0, 80) ?? "",
  };
});
function changed(a, b) {
  const out = [];
  if (a.clips !== b.clips) out.push("changed clips");
  if (a.tracks !== b.tracks) out.push("changed tracks");
  if (a.markers !== b.markers) out.push("added a section");
  if (a.zoom !== b.zoom) out.push(b.zoom > a.zoom ? "zoomed in" : "zoomed out");
  else if (a.scroll !== b.scroll) out.push("scrolled");
  if (a.playing !== b.playing) out.push(b.playing ? "started playback" : "stopped playback");
  if (a.loop !== b.loop) out.push("changed the loop");
  if (a.view !== b.view) out.push(`switched to ${b.view === "session" ? "Session View" : "Arrangement"}`);
  if (b.dialog && b.dialog !== a.dialog) out.push(`opened "${b.dialog}"`);
  if (b.toast && b.toast !== a.toast) out.push(`said "${b.toast}"`);
  return out.length ? out.join(", ") : "nothing";
}

/**
 * A key the persona presses from habit. `does` checks that it did what the
 * persona's DAW does (after the press); when it didn't, the log says what
 * happened instead, and anything it changed is undone.
 */
export async function habit(page, r, { key, app, means, does }) {
  await focusTimeline(page);
  const a = await look(page);
  await page.keyboard.press(key);
  await sleep(250);
  const b = await look(page);
  const worked = does ? !!(await does()) : false;
  const what = changed(a, b);
  r.habits.push({ key, app, means, worked, what: worked ? "works" : what });
  console.log(`  habit ${key} (${app}: ${means}): ${worked ? "works" : what}`);
  if (!worked) {
    if (b.dialog && b.dialog !== a.dialog) await page.keyboard.press("Escape");
    if (b.playing && !a.playing) await page.evaluate(() => __arrange.stop());
    if (b.clips !== a.clips || b.tracks !== a.tracks || b.markers !== a.markers) await page.evaluate(() => __arrange.command("undo"));
    if (b.view !== a.view) await page.evaluate(() => __arrange.command("view"));
    await sleep(150);
  }
  return worked;
}

// ---------- Audio in the page ----------

/**
 * Installed in every page (addInitScript): exports through the app's own
 * export code, parsed WAVs kept by key, and measurements on them, so the
 * samples never cross into Node.
 */
function installAnalysis() {
  const store = {};
  const db = (x) => 20 * Math.log10(x || 1e-12);
  function parseWav(buf) {
    const v = new DataView(buf);
    let o = 12, fmt = null, data = null, bext = null, chunks = [];
    while (o + 8 <= buf.byteLength) {
      const id = String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3)), size = v.getUint32(o + 4, true);
      chunks.push(id);
      if (id === "fmt ") fmt = { tag: v.getUint16(o + 8, true), ch: v.getUint16(o + 10, true), rate: v.getUint32(o + 12, true), bits: v.getUint16(o + 22, true) };
      if (fmt && fmt.tag === 0xfffe && id === "fmt ") fmt.tag = v.getUint16(o + 8 + 24, true);
      if (id === "data") data = { at: o + 8, size };
      if (id === "bext") bext = { ref: v.getUint32(o + 8 + 338, true) + v.getUint32(o + 8 + 342, true) * 2 ** 32, desc: new TextDecoder().decode(new Uint8Array(buf, o + 8, 256)).replace(/\0.*$/s, "") };
      o += 8 + size + (size & 1);
    }
    const bps = fmt.bits / 8, frames = Math.floor(data.size / (bps * fmt.ch));
    const ch = Array.from({ length: fmt.ch }, () => new Float32Array(frames));
    for (let i = 0; i < frames; i++) for (let c = 0; c < fmt.ch; c++) {
      const p = data.at + (i * fmt.ch + c) * bps;
      ch[c][i] = fmt.tag === 3 ? v.getFloat32(p, true)
        : bps === 3 ? (((v.getUint8(p) | (v.getUint8(p + 1) << 8) | (v.getInt8(p + 2) << 16))) / 8388608)
        : bps === 2 ? v.getInt16(p, true) / 32768 : v.getInt32(p, true) / 2147483648;
    }
    return { ch, rate: fmt.rate, bits: fmt.bits, float: fmt.tag === 3, frames, bext, chunks };
  }
  const span = (k, a, b) => { const f = store[k]; if (!f) throw new Error(`no export ${k}`); const s = Math.max(0, Math.round((a ?? 0) * f.rate)), e = Math.min(f.frames, b === undefined ? f.frames : Math.round(b * f.rate)); return { f, s, e }; };
  // BS.1770-4 K-weighting at 48 kHz (the engine's rate; 44.1 kHz exports are measured close enough).
  function kweight(x) {
    const y = new Float32Array(x.length);
    const st = [[1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585], [1, -2, 1, -1.99004745483398, 0.99007225036621]];
    let src = x;
    for (const [b0, b1, b2, a1, a2] of st) {
      let x1 = 0, x2 = 0, y1 = 0, y2 = 0;
      const out = new Float32Array(src.length);
      for (let i = 0; i < src.length; i++) { const v = b0 * src[i] + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2; x2 = x1; x1 = src[i]; y2 = y1; y1 = v; out[i] = v; }
      src = out;
    }
    y.set(src);
    return y;
  }
  window.__sc = {
    store,
    /** One export through the app (defaults: mix, as heard, 32-bit float, the song, plug-ins printed). Each file kept as `${tag}:${key}`. */
    async export(o, tag = "x") {
      const opts = { kind: "mix", mode: "heard", format: "float32", range: "song", plugins: "printed", tracks: [], notes: "", gainDb: new Map(), ...o };
      if (opts.kind === "stems" && !o.tracks) opts.tracks = __arrange.model.allTracks().filter((t) => !t.vca).map((t) => t.id);
      const r = await __arrange.exportRender(opts);
      const out = [];
      for (const f of r.files) {
        const w = parseWav(await f.data.arrayBuffer());
        store[`${tag}:${f.key}`] = w;
        out.push({ key: f.key, name: f.name, frames: w.frames, ch: w.ch.length, rate: w.rate, bits: w.bits, float: w.float, bext: w.bext, chunks: w.chunks });
      }
      window.__sc.last = r;
      return out;
    },
    /** RMS in dBFS over [a, b) seconds, all channels together. */
    rms(k, a, b) { const { f, s, e } = span(k, a, b); let sum = 0, n = 0; for (const c of f.ch) for (let i = s; i < e; i++) { sum += c[i] * c[i]; n++; } return db(Math.sqrt(sum / Math.max(1, n))); },
    peak(k, a, b) { const { f, s, e } = span(k, a, b); let p = 0; for (const c of f.ch) for (let i = s; i < e; i++) p = Math.max(p, Math.abs(c[i])); return db(p); },
    seconds(k) { return store[k].frames / store[k].rate; },
    /** Integrated loudness (LUFS, BS.1770-4 with both gates). */
    lufs(k) {
      const f = store[k], w = f.ch.map(kweight), blk = Math.round(0.4 * f.rate), hop = Math.round(0.1 * f.rate), L = [];
      for (let s = 0; s + blk <= f.frames; s += hop) { let z = 0; for (const c of w) { let q = 0; for (let i = s; i < s + blk; i++) q += c[i] * c[i]; z += q / blk; } L.push(z); }
      const lk = (z) => -0.691 + 10 * Math.log10(z || 1e-12);
      const a = L.filter((z) => lk(z) > -70);
      if (!a.length) return -Infinity;
      const rel = lk(a.reduce((x, y) => x + y, 0) / a.length) - 10;
      const g = a.filter((z) => lk(z) > rel);
      return lk(g.reduce((x, y) => x + y, 0) / g.length);
    },
    /** True peak (dBTP): 4x oversampled with a windowed sinc. */
    truePeak(k) {
      const f = store[k], taps = 12, os = 4, h = [];
      for (let p = 0; p < os; p++) { const row = []; for (let t = -taps; t < taps; t++) { const x = t + p / os; const s = x === 0 ? 1 : Math.sin(Math.PI * x) / (Math.PI * x); const win = 0.5 + 0.5 * Math.cos((Math.PI * x) / taps); row.push(s * win); } h.push(row); }
      // The native sample peak counts too, and the interpolation runs over the first and last samples as well
      // (the signal padded with silence), so a full-scale first or last sample is not missed.
      let m = 0, sp = 0;
      for (const c of f.ch) {
        for (let i = 0; i < f.frames; i++) sp = Math.max(sp, Math.abs(c[i]));
        const at = (j) => (j >= 0 && j < f.frames ? c[j] : 0);
        for (let i = 0; i < f.frames; i++) {
          if (Math.abs(c[i]) < 0.25 * m) continue;
          for (let p = 0; p < os; p++) { let v = 0; const row = h[p]; for (let t = 0; t < 2 * taps; t++) v += row[t] * at(i - taps + t + 1); m = Math.max(m, Math.abs(v)); }
        }
      }
      return db(Math.max(m, sp));
    },
    /** Hit times (s) in channel 0: where the level rises past `thr` dBFS after at least `gap` s below it. */
    onsets(k, thr = -30, gap = 0.05, ch = 0) {
      const f = store[k], x = f.ch[Math.min(ch, f.ch.length - 1)], t = 10 ** (thr / 20), g = Math.round(gap * f.rate), out = [];
      let quiet = g;
      for (let i = 0; i < f.frames; i++) { if (Math.abs(x[i]) >= t) { if (quiet >= g) out.push(i / f.rate); quiet = 0; } else quiet++; }
      return out;
    },
    /** Largest sample jump around time `at` (s) against the largest jump nearby: over ~1 means a click. */
    click(k, at, wide = 0.02) {
      const f = store[k], c = Math.round(at * f.rate), w = Math.round(wide * f.rate);
      let near = 0, edge = 0;
      for (const x of f.ch) for (let i = Math.max(1, c - w); i < Math.min(f.frames, c + w); i++) {
        const d = Math.abs(x[i] - x[i - 1]); if (Math.abs(i - c) <= 48) edge = Math.max(edge, d); else near = Math.max(near, d);
      }
      return edge / (near || 1e-9);
    },
    /** a minus b: the residual's RMS against a's, in dB. By default over the shorter of the two (lengths cut); `full`: over the longer, the missing end counting as silence (a render that dropped audio fails, a silent tail doesn't). */
    residual(a, b, shift = 0, full = false) {
      const x = store[a], y = store[b], n = full ? Math.max(x.frames, y.frames - shift) : Math.min(x.frames, y.frames - shift);
      let r = 0, s = 0;
      for (let c = 0; c < x.ch.length; c++) {
        const p = x.ch[c], q = y.ch[Math.min(c, y.ch.length - 1)];
        for (let i = 0; i < n; i++) { const pv = i < x.frames ? p[i] : 0, qv = i + shift < y.frames ? q[i + shift] : 0, d = pv - qv; r += d * d; s += pv * pv; }
      }
      return 10 * Math.log10((r || 1e-24) / (s || 1e-24));
    },
    /** The sum of several files, kept as `key`. */
    sum(key, keys) {
      const fs = keys.map((k) => store[k]), n = Math.max(...fs.map((f) => f.frames)), ch = Math.max(...fs.map((f) => f.ch.length));
      const out = Array.from({ length: ch }, () => new Float32Array(n));
      for (const f of fs) for (let c = 0; c < ch; c++) { const src = f.ch[Math.min(c, f.ch.length - 1)]; for (let i = 0; i < f.frames; i++) out[c][i] += src[i]; }
      store[key] = { ch: out, rate: fs[0].rate, frames: n };
    },
    /** Level of one frequency over [a, b) seconds (Goertzel), in dBFS of a full-scale sine. */
    tone(k, a, b, hz, ch = 0) {
      const { f, s, e } = span(k, a, b), x = f.ch[Math.min(ch, f.ch.length - 1)], w = (2 * Math.PI * hz) / f.rate, c = 2 * Math.cos(w);
      let p = 0, q = 0;
      for (let i = s; i < e; i++) { const z = x[i] + c * p - q; q = p; p = z; }
      const mag = Math.sqrt(p * p + q * q - c * p * q) / ((e - s) / 2);
      return db(mag);
    },
    /** The loudest of some frequencies over [a, b): its index. */
    which(k, a, b, hzs, ch = 0) { const l = hzs.map((hz) => window.__sc.tone(k, a, b, hz, ch)); return l.indexOf(Math.max(...l)); },
    drop(prefix) { for (const k of Object.keys(store)) if (k.startsWith(prefix)) delete store[k]; },
  };
}

/** Exports in the page (see installAnalysis): returns the files' facts; samples stay in the page. */
export const exp = (page, opts, tag) => page.evaluate(({ opts, tag }) => __sc.export(opts, tag), { opts, tag });
/** Calls one of __sc's measurements. */
export const measure = (page, fn, ...args) => page.evaluate(({ fn, args }) => __sc[fn](...args), { fn, args });
export const db2 = (x) => (Number.isFinite(x) ? x.toFixed(2) : String(x));

/** The files in a ZIP (stored or deflated), by name: what a stems download holds. */
export function unzip(buf) {
  const out = {};
  let e = buf.length - 22;
  while (e >= 0 && buf.readUInt32LE(e) !== 0x06054b50) e--;
  if (e < 0) return out;
  let p = buf.readUInt32LE(e + 16);
  for (let k = 0, n = buf.readUInt16LE(e + 10); k < n; k++) {
    const method = buf.readUInt16LE(p + 10), size = buf.readUInt32LE(p + 20), nl = buf.readUInt16LE(p + 28), xl = buf.readUInt16LE(p + 30), cl = buf.readUInt16LE(p + 32), at = buf.readUInt32LE(p + 42);
    const name = buf.subarray(p + 46, p + 46 + nl).toString("utf8");
    const body = at + 30 + buf.readUInt16LE(at + 26) + buf.readUInt16LE(at + 28), raw = buf.subarray(body, body + size);
    out[name] = method === 8 ? inflateRawSync(raw) : raw;
    p += 46 + nl + xl + cl;
  }
  return out;
}
