// A Playwright-like page for the Togeda window in the Mac app (./driver.mjs):
// the calls our scenario and e2e scripts use, so they run against the app
// as written. Pointer and keys are real AppKit events (the driver), the rest
// is the page's own JavaScript. What can't be done in the app (request
// routing, other browsers' prompts) throws "not in the app".
import { copyFileSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { app, appOrigin } from "./driver.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const unsupported = (what) => { throw new Error(`${what}: not in the app (browser tests only)`); };

// In the page: Playwright's selectors as our scripts use them (CSS, :has-text("…"), text=…).
const FIND = `
const __tq = (sel, root = document) => {
  if (sel.startsWith("__role=")) {
    // getByRole with a name: the role's own candidates first, then the name (its aria-label or its text, as before; exact: the whole name, else part of it).
    const r = JSON.parse(decodeURIComponent(sel.slice(7)));
    const norm = (x) => (x || "").replace(/\\s+/g, " ").trim();
    const want = norm(r.name).toLowerCase();
    return [...root.querySelectorAll(r.css)].filter((e) => [e.getAttribute("aria-label"), e.textContent].some((x) => { const n = norm(x).toLowerCase(); return x != null && (r.exact ? n === want : n.includes(want)); }));
  }
  if (sel.startsWith("text=")) {
    const t = sel.slice(5).replace(/^["']|["']$/g, "").toLowerCase();
    return [...root.querySelectorAll("body *")].filter((e) => (e.textContent || "").trim().toLowerCase().includes(t)
      && ![...e.children].some((c) => (c.textContent || "").trim().toLowerCase().includes(t)));
  }
  const m = sel.match(/^(.*?):has-text\\((["'\`])(.*?)\\2\\)(.*)$/);
  if (m) {
    const t = m[3].toLowerCase();
    let els = (m[1].startsWith("__role=") ? __tq(m[1], root) : [...root.querySelectorAll(m[1] || "*")]).filter((e) => (e.textContent || "").toLowerCase().includes(t));
    const rest = m[4].trim();
    if (rest) els = els.flatMap((e) => __tq(rest.replace(/^>\\s*/, ":scope > "), e));
    return els;
  }
  return [...root.querySelectorAll(sel)];
};
const __vis = (e) => { if (!e || !e.isConnected) return false; const r = e.getBoundingClientRect(), s = getComputedStyle(e);
  return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && Number(s.opacity) > 0; };
`;

/** Key combo "Meta+Shift+a" → { key, modifiers }. */
function combo(k) {
  const parts = k.split("+");
  const key = parts.pop() || "+";
  return { key: key === "" ? "+" : key, modifiers: parts.filter(Boolean).map((m) => (m === "ControlOrMeta" ? "Meta" : m)) };
}

class Keyboard {
  constructor(page) { this.page = page; }
  async press(k, opts = {}) {
    const { key, modifiers } = combo(k);
    for (const m of modifiers) await this.page.call("key", { key: m, kind: "down" });
    await this.page.call("key", { key, kind: "press" });
    for (const m of [...modifiers].reverse()) await this.page.call("key", { key: m, kind: "up" });
    if (opts.delay) await sleep(opts.delay);
    await sleep(30);
  }
  down(key) { return this.page.call("key", { key, kind: "down" }); }
  up(key) { return this.page.call("key", { key, kind: "up" }); }
  async type(text, opts = {}) {
    // One key at a time, each handled before the next, as a person types.
    for (const c of String(text)) { await this.page.call("text", { text: c }); if (opts.delay) await sleep(opts.delay); }
  }
  insertText(text) { return this.page.evaluate((t) => document.execCommand("insertText", false, t), text); }
}

class Mouse {
  constructor(page) { this.page = page; this.x = 0; this.y = 0; this.held = null; }
  async move(x, y, opts = {}) {
    const steps = Math.max(1, opts.steps ?? 1);
    const x0 = this.x, y0 = this.y;
    for (let i = 1; i <= steps; i++) {
      this.x = x0 + ((x - x0) * i) / steps;
      this.y = y0 + ((y - y0) * i) / steps;
      await this.page.call("mouse", { kind: "move", x: this.x, y: this.y });
    }
  }
  async down(opts = {}) { this.held = opts.button ?? "left"; await this.page.call("mouse", { kind: "down", x: this.x, y: this.y, button: this.held, clicks: opts.clickCount ?? 1 }); }
  async up(opts = {}) { await this.page.call("mouse", { kind: "up", x: this.x, y: this.y, button: opts.button ?? this.held ?? "left", clicks: opts.clickCount ?? 1 }); this.held = null; }
  async click(x, y, opts = {}) {
    await this.move(x, y);
    const n = opts.clickCount ?? 1;
    for (let i = 1; i <= n; i++) {
      await this.page.call("mouse", { kind: "down", x, y, button: opts.button ?? "left", clicks: i, modifiers: opts.modifiers });
      if (opts.delay) await sleep(opts.delay);
      await this.page.call("mouse", { kind: "up", x, y, button: opts.button ?? "left", clicks: i, modifiers: opts.modifiers });
    }
    await sleep(30);
  }
  dblclick(x, y, opts = {}) { return this.click(x, y, { ...opts, clickCount: 2 }); }
  wheel(dx, dy) { return this.page.call("wheel", { x: this.x, y: this.y, dx, dy }); }
}

export class Locator {
  constructor(page, sel, index = 0, all = false) { Object.assign(this, { page, sel, index, all }); }
  first() { return new Locator(this.page, this.sel, 0); }
  last() { return new Locator(this.page, this.sel, -1); }
  nth(i) { return new Locator(this.page, this.sel, i); }
  locator(sub) { return new Locator(this.page, `${this.sel} ${sub}`, this.index); }
  filter({ hasText } = {}) { return hasText ? new Locator(this.page, `${this.sel}:has-text(${JSON.stringify(String(hasText))})`, this.index) : this; }
  /** Runs fn(element, arg) in the page on this locator's element (null when there's none). */
  on(fn, arg) {
    return this.page.evaluate(`(async () => { ${FIND} const els = __tq(${JSON.stringify(this.sel)}); const e = els.at(${this.index}) ?? null; return (${fn})(e, ${JSON.stringify(arg ?? null)}, els); })()`);
  }
  count() { return this.on((e, a, els) => els.length); }
  async waitFor({ state = "visible", timeout = 30000 } = {}) { return this.page.waitForSelector(this.sel, { state, timeout, index: this.index }); }
  async click(opts = {}) { return this.page.clickAt(this.sel, this.index, opts); }
  async dblclick(opts = {}) { return this.page.clickAt(this.sel, this.index, { ...opts, clickCount: 2 }); }
  async hover(opts = {}) { const p = await this.page.point(this.sel, this.index, opts); await this.page.mouse.move(p.x, p.y); }
  async fill(text, opts = {}) { return this.page.fillAt(this.sel, this.index, text, opts); }
  async press(key) { await this.focus(); return this.page.keyboard.press(key); }
  async type(text) { await this.focus(); return this.page.keyboard.type(text); }
  async focus() { await this.waitFor({ state: "attached" }); return this.on((e) => e?.focus()); }
  innerText() { return this.on((e) => e?.innerText ?? ""); }
  textContent() { return this.on((e) => e?.textContent ?? null); }
  inputValue() { return this.on((e) => e?.value ?? ""); }
  getAttribute(n) { return this.on((e, n) => e?.getAttribute(n) ?? null, n); }
  isVisible() { return this.on((e) => __vis(e)); }
  isEnabled() { return this.on((e) => !!e && !e.disabled && e.getAttribute("aria-disabled") !== "true"); }
  isDisabled() { return this.isEnabled().then((v) => !v); }
  isChecked() { return this.on((e) => !!e && (e.checked || e.getAttribute("aria-checked") === "true" || e.dataset.selected === "true")); }
  boundingBox() { return this.on((e) => { if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height }; }); }
  dispatchEvent(type) { return this.on((e, t) => e?.dispatchEvent(new MouseEvent(t, { bubbles: true, cancelable: true, view: window })), type); }
  evaluate(fn, arg) { return this.on(fn, arg); }
  allInnerTexts() { return this.on((e, a, els) => els.map((x) => x.innerText)); }
  allTextContents() { return this.on((e, a, els) => els.map((x) => x.textContent)); }
  async screenshot(opts = {}) { const b = await this.boundingBox(); return this.page.screenshot({ ...opts, clip: b }); }
}

