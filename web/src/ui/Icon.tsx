// Every icon in the app: a fixed square box (16 or 20 px) with the drawing
// centred in it by its own bounds, a 1 px line at any size (Leo 2026-10-28),, and a small
// optical nudge for shapes whose middle is not where the eye puts it (a play
// triangle looks centred a little right of its box). scripts/align-check.mjs
// measures the drawings against their buttons and reads the nudge from
// data-nudge.

import type { CSSProperties, ReactNode } from "react";
import { cx } from "./kit";

type Glyph = {
  /** Drawn in px, any origin. */
  body: ReactNode;
  /** Centre of the drawing's bounds, line width included. */
  c: [number, number];
  /** Outline (currentColor line) rather than a filled shape. */
  line?: boolean;
  /** Optical offset from the geometric centre, in px. */
  nudge?: [number, number];
};

const GLYPHS = {
  // Transport
  play: { body: <path d="M1.5 1.2c0-.6.6-.9 1.1-.6l7.6 4.8c.5.3.5.9 0 1.2L2.6 11.4c-.5.3-1.1 0-1.1-.6z" />, c: [6.04, 6], nudge: [0.75, 0] },
  playSm: { body: <path d="M1.5 0.8l6 3.7-6 3.7z" />, c: [4.5, 4.5], nudge: [0.5, 0] },
  stop: { body: <rect width="10" height="10" rx="1.5" />, c: [5, 5] },
  pause: { body: <><rect width="3.5" height="11" rx="1" /><rect x="6.5" width="3.5" height="11" rx="1" /></>, c: [5, 5.5] },
  stopSm: { body: <rect width="8" height="8" rx="1.5" />, c: [4, 4] },
  pauseSm: { body: <><rect width="2.5" height="8" rx="0.5" /><rect x="5" width="2.5" height="8" rx="0.5" /></>, c: [3.75, 4] },
  record: { body: <circle cx="5" cy="5" r="5" />, c: [5, 5] },
  arm: { body: <circle cx="4" cy="4" r="4" />, c: [4, 4] },
  loop: { body: <path d="M3 5V4.5A2.5 2.5 0 0 1 5.5 2H13l-2-1.5M13 7v.5A2.5 2.5 0 0 1 10.5 10H3l2 1.5" />, c: [8, 6], line: true },
  // Toolbar
  sidebar: { body: <><rect x="1" y="1" width="16" height="12" rx="2.5" /><path d="M6.5 1v12M2.8 4h2M2.8 6.5h2" /></>, c: [9, 7], line: true },
  // Audio latency (the Audio menu): a gauge, its needle near the fast end.
  gauge: { body: <path d="M2 12a6 6 0 0 1 12 0M8 12l3.25-3.5M3.75 7.75l1 .75M8 6v1.25M12.25 7.75l-1 .75" />, c: [8, 9], line: true },
  // Browser
  wave: { body: <path d="M2 7v2M5 4.5v7M8 2v12M11 5v6M14 7v2" />, c: [8, 8], line: true },
  jam: { body: <><circle cx="5.5" cy="6" r="2.25" /><circle cx="11" cy="6" r="2.25" /><path d="M1.75 13c.4-2 1.9-3.25 3.75-3.25S8.85 11 9.25 13M8.5 10.3c.7-.4 1.5-.55 2.5-.55 1.85 0 3.35 1.25 3.75 3.25" /></>, c: [8.25, 8.38], line: true },
  plug: { body: <path d="M6 1.5v3.5M10 1.5v3.5M3.5 5h9v3a4.5 4.5 0 0 1-9 0zM8 12.5v2" />, c: [8, 8], line: true },
  projects: { body: <><rect x="1.75" y="1.75" width="5.25" height="5.25" rx="1" /><rect x="9" y="1.75" width="5.25" height="5.25" rx="1" /><rect x="1.75" y="9" width="5.25" height="5.25" rx="1" /><rect x="9" y="9" width="5.25" height="5.25" rx="1" /></>, c: [8, 8], line: true },
  // A record (Leo 2026-11-08, albums in the Projects panel).
  album: { body: <><circle cx="8" cy="8" r="6.25" /><circle cx="8" cy="8" r="1.75" /></>, c: [8, 8], line: true },
  folder: { body: <path d="M1.75 4.5c0-.7.55-1.25 1.25-1.25h3l1.5 1.5h5.5c.7 0 1.25.55 1.25 1.25v6c0 .7-.55 1.25-1.25 1.25H3c-.7 0-1.25-.55-1.25-1.25z" />, c: [8, 8.25], line: true },
  mic: { body: <><rect x="5.75" y="1.75" width="4.5" height="8" rx="2.25" /><path d="M3.5 8a4.5 4.5 0 0 0 9 0M8 12.5v2" /></>, c: [8, 8.13], line: true },
  library: { body: <path d="M3 2.5v11M6.5 2.5v11M10 3l3 10.5" />, c: [8, 8], line: true },
  headphones: { body: <><path d="M2.5 10V8a5.5 5.5 0 0 1 11 0v2" /><rect x="1.75" y="9.5" width="3" height="4.75" rx="1" /><rect x="11.25" y="9.5" width="3" height="4.75" rx="1" /></>, c: [8, 8.38], line: true },
  // One person (the comments panel's From pop-up).
  person: { body: <><circle cx="8" cy="5.5" r="2.75" /><path d="M2.75 14c.45-2.6 2.6-4.25 5.25-4.25s4.8 1.65 5.25 4.25" /></>, c: [8, 8.13], line: true },
  search: { body: <><circle cx="6.5" cy="6.5" r="4" /><path d="M9.5 9.5l3 3" /></>, c: [7.5, 7.5], line: true },
  clear: { body: <path d="M0 0l5 5M5 0l-5 5" />, c: [2.5, 2.5], line: true },
  // Close a panel or a mode (was a ✕ character).
  close: { body: <path d="M0 0l8 8M8 0l-8 8" />, c: [4, 4], line: true },
  // Like on a comment (was the 👍 emoji, which draws in color and its own font).
  thumb: { body: <path d="M1.5 6.5h3v7h-3zM4.5 7l2.75-5.25c.95 0 1.6.8 1.4 1.7L8.25 6h4.1c.8 0 1.4.75 1.2 1.55l-1.25 5c-.15.55-.65.95-1.2.95H4.5" />, c: [7.6, 7.6], line: true },
  bars: { body: <path d="M0 2h2v4H0zM3 0h2v8H3zM6 1h2v6H6z" />, c: [4, 4] },
  // Pop-up menu arrows (macOS pop-up button).
  updown: { body: <path d="M0 3l2.5-2.5L5 3M0 7l2.5 2.5L5 7" />, c: [2.5, 5], line: true },
  // Down; rotate the Icon for right.
  chevron: { body: <path d="M0 0l3 3 3-3" />, c: [3, 1.5], line: true },
  // The current choice in a menu.
  check: { body: <path d="M0 3.25l2.5 2.5L7.5 0.75" />, c: [3.75, 3.25], line: true },
  // Plug-in chain
  dots: { body: <><circle cx="2" cy="2" r="1.5" /><circle cx="7" cy="2" r="1.5" /><circle cx="12" cy="2" r="1.5" /></>, c: [7, 2] },
  arrow: { body: <path d="M1 6h11M8 2l4 4-4 4" />, c: [6.5, 6], line: true },
  power: { body: <path d="M5 1v4M2.6 2.8a3.4 3.4 0 1 0 4.8 0" />, c: [5, 4.8], line: true },
  info: { body: <><circle cx="6" cy="6" r="5" /><path d="M6 3.5v3M6 8.5v0.2" /></>, c: [6, 6], line: true },
  // Protect Track's padlock.
  lock: { body: <><rect x="0.5" y="5" width="9" height="6.5" rx="1" /><path d="M2.5 5V3.5a2.5 2.5 0 0 1 5 0V5" /></>, c: [5, 6], line: true },
  // Save a preset: into the tray (Live's Save Preset)
  save: { body: <path d="M7 1v7.5M4 5.5l3 3 3-3M1.5 9v3.5h11V9" />, c: [7, 6.75], line: true },
  // Live's hot-swap arrows: swap a plug-in for another
  swap: { body: <path d="M10.5 5A4.6 4.6 0 0 0 2.3 3.6M1.5 7a4.6 4.6 0 0 0 8.2 1.4M2.3 1v2.6h2.6M9.7 11V8.4H7.1" />, c: [6, 6], line: true },
  // Info bar: Send Feedback and Keyboard Shortcuts (Leo 2026-10-28: icons, no text).
  bug: { body: <><rect x="5" y="5" width="6" height="9" rx="3" /><path d="M6 5a2 2 0 0 1 4 0M8 8v6M5 8.5H2.5M11 8.5h2.5M5 11.5L3 13M11 11.5l2 1.5M5.5 6.5l-2-1.5M10.5 6.5l2-1.5" /></>, c: [8, 8.5], line: true },
  keyboard: { body: <><rect x="1.5" y="4" width="13" height="8" rx="1.5" /><path d="M4 6.75h1M7.5 6.75h1M11 6.75h1M4.5 9.5h7" /></>, c: [8, 8], line: true },
  plus: { body: <path d="M8 2v12M2 8h12" />, c: [8, 8], line: true },
  // MIDI Map Mode in the info bar: a 5-pin DIN socket.
  midi: { body: <><circle cx="8" cy="8" r="6" /><circle cx="4.75" cy="8.5" r="0.5" /><circle cx="11.25" cy="8.5" r="0.5" /><circle cx="5.6" cy="5.6" r="0.5" /><circle cx="10.4" cy="5.6" r="0.5" /><circle cx="8" cy="4.6" r="0.5" /><path d="M7 11.75h2" /></>, c: [8, 8], line: true },
  // Info bar: the view you are in, Arrangement (tracks across) or Session (columns).
  viewArrange: { body: <path d="M2 4h12M2 8h12M2 12h12" />, c: [8, 8], line: true },
  viewSession: { body: <path d="M4 2v12M8 2v12M12 2v12" />, c: [8, 8], line: true },
  // A section's flag (the Sections list in the browser panel).
  section: { body: <path d="M3 14V2.5h9.5l-2.25 3 2.25 3H3" />, c: [8, 8], line: true },
  // Toolbar: Comments, History, Share, Export and Import.
  comment: { body: <path d="M2.5 2.75h11c.4 0 .75.35.75.75v7c0 .4-.35.75-.75.75H7.5l-3 2.5v-2.5h-2c-.4 0-.75-.35-.75-.75v-7c0-.4.35-.75.75-.75z" />, c: [8, 8.13], line: true },
  history: { body: <><path d="M2.5 8a5.5 5.5 0 1 0 1.6-3.9M2.4 2.3v2.4h2.4" /><path d="M8 5v3.25l2.25 1.5" /></>, c: [8, 8], line: true },
  share: { body: <><circle cx="6" cy="5.5" r="2.5" /><path d="M1.5 14c.4-2.4 2.25-3.9 4.5-3.9s4.1 1.5 4.5 3.9M12.75 4.5v5M10.25 7h5" /></>, c: [8.38, 8.25], line: true },
  // The same page with an arrow pointing out of it (Export) or back into it (Import), so the two read as a pair (Leo 2026-10-28).
  export: { body: <path d="M3 2h5.5L11 4.5V7M11 12v2H3V2M7 9.5h8M13 7.5l2 2-2 2" />, c: [9, 8], line: true },
  import: { body: <path d="M3 2h5.5L11 4.5V7M11 12v2H3V2M8 9.5h7M10 7.5l-2 2 2 2" />, c: [9, 8], line: true },
} satisfies Record<string, Glyph>;

export type IconName = keyof typeof GLYPHS;

export function Icon({ name, size = 16, className, style }: { name: IconName; size?: 16 | 20; className?: string; style?: CSSProperties }) {
  const g: Glyph = GLYPHS[name];
  const [nx, ny] = g.nudge ?? [0, 0];
  const x = size / 2 - g.c[0] + nx, y = size / 2 - g.c[1] + ny;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true" data-icon={name} data-nudge={g.nudge ? `${nx} ${ny}` : undefined}
      className={cx("icon flex-none block", g.line && "stroke", className)} style={style}>
      <g transform={`translate(${x} ${y})`}>{g.body}</g>
    </svg>
  );
}
