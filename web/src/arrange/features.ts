// Recording (Record, Record Enable, R/F9, a track's Input): hidden from
// 2026-10-27, back on 2026-11-10 (Leo, "add it back", for outboard gear);
// ?record=0 hides it again.
export const RECORDING = new URLSearchParams(location.search).get("record") !== "0";

// Long files play from disk (./streamer.ts) instead of being held in memory;
// ?stream=0 holds them all in memory as before.
export const STREAMING = new URLSearchParams(location.search).get("stream") !== "0";

// The drum step sequencer (StepSeq, Clip View of a drum track): hidden for now (Leo 2026-11-28, "remove drum midi
// for now"); drum clips open in the piano roll. ?steps=1 shows it and its Steps / Piano Roll switch again.
export const DRUM_STEPS = new URLSearchParams(location.search).get("steps") === "1";
