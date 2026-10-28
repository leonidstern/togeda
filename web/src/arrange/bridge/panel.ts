// Plug-ins panel (bottom panel, "Plug-ins" in the toolbar): the selected
// track's insert chain run by Togeda Bridge. Search, insert, reorder, bypass,
// remove and a generic parameter list all live here; "Edit" opens the
// plug-in's own window on the desktop (Leo 2026-10-26: the bridge only runs
// plug-ins).
//
// The panel keeps a fixed skeleton and refreshes its parts separately, so a
// stats tick never replaces a slider mid-drag or a search box mid-word.

import { storeFxState } from "../fxstates";
import { isMac } from "../keys";
import { newId, type FxParamInfo, type Model, type Track } from "../model";
import { LINKS, type BridgeClient, type PluginInfo, type SlotStatus } from "./client";

export type PanelHost = {
  bridge: BridgeClient;
  model: Model;
  project: () => string;
  track: () => Track | null;
  canEdit: () => boolean;
  user: () => string;
  toast: (text: string) => void;
};

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

// Apple's own effects, on every Mac: the 8 x 2 measurement uses them.
const BENCH = ["AU:aufx:mrev:appl", "AU:aufx:lmtr:appl"];

const STATUS: Record<string, string> = {
  loading: "Loading…",
  missing: `Not installed on this ${isMac ? "Mac" : "PC"}`,
  limit: "Too many plug-ins on this track",
};

