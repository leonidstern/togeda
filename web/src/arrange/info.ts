// What the info bar says (Live's Info View, Leo 2026-10-27): the drag in
// progress, else what the pointer is over, on the timeline or in a panel.
// Its own signal, so a hover re-renders the bar and nothing else.

import { signal } from "../ui/store";
import { appState } from "../appState";

let canvas = "", dom = "", drag = "";
let help = (() => { try { return appState.getItem("daw.infoHelp") !== "0"; } catch { return true; } })();
const sig = signal();
const set = (f: () => void, before: string) => { f(); if (info.text() !== before) sig.bump(); };

export const info = {
  sig,
  text: () => drag || dom || canvas,
  canvas(t: string) { const b = info.text(); set(() => { canvas = t; }, b); },
  dom(t: string) { const b = info.text(); set(() => { dom = t; }, b); },
  drag(t: string) { const b = info.text(); set(() => { drag = t; }, b); },
  /** "?" hides the left side's words; the status on the right stays. */
  help: () => help,
  toggleHelp() {
    help = !help;
    try { appState.setItem("daw.infoHelp", help ? "1" : "0"); } catch { /* private window */ }
    sig.bump();
  },
};

/** A panel's words for the bar: `data-info` on it or an ancestor (Tip sets it), else a control's accessible name. */
export function domInfo(el: Element | null): string {
  if (!el) return "";
  const tagged = el.closest("[data-info]");
  if (tagged) return tagged.getAttribute("data-info") ?? "";
  const ctl = el.closest("button,[role=button],[role=slider],[role=switch],[role=checkbox],input,a[href]");
  return ctl?.getAttribute("aria-label") ?? "";
}