export class AppPage {
  constructor(ctx) {
    this.ctx = ctx;
    this.keyboard = new Keyboard(this);
    this.mouse = new Mouse(this);
    this.listeners = new Map();
    this.errors = [];
  }
  async call(op, fields) { return (await app()).call(op, fields); }
  context() { return this.ctx; }
  url() { return this._url ?? `${appOrigin}/`; }
  isClosed() { return false; }

  async evaluate(fn, arg) {
    const body = typeof fn === "function"
      ? `const __f = (${fn}); const __v = await __f(JSON.parse(arg)); return JSON.stringify(__v === undefined ? null : __v);`
      : `const __v = await (${fn}); return JSON.stringify(__v === undefined ? null : __v);`;
    const v = await this.call("eval", { js: body, arg: arg === undefined ? null : arg });
    return v === null ? undefined : v;
  }
  async evaluateHandle(fn, arg) { return { jsonValue: async () => this.evaluate(fn, arg), dispose: async () => {} }; }
  async waitForFunction(fn, arg, opts = {}) {
    const timeout = opts.timeout ?? 30000, every = typeof opts.polling === "number" ? opts.polling : 100;
    const end = Date.now() + (timeout || 1e9);
    for (;;) {
      const v = await this.evaluate(fn, arg).catch((e) => { if (Date.now() > end) throw e; return undefined; });
      if (v) return { jsonValue: async () => v, dispose: async () => {} };
      if (Date.now() > end) throw new Error(`waitForFunction: timeout ${timeout} ms exceeded`);
      await sleep(every);
    }
  }
  waitForTimeout(ms) { return sleep(ms); }

