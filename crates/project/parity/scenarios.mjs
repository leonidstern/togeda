// The scripts edit-merge.mjs runs and golden.mjs freezes: two concurrent edits, a collaborator's change, Undo, the
// 200-step cap. Each is built from what the start file holds (its track, clip and section ids); `d0` is a dump of it.

/** Merge: A and B edit the same snapshot concurrently (same tracks, clips, sections, tempo). */
export function mergeScripts(d0) {
  const t0 = d0.tracks[0].id, t1 = d0.tracks[1].id, c0 = d0.clips[0], c1 = d0.clips[1], m0 = d0.markers[0]?.id;
  const A = [
    { op: "tx", name: "A: Rename", ops: [{ op: "setTrack", id: t0, name: "A name", volumeDb: -3 }] },
    { op: "placeClips", moves: [{ id: c0.id, span: { ...c0.span, s: c0.span.s + 1920 } }] },
    { op: "split", ids: [c1.id], tick: c1.span.s + 7680 },
    { op: "addTrack", name: "A track", as: "x" },
    { op: "addClip", track: "$x", tick: 0, blob: "b".repeat(64), frames: 48000 * 6, name: "A clip" },
    { op: "addMarker", tick: 3840 * 3 + 5, name: "A mark" },
    { op: "setTempo", bpm: 101, at: 0 },
    { op: "editSigs", put: [{ bar: 9, n: 3, d: 4 }] },
    { op: "addComment", anchor: { k: "song" }, body: "A says hi", mentions: [] },
    ...(m0 ? [{ op: "setMarker", id: m0, name: "A renamed" }] : []),
    { op: "setTrack", id: t1, volumeDb: -9 },
  ];
  const B = [
    { op: "tx", name: "B: Rename", ops: [{ op: "setTrack", id: t0, name: "B name", pan: -0.5 }] },
    { op: "placeClips", moves: [{ id: c0.id, span: { ...c0.span, s: c0.span.s + 960 } }] },
    { op: "duplicate", ids: [c1.id] },
    { op: "addTrack", name: "B track", as: "y" },
    { op: "addClip", track: "$y", tick: 960, blob: "c".repeat(64), frames: 48000 * 3, name: "B clip" },
    { op: "addMarker", tick: 3840 * 5 + 9, name: "B mark" },
    { op: "editTempo", put: [{ tick: 3840 * 2, bpm: 133 }] },
    { op: "editSigs", put: [{ bar: 9, n: 5, d: 4 }] },
    { op: "addComment", anchor: { k: "song" }, body: "B says hi", mentions: [] },
    ...(m0 ? [{ op: "setMarker", id: m0, tick: 3840 * 7 }] : []),
    { op: "deleteTrack", id: t1 },
  ];
  return { A, B };
}

/** Undo: Y is a collaborator who changes the same keys from the same snapshot. */
export function collaboratorScript(d0) {
  const t0 = d0.tracks[0].id, c0 = d0.clips[0];
  return [
    { op: "setTrack", id: t0, name: "Y name" },
    { op: "placeClips", moves: [{ id: c0.id, span: { ...c0.span, s: c0.span.s + 7680 } }] },
  ];
}

/** Undo: X's steps, with Y's file (`y`) coming in half way. */
export function undoScript(d0, y) {
  const t0 = d0.tracks[0].id, c0 = d0.clips[0];
  return [
    { op: "tx", name: "Rename Track", ops: [{ op: "setTrack", id: t0, name: "X name" }] },
    { op: "tx", name: "Move Clip", ops: [{ op: "placeClips", moves: [{ id: c0.id, span: { ...c0.span, s: c0.span.s + 3840 } }] }] },
    { op: "tx", name: "Add Marker", ops: [{ op: "addMarker", tick: 3840 * 11, name: "X mark" }] },
    { op: "next", as: "n1" },
    { op: "steps", as: "st1" },
    { op: "import", file: y },
    { op: "undo", as: "u1" },   // the marker: nobody else touched it
    { op: "undo", as: "u2" },   // the move: Y moved the clip since
    { op: "undo", as: "u3" },   // the rename: Y renamed since
    { op: "next", as: "n2" },
    { op: "steps", as: "st2" },
    { op: "redo", as: "r1" },
    { op: "next", redo: true, as: "n3" },
  ];
}

/** 230 steps: Undo keeps 200. */
export function manyScript(d0) {
  const t0 = d0.tracks[0].id;
  const many = Array.from({ length: 230 }, (_, i) => ({ op: "tx", name: `Step ${i}`, ops: [{ op: "setTrack", id: t0, volumeDb: -(i % 40) }] }));
  many.push({ op: "steps", as: "n" });
  return many;
}
