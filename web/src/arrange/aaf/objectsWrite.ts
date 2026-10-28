// Writes AAF objects into a compound file the way the AAF SDK lays them
// out (as Premiere Pro, Media Composer and Pro Tools write them): one
// storage per object holding a "properties" stream, strong references as
// child storages, sets and vectors with an index stream, weak references
// through the "referenced properties" table, and a MetaDictionary with the
// classes and types the file uses. Objects are given by class and property
// name; the object model (./metamodel.ts) says how each is stored.

import { writeCfb, type WEntry } from "./cfbWrite";
import { CLASSES, TYPES, type ClassDef, type PropDef, type TypeDef } from "./metamodel";

/** An object to write: its class name and its properties by name. */
export type WObj = { cls: string; props: Record<string, unknown> };
export const obj = (cls: string, props: Record<string, unknown>): WObj => ({ cls, props });
/** An indirect value (a parameter's value): its type's AUID and the bytes. */
export type Indirect = { type: string; bytes: Uint8Array };
/** Raw bytes for a property, as they're stored. */
export type Raw = { raw: Uint8Array };

const ROOT: ClassDef = ["b3b398a5-1c90-11d4-8053-080036210804", null, true, [
  ["MetaDictionary", "0d010301-0101-0100-060e-2b3401010102", 0x0001, "05022700-0000-0000-060e-2b3401040101", false, false],
  ["Header", "0d010301-0102-0100-060e-2b3401010102", 0x0002, "05022800-0000-0000-060e-2b3401040101", false, false],
]];
const SF_DATA = 0x82, SF_STREAM = 0x42, SF_STRONG = 0x22, SF_VECTOR = 0x32, SF_SET = 0x3a, SF_WEAK = 0x02, SF_WEAK_VECTOR = 0x12, SF_WEAK_SET = 0x1a;

// ---------- Bytes ----------

/** An AUID's 16 bytes from its string (Windows GUID layout, as AAF stores it). */
export function auidBytes(s: string): Uint8Array {
  const h = s.replace(/-/g, "");
  if (!/^[0-9a-fA-F]{32}$/.test(h)) throw new Error(`not an AUID: ${s}`);
  const b = Uint8Array.from(h.match(/../g)!, (x) => parseInt(x, 16));
  return Uint8Array.from([b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], ...b.subarray(8)]);
}
export function utf16z(s: string): Uint8Array {
  const b = new Uint8Array(s.length * 2 + 2);
  for (let i = 0; i < s.length; i++) { const c = s.charCodeAt(i); b[i * 2] = c & 255; b[i * 2 + 1] = c >> 8; }
  return b;
}
export function concat(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) { out.set(p, o); o += p.length; }
  return out;
}
const le = (n: number | bigint, size: number, signed = false): Uint8Array => {
  const b = new Uint8Array(size), v = new DataView(b.buffer);
  if (size === 1) signed ? v.setInt8(0, Number(n)) : v.setUint8(0, Number(n));
  else if (size === 2) signed ? v.setInt16(0, Number(n), true) : v.setUint16(0, Number(n), true);
  else if (size === 4) signed ? v.setInt32(0, Number(n), true) : v.setUint32(0, Number(n), true);
  else signed ? v.setBigInt64(0, BigInt(n), true) : v.setBigUint64(0, BigInt(n), true);
  return b;
};

// ---------- The object model ----------

