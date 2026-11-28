// Alignment check: opens the arrangement with the demo song, goes through the
// main views (arrangement, mixer, track view, export sheet, audio menu) and
// measures every button: the centre of its icon drawing and the centre of its
// label's capital letters against the centre of the button. Anything more
// than 0.5 px off is listed, and the run fails.
// Icons are measured from their SVG geometry (stroke included), labels from
// the font's cap height and baseline, so no pixel noise. An icon drawn off
// centre on purpose (the play triangle) says so in data-nudge="x y".
// With a screenshot dir it also saves each view as <view>.png, and with a
// baseline dir (an earlier run's screenshots) it compares them and writes
// <view>-diff.png (changed pixels in red) for every view that moved.
// Runs on your own machine only, not in CI (Leo 2026-10-27).
// Usage: node web/scripts/align-check.mjs http://localhost:4173/ [relay url] [screenshot dir] [baseline dir]
// Needs a dev relay (no SUPABASE_URL), by default ws://localhost:8080/v1.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { pathToFileURL } from "node:url";

export const LIMIT = 0.5;

/** Measures the buttons on the page as it is now. */
export function measure(page) {
  return page.evaluate(() => {
    const out = [];
    const metrics = new Map();
    // Where the browser puts the baseline below the top of a text's box, and
    // the cap height, measured on a hidden copy of the font so rounding is the
    // browser's own.
    const fontMetrics = (cs) => {
      const key = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
      if (!metrics.has(key)) {
        const probe = document.createElement("div");
        probe.style.cssText = `position:absolute;left:0;top:0;visibility:hidden;white-space:nowrap;line-height:normal;font-weight:${cs.fontWeight};font-size:${cs.fontSize};font-family:${cs.fontFamily}`;
        probe.innerHTML = 'H<i style="display:inline-block;width:0;height:0;vertical-align:baseline"></i><b style="display:inline-block;font-weight:inherit;text-box:trim-both cap alphabetic">H</b>';
        document.body.append(probe);
        const range = document.createRange();
        range.selectNodeContents(probe.firstChild);
        const g = document.createElement("canvas").getContext("2d");
        g.font = `${cs.fontWeight} 1000px ${cs.fontFamily}`;
        const cap = CSS.supports("text-box", "trim-both cap alphabetic") ? probe.lastChild.getBoundingClientRect().height
          : (g.measureText("H").actualBoundingBoxAscent / 1000) * parseFloat(cs.fontSize);
        metrics.set(key, { baseline: probe.children[0].getBoundingClientRect().bottom - range.getBoundingClientRect().top, cap });
        probe.remove();
      }
      return metrics.get(key);
    };
    const name = (el) => el.id ? `#${el.id}` : el.getAttribute("aria-label") ?? el.textContent.trim().slice(0, 30);
    const visible = (r) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
    // Union of the shapes' boxes in page pixels, strokes included.
    const iconBox = (svg) => {
      let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
      for (const s of svg.querySelectorAll("path, rect, circle, line, ellipse, polygon, polyline")) {
        const b = s.getBBox(), m = s.getScreenCTM();
        const cs = getComputedStyle(s);
        const sw = cs.stroke !== "none" ? parseFloat(cs.strokeWidth) / 2 : 0;
        const scale = Math.hypot(m.a, m.b);
        for (const [x, y] of [[b.x, b.y], [b.x + b.width, b.y], [b.x, b.y + b.height], [b.x + b.width, b.y + b.height]]) {
          const px = m.a * x + m.c * y + m.e, py = m.b * x + m.d * y + m.f;
          x0 = Math.min(x0, px - sw * scale); x1 = Math.max(x1, px + sw * scale);
          y0 = Math.min(y0, py - sw * scale); y1 = Math.max(y1, py + sw * scale);
        }
      }
      return x0 === Infinity ? null : { cx: (x0 + x1) / 2, cy: (y0 + y1) / 2 };
    };
    const buttons = document.querySelectorAll("button, [role=button], [role=tab], [role=radio], [role=switch], a[class*='rounded']");
    for (const el of buttons) {
      const r = el.getBoundingClientRect();
      if (!visible(r) || getComputedStyle(el).visibility === "hidden") continue;
      const bx = r.left + r.width / 2, by = r.top + r.height / 2;
      const svgs = [...el.querySelectorAll("svg")].filter((s) => s.getBoundingClientRect().width > 0);
      // Text directly in the button or in a plain label span (not in nested controls).
      const texts = [];
      const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.textContent.trim() && !n.parentElement.closest("svg")) texts.push(n);
      if (svgs.length === 1) {
        const ink = iconBox(svgs[0]);
        if (ink) {
          const [nx, ny] = (svgs[0].dataset.nudge ?? "0 0").split(" ").map(Number);
          // Icon-only buttons are centred both ways; next to a label only across
          // the line (up and down in a row, left and right in a column).
          const column = getComputedStyle(el).flexDirection.startsWith("column");
          const dy = texts.length && column ? 0 : ink.cy - ny - by;
          const dx = texts.length && !column ? 0 : ink.cx - nx - bx;
          out.push({ what: "icon", el: name(el), icon: svgs[0].dataset.icon ?? "", dx: +dx.toFixed(2), dy: +dy.toFixed(2) });
        }
      }
      if (texts.length) {
        const range = document.createRange();
        range.setStart(texts[0], 0);
        range.setEnd(texts.at(-1), texts.at(-1).length);
        const rects = [...range.getClientRects()].filter((q) => q.width > 0);
        if (!rects.length || rects.some((q) => Math.abs(q.top - rects[0].top) > 1)) continue; // wrapped: not a one-line label
        if (getComputedStyle(el).writingMode.startsWith("vertical")) continue;
        const fm = fontMetrics(getComputedStyle(texts[0].parentElement));
        const dy = rects[0].top + fm.baseline - fm.cap / 2 - by;
        out.push({ what: "label", el: name(el), icon: "", dx: 0, dy: +dy.toFixed(2) });
      }
    }
    return out;
  });
}

