// XML property lists, read and written (Apple's plist 1.0: dict, array, string, integer, real, true, false, data,
// date). Plug-in states that are property lists (an AU's ClassInfo) are built and changed here, in the page and in
// `togeda`, with no Mac tools: AUSampler drum kits (sampler.ts). Binary plists aren't read here (the app reads
// both; `togeda` turns binary into XML with plutil first).

export type PlistValue = string | number | boolean | Uint8Array | Date | PlistValue[] | PlistDict | { real: number };
export type PlistDict = { [key: string]: PlistValue };

const unescape = (s: string) => s.replace(/&(lt|gt|amp|quot|apos|#\d+|#x[0-9a-f]+);/gi, (_, e: string) => {
  const l = e.toLowerCase();
  return l === "lt" ? "<" : l === "gt" ? ">" : l === "amp" ? "&" : l === "quot" ? '"' : l === "apos" ? "'" : String.fromCodePoint(l[1] === "x" ? parseInt(l.slice(2), 16) : parseInt(l.slice(1), 10));
});
const escape = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function b64decode(s: string): Uint8Array {
  const bin = atob(s.replace(/\s+/g, ""));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
function b64encode(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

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

/** Writes a value as an XML plist. Whole numbers are integers unless given as { real }. */
export function plistXml(v: PlistValue): string {
  const out: string[] = ['<?xml version="1.0" encoding="UTF-8"?>', '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">', '<plist version="1.0">'];
  const put = (x: PlistValue, pad: string) => {
    if (typeof x === "string") out.push(`${pad}<string>${escape(x)}</string>`);
    else if (typeof x === "boolean") out.push(`${pad}<${x}/>`);
    else if (typeof x === "number") out.push(Number.isInteger(x) ? `${pad}<integer>${x}</integer>` : `${pad}<real>${x}</real>`);
    else if (x instanceof Uint8Array) out.push(`${pad}<data>${b64encode(x)}</data>`);
    else if (x instanceof Date) out.push(`${pad}<date>${x.toISOString().replace(/\.\d+Z$/, "Z")}</date>`);
    else if (Array.isArray(x)) {
      if (!x.length) { out.push(`${pad}<array/>`); return; }
      out.push(`${pad}<array>`); for (const y of x) put(y, pad + "\t"); out.push(`${pad}</array>`);
    } else if ("real" in x && typeof (x as { real: unknown }).real === "number" && Object.keys(x).length === 1) out.push(`${pad}<real>${(x as { real: number }).real}</real>`);
    else {
      const keys = Object.keys(x);
      if (!keys.length) { out.push(`${pad}<dict/>`); return; }
      out.push(`${pad}<dict>`);
      for (const k of keys) { out.push(`${pad}\t<key>${escape(k)}</key>`); put((x as PlistDict)[k], pad + "\t"); }
      out.push(`${pad}</dict>`);
    }
  };
  put(v, "");
  out.push("</plist>", "");
  return out.join("\n");
}

/** UTF-8 text to base64 and back (plug-in states travel as base64). */
export function textToB64(s: string): string { return b64encode(new TextEncoder().encode(s)); }
export function b64ToText(s: string): string { return new TextDecoder().decode(b64decode(s)); }
/** Whether a base64 state is an XML plist (a binary one starts "bplist"). */
export function isXmlPlist(b64: string): boolean { return /^\s*<\?xml|^\s*<plist/.test(b64ToText(b64.slice(0, 64)).replace(/^﻿/, "")); }