export function createPluginPanel(h: PanelHost) {
  const ui = { slot: null as string | null, adding: false, search: "", filter: "", code: "", dragging: false };
  const saves = new Map<string, number>(); // "track|key" -> latest settings save, so an older upload can't win
  function saveInline(track: string, key: string, plugin: string, data: string, params: (FxParamInfo & { v: number })[]) {
    if (h.model.setFxState(track, key, plugin, data, params) || warned.has(`${track}|${key}`)) return;
    warned.add(`${track}|${key}`);
    const name = h.model.fxTracks().find((t) => t.id === track)?.fx.find((s) => s.key === key)?.name ?? "This plug-in";
    h.toast(`${name}'s settings are too big to share (${Math.round((data.length * 3) / 4 / 1024)} KB). Others get its knob values only.`);
  }
  const cache = new WeakMap<Element, string>();
  const put = (el: Element | null, html: string) => {
    if (!el || cache.get(el) === html) return;
    cache.set(el, html);
    el.innerHTML = html;
  };

  function slotStatus(t: Track, key: string): SlotStatus | undefined {
    return h.bridge.chains.get(t.id)?.slots.find((s) => s.key === key);
  }

  function chainHtml(t: Track): string {
    const b = h.bridge;
    const edit = h.canEdit();
    const rows = t.fx.map((s, i) => {
      const st = slotStatus(t, s.key);
      let note = "";
      if (b.state !== "ready") note = "Plays without it: Togeda Bridge isn't connected";
      else if (b.noLink(t.id)) note = `Plays without it: Togeda runs plug-ins on ${LINKS} tracks at most`;
      else if (!st) note = "…";
      else if (st.status === "ok") note = st.warning ?? (st.latency ? `${((st.latency / 48000) * 1000).toFixed(1)} ms latency` : "");
      else note = st.status === "failed" ? `Didn't load: ${st.error ?? ""}` : STATUS[st.status] ?? st.status;
      const ok = st?.status === "ok";
      return `<div class="fx-slot${ui.slot === s.key ? " sel" : ""}${ok ? "" : " off"}" data-fx-slot="${esc(s.key)}">
        <button class="fx-pwr" data-fx-bypass="${esc(s.key)}" aria-pressed="${!s.bypass}" title="${s.bypass ? "Turn on" : "Bypass"}" ${edit ? "" : "disabled"}>
          <svg width="12" height="12" viewBox="0 0 12 12" class="stroke" aria-hidden="true"><path d="M6 1.2v4.3M3.2 3a4.2 4.2 0 1 0 5.6 0"></path></svg></button>
        <span class="nm">${esc(s.name)}<small>${esc(s.vendor)} · ${esc(s.format)}</small></span>
        <span class="note">${esc(note)}</span>
        <button class="tb" data-fx-move="${esc(s.key)}|-1" aria-label="Move up" ${edit && i > 0 ? "" : "disabled"}>↑</button>
        <button class="tb" data-fx-move="${esc(s.key)}|1" aria-label="Move down" ${edit && i < t.fx.length - 1 ? "" : "disabled"}>↓</button>
        <button class="push small" data-fx-edit="${esc(s.key)}" ${ok ? "" : "disabled"} title="Open the plug-in's window on your desktop">Edit</button>
        <button class="tb" data-fx-remove="${esc(s.key)}" aria-label="Remove ${esc(s.name)}" ${edit ? "" : "disabled"}>✕</button>
      </div>`;
    });
    if (!rows.length) rows.push(`<p class="hint">No plug-ins on this track.</p>`);
    return rows.join("");
  }

  function connHtml(): string {
    const b = h.bridge;
    switch (b.state) {
      case "ready":
        return `<span class="fx-dot on"></span>Togeda Bridge ${esc(b.version)} · ${b.plugins.length} plug-ins${b.url.startsWith("wss") ? "" : " · unencrypted"}
          <span class="flex"></span><button class="push small" data-fx="rescan">Rescan</button><button class="push small" data-fx="disconnect">Disconnect</button>`;
      case "connecting":
        return `<span class="fx-dot"></span><span>${esc(b.message || "Looking for Togeda Bridge…")}</span>`;
      case "pairing":
        return `<span class="fx-dot"></span><span>Enter the code shown in Togeda Bridge:</span>
          <input id="fx-code" inputmode="numeric" maxlength="7" placeholder="123 456" autocomplete="off" aria-label="Pairing code">
          <button class="push small primary" data-fx="pair">Pair</button>${b.message ? `<span class="fx-msg">${esc(b.message)}</span>` : ""}`;
      default:
        return `<span class="fx-dot"></span><span>${esc(b.message || `Togeda Bridge runs your plug-ins on this ${isMac ? "Mac" : "PC"}, so they play in Togeda.`)}</span>
          <span class="flex"></span><button class="push small primary" data-fx="connect">Open Togeda Bridge</button>`;
    }
  }

  function resultsHtml(): string {
    const q = ui.search.trim().toLowerCase();
    const list = h.bridge.plugins.filter((p) => !q || `${p.name} ${p.vendor} ${p.category}`.toLowerCase().includes(q)).slice(0, 60);
    if (!list.length) return `<p class="hint">${h.bridge.plugins.length ? "Nothing matches." : "No plug-ins listed."}</p>`;
    return list.map((p) => `<button class="fx-result" data-fx-insert="${esc(p.id)}">${esc(p.name)}<small>${esc(p.vendor)} · ${esc(p.category)} · ${esc(p.format)}</small></button>`).join("");
  }

  function paramsHtml(t: Track | null): string {
    const s = t?.fx.find((x) => x.key === ui.slot);
    if (!t || !s) return `<div class="empty">Select a plug-in to see its parameters.</div>`;
    if (slotStatus(t, s.key)?.status !== "ok") return `<div class="empty">${esc(s.name)} isn't running here.</div>`;
    const list = h.bridge.params.get(`${t.id}|${s.key}`);
    if (!list) return `<div class="empty">Loading parameters…</div>`;
    const f = ui.filter.trim().toLowerCase();
    const shown = list.filter((p) => !f || p.name.toLowerCase().includes(f)).slice(0, 300);
    if (!shown.length) return `<div class="empty">No parameters${f ? " match" : ""}.</div>`;
    return shown.map((p) => {
      const step = p.steps > 1 ? 1 / (p.steps - 1) : 0.001;
      return `<label class="fx-p"><span class="pn" title="${esc(p.name)}">${esc(p.name)}</span>
        <input type="range" min="0" max="1" step="${step}" value="${p.v}" data-fx-param="${p.i}" aria-label="${esc(p.name)}" ${h.canEdit() ? "" : "disabled"}>
        <span class="pv">${esc(p.text)}${p.unit && !p.text.includes(p.unit) ? ` ${esc(p.unit)}` : ""}</span></label>`;
    }).join("");
  }

  function render(el: HTMLElement) {
    if (el.dataset.mode !== "fx") {
      el.dataset.mode = "fx";
      el.innerHTML = `<div class="fx-left"><div class="fx-conn"></div><h3 class="fx-title"></h3><div class="fx-chain"></div>
          <div class="fx-add"><button class="push small" data-fx="add">+ Add Plug-in</button>
            <input id="fx-search" placeholder="Search plug-ins" aria-label="Search plug-ins" hidden>
            <span class="flex"></span><button class="push small" data-fx="bench" title="Adds two of Apple's effects to eight tracks and shows the numbers">Run 8 × 2 Test</button></div>
          <div class="fx-results" hidden></div></div>
        <div class="fx-right"><div class="fx-phead"><h3 class="fx-ptitle"></h3><span class="flex"></span>
          <input id="fx-pfilter" placeholder="Filter" aria-label="Filter parameters"></div><div class="fx-plist"></div>
          <div class="fx-stats"></div></div>`;
    }
    const t = h.track();
    const b = h.bridge;
    put(el.querySelector(".fx-conn"), connHtml());
    put(el.querySelector(".fx-title"), t ? `Plug-ins on ${esc(t.name)}` : "Plug-ins");
    put(el.querySelector(".fx-chain"), t ? chainHtml(t) : `<p class="hint">Select a track to see its plug-ins.</p>`);
    const search = el.querySelector<HTMLInputElement>("#fx-search")!;
    const results = el.querySelector<HTMLElement>(".fx-results")!;
    search.hidden = results.hidden = !ui.adding;
    if (ui.adding) put(results, resultsHtml());
    (el.querySelector("[data-fx=add]") as HTMLButtonElement).disabled = !t || !h.canEdit();
    (el.querySelector("[data-fx=bench]") as HTMLButtonElement).hidden = b.state !== "ready" || !h.canEdit();
    const s = t?.fx.find((x) => x.key === ui.slot);
    put(el.querySelector(".fx-ptitle"), s ? esc(s.name) : "Parameters");
    const pk = t && s ? `${t.id}|${s.key}` : "";
    if (t && s && slotStatus(t, s.key)?.status === "ok" && !b.params.has(pk) && !requested.has(pk)) {
      requested.add(pk); // the reply fills b.params
      b.requestParams(t.id, s.key);
    }
    if (!ui.dragging) put(el.querySelector(".fx-plist"), paramsHtml(t));
    put(el.querySelector(".fx-stats"), b.summary().map((l) => `<div>${esc(l)}</div>`).join("")
      || (b.state === "ready" ? `<div>Numbers appear while plug-in tracks play.</div>` : ""));
  }
  const requested = new Set<string>();
  let lastParamCommit = 0;
  const warned = new Set<string>(); // slots whose settings were too big to save, told once

  /** Adds `p` to the track's chain, at the end or at `index`, as one undo step. */
  function insert(p: PluginInfo, trackId = h.track()?.id, index?: number) {
    if (!trackId || !h.canEdit()) return;
    const key = newId();
    h.model.addFx(trackId, { key, plugin: p.id, name: p.name, vendor: p.vendor, format: p.format }, index === undefined);
    if (index !== undefined) h.model.placeFx(trackId, key, index);
    ui.slot = key;
    ui.adding = false;
    ui.search = "";
  }

  // 8 tracks x 2 plug-ins (brief item 7): copies of the demo stems fill up to
  // eight tracks, then Apple's Matrix Reverb and Peak Limiter go on each.
  function bench() {
    const m = h.model;
    const ids = BENCH.filter((id) => h.bridge.plugins.some((p) => p.id === id));
    const fx = ids.length === 2 ? ids : h.bridge.plugins.filter((p) => p.category === "Effect").slice(0, 2).map((p) => p.id);
    if (fx.length < 2) return h.toast("Togeda Bridge lists fewer than two effects.");
    let tracks = m.tracks().filter((t) => m.clips().some((c) => c.span.t === t.id));
    if (!tracks.length) return h.toast("Add some audio first (Load Demo Song works).");
    const sources = tracks.filter((t) => !t.lanes.length);
    for (let i = 0; tracks.length < 8 && sources.length; i++) {
      const src = sources[i % sources.length];
      const id = m.addTrack(`${src.name} ${Math.floor(i / sources.length) + 2}`, src.color);
      for (const c of m.clips().filter((c) => c.span.t === src.id && !c.lane))
        m.addClip({ track: id, tick: c.span.s, blob: c.blob, frames: c.span.n, name: c.name, offset: c.span.o, ch: c.ch }, false);
      m.doc.commit();
      tracks = m.tracks().filter((t) => m.clips().some((c) => c.span.t === t.id));
    }
    for (const t of tracks.slice(0, 8)) {
      for (const id of fx) {
        const p = h.bridge.plugins.find((x) => x.id === id)!;
        m.addFx(t.id, { key: newId(), plugin: p.id, name: p.name, vendor: p.vendor, format: p.format }, false);
      }
      m.doc.commit();
    }
    h.toast("Added two effects to 8 tracks. Play for a minute, then read the numbers.");
  }

  function onClick(ev: MouseEvent) {
    const el = ev.target as HTMLElement;
    const t = h.track();
    const b = h.bridge;
    const btn = el.closest<HTMLButtonElement>("button");
    const slotRow = el.closest<HTMLElement>("[data-fx-slot]");
    if (slotRow && !btn) { ui.slot = slotRow.dataset.fxSlot!; return true; }
    if (!btn) return false;
    const d = btn.dataset;
    if (d.fx === "connect") { void b.open(); return true; }
    if (d.fx === "disconnect") { b.disconnect(); return true; }
    if (d.fx === "rescan") { b.rescan(); return true; }
    if (d.fx === "pair") {
      const code = (document.querySelector<HTMLInputElement>("#fx-code")?.value ?? "").replace(/\D/g, "");
      if (code.length === 6) void b.pair(code); else h.toast("The code has six digits.");
      return true;
    }
    if (d.fx === "add") {
      ui.adding = !ui.adding;
      if (ui.adding && b.state !== "ready") h.toast("Open Togeda Bridge to see your plug-ins.");
      setTimeout(() => document.querySelector<HTMLInputElement>("#fx-search")?.focus());
      return true;
    }
    if (d.fx === "bench") { bench(); return true; }
    if (d.fxInsert) { const p = b.plugins.find((x) => x.id === d.fxInsert); if (p) insert(p); return true; }
    if (!t) return false;
    if (d.fxBypass && h.canEdit()) {
      const s = t.fx.find((x) => x.key === d.fxBypass);
      if (s) h.model.setFxBypass(t.id, s.key, !s.bypass);
      return true;
    }
    if (d.fxRemove && h.canEdit()) { h.model.removeFx(t.id, d.fxRemove); return true; }
    if (d.fxMove && h.canEdit()) {
      const [key, dir] = d.fxMove.split("|");
      h.model.moveFx(t.id, key, Number(dir) < 0 ? -1 : 1);
      return true;
    }
    if (d.fxEdit) { ui.slot = d.fxEdit; b.openEditor(t.id, d.fxEdit); return true; }
    return false;
  }

  function onInput(ev: Event) {
    const i = ev.target as HTMLInputElement;
    if (i.id === "fx-search") { ui.search = i.value; return true; }
    if (i.id === "fx-pfilter") { ui.filter = i.value; return true; }
    if (i.dataset.fxParam) {
      const t = h.track();
      if (t && ui.slot) setParam(t.id, ui.slot, Number(i.dataset.fxParam), Number(i.value));
      return true;
    }
    return false;
  }

  /** A user's parameter move: to the plug-in now, and into the project (p:<id>). */
  function setParam(track: string, key: string, index: number, v: number) {
    if (!h.canEdit()) return;
    const id = h.bridge.setParam(track, key, index, v);
    // Collaborators hear a drag about ten times a second; it ends with a commit on release.
    const now = performance.now(), live = !ui.dragging || now - lastParamCommit > 100;
    if (id) h.model.setFxParam(track, key, id, v, live);
    if (live) lastParamCommit = now;
  }

  function onKey(ev: KeyboardEvent) {
    const i = ev.target as HTMLInputElement;
    if (i.id === "fx-code" && ev.key === "Enter") {
      const code = i.value.replace(/\D/g, "");
      if (code.length === 6) void h.bridge.pair(code);
    }
    if (i.id === "fx-search" && ev.key === "Enter") {
      const q = ui.search.trim().toLowerCase();
      const p = h.bridge.plugins.find((x) => `${x.name} ${x.vendor}`.toLowerCase().includes(q));
      if (p) insert(p);
    }
    if (ev.key === "Escape" && i.id === "fx-search") ui.adding = false;
  }

  return {
    render,
    /** Track View cards use these directly. */
    insert,
    bench,
    setParam,
    onClick,
    onInput,
    onKey,
    /** Slider drags: hold the parameter list still until release. */
    setDragging(on: boolean) { ui.dragging = on; if (!on) h.model.doc.commit(); },
    reset(el: HTMLElement) { delete el.dataset.mode; },
    /**
     * Saved settings for a slot (from the bridge's "state" reply): stored in
     * the bucket and only their hash written into the project. Offline, the
     * blob itself goes in, as before.
     */
    saveState(track: string, key: string, plugin: string, data: string, params: (FxParamInfo & { v: number })[]) {
      if (!h.canEdit()) return;
      // The state reply has no step counts; the slot's live parameter list does.
      const live = new Map((h.bridge.params.get(`${track}|${key}`) ?? []).map((p) => [p.id, p.steps]));
      const withSteps = params.map((p) => ({ ...p, steps: live.get(p.id) }));
      const k = `${track}|${key}`, n = (saves.get(k) ?? 0) + 1;
      saves.set(k, n);
      const latest = () => saves.get(k) === n && h.canEdit();
      storeFxState(h.project(), data).then(
        (hash) => { if (latest()) h.model.setFxStateHash(track, key, plugin, hash, withSteps); },
        () => { if (latest()) saveInline(track, key, plugin, data, withSteps); });
    },
    /** A parameter the plug-in changed itself (its own window): into the project. */
    saveParam(track: string, key: string, id: string, v: number) {
      if (h.canEdit()) h.model.setFxParam(track, key, id, v);
    },
  };
}
