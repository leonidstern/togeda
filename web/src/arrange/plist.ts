// XML property lists, read and written (Apple's plist 1.0: dict, array, string, integer, real, true, false, data,
// date). Plug-in states that are property lists (an AU's ClassInfo) are built and changed here, in the page and in
// `togeda`, with no Mac tools: AUSampler drum kits (sampler.ts). Binary plists aren't read here (the app reads
// both; `togeda` turns binary into XML with plutil first).

import { fromBase64 } from "../bytes";

export type PlistValue = string | number | boolean | Uint8Array | Date | PlistValue[] | PlistDict | { real: number };
export type PlistDict = { [key: string]: PlistValue };

const unescape = (s: string) => s.replace(/&(lt|gt|amp|quot|apos|#\d+|#x[0-9a-f]+);/gi, (_, e: string) => {
  const l = e.toLowerCase();
  return l === "lt" ? "<" : l === "gt" ? ">" : l === "amp" ? "&" : l === "quot" ? '"' : l === "apos" ? "'" : String.fromCodePoint(l[1] === "x" ? parseInt(l.slice(2), 16) : parseInt(l.slice(1), 10));
});

const b64decode = (s: string) => fromBase64(s.replace(/\s+/g, ""));

/** Reads an XML plist's top value. Throws on anything else. */
export function parsePlist(xml: string): PlistValue {
  // Tags only: comments, the header and doctype dropped; text between tags kept with the tag before it.
  const src = xml.replace(/<!--[\s\S]*?-->/g, "").replace(/<\?[\s\S]*?\?>/g, "").replace(/<!DOCTYPE[\s\S]*?>/i, "");
  const re = /<(\/?)([a-zA-Z]+)\s*(\/?)>([^<]*)/g;
  const toks: { close: boolean; name: string; empty: boolean; text: string }[] = [];
  for (let m: RegExpExecArray | null; (m = re.exec(src)); ) toks.push({ close: m[1] === "/", name: m[2], empty: m[3] === "/", text: m[4] });
  let i = 0;
  const text = (name: string): string => {
    const open = toks[i++];
    if (open.empty) return "";
    const t = open.text, close = toks[i++];
    if (!close?.close || close.name !== name) throw new Error(`plist: <${name}> not closed`);
    return unescape(t);
  };
  const value = (): PlistValue => {
    const t = toks[i];
    if (!t || t.close) throw new Error("plist: a value was expected");
    switch (t.name) {
      case "plist": { i++; if (t.empty) return {}; const v = value(); if (!toks[i]?.close) throw new Error("plist: one value only"); i++; return v; }
      case "dict": {
        i++;
        const d: PlistDict = {};
        if (t.empty) return d;
        while (!(toks[i]?.close && toks[i].name === "dict")) {
          if (toks[i]?.name !== "key") throw new Error("plist: a dict holds key, value pairs");
          const k = text("key");
          d[k] = value();
        }
        i++;
        return d;
      }
      case "array": {
        i++;
        const a: PlistValue[] = [];
        if (t.empty) return a;
        while (!(toks[i]?.close && toks[i].name === "array")) a.push(value());
        i++;
        return a;
      }
      case "string": return text("string");
      case "integer": return parseInt(text("integer").trim(), 10);
      case "real": return { real: parseFloat(text("real").trim()) };
      case "true": i++; return true;
      case "false": i++; return false;
      case "data": return b64decode(text("data"));
      case "date": return new Date(text("date").trim());
      default: throw new Error(`plist: <${t.name}> isn't a plist value`);
    }
  };
  const v = value();
  return v;
}

/** Base64 to UTF-8 text (plug-in states travel as base64). */
export function b64ToText(s: string): string { return new TextDecoder().decode(b64decode(s)); }
