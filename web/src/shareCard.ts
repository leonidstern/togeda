// A link's preview card (Leo 2026-10-29, prettier links, pick 3 and 6): the
// picture Messages, Slack or WhatsApp show when a Togeda link is pasted. The
// sharer's page draws it, 1200 x 630 as chat apps want, when the project's
// link is copied (the arrangement: clips in track colors with their
// waveforms, under the song's name) or a review is sent (the mix's
// waveform). The api keeps it (services/api/src/links.rs) and the web's
// Pages Function (edge/pages) names it in the page's preview tags.

import { C, personColor } from "./palette";

export const CARD_W = 1200, CARD_H = 630;
const PAD = 64;
const FONT = "Inter, -apple-system, BlinkMacSystemFont, sans-serif";
const SLAB = "M6 10.4H26V22H21.23A5.6 5.6 0 1 0 10.77 22H6Z";

/** One track's clips: ticks, and the clip's level (0-1) a fraction of the way through it, when its audio is here. */
export type CardTrack = { color: string; clips: { s: number; e: number; level?: (x: number) => number }[] };

export type SongCard = {
  name: string;
  /** Who copied the link: "Leo shared a song". */
  by: string;
  /** "4:12 · 6 tracks · 120 BPM" */
  facts: string[];
  tracks: CardTrack[];
  sections: { s: number; name: string }[];
  /** Ticks across the arrangement. */
  total: number;
};

export type ReviewCard = {
  name: string;
  /** "v3" or "v3 · Final mix" */
  version: string;
  /** "4:12", "starts 01:00:00:00" */
  facts: string[];
  /** The mix's peaks, 0-255 (the review's own, as reviewers see them). */
  peaks: number[];
  /** The review's cover picture (square), drawn on the right. */
  cover?: Blob | null;
};

/** A picked cover as the review keeps it: the middle square, at most 1,000 px, as a JPEG. */
export async function squareCover(file: Blob): Promise<Blob> {
  const bmp = await createImageBitmap(file);
  const side = Math.min(bmp.width, bmp.height), out = Math.min(1000, side);
  const el = document.createElement("canvas");
  el.width = el.height = out;
  el.getContext("2d")!.drawImage(bmp, (bmp.width - side) / 2, (bmp.height - side) / 2, side, side, 0, 0, out, out);
  bmp.close();
  return new Promise((ok, err) => el.toBlob((b) => (b ? ok(b) : err(new Error("couldn't read the picture"))), "image/jpeg", 0.86));
}

