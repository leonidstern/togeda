import { PPQ } from "file:///home/user/browser-daw/web/scripts/.undo-test-model.mjs";
import { framesToTc, nominal, tcAt } from "./.undo-test-timecode.mjs";
import { clock as voiceClock, spoken } from "./.undo-test-voice.mjs";
function bars(model, t) {
  return model.barsText(t);
}
function clock(model, t) {
  const s = model.tempoMap().frameAt(t) / model.rate();
  return `${Math.floor(s / 60)}:${(s % 60).toFixed(3).padStart(6, "0")}`;
}
function picture(model) {
  const v = model.video();
  return v ? { rate: model.videoRate(), tc: v.tc, at: model.videoAt(), offset: 0 } : null;
}
const timecode = (model, p, t) => tcAt(p, model.ticksToFrames(t) / model.rate());
function songStartTc(model) {
  const p = picture(model);
  if (!p) return null;
  const at = p.tc - p.at * p.rate.fps, whole = Math.floor(at + 1e-6), sub = Math.min(99, Math.round((at - whole) * 100));
  const text = framesToTc(whole, p.rate), [h, m, s, f] = text.split(/[:;]/).map(Number);
  return { text, h, m, s, f, sub, fps: p.rate.fps, df: p.rate.df };
}
function posted(at) {
  const d = new Date(at), p = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
const oneLine = (s) => s.replace(/\s+/g, " ").trim();
function vlq(n) {
  const out = [n & 127];
  while (n >>= 7) out.unshift(n & 127 | 128);
  return out;
}
const meta = (type, data) => [255, type, ...vlq(data.length), ...data];
function commentsMidi(model, list, w) {
  const utf8 = (s) => [...new TextEncoder().encode(s)];
  const map = model.tempoMap();
  const tempo = (bpm) => {
    const us = Math.round(6e7 / bpm);
    return meta(81, [us >> 16 & 255, us >> 8 & 255, us & 255]);
  };
  const events = [[0, meta(3, utf8("Comments"))], [0, tempo(map.bpm0)]];
  const tc = songStartTc(model);
  if (tc) {
    const n = nominal(tc.fps), half = n > 30 ? 2 : 1, code = n / half === 24 ? 0 : n / half === 25 ? 1 : tc.df ? 2 : 3;
    events.push([0, meta(84, [code << 5 | tc.h, tc.m, tc.s, Math.floor(tc.f / half), tc.sub])]);
  }
  let from = 0;
  for (const p of map.points) {
    if (p.ramp) for (let t = from + PPQ / 4; t < p.tick; t += PPQ / 4) events.push([Math.round(t), tempo(map.bpmAt(t))]);
    events.push([p.tick, tempo(p.bpm)]);
    from = p.tick;
  }
  for (const x of map.sigStarts()) events.push([Math.round(x.tick), meta(88, [x.n, Math.round(Math.log2(x.d)), 24, 8])]);
  list.forEach((t, i) => {
    const end = w.endOf(t.anchor);
    const range = end !== null ? ` (to ${bars(model, end)})` : t.anchor.k === "song" ? " (whole song)" : "";
    const text = `${i + 1} ${w.nameOf(t.author)}: ${oneLine(spoken(t.body, t.voice))}`.slice(0, 120) + range;
    events.push([Math.round(w.tickOf(t.anchor)), meta(6, utf8(text))]);
  });
  events.sort((a, b) => a[0] - b[0]);
  const track = [];
  let last = 0;
  for (const [at, ev] of events) {
    track.push(...vlq(at - last), ...ev);
    last = at;
  }
  track.push(0, ...meta(47, []));
  const u32 = (v) => [v >>> 24 & 255, v >>> 16 & 255, v >>> 8 & 255, v & 255];
  const bytes = new Uint8Array([
    ...utf8("MThd"),
    ...u32(6),
    0,
    0,
    0,
    1,
    PPQ >> 8 & 255,
    PPQ & 255,
    ...utf8("MTrk"),
    ...u32(track.length),
    ...track
  ]);
  return new Blob([bytes], { type: "audio/midi" });
}
const cell = (v) => {
  const s = String(v);
  return /[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
};
function commentsCsv(model, list, w) {
  const trackName = (id) => id && model.tracks().find((t) => t.id === id)?.name || "";
  const p = picture(model), tc = (t) => !p ? [] : t === null ? [""] : [timecode(model, p, t)];
  const rows = [[
    "Number",
    "Status",
    "Start (Bars)",
    "Start (Time)",
    ...p ? ["Start (Timecode)"] : [],
    "End (Bars)",
    "End (Time)",
    ...p ? ["End (Timecode)"] : [],
    "Track",
    "From",
    "Comment",
    "Voice Note",
    "Replies",
    "Posted",
    // A pin on the picture (picture pins rec 6): where, as parts of the frame from the top left (0 to 1).
    ...p ? ["Picture X", "Picture Y", "Picture Width", "Picture Height"] : []
  ]];
  list.forEach((t, i) => {
    const song = t.anchor.k === "song";
    const s = w.tickOf(t.anchor), e = w.endOf(t.anchor);
    const replies = t.replies.map((r) => `${w.nameOf(r.author)}: ${oneLine(spoken(r.body, r.voice))}`).join("\n");
    rows.push([
      i + 1,
      t.resolved ? "Resolved" : "Open",
      song ? "Whole project" : bars(model, s),
      song ? "" : clock(model, s),
      ...tc(song ? null : s),
      e === null ? "" : bars(model, e),
      e === null ? "" : clock(model, e),
      ...tc(e),
      trackName(w.trackOf(t.anchor)),
      w.nameOf(t.author),
      t.body,
      t.voice ? voiceClock(t.voice.s) : "",
      replies,
      posted(t.at),
      ...!p ? [] : t.anchor.piece?.k === "spot" ? [t.anchor.piece.x, t.anchor.piece.y, t.anchor.piece.w, t.anchor.piece.h] : ["", "", "", ""]
    ]);
  });
  return new Blob(["\uFEFF" + rows.map((r) => r.map(cell).join(",")).join("\r\n") + "\r\n"], { type: "text/csv" });
}
export {
  commentsCsv,
  commentsMidi,
  songStartTc
};
