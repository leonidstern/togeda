// Export Comments (Comments panel): the comments shown, as markers in a
// Standard MIDI File, which Pro Tools, Cubase and Logic import onto their
// marker track (Pro Tools: memory locations), or as a CSV spreadsheet.
// Both start at bar 1 with the song's tempo and time signature.

import type { Anchor, Thread } from "./collab";
import { PPQ, type Model } from "./model";
import { clock as voiceClock, spoken } from "./voice";

type Where = {
  nameOf: (id: string) => string;
  tickOf: (a: Anchor) => number;
  endOf: (a: Anchor) => number | null;
  trackOf: (a: Anchor) => string | null;
};

/** 9.1.1 in bars, beats and sixteenths, whatever the panel's clock shows. */
function bars(model: Model, t: number): string { return model.barsText(t); }
/** 1:04.250 */
function clock(model: Model, t: number): string {
  const s = model.tempoMap().frameAt(t) / model.rate();
  return `${Math.floor(s / 60)}:${(s % 60).toFixed(3).padStart(6, "0")}`;
}
/** 2026-10-28 09:14, in local time. */
function posted(at: number): string {
  const d = new Date(at), p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
const oneLine = (s: string) => s.replace(/\s+/g, " ").trim();

// ---------- MIDI markers ----------

function vlq(n: number): number[] {
  const out = [n & 0x7f];
  while ((n >>= 7)) out.unshift((n & 0x7f) | 0x80);
  return out;
}
const meta = (type: number, data: number[]) => [0xff, type, ...vlq(data.length), ...data];

/** Format 0, 960 ticks a quarter like the project, so ticks carry over as they are. */
export function commentsMidi(model: Model, list: Thread[], w: Where): Blob {
  const utf8 = (s: string) => [...new TextEncoder().encode(s)];
  const map = model.tempoMap();
  const tempo = (bpm: number) => { const us = Math.round(60_000_000 / bpm); return meta(0x51, [(us >> 16) & 0xff, (us >> 8) & 0xff, us & 0xff]); };
  const events: [number, number[]][] = [[0, meta(0x03, utf8("Comments"))], [0, tempo(map.bpm0)]];
  // The tempo map: a step at each point; MIDI has no ramps, so a ramp steps every sixteenth.
  let from = 0;
  for (const p of map.points) {
    if (p.ramp) for (let t = from + PPQ / 4; t < p.tick; t += PPQ / 4) events.push([Math.round(t), tempo(map.bpmAt(t))]);
    events.push([p.tick, tempo(p.bpm)]);
    from = p.tick;
  }
  for (const x of map.sigStarts()) events.push([Math.round(x.tick), meta(0x58, [x.n, Math.round(Math.log2(x.d)), 24, 8])]);
  list.forEach((t, i) => {
    const end = w.endOf(t.anchor);
    const range = end !== null ? ` (to ${bars(model, end)})` : t.anchor.k === "song" ? " (whole song)" : "";
    // Long markers are cut: DAWs show a line, and the CSV has the full text.
    const text = `${i + 1} ${w.nameOf(t.author)}: ${oneLine(spoken(t.body, t.voice))}`.slice(0, 120) + range;
    events.push([Math.round(w.tickOf(t.anchor)), meta(0x06, utf8(text))]);
  });
  events.sort((a, b) => a[0] - b[0]); // stable: tempo and signature before a marker on the same tick
  const track: number[] = [];
  let last = 0;
  for (const [at, ev] of events) { track.push(...vlq(at - last), ...ev); last = at; }
  track.push(0, ...meta(0x2f, []));
  const u32 = (v: number) => [(v >>> 24) & 0xff, (v >>> 16) & 0xff, (v >>> 8) & 0xff, v & 0xff];
  const bytes = new Uint8Array([
    ...utf8("MThd"), ...u32(6), 0, 0, 0, 1, (PPQ >> 8) & 0xff, PPQ & 0xff,
    ...utf8("MTrk"), ...u32(track.length), ...track,
  ]);
  return new Blob([bytes], { type: "audio/midi" });
}

// ---------- CSV ----------

const cell = (v: string | number) => {
  const s = String(v);
  return /[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
};

export function commentsCsv(model: Model, list: Thread[], w: Where): Blob {
  const trackName = (id: string | null) => (id && model.tracks().find((t) => t.id === id)?.name) || "";
  const likes = (t: Thread, id: string) => (t.likes[id] ?? []).length;
  const rows: (string | number)[][] = [[
    "Number", "Status", "Start (Bars)", "Start (Time)", "End (Bars)", "End (Time)", "Track",
    "From", "Comment", "Voice Note", "Likes", "Replies", "Posted",
  ]];
  list.forEach((t, i) => {
    const song = t.anchor.k === "song";
    const s = w.tickOf(t.anchor), e = w.endOf(t.anchor);
    const replies = t.replies.map((r) => `${w.nameOf(r.author)}: ${oneLine(spoken(r.body, r.voice))}`).join("\n");
    rows.push([
      i + 1, t.resolved ? "Resolved" : "Open",
      song ? "Whole song" : bars(model, s), song ? "" : clock(model, s),
      e === null ? "" : bars(model, e), e === null ? "" : clock(model, e),
      trackName(w.trackOf(t.anchor)), w.nameOf(t.author), t.body, t.voice ? voiceClock(t.voice.s) : "", likes(t, t.id), replies,
      posted(t.at),
    ]);
  });
  // A byte order mark, so Excel reads the names and emoji as UTF-8.
  return new Blob(["﻿" + rows.map((r) => r.map(cell).join(",")).join("\r\n") + "\r\n"], { type: "text/csv" });
}