const byAuid = new Map<string, string>();
for (const [name, c] of Object.entries(CLASSES)) byAuid.set(c[0], name);
// Properties without a fixed pid (later additions to the model) get one from the top down, as the SDK does.
let dynamic = 0xffff;
for (const c of Object.values(CLASSES)) for (const p of c[3]) if (p[2] === null) p[2] = dynamic--;
const propPid = new Map<string, number>();
for (const c of [...Object.values(CLASSES), ROOT]) for (const p of c[3]) propPid.set(p[1], p[2]!);
const classOf = (name: string): ClassDef => (name === "Root" ? ROOT : CLASSES[name] ?? (() => { throw new Error(`unknown AAF class ${name}`); })());
/** A class and its ancestors, the class first. */
function lineage(name: string): string[] {
  const out = [name];
  for (let c = classOf(name); c[1] && c[1] !== c[0]; c = classOf(byAuid.get(c[1])!)) out.push(byAuid.get(c[1])!);
  return out;
}
function allProps(name: string): Map<string, PropDef> {
  const m = new Map<string, PropDef>();
  for (const n of lineage(name)) for (const p of classOf(n)[3]) if (!m.has(p[0])) m.set(p[0], p);
  return m;
}
const typeOf = (auid: string): TypeDef => TYPES[auid] ?? (() => { throw new Error(`unknown AAF type ${auid}`); })();
/** The property a class's objects are keyed by in a set. */
function uniqueProp(cls: string): PropDef {
  for (const p of allProps(cls).values()) if (p[5]) return p;
  throw new Error(`${cls} has no unique key`);
}
/** Storage names as the SDK mangles them: a long property name keeps its first 8 and last 7 letters. */
const storageName = (name: string, pid: number) => `${name.length > 15 ? `${name.slice(0, 8)}-${name.slice(-7)}` : name}-${pid.toString(16)}`;

// ---------- Writing ----------

export class AafWriter {
  /** "referenced properties": pid paths from the root, by first use. */
  private paths: string[] = [];
  private used = new Set<string>();

  /** The whole file: `header` under the root, with its MetaDictionary. */
  file(header: WObj): Blob {
    const head = this.storage(header, "Header-2");
    const meta = this.storage(this.metaDictionary(), "MetaDictionary-1");
    const root = this.storage(obj("Root", {}), "Root Entry", [[1, meta, "MetaDictionary-1"], [2, head, "Header-2"]]);
    const refs = concat([Uint8Array.of(0x4c), le(this.paths.length, 2), le(this.paths.reduce((n, p) => n + p.split("/").length + 1, 0), 4),
      ...this.paths.flatMap((p) => [...p.split("/").map((x) => le(parseInt(x, 16), 2)), le(0, 2)])]);
    root.children!.push({ name: "referenced properties", type: 2, data: refs });
    return writeCfb(root);
  }

  private pathIndex(target: string[]): number {
    const key = target.map((a) => { const pid = propPid.get(a); if (pid === undefined) throw new Error(`unknown property ${a}`); return pid.toString(16); }).join("/");
    let i = this.paths.indexOf(key);
    if (i < 0) { i = this.paths.length; this.paths.push(key); }
    return i;
  }
  /** A weak reference to the object keyed `key` in its set: [index, key pid, key size, key]. */
  private weak(t: Extract<TypeDef, { k: "weak" }>, key: unknown): { head: Uint8Array; key: Uint8Array } {
    const cls = byAuid.get(t.cls)!, up = uniqueProp(cls);
    const k = this.data(typeOf(up[3]), key);
    return { head: concat([le(this.pathIndex(t.target), 2), le(up[2]!, 2), le(k.length, 1)]), key: k };
  }

