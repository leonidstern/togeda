// Recording is hidden for now (Leo 2026-10-27): no Record or Arm buttons, no
// R/F9, no Audio From. The code stays; ?record=1 turns it back on, and the
// end-to-end tests use that.
export const RECORDING = new URLSearchParams(location.search).get("record") === "1";

// Long files play from disk (./streamer.ts) instead of being held in memory;
// ?stream=0 holds them all in memory as before.
export const STREAMING = new URLSearchParams(location.search).get("stream") !== "0";
