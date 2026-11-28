// Recording (Record, Record Enable, R/F9, a track's Input): hidden from
// 2026-10-27, back on 2026-11-10 (Leo, "add it back", for outboard gear);
// ?record=0 hides it again.
export const RECORDING = new URLSearchParams(location.search).get("record") !== "0";

// Long files play from disk (./streamer.ts) instead of being held in memory;
// ?stream=0 holds them all in memory as before.
export const STREAMING = new URLSearchParams(location.search).get("stream") !== "0";