/** Clicks the view button once if needed and waits (5 s) for the view; fails naming it. */
async function toView(page, v) {
  await page.evaluate((v) => { const b = document.querySelector("button[data-view]"); if (b?.dataset.view !== v) b?.click(); }, v);
  await page.waitForFunction((v) => document.querySelector("button[data-view]")?.dataset.view === v, v, { timeout: 5000 })
    .catch(() => { throw new Error(`the "${v}" view didn't show within 5 s`); });
}

/** The views that are checked and photographed, in order. */
export const VIEWS = [
  { name: "arrange", open: async () => {} },
  { name: "session", open: async (page) => { await toView(page, "session"); } },
  { name: "track", open: async (page) => {
    await toView(page, "arrange");
    await page.evaluate(() => { if (!__arrange.st.fx) __arrange.act.toggleFx(); }); // Track View (no toolbar button since 2026-10-28)
    await page.evaluate(() => document.querySelector("[data-track]").click()); // selects the first track
    await page.click("#detail-track");
  } },
  { name: "export", open: async (page) => { await page.evaluate(() => { if (__arrange.st.fx) __arrange.act.toggleFx(); }); await page.click("#export"); }, close: true },
  { name: "audio", open: async (page) => { await page.click("#audio-toggle"); }, close: true },
];

/** Opens a new project with the demo song, ready to measure. */
export async function openDemo(browser, app, relay) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2, reducedMotion: "reduce" });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log("page error:", e.message));
  await page.goto(`${app}arrange.html?project=${randomUUID()}&dev_user=anna&relay=${relay}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 30000 });
  await page.click("#demo");
  await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
  await page.evaluate(() => document.fonts.ready);
  await page.mouse.move(1, 855); // no hover
  await page.waitForTimeout(500);
  return page;
}

/** Goes through the views; calls back with each view's name once it is open. */
export async function eachView(page, fn) {
  for (const v of VIEWS) {
    await v.open(page);
    await page.mouse.move(1, 855);
    await page.waitForTimeout(400);
    await fn(v.name);
    if (v.close) { await page.keyboard.press("Escape"); await page.waitForTimeout(300); }
  }
}

/** Compares two PNGs in the browser; returns the changed pixel count and a diff image. */
async function compare(page, a, b) {
  return page.evaluate(async ([a, b]) => {
    const load = async (b64) => { const i = new Image(); i.src = `data:image/png;base64,${b64}`; await i.decode(); return i; };
    const [ia, ib] = [await load(a), await load(b)];
    if (ia.width !== ib.width || ia.height !== ib.height) return { changed: -1, diff: null };
    const c = document.createElement("canvas");
    c.width = ia.width; c.height = ia.height;
    const g = c.getContext("2d");
    g.drawImage(ia, 0, 0); const da = g.getImageData(0, 0, c.width, c.height);
    g.drawImage(ib, 0, 0); const db = g.getImageData(0, 0, c.width, c.height);
    let changed = 0;
    for (let i = 0; i < da.data.length; i += 4) {
      const d = Math.abs(da.data[i] - db.data[i]) + Math.abs(da.data[i + 1] - db.data[i + 1]) + Math.abs(da.data[i + 2] - db.data[i + 2]);
      if (d > 24) { changed++; db.data.set([255, 0, 0, 255], i); } else db.data[i + 3] = 60;
    }
    g.putImageData(db, 0, 0);
    return { changed, diff: c.toDataURL("image/png").split(",")[1] };
  }, [a.toString("base64"), b.toString("base64")]);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { chromium } = await import("playwright");
  const [app, relay = "ws://localhost:8080/v1", shots, baseline] = process.argv.slice(2);
  if (!app) throw new Error("usage: align-check.mjs <app url> [relay url] [screenshot dir] [baseline dir]");
  if (shots) mkdirSync(shots, { recursive: true });
  const browser = await chromium.launch();
  const page = await openDemo(browser, app.endsWith("/") ? app : `${app}/`, relay);
  const blank = await browser.newPage();
  let bad = 0, total = 0, moved = 0;
  await eachView(page, async (view) => {
    if (shots) {
      const png = await page.screenshot({ path: `${shots}/${view}.png` });
      if (baseline && existsSync(`${baseline}/${view}.png`)) {
        const { changed, diff } = await compare(blank, readFileSync(`${baseline}/${view}.png`), png);
        if (changed) {
          moved++;
          console.log(`MOVED ${view}: ${changed < 0 ? "different size" : `${changed} pixels changed, see ${view}-diff.png`}`);
          if (diff) writeFileSync(`${shots}/${view}-diff.png`, Buffer.from(diff, "base64"));
        }
      }
    }
    const seen = new Set();
    for (const m of await measure(page)) {
      const key = `${m.what}|${m.el}|${m.icon}`;
      if (seen.has(key)) continue;
      seen.add(key);
      total++;
      const off = Math.max(Math.abs(m.dx), Math.abs(m.dy));
      if (off > LIMIT) { bad++; console.log(`OFF  ${view.padEnd(8)} ${m.what.padEnd(5)} ${m.el}${m.icon ? ` (${m.icon})` : ""}: x ${m.dx}, y ${m.dy}`); }
    }
  });
  await browser.close();
  console.log(`${total - bad} of ${total} centred within ${LIMIT} px${baseline ? `; ${moved} view${moved === 1 ? "" : "s"} changed from the baseline` : ""}`);
  process.exit(bad || moved ? 1 : 0);
}
