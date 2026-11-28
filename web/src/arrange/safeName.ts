// A file name from free text (stems, exports, Project Conventions' patterns): no characters Mac or Windows refuse, at most 60.
export function safeName(s: string, fallback = "Track"): string {
  const out = s.replace(/[\\/:*?"<>|\u0000-\u001f\u007f]/g, "_").replace(/\s+/g, " ").trim()
    .replace(/[. ]+$/, "").slice(0, 60).trim();
  return out || fallback;
}