  // ---------- Elements ----------

  locator(sel) { return new Locator(this, sel); }
  getByText(text) { return new Locator(this, `text=${JSON.stringify(String(text))}`); }
  getByRole(role, { name, exact = false } = {}) {
    const implicit = { button: "button,[role=button]", link: "a[href],[role=link]", checkbox: "input[type=checkbox],[role=checkbox]", textbox: "input:not([type]),input[type=text],textarea,[role=textbox]",
      menuitem: "[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio]", dialog: "[role=dialog],dialog", heading: "h1,h2,h3,h4,h5,h6,[role=heading]", tab: "[role=tab]", option: "[role=option],option" }[role] ?? `[role=${role}]`;
    return name ? new Locator(this, `__role=${encodeURIComponent(JSON.stringify({ css: implicit, name: String(name), exact }))}`) : new Locator(this, implicit);
  }
  async $(sel) { return (await this.locator(sel).count()) ? this.locator(sel).first() : null; }
  async $$(sel) { const n = await this.locator(sel).count(); return Array.from({ length: n }, (_, i) => this.locator(sel).nth(i)); }
  $eval(sel, fn, arg) { return this.locator(sel).first().on(fn, arg); }
  $$eval(sel, fn, arg) { return this.evaluate(`(async () => { ${FIND} return (${fn})(__tq(${JSON.stringify(sel)}), ${JSON.stringify(arg ?? null)}); })()`); }