/** "4:12", or "1:02:03" past an hour. */
export function clock(secs: number): string {
  const s = Math.max(0, Math.round(secs)), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}` : `${m}:${String(r).padStart(2, "0")}`;
}

async function canvas(): Promise<[HTMLCanvasElement, CanvasRenderingContext2D]> {
  // The bundled Inter, so a card looks the same whoever drew it.
  await Promise.all(["500 76px", "500 34px", "500 22px"].map((f) => document.fonts?.load(`${f} Inter`).catch(() => [])));
  const el = document.createElement("canvas");
  el.width = CARD_W;
  el.height = CARD_H;
  const g = el.getContext("2d")!;
  g.fillStyle = C.lane;
  g.fillRect(0, 0, CARD_W, CARD_H);
  g.textBaseline = "alphabetic";
  return [el, g];
}

function png(el: HTMLCanvasElement): Promise<Blob> {
  return new Promise((ok, err) => el.toBlob((b) => (b ? ok(b) : err(new Error("couldn't draw the card"))), "image/png"));
}

/** The Slab mark and "Togeda" along the top. */
function brand(g: CanvasRenderingContext2D) {
  g.save();
  g.translate(PAD, 52);
  g.scale(44 / 32, 44 / 32);
  g.fillStyle = "#0e0e0f"; // ds-ok: the chat preview image's own background
  g.fillRect(0, 0, 32, 32);
  g.fillStyle = C.white;
  g.fill(new Path2D(SLAB));
  g.restore();
  g.fillStyle = C.text2;
  g.font = `500 28px ${FONT}`;
  g.fillText("Togeda", PAD + 58, 84);
}

/** The name as large as fits (76 px down to 52), on two lines if it must; past that it's cut. */
function title(g: CanvasRenderingContext2D, text: string, right: number): number {
  const room = right - PAD;
  for (let size = 76; size >= 52; size -= 4) {
    g.font = `500 ${size}px ${FONT}`;
    if (g.measureText(text).width <= room) {
      g.fillStyle = C.text;
      g.fillText(text, PAD, 196);
      return 196;
    }
  }
  g.font = `500 52px ${FONT}`;
  const words = text.split(/\s+/);
  let first = "";
  for (const w of words) {
    const next = first ? `${first} ${w}` : w;
    if (g.measureText(next).width > room && first) break;
    first = next;
  }
  let rest = text.slice(first.length).trim();
  while (rest && g.measureText(rest).width > room) rest = `${rest.slice(0, -2).trimEnd()}…`;
  g.fillStyle = C.text;
  g.fillText(first, PAD, 170);
  if (rest) g.fillText(rest, PAD, 232);
  return rest ? 232 : 170;
}

function facts(g: CanvasRenderingContext2D, parts: string[], y: number, right = CARD_W - PAD) {
  g.fillStyle = C.text2;
  g.font = `500 34px ${FONT}`;
  let line = parts.join(" · ");
  while (line.length > 1 && g.measureText(line).width > right - PAD) line = `${line.slice(0, -2).trimEnd()}…`;
  g.fillText(line, PAD, y + 58);
}

/** The project's card: the arrangement under the name. */
export async function songCard(c: SongCard): Promise<Blob> {
  const [el, g] = await canvas();
  brand(g);
  // Who shared it, as their avatar.
  const by = c.by.trim();
  if (by) {
    g.fillStyle = personColor(by);
    g.beginPath();
    g.arc(CARD_W - PAD - 26, 74, 26, 0, Math.PI * 2);
    g.fill();
    g.fillStyle = C.ink;
    g.font = `500 26px ${FONT}`;
    g.textAlign = "center";
    g.fillText(by[0].toUpperCase(), CARD_W - PAD - 26, 83);
    g.textAlign = "left";
  }
  const y = title(g, c.name, CARD_W - PAD);
  facts(g, [by ? `${by} shared a project` : "A project", ...c.facts], y);

  const x0 = PAD, w = CARD_W - 2 * PAD, total = Math.max(1, c.total);
  const top = y + 102, bottom = CARD_H - 24;
  const X = (t: number) => x0 + (Math.min(total, Math.max(0, t)) / total) * w;
  // Section names along the top, each from where it starts (one that would overlap the last is left out).
  g.font = `500 22px ${FONT}`;
  let free = x0;
  for (const s of c.sections) {
    const x = X(s.s);
    if (x < free) continue;
    const tw = g.measureText(s.name).width + 16;
    if (x + tw > x0 + w) break;
    g.fillStyle = C.panel;
    g.fillRect(x, top, tw, 30);
    g.fillStyle = C.rulerText;
    g.fillText(s.name, x + 8, top + 22);
    free = x + tw + 6;
  }
  // One lane per track, as tall as fits (40 px at most), squeezed to lines when there are many.
  const lanesTop = top + (c.sections.length ? 38 : 0), room = bottom - lanesTop;
  const n = Math.max(1, c.tracks.length), pitch = Math.max(2, Math.min(52, room / n)), lane = pitch >= 8 ? pitch - 4 : pitch - 1;
  // The loudest clip fills its lane: a quiet song still reads at thumbnail size.
  let loudest = 0;
  for (const t of c.tracks) for (const clip of t.clips) for (let i = 0; clip.level && i <= 64; i++) loudest = Math.max(loudest, clip.level(i / 64));
  const scale = loudest > 0 ? 0.9 / loudest : 1;
  c.tracks.forEach((t, i) => {
    const ly = lanesTop + i * pitch;
    if (ly + lane > bottom + 0.5) return;
    g.fillStyle = C.arrange;
    g.fillRect(x0, ly, w, lane);
    for (const clip of t.clips) {
      const a = X(clip.s), b = X(clip.e);
      if (b - a < 1) continue;
      g.fillStyle = t.color;
      g.fillRect(a, ly, b - a, lane);
      if (!clip.level || lane < 8) continue;
      // The waveform, darker than the clip (the timeline's own look).
      g.fillStyle = "rgba(0,0,0,0.5)";
      const mid = ly + lane / 2, half = lane / 2 - 2;
      for (let x = Math.ceil(a); x < b; x += 2) {
        const v = Math.min(1, clip.level((x - a) / (b - a)) * scale);
        if (v > 0.004) g.fillRect(x, mid - v * half, 1.5, Math.max(1, v * half * 2));
      }
    }
  });
  return png(el);
}

/** A review's card: "For review" and the mix's waveform. */
export async function reviewCard(c: ReviewCard): Promise<Blob> {
  const [el, g] = await canvas();
  brand(g);
  g.font = `500 26px ${FONT}`;
  const tag = "Review", tw = g.measureText(tag).width + 28;
  g.fillStyle = C.accent;
  g.fillRect(CARD_W - PAD - tw, 56, tw, 40);
  g.fillStyle = C.white;
  g.fillText(tag, CARD_W - PAD - tw + 14, 85);
  // With a cover: the picture on the right, the words and the waveform beside it.
  const art = c.cover ? await createImageBitmap(c.cover).catch(() => null) : null;
  const S = 400, artX = CARD_W - PAD - S, right = art ? artX - 40 : CARD_W - PAD;
  if (art) {
    const side = Math.min(art.width, art.height);
    g.drawImage(art, (art.width - side) / 2, (art.height - side) / 2, side, side, artX, 136, S, S);
    art.close();
  }
  const y = title(g, `${c.name}  ${c.version}`, right);
  facts(g, ["For review", ...c.facts], y, right);
  // The mix as Logic draws it: the peak, and a brighter inside.
  const x0 = PAD, w = right - PAD, mid = Math.round((y + 102 + CARD_H - 24) / 2), half = Math.min(120, (CARD_H - 24 - (y + 102)) / 2);
  const p = c.peaks.length ? c.peaks : [0];
  for (let x = 0; x < w; x += 2) {
    const v = (p[Math.min(p.length - 1, Math.floor((x / w) * p.length))] ?? 0) / 255;
    g.fillStyle = C.ctl;
    g.fillRect(x0 + x, mid - v * half, 1.5, Math.max(1, v * half * 2));
    g.fillStyle = C.text2;
    g.fillRect(x0 + x, mid - v * half * 0.55, 1.5, Math.max(1, v * half * 1.1));
  }
  return png(el);
}
