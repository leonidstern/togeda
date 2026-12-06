// The code picture's runtime for the native app (picture_mount.rs open_code); it was web/public/picture-frame.js until
// the web editor went (2026-12-02).
// The picture track's code frame (Leo 2026-11-29, "what about svg animation
// and code", recs 14-17 of the picture pins page; crates/editor_core/src/code_picture.rs
// makes the frame). An animated SVG or an HTML page with CSS and JavaScript
// plays as the picture, and Togeda holds its clock: every animation on the page
// is paused and set to the playhead's time, so it is frame exact, scrubs and
// loops. Hand-drawn things (canvas, WebGL) read `togeda.time` or subscribe with
// `togeda.onFrame(fn)`. This runs in a sandboxed iframe (another origin, no
// access to Togeda or the person's account) under a policy with no network.
//
// Messages from the page: {togeda: "load", kind: "svg" | "html", code} and
// {togeda: "time", t, playing}. To the page: {togeda: "ready"}, {togeda:
// "loaded", duration, cuts, w, h} and {togeda: "error", text}.
(() => {
  "use strict";
  const parentWin = window.parent;
  const fns = [];
  let t = 0;
  const api = {
    get time() { return t; },
    playing: false,
    /** Set by the code: cut marks, in seconds (or data-cuts / <meta name="togeda:cuts">). */
    cuts: null,
    /** Set by the code: its length in seconds (or data-duration / <meta name="togeda:duration">). */
    duration: null,
    /** fn(seconds) on every frame Togeda shows. */
    onFrame(fn) { if (typeof fn === "function") fns.push(fn); return () => { const i = fns.indexOf(fn); if (i >= 0) fns.splice(i, 1); }; },
  };
  Object.defineProperty(window, "togeda", { value: api });
  const say = (m) => parentWin.postMessage({ togeda: m.kind, ...m }, "*");
  addEventListener("error", (e) => say({ kind: "error", text: String(e.message || e.error || "error").slice(0, 300) }));

  /** Every animation on the page at time `s`. */
  function apply(s) {
    t = s;
    try {
      for (const a of document.getAnimations()) { if (a.playState !== "paused") a.pause(); a.currentTime = s * 1000; }
    } catch { /* an animation that can't be set */ }
    for (const svg of document.querySelectorAll("svg")) {
      if (svg.ownerSVGElement || typeof svg.setCurrentTime !== "function") continue;
      try { svg.pauseAnimations(); svg.setCurrentTime(s); } catch { /* no SMIL */ }
    }
    for (const fn of fns.slice()) { try { fn(s); } catch (e) { say({ kind: "error", text: String(e && e.message || e).slice(0, 300) }); } }
    dispatchEvent(new CustomEvent("togeda:time", { detail: s }));
  }

  /** The longest animation's end, in seconds, or null when every one runs forever. */
  function animationsEnd() {
    let end = 0;
    try {
      for (const a of document.getAnimations()) {
        const e = a.effect && a.effect.getComputedTiming().endTime;
        if (typeof e === "number" && Number.isFinite(e)) end = Math.max(end, e / 1000);
      }
    } catch { /* none */ }
    return end > 0 ? end : null;
  }
  const meta = (name) => { const m = document.querySelector(`meta[name="togeda:${name}"]`); return m ? m.getAttribute("content") : null; };
  const num = (v) => { const n = Number(v); return Number.isFinite(n) && n > 0 ? n : null; };
  const cutsFrom = (v) => (v == null ? null : String(v).split(/[\s,]+/).map(Number).filter((x) => Number.isFinite(x) && x > 0));

  function report() {
    const root = document.documentElement, svg = document.querySelector("svg");
    const duration = num(api.duration) ?? num(meta("duration")) ?? num(root.dataset.duration) ?? num(svg && svg.dataset.duration) ?? animationsEnd();
    const cuts = Array.isArray(api.cuts) ? api.cuts.map(Number).filter((x) => Number.isFinite(x) && x > 0) : cutsFrom(meta("cuts") ?? root.dataset.cuts ?? (svg && svg.dataset.cuts));
    say({ kind: "loaded", duration, cuts });
  }

  /** The code as this frame's document, its scripts made again so they run (in order, from blob URLs this frame makes). */
  function load(kind, code) {
    const html = kind === "svg"
      ? `<!doctype html><html><head><style>html,body{margin:0;height:100%;overflow:hidden;background:#000}body>svg{display:block;width:100%;height:100%}</style></head><body>${code}</body></html>`
      : code;
    const doc = new DOMParser().parseFromString(html, "text/html");
    const root = document.adoptNode(doc.documentElement);
    if (!root.querySelector("head > style[data-togeda]")) {
      const st = document.createElement("style");
      st.dataset.togeda = "";
      st.textContent = "html{background:#000}";
      (root.querySelector("head") || root).prepend(st);
    }
    const scripts = [...root.querySelectorAll("script")];
    document.replaceChild(root, document.documentElement);
    for (const old of scripts) {
      const s = document.createElement("script");
      for (const a of old.getAttributeNames()) if (a !== "src") s.setAttribute(a, old.getAttribute(a));
      const src = old.getAttribute("src") || old.getAttribute("href");
      if (src) s.src = src; // only blob: and data: ones load: the policy allows no network
      else s.src = URL.createObjectURL(new Blob([old.textContent || ""], { type: "text/javascript" }));
      s.async = false;
      old.replaceWith(s);
    }
    apply(t);
    // The code's own scripts set cuts and a length as they run: report after they had a moment.
    setTimeout(() => { apply(t); report(); }, 300);
  }

  addEventListener("message", (e) => {
    if (e.source !== parentWin) return;
    const m = e.data;
    if (!m || typeof m !== "object") return;
    if (m.togeda === "load" && (m.kind === "svg" || m.kind === "html") && typeof m.code === "string") load(m.kind, m.code);
    else if (m.togeda === "time" && typeof m.t === "number" && Number.isFinite(m.t)) { api.playing = !!m.playing; apply(m.t); }
  });
  say({ kind: "ready" });
})();
