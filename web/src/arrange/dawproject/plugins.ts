// Plug-in settings from a DAWproject file, turned into what Togeda Bridge loads
// (bridge/src/core/Vst3Host.cpp, bridge/src/mac/AuHost.mm):
//   VST3: a .vstpreset file. Its "Comp" and "Cont" chunks become the bridge's
//         "DBV3" blob (u32 size + component state, u32 size + controller state).
//   AU:   an .aupreset (the unit's ClassInfo property list). The bridge hands
//         the plist to AUAudioUnit.fullState as is, XML or binary.
//   CLAP: the plug-in's own state stream (clap_plugin_state), as is.
// Plug-in ids follow the bridge: "VST3:<32 hex digits>",
// "AU:<type>:<subtype>:<manufacturer>" and "CLAP:<plug-in id>".
// ./write.ts turns them back into these files for export.

import { kid, kids, parseXml, xsBool, type El } from "./xml";

export function toBase64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

/** A VST3 class id as the bridge writes it: 32 upper-case hex digits. */
export function vst3Uid(s: string): string | null {
  const hex = s.replace(/[{}\-\s]/g, "").toUpperCase();
  return /^[0-9A-F]{32}$/.test(hex) ? hex : null;
}

/** Reads a .vstpreset: its class id and the bridge's DBV3 blob, or null. */
export function vstPreset(b: Uint8Array): { uid: string | null; blob: Uint8Array } | null {
  if (b.length < 48 || String.fromCharCode(...b.subarray(0, 4)) !== "VST3") return null;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const uid = vst3Uid(String.fromCharCode(...b.subarray(8, 40)));
  const list = Number(v.getBigInt64(40, true));
  if (list < 48 || list + 8 > b.length || String.fromCharCode(...b.subarray(list, list + 4)) !== "List") return null;
  const count = v.getInt32(list + 4, true);
  const chunks: Record<string, Uint8Array> = {};
  for (let k = 0, at = list + 8; k < count && at + 20 <= b.length; k++, at += 20) {
    const id = String.fromCharCode(...b.subarray(at, at + 4));
    const off = Number(v.getBigInt64(at + 4, true)), size = Number(v.getBigInt64(at + 12, true));
    if (off >= 0 && size >= 0 && off + size <= b.length) chunks[id] = b.subarray(off, off + size);
  }
  const comp = chunks.Comp;
  if (!comp) return null;
  const ctrl = chunks.Cont ?? new Uint8Array(0);
  const out = new Uint8Array(12 + comp.length + ctrl.length);
  const ov = new DataView(out.buffer);
  out.set([0x44, 0x42, 0x56, 0x33]); // "DBV3"
  ov.setUint32(4, comp.length, true);
  out.set(comp, 8);
  ov.setUint32(8 + comp.length, ctrl.length, true);
  out.set(ctrl, 12 + comp.length);
  return { uid, blob: out };
}

const fourcc = (n: number) => String.fromCharCode((n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255);
const isCode = (s: string) => /^[\x20-\x7e]{4}$/.test(s);

/** An AU id from three four-character codes or their numbers, as some hosts write them. */
export function auIdFrom(text: string): string | null {
  const parts = text.split(/[:,;\s]+/).filter(Boolean);
  if (parts.length !== 3) return null;
  const codes = parts.map((p) => (/^\d+$/.test(p) ? fourcc(Number(p)) : p));
  return codes.every(isCode) ? `AU:${codes.join(":")}` : null;
}

/** The AU id inside an XML .aupreset (keys type, subtype, manufacturer). */
export function auPresetId(b: Uint8Array): string | null {
  const text = new TextDecoder().decode(b);
  if (!text.trimStart().startsWith("<")) return null; // binary plist: id from deviceID instead
  let dict: El | undefined;
  try {
    dict = kid(parseXml(text), "dict");
  } catch {
    return null;
  }
  if (!dict) return null;
  const vals: Record<string, string> = {};
  const items = dict.children;
  for (let i = 0; i + 1 < items.length; i++) {
    if (items[i].name === "key" && items[i + 1].name === "integer") vals[items[i].text.trim()] = items[i + 1].text.trim();
  }
  const keys = ["type", "subtype", "manufacturer"];
  if (!keys.every((k) => /^-?\d+$/.test(vals[k] ?? ""))) return null;
  const codes = keys.map((k) => fourcc(Number(vals[k]) >>> 0));
  return codes.every(isCode) ? `AU:${codes.join(":")}` : null;
}

/** The device elements DAWproject defines, by kind. */
export const PLUGIN_TAGS = ["Vst3Plugin", "AuPlugin", "ClapPlugin", "Vst2Plugin"] as const;
export const BUILTIN_TAGS = ["Equalizer", "Compressor", "NoiseGate", "Limiter", "BuiltinDevice", "Device"] as const;

/** Every device element of a channel, in chain order. */
export function devices(channel: El): El[] {
  const d = kid(channel, "Devices");
  return d ? d.children.filter((c) => (PLUGIN_TAGS as readonly string[]).includes(c.name) || (BUILTIN_TAGS as readonly string[]).includes(c.name)) : [];
}

/** True when the device's On/Off parameter is off. */
export function deviceOff(dev: El): boolean {
  return kids(dev, "Enabled").some((e) => xsBool(e.attrs.value) === false);
}
