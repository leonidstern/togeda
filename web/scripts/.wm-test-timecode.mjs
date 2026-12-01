const RATES = [
  { id: "23.976", label: "23.976 fps", rate: { fps: 24e3 / 1001, df: false } },
  { id: "24", label: "24 fps", rate: { fps: 24, df: false } },
  { id: "25", label: "25 fps", rate: { fps: 25, df: false } },
  { id: "29.97", label: "29.97 fps", rate: { fps: 3e4 / 1001, df: false } },
  { id: "29.97df", label: "29.97 fps Drop", rate: { fps: 3e4 / 1001, df: true } },
  { id: "30", label: "30 fps", rate: { fps: 30, df: false } },
  { id: "50", label: "50 fps", rate: { fps: 50, df: false } },
  { id: "59.94", label: "59.94 fps", rate: { fps: 6e4 / 1001, df: false } },
  { id: "59.94df", label: "59.94 fps Drop", rate: { fps: 6e4 / 1001, df: true } },
  { id: "60", label: "60 fps", rate: { fps: 60, df: false } }
];
function nearestRate(fps, df = false) {
  let best = RATES[1].rate;
  for (const r of RATES) if (Math.abs(r.rate.fps - fps) < Math.abs(best.fps - fps) - 1e-9) best = r.rate;
  return { fps: best.fps, df: df && dropable(best.fps) };
}
const rateId = (r) => RATES.find((x) => Math.abs(x.rate.fps - r.fps) < 1e-6 && x.rate.df === r.df)?.id ?? "24";
const rateLabel = (r) => RATES.find((x) => Math.abs(x.rate.fps - r.fps) < 1e-6 && x.rate.df === r.df)?.label ?? `${Number(r.fps.toFixed(3))} fps${r.df ? " Drop" : ""}`;
const nominal = (fps) => Math.round(fps);
const dropable = (fps) => nominal(fps) % 30 === 0 && Math.abs(fps - nominal(fps)) > 0.01;
function framesToTc(frames, r) {
  const n = nominal(r.fps), day = n * 86400;
  let f = Math.round(frames);
  if (r.df && dropable(r.fps)) {
    const drop = n / 30 * 2, per10 = n * 600 - drop * 9, per1 = n * 60 - drop;
    f = (f % (per10 * 144) + per10 * 144) % (per10 * 144);
    const d = Math.floor(f / per10), m = f % per10;
    f += drop * 9 * d + (m > drop ? drop * Math.floor((m - drop) / per1) : 0);
  }
  f = (f % day + day) % day;
  const ff = f % n, s = Math.floor(f / n) % 60, mi = Math.floor(f / (n * 60)) % 60, h = Math.floor(f / (n * 3600));
  const p = (v) => String(v).padStart(2, "0");
  return `${p(h)}:${p(mi)}:${p(s)}${r.df && dropable(r.fps) ? ";" : ":"}${p(ff)}`;
}
function tcToFrames(text, r) {
  const parts = text.trim().split(/[:;.,]/).map((x) => x.trim());
  if (!parts.length || parts.length > 4 || parts.some((x) => !/^\d{1,3}$/.test(x))) return null;
  while (parts.length < 4) parts.unshift("0");
  const [h, mi, s, ff] = parts.map(Number), n = nominal(r.fps);
  if (mi > 59 || s > 59 || ff >= n || h > 23) return null;
  let f = ((h * 60 + mi) * 60 + s) * n + ff;
  if (r.df && dropable(r.fps)) {
    const drop = n / 30 * 2, mins = h * 60 + mi;
    if (s === 0 && ff < drop && mins % 10 !== 0) return null;
    f -= drop * (mins - Math.floor(mins / 10));
  }
  return f;
}
function lengthToFrames(text, r) {
  const t = text.trim(), ms = /^(\d+(?:\.\d+)?)\s*ms$/i.exec(t);
  if (ms) return Number(ms[1]) / 1e3 * r.fps;
  const parts = t.split(/[:;.,]/);
  if (parts.length === 5 && /^\d{1,2}$/.test(parts[4].trim())) {
    const f = tcToFrames(parts.slice(0, 4).join(":"), { fps: r.fps, df: false });
    return f === null ? null : f + Number(parts[4].trim().padEnd(2, "0")) / 100;
  }
  return tcToFrames(t, { fps: r.fps, df: false });
}
function framesToLength(frames, r) {
  let whole = Math.floor(frames + 1e-9), sub = Math.round((frames - whole) * 100);
  if (sub >= 100) {
    whole++;
    sub = 0;
  }
  return framesToTc(whole, { fps: r.fps, df: false }) + (sub ? `.${String(sub).padStart(2, "0")}` : "");
}
const FRAME_SLACK = 1e-3;
const frameAt = (p, t) => Math.floor((t - p.at) * p.rate.fps - p.offset + FRAME_SLACK);
const timeOfFrame = (p, f) => p.at + (f + p.offset) / p.rate.fps;
const tcAt = (p, t) => framesToTc(p.tc + frameAt(p, t), p.rate);
function dayFrames(r) {
  const n = nominal(r.fps);
  if (r.df && dropable(r.fps)) return (n * 600 - n / 30 * 2 * 9) * 144;
  return n * 86400;
}
function timeOfTc(p, frames, length = 0) {
  const day = dayFrames(p.rate);
  if (frames < p.tc && length > 0 && p.tc + length > day) frames += day;
  const t = timeOfFrame(p, frames - p.tc);
  return t >= 0 ? t : null;
}
const videoTime = (p, t) => t - p.at - p.offset / p.rate.fps;
export {
  FRAME_SLACK,
  RATES,
  dayFrames,
  frameAt,
  framesToLength,
  framesToTc,
  lengthToFrames,
  nearestRate,
  nominal,
  rateId,
  rateLabel,
  tcAt,
  tcToFrames,
  timeOfFrame,
  timeOfTc,
  videoTime
};
