// Recording is hidden for now (Leo 2026-10-27): no Record or Arm buttons, no
// R/F9, no Audio From. The code stays; ?record=1 turns it back on, and the
// end-to-end tests use that.
export const RECORDING = new URLSearchParams(location.search).get("record") === "1";