  /** `extra`: references the caller made itself (the root's). */
  private storage(o: WObj, name: string, extra: [number, WEntry, string][] = []): WEntry {
    const lin = lineage(o.cls);
    for (const n of lin) this.used.add(n);
    const props = allProps(o.cls), cls = classOf(o.cls);
    const entries: [number, number, Uint8Array][] = [];
    const children: WEntry[] = [];
    for (const [pid, child, cname] of extra) { entries.push([pid, SF_STRONG, utf16z(cname)]); children.push(child); }
    for (const [pname, value] of Object.entries(o.props)) {
      if (value === undefined || value === null) continue;
      const p = props.get(pname);
      if (!p) throw new Error(`${o.cls} has no property ${pname}`);
      const [, , pidOrNull, typeAuid] = p, pid = pidOrNull!, t = typeOf(typeAuid), sname = storageName(pname, pid);
      if (t.k === "strong") {
        entries.push([pid, SF_STRONG, utf16z(sname)]);
        children.push(this.storage(value as WObj, sname));
      } else if ((t.k === "varray" || t.k === "set") && typeOf(t.el).k === "strong") {
        const items = value as WObj[], set = t.k === "set";
        entries.push([pid, set ? SF_SET : SF_VECTOR, utf16z(sname)]);
        const head = [le(items.length, 4), le(items.length, 4), le(0xffffffff, 4)];
        let index: Uint8Array;
        if (set) {
          const up = uniqueProp(byAuid.get((typeOf(t.el) as Extract<TypeDef, { k: "strong" }>).cls)!);
          const keys = items.map((it) => this.data(typeOf(up[3]), it.props[up[0]]));
          index = concat([...head, le(up[2]!, 2), le(keys[0]?.length ?? 16, 1), ...items.flatMap((_, i) => [le(i, 4), le(1, 4), keys[i]])]);
        } else index = concat([...head, ...items.map((_, i) => le(i, 4))]);
        items.forEach((it, i) => children.push(this.storage(it, `${sname}{${i.toString(16)}}`)));
        children.push({ name: `${sname} index`, type: 2, data: index });
      } else if (t.k === "weak") {
        const w = this.weak(t, value);
        entries.push([pid, SF_WEAK, concat([w.head, w.key])]);
      } else if ((t.k === "varray" || t.k === "set") && typeOf(t.el).k === "weak") {
        const keys = value as unknown[], wt = typeOf(t.el) as Extract<TypeDef, { k: "weak" }>;
        const ws = keys.map((k) => this.weak(wt, k));
        entries.push([pid, t.k === "set" ? SF_WEAK_SET : SF_WEAK_VECTOR, utf16z(sname)]);
        const head = ws[0]?.head ?? concat([le(this.pathIndex(wt.target), 2), le(uniqueProp(byAuid.get(wt.cls)!)[2]!, 2), le(16, 1)]);
        children.push({ name: `${sname} index`, type: 2, data: concat([le(keys.length, 4), head, ...ws.map((w) => w.key)]) });
      } else if (t.k === "stream") {
        entries.push([pid, SF_STREAM, concat([Uint8Array.of(0x55), utf16z(sname)])]);
        children.push({ name: sname, type: 2, data: value as Blob | Uint8Array });
      } else {
        entries.push([pid, SF_DATA, this.data(t, value)]);
      }
    }
    const stream = concat([Uint8Array.of(0x4c, 0x20), le(entries.length, 2),
      ...entries.map(([pid, f, d]) => concat([le(pid, 2), le(f, 2), le(d.length, 2)])), ...entries.map(([, , d]) => d)]);
    if (stream.length > 0xffff * 4) throw new Error(`${o.cls}'s properties are too big`);
    return { name, type: 1, clsid: auidBytes(cls[0]), children: [{ name: "properties", type: 2, data: stream }, ...children] };
  }

  /** A data property's bytes. */
  private data(t: TypeDef, v: unknown): Uint8Array {
    if (v && typeof v === "object" && "raw" in v) return (v as Raw).raw;
    switch (t.k) {
      case "int": return le(v as number | bigint, t.size, t.signed);
      case "enum": return this.data(typeOf(t.base), typeof v === "boolean" ? (v ? 1 : 0) : typeof v === "string" ? t.els.find((e) => e[0] === v)![1] : v);
      case "extenum": return auidBytes(v as string);
      case "rename": return this.data(typeOf(t.base), v);
      case "string": return Array.isArray(v) ? concat(v.map(utf16z)) : utf16z(v as string); // names: one string of null-terminated names
      case "fixed": return v as Uint8Array;
      case "indirect": case "opaque": { const x = v as Indirect; return concat([Uint8Array.of(0x4c), auidBytes(x.type), x.bytes]); }
      case "varray": {
        const el = typeOf(t.el);
        if (v instanceof Uint8Array) return v; // bytes (aafDataValue)
        if (el.k === "char") return concat((v as string[]).map(utf16z)); // a string array
        return concat((v as unknown[]).map((x) => this.data(el, x)));
      }
      case "set": return concat((v as unknown[]).map((x) => this.data(typeOf(t.el), x)));
      case "record": {
        if (t.name === "AUID") return auidBytes(v as string);
        if (t.name === "MobIDType") { if (!(v instanceof Uint8Array) || v.length !== 32) throw new Error("a MobID is 32 bytes"); return v; }
        if (Array.isArray(v)) return concat(t.members.map(([, mt], i) => this.data(typeOf(mt), v[i])));
        const r = v as Record<string, unknown>;
        return concat(t.members.map(([mn, mt]) => this.data(typeOf(mt), r[mn])));
      }
      default: throw new Error(`can't write a ${t.k} (${t.name}) as data`);
    }
  }

