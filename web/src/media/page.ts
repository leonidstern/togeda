// Check page for the audio pipeline (staging /media.html). Not the product
// UI: the arrangement view will use the same MediaPipeline.
//   media.html?dev_user=anna            local dev sign-in
//   media.html?open=<hash>,<hash>       cold open those blobs, as a collaborator would
//   media.html?quick=1                  uploads send the test's quick copies first
//   media.html?app=1                    originals go through the test's stand-in for the Mac app
//   media.html?above=<bytes>            originals over that wait for media.releaseOriginals() (cloud upload pick 9)
import { createClient } from "@supabase/supabase-js";
import { MediaPipeline, type AppJob, type AppJobState, type Meta } from "./index";
import { ScratchRecorder, type EngineHandle } from "./recorder";
import "./page.css";
import { fromBase64 } from "../bytes";

const params = new URLSearchParams(location.search);
const project = params.get("project") ?? "00000000-0000-4000-8000-00000000da00";
const devUser = params.get("dev_user");
const env = {
  api: (import.meta.env.VITE_API_URL as string | undefined) ?? "http://localhost:8081",
  media: (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787",
  supabaseUrl: import.meta.env.VITE_SUPABASE_URL as string | undefined,
  supabaseKey: import.meta.env.VITE_SUPABASE_ANON_KEY as string | undefined,
};
const $ = <T extends HTMLElement>(sel: string) => document.querySelector<T>(sel)!;
const note = (s: string) => ($("#note").textContent = s);

const supabase = !devUser && env.supabaseUrl && env.supabaseKey ? createClient(env.supabaseUrl, env.supabaseKey) : null;
async function auth(): Promise<Record<string, string>> {
  if (devUser) return { "X-Dev-User": devUser };
  const token = (await supabase?.auth.getSession())?.data.session?.access_token;
  return token ? { Authorization: `Bearer ${token}` } : {};
}
const who = devUser ?? (await supabase?.auth.getSession())?.data.session?.user.email;
$("#who").textContent = who ? `signed in as ${who}` : "not signed in (sign in on the start page)";

// The device rate is known only once audio starts; 48 kHz is what the engine asks for.
// ?quick=1: quick copies come from the test (window.__quick), as the Mac app makes them (cloud upload pick 5).
const quickFrom = (window as unknown as { __quick?: (hash: string) => Promise<string | null> }).__quick;
const quick = params.get("quick") && quickFrom ? {
  async make(hash: string) {
    const b64 = await quickFrom(hash);
    return b64 ? fromBase64(b64) : null;
  },
} : undefined;
// ?app=1: originals go through the test's app (window.__appSend), as the Mac app sends them (cloud upload pick 6).
const w = window as unknown as { __appSend?: (job: AppJob) => Promise<boolean>; __appUploads?: (items: AppJobState[]) => void };
const appSend = w.__appSend;
const app = params.get("app") && appSend ? { send: (job: AppJob) => appSend(job), on: (fn: (items: AppJobState[]) => void) => { w.__appUploads = fn; } } : undefined;
const above = Number(params.get("above") ?? 0);
const media = new MediaPipeline({ api: env.api, media: env.media, project, rate: 48000, auth, quick, app,
  ...(above > 0 ? { askAbove: { bytes: above, ok: () => false } } : {}) });
(window as unknown as { media: MediaPipeline }).media = media; // for the e2e test

const rows = new Map<string, HTMLTableRowElement>();
function row(hash: string, name: string): HTMLTableRowElement {
  let tr = rows.get(hash);
  if (!tr) {
    tr = document.createElement("tr");
    tr.dataset.hash = hash;
    tr.innerHTML = `<td><span class="name"></span><br><small>${hash.slice(0, 12)}…</small></td><td class="info"></td><td><canvas width="480" height="80"></canvas></td><td class="state">…</td>`;
    $("#list tbody").appendChild(tr);
    rows.set(hash, tr);
    // The state may have changed before the row existed.
    const st = media.state(hash);
    if (st) paint({ hash, ...st });
  }
  tr.querySelector(".name")!.textContent = name;
  return tr;
}

function describe(m: Meta): string {
  const secs = m.frames / m.rate;
  const len = `${Math.floor(secs / 60)}:${String(Math.round(secs % 60)).padStart(2, "0")}`;
  return `${m.format.toUpperCase()} ${m.rate / 1000} kHz ${m.bits ? `${m.bits}-bit ` : ""}${m.channels === 1 ? "mono" : m.channels === 2 ? "stereo" : `${m.channels} ch`}, ${len}`;
}

async function draw(hash: string): Promise<void> {
  const p = await media.peaks(hash);
  const canvas = rows.get(hash)?.querySelector("canvas");
  if (!p || !canvas) return;
  const g = canvas.getContext("2d")!;
  const w = canvas.width, h = canvas.height;
  // Pick the finest level with at least one peak per pixel column.
  const level = [...p.levels].reverse().find((l) => l.count >= w) ?? p.levels[0];
  g.clearRect(0, 0, w, h);
  g.fillStyle = "#3e63dd";
  const per = level.count / w;
  for (let x = 0; x < w; x++) {
    let lo = 127, hi = -127;
    for (let i = Math.floor(x * per); i < Math.max(Math.floor((x + 1) * per), Math.floor(x * per) + 1) && i < level.count; i++) {
      lo = Math.min(lo, level.data[i * p.channels * 2]);
      hi = Math.max(hi, level.data[i * p.channels * 2 + 1]);
    }
    if (hi < lo) continue;
    const y0 = h / 2 - (hi / 127) * (h / 2), y1 = h / 2 - (lo / 127) * (h / 2);
    g.fillRect(x, y0, 1, Math.max(1, y1 - y0));
  }
  canvas.dataset.drawn = "true";
}

type StateDetail = { hash: string; state: string; progress?: number; error?: string; holderName?: string };
function paint(d: StateDetail): void {
  const tr = rows.get(d.hash);
  if (!tr) return;
  const cell = tr.querySelector<HTMLElement>(".state")!;
  cell.dataset.state = tr.dataset.state = d.state;
  cell.textContent =
    d.state === "uploading" ? `Uploading ${Math.round((d.progress ?? 0) * 100)}%`
    : d.state === "verifying" ? "Checking on the server"
    : d.state === "ready" ? "Ready"
    : d.state === "waiting" ? `Waiting for audio${d.holderName ? ` from ${d.holderName}` : ""}`
    : d.state === "local" ? "Saved in this browser"
    : d.state === "invalid" ? `Not readable audio (${d.error})`
    : `Upload failed${d.error ? ` (${d.error})` : ""}`;
}
media.addEventListener("state", (ev) => paint((ev as CustomEvent).detail as StateDetail));
media.addEventListener("peaks", (ev) => void draw((ev as CustomEvent).detail.hash));
media.addEventListener("pcm", (ev) => {
  const { hash, quality } = (ev as CustomEvent).detail as { hash: string; quality: string };
  const tr = rows.get(hash);
  if (tr) tr.dataset[quality] = "true";
});

async function importFiles(files: File[]): Promise<void> {
  const t0 = performance.now();
  const results = await media.importFiles(files, (f, phase, done) => note(`${f.name}: ${phase} ${Math.round(done * 100)}%`));
  for (const r of results) {
    if ("error" in r) {
      note(`${r.file.name}: ${r.error}`);
      continue;
    }
    row(r.meta.hash, r.meta.name).querySelector(".info")!.textContent = describe(r.meta);
    void draw(r.meta.hash);
  }
  note(`Imported ${results.length} file(s) in ${Math.round(performance.now() - t0)} ms`);
}

$<HTMLInputElement>("#files").onchange = (ev) => void importFiles(Array.from((ev.target as HTMLInputElement).files ?? []));
const drop = $("#drop");
drop.ondragover = (ev) => {
  ev.preventDefault();
  drop.classList.add("over");
};
drop.ondragleave = () => drop.classList.remove("over");
drop.ondrop = (ev) => {
  ev.preventDefault();
  drop.classList.remove("over");
  void importFiles(Array.from(ev.dataTransfer?.files ?? []));
};

// Cold open as a collaborator: ?open=<hash>,<hash>
const open = (params.get("open") ?? "").split(",").filter((h) => /^[0-9a-f]{64}$/.test(h));
if (open.length) {
  open.forEach((h, i) => row(h, `Clip ${i + 1}`));
  media.open(open.map((hash, i) => ({ hash, distance: i, visible: true })));
}

// ---------- Engine and scratch recording ----------

type Engine = EngineHandle & { _daw_start(): void; _daw_set_gain(t: number, g: number): void };
let recorder: ScratchRecorder | null = null;

$("#engine").onclick = async () => {
  const script = document.createElement("script");
  script.src = `${__ENGINE__}daw_engine.js`;
  await new Promise((ok, err) => {
    script.onload = ok;
    script.onerror = err;
    document.head.appendChild(script);
  });
  const engine = await (window as unknown as { createDawEngine: () => Promise<Engine> }).createDawEngine();
  engine._daw_start();
  // The smoke-test tones are the "playback" until the arrangement engine lands.
  engine._daw_set_gain(0, 0.05);
  engine._daw_set_gain(1, 0.05);
  recorder = new ScratchRecorder(engine, media);
  $<HTMLButtonElement>("#engine").disabled = true;
  $<HTMLButtonElement>("#input").disabled = false;
  note("Audio started");
};

function showLatency(): void {
  if (!recorder) return;
  const l = recorder.latency();
  const ms = ((l.frames / media.rate) * 1000).toFixed(1);
  $("#latency").textContent = `Latency ${ms} ms (${l.source === "calibrated" ? "calibrated" : l.source === "estimate" ? "browser estimate" : "default 20 ms, calibrate for better timing"})`;
}

$("#input").onclick = async () => {
  try {
    note(`Input: ${await recorder!.openInput()}`);
    $<HTMLButtonElement>("#cal").disabled = false;
    $<HTMLButtonElement>("#record").disabled = false;
    showLatency();
  } catch (e) {
    note(`Microphone: ${e instanceof Error ? e.message : e}`);
  }
};

$("#cal").onclick = async () => {
  note("Calibrating: connect output to input, or hold the phone or laptop mic near the speaker…");
  try {
    const r = await recorder!.calibrate();
    note(r.status === "ok" ? `Calibrated: ${r.latencyMs.toFixed(1)} ms (spread ${r.spreadMs.toFixed(2)} ms)` : r.status === "no-signal" ? "No signal: the sweeps were not heard" : `Unreliable: the three sweeps disagree by ${r.spreadMs.toFixed(1)} ms`);
  } catch (e) {
    note(`Calibration: ${e instanceof Error ? e.message : e}`);
  }
  showLatency();
};

let takes = 0;
$("#record").onclick = async () => {
  const button = $<HTMLButtonElement>("#record");
  if (button.textContent === "Record") {
    recorder!.start();
    button.textContent = "Stop";
    recorder!.addEventListener("progress", (ev) => {
      if (button.textContent === "Stop") note(`Recording ${((ev as CustomEvent).detail.frames / media.rate).toFixed(1)} s`);
    });
    return;
  }
  button.textContent = "Record";
  try {
    const take = await recorder!.stop(`Take ${++takes}`);
    row(take.meta.hash, take.meta.name).querySelector(".info")!.textContent =
      `${describe(take.meta)}, starts at engine frame ${take.startFrame} (latency ${take.latency.frames} frames, ${take.latency.source})`;
    void draw(take.meta.hash);
    note(`Saved ${take.meta.name} as 24-bit FLAC`);
  } catch (e) {
    note(`Recording: ${e instanceof Error ? e.message : e}`);
  }
};