  async waitForSelector(sel, { state = "visible", timeout = 30000, index = 0 } = {}) {
    const end = Date.now() + (timeout || 1e9);
    for (;;) {
      const s = await this.evaluate(`(async () => { ${FIND} const e = __tq(${JSON.stringify(sel)}).at(${index}); return { there: !!e, visible: __vis(e) }; })()`).catch(() => ({ there: false, visible: false }));
      const done = state === "attached" ? s.there : state === "detached" ? !s.there : state === "hidden" ? !s.visible : s.visible;
      if (done) return state === "detached" || state === "hidden" ? null : this.locator(sel).nth(index);
      if (Date.now() > end) throw new Error(`waitForSelector "${sel}" (${state}): timeout ${timeout} ms exceeded`);
      await sleep(100);
    }
  }
  /** The point to click on an element (its center, or opts.position), scrolled into view. */
  async point(sel, index = 0, opts = {}) {
    await this.waitForSelector(sel, { state: "visible", timeout: opts.timeout ?? 30000, index });
    const p = await this.evaluate(`(async () => { ${FIND} const e = __tq(${JSON.stringify(sel)}).at(${index});
      let r = e.getBoundingClientRect();
      if (r.bottom < 0 || r.right < 0 || r.top > innerHeight || r.left > innerWidth) { e.scrollIntoView({ block: "center", inline: "center" }); await new Promise((ok) => requestAnimationFrame(ok)); r = e.getBoundingClientRect(); }
      const pos = ${JSON.stringify(opts.position ?? null)};
      return pos ? { x: r.left + pos.x, y: r.top + pos.y } : { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    return p;
  }
  async clickAt(sel, index, opts = {}) {
    const p = await this.point(sel, index, opts);
    if (opts.force === undefined && opts.trial) return;
    for (const m of opts.modifiers ?? []) await this.keyboard.down(m === "ControlOrMeta" ? "Meta" : m);
    await this.mouse.click(p.x, p.y, opts);
    for (const m of [...(opts.modifiers ?? [])].reverse()) await this.keyboard.up(m === "ControlOrMeta" ? "Meta" : m);
  }
  click(sel, opts) { return this.clickAt(sel, 0, opts); }
  dblclick(sel, opts = {}) { return this.clickAt(sel, 0, { ...opts, clickCount: 2 }); }
  async hover(sel, opts) { const p = await this.point(sel, 0, opts); await this.mouse.move(p.x, p.y); }
  async focus(sel) { return this.locator(sel).focus(); }
  async fillAt(sel, index, text, opts = {}) {
    await this.waitForSelector(sel, { state: "visible", timeout: opts.timeout ?? 30000, index });
    // Focused and selected as a click and Select All would, then typed with real keys.
    await this.locator(sel).nth(index).on((e) => { e.focus(); if (e.select) e.select(); else document.execCommand("selectAll"); });
    if (text === "") await this.keyboard.press("Backspace");
    else await this.keyboard.type(String(text));
  }
  fill(sel, text, opts) { return this.fillAt(sel, 0, text, opts); }
  async press(sel, key) { await this.locator(sel).focus(); return this.keyboard.press(key); }
  async type(sel, text) { await this.locator(sel).focus(); return this.keyboard.type(text); }
  textContent(sel) { return this.locator(sel).textContent(); }
  innerText(sel) { return this.locator(sel).innerText(); }
  inputValue(sel) { return this.locator(sel).inputValue(); }
  isVisible(sel) { return this.locator(sel).isVisible(); }
  getAttribute(sel, name) { return this.locator(sel).getAttribute(name); }
  isDisabled(sel) { return this.locator(sel).isDisabled(); }
  isEnabled(sel) { return this.locator(sel).isEnabled(); }
  isChecked(sel) { return this.locator(sel).isChecked(); }
  dispatchEvent(sel, type) { return this.locator(sel).dispatchEvent(type); }

  /** Files into a file input (paths or { name, mimeType, buffer }), as the person's choice would. */
  async setInputFiles(sel, files) {
    const list = (Array.isArray(files) ? files : [files]).map((f) => (typeof f === "string" ? { name: basename(f), mimeType: "", buffer: readFileSync(f) } : f));
    const key = `u${Date.now()}${Math.random().toString(36).slice(2)}`;
    for (const [i, f] of list.entries()) {
      const b64 = Buffer.from(f.buffer).toString("base64");
      for (let o = 0; o < b64.length || o === 0; o += 4 << 20)
        await this.evaluate(({ key, i, part }) => { const u = (window.__up ??= {}); ((u[key] ??= [])[i] ??= []).push(part); }, { key, i, part: b64.slice(o, o + (4 << 20)) });
    }
    await this.evaluate(`(async () => { ${FIND} const e = __tq(${JSON.stringify(sel)})[0];
      const meta = ${JSON.stringify(list.map((f) => ({ name: f.name, type: f.mimeType ?? "" })))};
      const parts = window.__up[${JSON.stringify(key)}] ?? []; delete window.__up[${JSON.stringify(key)}];
      const dt = new DataTransfer();
      meta.forEach((m, i) => { const bin = atob((parts[i] ?? []).join("")); const bytes = new Uint8Array(bin.length); for (let j = 0; j < bin.length; j++) bytes[j] = bin.charCodeAt(j); dt.items.add(new File([bytes], m.name, { type: m.type })); });
      e.files = dt.files; e.dispatchEvent(new Event("input", { bubbles: true })); e.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  }

  // ---------- Pages, pictures, events ----------

  async goto(url) {
    const u = new URL(url, appOrigin);
    const target = `${appOrigin}${u.pathname}${u.search}${u.hash}`;
    this._url = target;
    await this.call("load", { url: target });
    await this.loaded(target);
    return { ok: () => true, status: () => 200 };
  }
  async loaded(target) {
    let last = null;
    for (let i = 0; i < 300; i++) {
      await sleep(100);
      const s = await this.evaluate(() => ({ href: location.href, ready: document.readyState })).catch(() => null);
      last = s;
      if (s && s.ready !== "loading" && (!target || s.href === target || s.href.startsWith(target.split("?")[0]))) return;
    }
    throw new Error(`the page never became ready${target ? ` at ${target}` : ""} in 30 s (last seen: ${last ? `${last.href}, ${last.ready}` : "no answer"})`);
  }
  async reload() { await this.call("reload"); await sleep(300); await this.loaded(); }
  async waitForURL(pred, { timeout = 30000 } = {}) {
    const end = Date.now() + timeout;
    while (Date.now() < end) {
      const href = await this.evaluate(() => location.href).catch(() => "");
      if (typeof pred === "function" ? pred(new URL(href)) : pred instanceof RegExp ? pred.test(href) : href.includes(String(pred).replace(/\*\*/g, ""))) { this._url = href; return; }
      await sleep(100);
    }
    throw new Error("waitForURL: timeout");
  }
  waitForLoadState() { return this.loaded(); }
  async screenshot(opts = {}) {
    const path = opts.path ?? join(mkdtempSync(join(tmpdir(), "shot-")), "shot.png");
    await this.call("shot", { path, ...(opts.clip ? { clip: opts.clip } : {}) });
    return readFileSync(path);
  }
  async setViewportSize({ width, height }) { await this.call("window", { action: "size", width, height }); }
  viewportSize() { return null; }
  bringToFront() { return this.call("window", { action: "key" }); }
  async close() { return this.ctx.close(); }

  on(event, fn) {
    if (!this.listeners.has(event)) this.listeners.set(event, new Set());
    this.listeners.get(event).add(fn);
    if (event === "pageerror") this.watchErrors();
    if (event === "download") void app().then((a) => a.on("download", (m) => fn(download(m.path))));
    return this;
  }
  off(event, fn) { this.listeners.get(event)?.delete(fn); return this; }
  async watchErrors() {
    if (this.watching) return;
    this.watching = true;
    while (this.watching) {
      await sleep(700);
      const list = await this.evaluate(() => { const v = window.__pageErrors ?? []; window.__pageErrors = []; return v; }).catch(() => []);
      for (const m of list ?? []) for (const f of this.listeners.get("pageerror") ?? []) f(new Error(m));
    }
  }
  async waitForEvent(event, opts = {}) {
    const a = await app();
    const timeout = typeof opts === "number" ? opts : opts.timeout ?? 30000;
    return new Promise((ok, err) => {
      const t = setTimeout(() => { off(); err(new Error(`waitForEvent ${event}: timeout`)); }, timeout);
      const off = a.on(event, (m) => {
        clearTimeout(t);
        off();
        if (event === "download") ok(download(m.path));
        else if (event === "filechooser") ok({ isMultiple: () => m.multiple, setFiles: (f) => this.chooseFiles(f) });
        else ok(m);
      });
    });
  }
  async chooseFiles(files) {
    const dir = mkdtempSync(join(tmpdir(), "files-"));
    const paths = (Array.isArray(files) ? files : [files]).map((f) => {
      if (typeof f === "string") return f;
      const p = join(dir, f.name);
      writeFileSync(p, f.buffer);
      return p;
    });
    return this.call("chooseFiles", { paths });
  }

  route() { unsupported("page.route"); }
  routeWebSocket() { unsupported("page.routeWebSocket"); }
  exposeFunction() { unsupported("page.exposeFunction"); }
  tap() { unsupported("page.tap"); }

  // ---------- The app itself (app-only tests) ----------

  /** Chooses a native menu item by its titles: "File/Save Version…". */
  menu(path) { return this.call("menu", { path }); }
  /** The menu bar: titles, items, keys, whether each is on. */
  menus() { return this.call("menus"); }
  /** The window: frame, full screen, the window buttons in page coordinates. */
  chrome() { return this.call("chrome"); }
  window(action, fields = {}) { return this.call("window", { action, ...fields }); }
  openFiles(paths) { return this.call("openFiles", { paths }); }
  /** The page's messages to the app since the last call ({ t, … }). */
  messages() { return this.call("messages"); }
  stubSignIn(url) { return this.call("stub", { signIn: url }); }
  updateReady(version) { return this.call("updateReady", { version }); }
  /** Blocks the page's requests to addresses matching these patterns (regex source); none = all through again. */
  block(patterns = []) { return this.call("block", { patterns }); }
}

const download = (path) => ({
  path: async () => path,
  suggestedFilename: () => basename(path),
  saveAs: async (to) => copyFileSync(path, to),
  failure: async () => null,
  createReadStream: async () => (await import("node:fs")).createReadStream(path),
});

/** The app as a Playwright context: one page, the window. */
export class AppContext {
  constructor(options = {}) {
    this.options = options;
    this.scripts = [
      // Errors for page.on("pageerror").
      `window.__pageErrors = []; addEventListener("error", (e) => window.__pageErrors.push(String(e.message))); addEventListener("unhandledrejection", (e) => window.__pageErrors.push(String(e.reason?.message ?? e.reason)));`,
    ];
    this.page = new AppPage(this);
    this.closed = false;
  }
  async init() {
    await app();
    await this.page.call("scripts", { list: this.scripts });
    const v = this.options.viewport;
    if (v) await this.page.setViewportSize(v);
    await this.page.call("window", { action: "show" });
    return this;
  }
  async addInitScript(fn, arg) {
    this.scripts.push(typeof fn === "function" ? `(${fn})(${JSON.stringify(arg ?? null)});` : typeof fn === "string" ? fn : fn.content ?? readFileSync(fn.path, "utf8"));
    await this.page.call("scripts", { list: this.scripts });
  }
  async newPage() { return this.page; }
  pages() { return [this.page]; }
  async close() {
    if (this.closed) return;
    this.closed = true;
    this.page.watching = false;
    // The window stays; its song goes (engine and sockets with it).
    await this.page.call("load", { url: "about:blank" }).catch(() => {});
    await this.page.call("scripts", { list: [] }).catch(() => {});
    this.onClose?.();
  }
  grantPermissions() { return Promise.resolve(); }
  clearPermissions() { return Promise.resolve(); }
  setOffline() { unsupported("context.setOffline (use page.block)"); }
  route() { unsupported("context.route (use page.block)"); }
  routeWebSocket() { unsupported("context.routeWebSocket (use page.block)"); }
  unrouteAll() { return Promise.resolve(); }
  setDefaultTimeout() {}
  setDefaultNavigationTimeout() {}
}
