// A plug-in's saved settings by the preset they name (no other imports: the headless CLI uses it too).

/**
 * The preset or patch a plug-in's saved settings name, when they say (Leo 2026-11-28, "i made different presets
 * from omni, its not count as changes?"): Omnisphere's PatchName, and the usual preset-name keys of other
 * plug-ins' settings (XML attributes or elements, plain text). Null when the settings don't name one.
 */
export function presetName(b64: string | null | undefined): string | null {
  if (!b64) return null;
  let text: string;
  try {
    const raw = atob(b64.length > 4_000_000 ? b64.slice(0, 4_000_000) : b64);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
    text = new TextDecoder("utf-8").decode(bytes);
  } catch { return null; }
  // The first one that names something (Omnisphere has an empty PatchName per unused part).
  const re = /(?:OrigPatchName|PatchName|patchName|PresetName|presetName|ProgramName|programName|preset_name)\s*=\s*"([^"]{0,120})"|<(?:PatchName|PresetName|ProgramName)>([^<]{0,120})</g;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    const name = (m[1] ?? m[2] ?? "").trim();
    if (name && /[\p{L}\p{N}]/u.test(name)) return name.replace(/&amp;/g, "&").replace(/&quot;/g, '"').replace(/&apos;/g, "'");
  }
  return null;
}