  // ---------- The MetaDictionary ----------

  /** The classes this file uses (with their ancestors) and the types their properties need, the classes those name included. */
  private metaDictionary(): WObj {
    const meta = ["ClassDefinition", "PropertyDefinition", "MetaDictionary"];
    const classes = new Set<string>(), types = new Set<string>();
    const addClass = (n: string) => { for (const x of lineage(n)) if (!classes.has(x)) { classes.add(x); for (const p of classOf(x)[3]) addType(p[3]); } };
    const kindClass: Record<TypeDef["k"], string> = {
      int: "TypeDefinitionInteger", enum: "TypeDefinitionEnumeration", record: "TypeDefinitionRecord", fixed: "TypeDefinitionFixedArray",
      varray: "TypeDefinitionVariableArray", string: "TypeDefinitionString", set: "TypeDefinitionSet", rename: "TypeDefinitionRename",
      stream: "TypeDefinitionStream", opaque: "TypeDefinitionOpaque", char: "TypeDefinitionCharacter", indirect: "TypeDefinitionIndirect",
      extenum: "TypeDefinitionExtendibleEnumeration", strong: "TypeDefinitionStrongObjectReference", weak: "TypeDefinitionWeakObjectReference",
    };
    const addType = (a: string) => {
      if (types.has(a)) return;
      types.add(a);
      const t = typeOf(a);
      addClass(kindClass[t.k]);
      if ("el" in t) addType(t.el);
      if ("base" in t) addType(t.base);
      if (t.k === "record") for (const [, m] of t.members) addType(m);
      if (t.k === "strong" || t.k === "weak") addClass(byAuid.get(t.cls)!);
    };
    for (const n of [...this.used].filter((n) => n !== "Root")) addClass(n);
    for (const n of meta) addClass(n);

    const prop = (p: PropDef) => obj("PropertyDefinition", {
      Identification: p[1], Name: p[0], Type: p[3], IsOptional: p[4], LocalIdentification: p[2], IsUniqueIdentifier: p[5] || undefined,
    });
    const classDefs = [...classes].map((n) => {
      const c = classOf(n);
      return obj("ClassDefinition", { Identification: c[0], Name: n, ParentClass: c[1] ?? c[0], Properties: c[3].length ? c[3].map(prop) : undefined, IsConcrete: c[2] });
    });
    const typeDefs = [...types].map((a) => {
      const t = typeOf(a), base = { Identification: a, Name: t.name };
      switch (t.k) {
        case "int": return obj("TypeDefinitionInteger", { ...base, Size: t.size, IsSigned: t.signed });
        case "enum": return obj("TypeDefinitionEnumeration", { ...base, ElementType: t.base, ElementNames: t.els.map((e) => e[0]), ElementValues: t.els.map((e) => BigInt(e[1])) });
        case "extenum": return obj("TypeDefinitionExtendibleEnumeration", { ...base, ElementNames: t.els.map((e) => e[0]), ElementValues: t.els.map((e) => e[1]) });
        case "record": return obj("TypeDefinitionRecord", { ...base, MemberTypes: t.members.map((m) => m[1]), MemberNames: t.members.map((m) => m[0]) });
        case "fixed": return obj("TypeDefinitionFixedArray", { ...base, ElementType: t.el, ElementCount: t.count });
        case "varray": return obj("TypeDefinitionVariableArray", { ...base, ElementType: t.el });
        case "set": return obj("TypeDefinitionSet", { ...base, ElementType: t.el });
        case "string": return obj("TypeDefinitionString", { ...base, ElementType: t.el });
        case "rename": return obj("TypeDefinitionRename", { ...base, RenamedType: t.base });
        case "strong": return obj("TypeDefinitionStrongObjectReference", { ...base, ReferencedType: t.cls });
        case "weak": return obj("TypeDefinitionWeakObjectReference", { ...base, ReferencedType: t.cls, TargetSet: t.target });
        default: return obj(kindClass[t.k], base);
      }
    });
    return obj("MetaDictionary", { ClassDefinitions: classDefs, TypeDefinitions: typeDefs });
  }
}
