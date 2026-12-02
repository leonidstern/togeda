// Writes the small AAF files the native editor's tests read (crates/editor_core/tests/fixtures/): the same
// Premiere-style sequence as aaf-test.mjs at 8 kHz, and a linked one (its audio is a file beside it).
// Usage (from web/): node scripts/aaf-fixtures-write.mjs
import { writeFileSync } from "node:fs";
import { buildAaf, wav } from "./aaf-fixtures.mjs";

const out = new URL("../../crates/editor_core/tests/fixtures/", import.meta.url);
const R = 8000, TC = 10 * 3600 * 25;
const reel = {
  app: ["Adobe", "Premiere Pro"], name: "Reel 1", rate: [25, 1], tc: { start: TC, fps: 25, drop: false },
  sources: {
    dlg: { name: "Dialog 01.wav", rate: R, wav: wav({ rate: R, frames: R * 12, hz: [220] }) },
    musL: { name: "Score.L", rate: R, wav: wav({ rate: R, frames: R * 5, hz: [330] }) },
    musR: { name: "Score.R", rate: R, wav: wav({ rate: R, frames: R * 5, hz: [440] }) },
    fx: { name: "Door", rate: R, wav: wav({ rate: R, frames: R * 2, bits: 24, hz: [0] }), raw: true },
  },
  tracks: [
    { name: "Dialog", items: [
      { filler: 25 },
      { clip: "dlg", start: 50, len: 100, gainDb: -6 },
      { transition: 25, cut: 12 },
      { clip: "dlg", start: 200, len: 75, gainPts: [[0, 0], [1, -12]] },
      { transition: 10, lin: true },
      { filler: 50 },
    ] },
    { name: "Music", items: [{ clip: ["musL", "musR"], start: 0, len: 100 }] },
    { name: "FX", items: [{ filler: 50 }, { clip: "fx", start: 0, len: 25, mute: true }] },
  ],
  trackGainDb: [0, -3],
  markers: [{ pos: 50, text: "Scene 2" }, { pos: 125, text: "Cut" }],
};
writeFileSync(new URL("reel.aaf", out), buildAaf(reel));

const linked = {
  app: ["Avid Technology", "Media Composer"], name: "Linked", rate: [25, 1], tc: { start: 90000, fps: 25, drop: false },
  sources: { dlg: { name: "Linked Dialog", rate: R, wav: wav({ rate: R, frames: R * 4, hz: [220] }), url: "file:///Volumes/Media/Linked%20Dialog.wav" } },
  tracks: [{ name: "A1", items: [{ clip: "dlg", start: 25, len: 50 }] }],
  markers: [],
};
writeFileSync(new URL("linked.aaf", out), buildAaf(linked));
