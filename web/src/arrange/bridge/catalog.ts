// The plug-in catalog (Leo 2026-10-27): each plug-in Togeda Bridge loads in
// this browser is sent once per version, with its name, vendor, tags and its
// parameters' names, units, steps and texts, so device pictures can be mapped
// for the plug-ins people use most (POST /v1/plugins). Never audio, settings
// or who sent it. On by default: a notice the first time, and a switch in the
// Togeda Bridge menu.

import { api } from "../../account";
import type { Param, PluginInfo } from "./client";
import { BRIDGE_TITLE } from "./name";
import { appState } from "../../appState";

const OFF = "togeda.pluginCatalog.off", SENT = "togeda.pluginCatalog.sent", TOLD = "togeda.pluginCatalog.told";
const BATCH = 20;

const get = (k: string) => { try { return appState.getItem(k); } catch { return null; } };
const put = (k: string, v: string | null) => {
  try { if (v === null) appState.removeItem(k); else appState.setItem(k, v); } catch { /* private window: send again next time */ }
};

// A switch turned off on this page stays off here even when the browser can't save it.
let offHere = false;
export const catalogOn = () => !offHere && get(OFF) !== "1";
export function setCatalogOn(on: boolean) { offHere = !on; put(OFF, on ? null : "1"); if (!on) queue.clear(); }
/** Shows the one-time notice; the arranger sets it to its toast. */
export const catalog = { notify: (_text: string) => {} };

type Entry = { id: string; version: string; format: string; name: string; vendor: string; tags: string;
  params: { name: string; unit: string; steps: number; text: string }[] };
const queue = new Map<string, Entry>();
let timer = 0;

function sent(): Set<string> {
  try { return new Set(JSON.parse(get(SENT) ?? "[]") as string[]); } catch { return new Set(); }
}

/** A plug-in's parameter list came in: queue it if it hasn't been sent from here. */
export function catalogSeen(info: PluginInfo, params: Param[]) {
  const k = `${info.id}@${info.version}`;
  if (!catalogOn() || queue.has(k) || sent().has(k)) return;
  queue.set(k, { id: info.id, version: info.version, format: info.format, name: info.name, vendor: info.vendor, tags: info.tags ?? "",
    params: params.slice(0, 2048).map((p) => ({ name: p.name, unit: p.unit, steps: p.steps, text: p.text })) });
  if (!timer) timer = window.setTimeout(flush, 3000);
}

async function flush() {
  timer = 0;
  if (!catalogOn() || !queue.size) return;
  const batch = [...queue.entries()].slice(0, BATCH);
  for (const [k] of batch) queue.delete(k);
  try {
    await api("/v1/plugins", { method: "POST", body: { plugins: batch.map(([, e]) => e) } });
    const done = sent();
    for (const [k] of batch) done.add(k);
    put(SENT, JSON.stringify([...done]));
    if (!get(TOLD)) {
      put(TOLD, "1");
      catalog.notify(`Togeda shares the names of your plug-ins' controls (no audio or settings) to draw better device pictures. Turn it off in the ${BRIDGE_TITLE} menu in Track View.`);
    }
  } catch { /* signed out or offline: sent again when the plug-in next loads */ }
  if (queue.size) timer = window.setTimeout(flush, 3000);
}
