// Esc cancels the drag in progress, wherever it runs (timeline, track
// headers, Clip View), and leaves things as they were before it (F3). A drag
// registers how to undo itself when it starts and clears that when it ends;
// while one runs, Esc does nothing else (it would deselect).

let cancel: (() => void) | null = null;

export function dragStarted(undo: () => void) { cancel = undo; }
export function dragEnded() { cancel = null; }
/** A drag is running: edit keys wait for it to end (N4). */
export const dragging = () => cancel !== null;

/** The Project Audio file being dragged, for the drop ghost (C3): drag events
 * don't tell the timeline what they carry until the drop. */
export const fileDrag = { blob: null as string | null };
/** The Session clip or scene being dragged from the clip launcher, for the timeline's drop ghosts. */
export const sessionDrag = { clip: null as string | null, scene: null as string | null };

addEventListener("keydown", (ev) => {
  if (ev.key !== "Escape" || !cancel) return;
  ev.preventDefault();
  ev.stopImmediatePropagation();
  const c = cancel;
  cancel = null;
  c();
}, { capture: true });
