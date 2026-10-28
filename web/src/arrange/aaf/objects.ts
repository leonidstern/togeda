// The AAF object model on top of the compound file (./cfb.ts): each object
// is a storage whose class is its class id and whose "properties" stream
// lists its properties by id; strong references are child storages, weak
// references the AUID or MobID of what they point to. Property and class ids
// follow the AAF Object Specification v1.1 (pyaaf2, MIT, as the reference).

import { auid, Cfb, type Entry } from "./cfb";

/** Class AUID → [name, parent's name] for the classes the specification defines. */
const CLASSES: Record<string, [string, string | null]> = {
  "0d010101-0101-0100-060e-2b3402060101": ["InterchangeObject", null],
  "0d010101-0101-0200-060e-2b3402060101": ["Component", "InterchangeObject"],
  "0d010101-0101-0300-060e-2b3402060101": ["Segment", "Component"],
  "0d010101-0101-0400-060e-2b3402060101": ["EdgeCode", "Segment"],
  "0d010101-0101-0500-060e-2b3402060101": ["EssenceGroup", "Segment"],
  "0d010101-0101-0600-060e-2b3402060101": ["Event", "Segment"],
  "0d010101-0101-0700-060e-2b3402060101": ["GPITrigger", "Event"],
  "0d010101-0101-0800-060e-2b3402060101": ["CommentMarker", "Event"],
  "0d010101-0101-0900-060e-2b3402060101": ["Filler", "Segment"],
  "0d010101-0101-0a00-060e-2b3402060101": ["OperationGroup", "Segment"],
  "0d010101-0101-0b00-060e-2b3402060101": ["NestedScope", "Segment"],
  "0d010101-0101-0c00-060e-2b3402060101": ["Pulldown", "Segment"],
  "0d010101-0101-0d00-060e-2b3402060101": ["ScopeReference", "Segment"],
  "0d010101-0101-0e00-060e-2b3402060101": ["Selector", "Segment"],
  "0d010101-0101-0f00-060e-2b3402060101": ["Sequence", "Segment"],
  "0d010101-0101-1000-060e-2b3402060101": ["SourceReference", "Segment"],
  "0d010101-0101-1100-060e-2b3402060101": ["SourceClip", "SourceReference"],
  "0d010101-0101-1200-060e-2b3402060101": ["TextClip", "SourceReference"],
  "0d010101-0101-1300-060e-2b3402060101": ["HTMLClip", "TextClip"],
  "0d010101-0101-1400-060e-2b3402060101": ["Timecode", "Segment"],
  "0d010101-0101-1500-060e-2b3402060101": ["TimecodeStream", "Segment"],
  "0d010101-0101-1600-060e-2b3402060101": ["TimecodeStream12M", "TimecodeStream"],
  "0d010101-0101-1700-060e-2b3402060101": ["Transition", "Component"],
  "0d010101-0101-1800-060e-2b3402060101": ["ContentStorage", "InterchangeObject"],
  "0d010101-0101-1900-060e-2b3402060101": ["ControlPoint", "InterchangeObject"],
  "0d010101-0101-1a00-060e-2b3402060101": ["DefinitionObject", "InterchangeObject"],
  "0d010101-0101-1b00-060e-2b3402060101": ["DataDefinition", "DefinitionObject"],
  "0d010101-0101-1c00-060e-2b3402060101": ["OperationDefinition", "DefinitionObject"],
  "0d010101-0101-1d00-060e-2b3402060101": ["ParameterDefinition", "DefinitionObject"],
  "0d010101-0101-1e00-060e-2b3402060101": ["PluginDefinition", "DefinitionObject"],
  "0d010101-0101-1f00-060e-2b3402060101": ["CodecDefinition", "DefinitionObject"],
  "0d010101-0101-2000-060e-2b3402060101": ["ContainerDefinition", "DefinitionObject"],
  "0d010101-0101-2100-060e-2b3402060101": ["InterpolationDefinition", "DefinitionObject"],
  "0d010101-0101-2200-060e-2b3402060101": ["Dictionary", "InterchangeObject"],
  "0d010101-0101-2300-060e-2b3402060101": ["EssenceData", "InterchangeObject"],
  "0d010101-0101-2400-060e-2b3402060101": ["EssenceDescriptor", "InterchangeObject"],
  "0d010101-0101-2500-060e-2b3402060101": ["FileDescriptor", "EssenceDescriptor"],
  "0d010101-0101-2600-060e-2b3402060101": ["AIFCDescriptor", "FileDescriptor"],
  "0d010101-0101-2700-060e-2b3402060101": ["DigitalImageDescriptor", "FileDescriptor"],
  "0d010101-0101-2800-060e-2b3402060101": ["CDCIDescriptor", "DigitalImageDescriptor"],
  "0d010101-0101-2900-060e-2b3402060101": ["RGBADescriptor", "DigitalImageDescriptor"],
  "0d010101-0101-2a00-060e-2b3402060101": ["HTMLDescriptor", "FileDescriptor"],
  "0d010101-0101-2b00-060e-2b3402060101": ["TIFFDescriptor", "FileDescriptor"],
  "0d010101-0101-2c00-060e-2b3402060101": ["WAVEDescriptor", "FileDescriptor"],
  "0d010101-0101-2d00-060e-2b3402060101": ["FilmDescriptor", "EssenceDescriptor"],
  "0d010101-0101-2e00-060e-2b3402060101": ["TapeDescriptor", "EssenceDescriptor"],
  "0d010101-0101-2f00-060e-2b3402060101": ["Header", "InterchangeObject"],
  "0d010101-0101-3000-060e-2b3402060101": ["Identification", "InterchangeObject"],
  "0d010101-0101-3100-060e-2b3402060101": ["Locator", "InterchangeObject"],
  "0d010101-0101-3200-060e-2b3402060101": ["NetworkLocator", "Locator"],
  "0d010101-0101-3300-060e-2b3402060101": ["TextLocator", "Locator"],
  "0d010101-0101-3400-060e-2b3402060101": ["Mob", "InterchangeObject"],
  "0d010101-0101-3500-060e-2b3402060101": ["CompositionMob", "Mob"],
  "0d010101-0101-3600-060e-2b3402060101": ["MasterMob", "Mob"],
  "0d010101-0101-3700-060e-2b3402060101": ["SourceMob", "Mob"],
  "0d010101-0101-3800-060e-2b3402060101": ["MobSlot", "InterchangeObject"],
  "0d010101-0101-3900-060e-2b3402060101": ["EventMobSlot", "MobSlot"],
  "0d010101-0101-3a00-060e-2b3402060101": ["StaticMobSlot", "MobSlot"],
  "0d010101-0101-3b00-060e-2b3402060101": ["TimelineMobSlot", "MobSlot"],
  "0d010101-0101-3c00-060e-2b3402060101": ["Parameter", "InterchangeObject"],
  "0d010101-0101-3d00-060e-2b3402060101": ["ConstantValue", "Parameter"],
  "0d010101-0101-3e00-060e-2b3402060101": ["VaryingValue", "Parameter"],
  "0d010101-0101-3f00-060e-2b3402060101": ["TaggedValue", "InterchangeObject"],
  "0d010101-0101-4000-060e-2b3402060101": ["KLVData", "InterchangeObject"],
  "0d010101-0101-4100-060e-2b3402060101": ["DescriptiveMarker", "CommentMarker"],
  "0d010101-0101-4200-060e-2b3402060101": ["SoundDescriptor", "FileDescriptor"],
  "0d010101-0101-4300-060e-2b3402060101": ["DataEssenceDescriptor", "FileDescriptor"],
  "0d010101-0101-4400-060e-2b3402060101": ["MultipleDescriptor", "FileDescriptor"],
  "0d010101-0101-4500-060e-2b3402060101": ["DescriptiveClip", "SourceClip"],
  "0d010101-0101-4700-060e-2b3402060101": ["AES3PCMDescriptor", "PCMDescriptor"],
  "0d010101-0101-4800-060e-2b3402060101": ["PCMDescriptor", "SoundDescriptor"],
  "0d010101-0101-4900-060e-2b3402060101": ["PhysicalDescriptor", "EssenceDescriptor"],
  "0d010101-0101-4a00-060e-2b3402060101": ["ImportDescriptor", "PhysicalDescriptor"],
  "0d010101-0101-4b00-060e-2b3402060101": ["RecordingDescriptor", "PhysicalDescriptor"],
  "0d010101-0101-4c00-060e-2b3402060101": ["TaggedValueDefinition", "DefinitionObject"],
  "0d010101-0101-4d00-060e-2b3402060101": ["KLVDataDefinition", "DefinitionObject"],
  "0d010101-0101-4e00-060e-2b3402060101": ["AuxiliaryDescriptor", "PhysicalDescriptor"],
  "0d010101-0101-4f00-060e-2b3402060101": ["RIFFChunk", "InterchangeObject"],
  "0d010101-0101-5000-060e-2b3402060101": ["BWFImportDescriptor", "ImportDescriptor"],
  "0d010101-0101-5100-060e-2b3402060101": ["MPEGVideoDescriptor", "CDCIDescriptor"],
  "0d010101-0201-0000-060e-2b3402060101": ["ClassDefinition", "MetaDefinition"],
  "0d010101-0202-0000-060e-2b3402060101": ["PropertyDefinition", "MetaDefinition"],
  "0d010101-0203-0000-060e-2b3402060101": ["TypeDefinition", "MetaDefinition"],
  "0d010101-0204-0000-060e-2b3402060101": ["TypeDefinitionInteger", "TypeDefinition"],
  "0d010101-0205-0000-060e-2b3402060101": ["TypeDefinitionStrongObjectReference", "TypeDefinition"],
  "0d010101-0206-0000-060e-2b3402060101": ["TypeDefinitionWeakObjectReference", "TypeDefinition"],
  "0d010101-0207-0000-060e-2b3402060101": ["TypeDefinitionEnumeration", "TypeDefinition"],
  "0d010101-0101-5900-060e-2b3402060101": ["SubDescriptor", "InterchangeObject"],
  "0d010101-0101-5a00-060e-2b3402060101": ["JPEG2000SubDescriptor", "SubDescriptor"],
  "0d010101-0101-5b00-060e-2b3402060101": ["VBIDataDescriptor", "DataEssenceDescriptor"],
  "0d010101-0101-5c00-060e-2b3402060101": ["ANCDataDescriptor", "DataEssenceDescriptor"],
  "0d010101-0101-6700-060e-2b3402060101": ["ContainerConstraintsSubDescriptor", "SubDescriptor"],
  "0d010101-0101-6800-060e-2b3402060101": ["MPEG4VisualSubDescriptor", "SubDescriptor"],
  "0d010101-0101-6a00-060e-2b3402060101": ["MCALabelSubDescriptor", "SubDescriptor"],
  "0d010101-0101-6b00-060e-2b3402060101": ["AudioChannelLabelSubDescriptor", "MCALabelSubDescriptor"],
  "0d010101-0101-6c00-060e-2b3402060101": ["SoundfieldGroupLabelSubDescriptor", "MCALabelSubDescriptor"],
  "0d010101-0101-6d00-060e-2b3402060101": ["GroupOfSoundfieldGroupsLabelSubDescriptor", "MCALabelSubDescriptor"],
  "0d010101-0101-6e00-060e-2b3402060101": ["AVCSubDescriptor", "SubDescriptor"],
  "0d010101-0101-5e00-060e-2b3402060101": ["MPEGAudioDescriptor", "SoundDescriptor"],
  "0d010101-0208-0000-060e-2b3402060101": ["TypeDefinitionFixedArray", "TypeDefinition"],
  "0d010101-0209-0000-060e-2b3402060101": ["TypeDefinitionVariableArray", "TypeDefinition"],
  "0d010101-020a-0000-060e-2b3402060101": ["TypeDefinitionSet", "TypeDefinition"],
  "0d010101-020b-0000-060e-2b3402060101": ["TypeDefinitionString", "TypeDefinition"],
  "0d010101-020c-0000-060e-2b3402060101": ["TypeDefinitionStream", "TypeDefinition"],
  "0d010101-020d-0000-060e-2b3402060101": ["TypeDefinitionRecord", "TypeDefinition"],
  "0d010101-020e-0000-060e-2b3402060101": ["TypeDefinitionRename", "TypeDefinition"],
  "0d010101-0220-0000-060e-2b3402060101": ["TypeDefinitionExtendibleEnumeration", "TypeDefinition"],
  "0d010101-0221-0000-060e-2b3402060101": ["TypeDefinitionIndirect", "TypeDefinition"],
  "0d010101-0222-0000-060e-2b3402060101": ["TypeDefinitionOpaque", "TypeDefinitionIndirect"],
  "0d010101-0223-0000-060e-2b3402060101": ["TypeDefinitionCharacter", "TypeDefinition"],
  "0e040101-0000-0000-060e-2b3402060101": ["TypeDefinitionGenericCharacter", "TypeDefinition"],
  "0d010101-0224-0000-060e-2b3402060101": ["MetaDefinition", null],
  "0d010101-0225-0000-060e-2b3402060101": ["MetaDictionary", null],
  "0d010400-0000-0000-060e-2b3402060101": ["DescriptiveObject", "InterchangeObject"],
  "0d010401-0000-0000-060e-2b3402060101": ["DescriptiveFramework", "InterchangeObject"],
};

/** Property ids (pids) this reader uses. */
export const P = {
  RootMetaDictionary: 0x0001, RootHeader: 0x0002,
  ClassDefinitions: 0x0003, MetaIdentification: 0x0005, MetaName: 0x0006, ParentClass: 0x0008,
  HeaderContent: 0x3b03, IdentificationList: 0x3b06,
  CompanyName: 0x3c01, ProductName: 0x3c02, ProductVersionString: 0x3c04,
  Mobs: 0x1901, EssenceData: 0x1902,
  MobID: 0x4401, MobName: 0x4402, Slots: 0x4403, UsageCode: 0x4408,
  SlotID: 0x4801, SlotName: 0x4802, Segment: 0x4803, PhysicalTrackNumber: 0x4804,
  EditRate: 0x4b01, Origin: 0x4b02, EventEditRate: 0x4901,
  DataDefinition: 0x0201, Length: 0x0202,
  Components: 0x1001,
  SourceID: 0x1101, SourceMobSlotID: 0x1102, ChannelIDs: 0x1103,
  StartTime: 0x1201, FadeInLength: 0x1202, FadeInType: 0x1203, FadeOutLength: 0x1204, FadeOutType: 0x1205,
  TransitionOperation: 0x1801, CutPoint: 0x1802,
  Operation: 0x0b01, InputSegments: 0x0b02, Parameters: 0x0b03,
  TimecodeStart: 0x1501, TimecodeFPS: 0x1502, TimecodeDrop: 0x1503,
  Choices: 0x0501, Selected: 0x0f01, Alternates: 0x0f02, NestedSlots: 0x0c01,
  ParameterDefinition: 0x4c01, ConstantValue: 0x4d01, Interpolation: 0x4e01, PointList: 0x4e02,
  PointValue: 0x1a02, PointTime: 0x1a03,
  EssenceDescription: 0x4701, Locator: 0x2f01, URLString: 0x4001,
  SampleRate: 0x3001, DescriptorLength: 0x3002, FileDescriptors: 0x3f01,
  QuantizationBits: 0x3d01, AudioSamplingRate: 0x3d03, Channels: 0x3d07, BlockAlign: 0x3d0a,
  WaveSummary: 0x3801, AifcSummary: 0x3101,
  EssenceMobID: 0x2701, EssenceStream: 0x2702,
  EventPosition: 0x0601, EventComment: 0x0602,
} as const;

/** A value of the AAF type "indirect": the AUID of its type and its bytes. */
export type Indirect = { type: string; data: Uint8Array };
export const T_RATIONAL = "03010100-0000-0000-060e-2b3401040101";
export const T_INT32 = "01010700-0000-0000-060e-2b3401040101";
export const T_UINT32 = "01010300-0000-0000-060e-2b3401040101";
export const T_INT64 = "01010800-0000-0000-060e-2b3401040101";
export const T_FLOAT = "01010200-0000-0000-060e-2b3401040201"; // aafFloat (pyaaf2 floats)
export const T_DOUBLE = "01010300-0000-0000-060e-2b3401040201";

/** A number from an indirect value (Rational, integers, floats), or null. */
export function indirectNumber(v: Indirect | null): number | null {
  if (!v) return null;
  const d = new DataView(v.data.buffer, v.data.byteOffset, v.data.byteLength);
  try {
    if (v.type === T_RATIONAL) { const n = d.getInt32(0, true), q = d.getInt32(4, true); return q ? n / q : null; }
    if (v.type === T_INT32) return d.getInt32(0, true);
    if (v.type === T_UINT32) return d.getUint32(0, true);
    if (v.type === T_INT64) return Number(d.getBigInt64(0, true));
    if (v.data.length === 8) return d.getFloat64(0, true);
    if (v.data.length === 4) return d.getFloat32(0, true);
  } catch { /* cut short */ }
  return null;
}

const SF_STRONG = 0x22, SF_STRONG_VECTOR = 0x32, SF_STRONG_SET = 0x3a, SF_WEAK = 0x02, SF_STREAM = 0x42;

function utf16(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i + 1 < b.length; i += 2) {
    const c = b[i] | (b[i + 1] << 8);
    if (c === 0) break;
    s += String.fromCharCode(c);
  }
  return s;
}
const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

export class AafObject {
  constructor(readonly file: AafFile, readonly entry: Entry, readonly cls: string, readonly props: Map<number, Uint8Array>,
    readonly formats: Map<number, number>) {}

  /** Whether the object is of class `name` or a subclass of it. */
  is(name: string): boolean { return this.file.isA(this.cls, name); }
  has(pid: number): boolean { return this.props.has(pid); }

  private view(pid: number, size: number): DataView | null {
    const b = this.props.get(pid);
    return b && b.length >= size ? new DataView(b.buffer, b.byteOffset, b.byteLength) : null;
  }
  u8(pid: number): number | null { return this.view(pid, 1)?.getUint8(0) ?? null; }
  u16(pid: number): number | null { return this.view(pid, 2)?.getUint16(0, true) ?? null; }
  u32(pid: number): number | null { return this.view(pid, 4)?.getUint32(0, true) ?? null; }
  i32(pid: number): number | null { return this.view(pid, 4)?.getInt32(0, true) ?? null; }
  i64(pid: number): number | null { const v = this.view(pid, 8); return v ? Number(v.getBigInt64(0, true)) : null; }
  bool(pid: number): boolean | null { const v = this.u8(pid); return v === null ? null : v !== 0; }
  str(pid: number): string | null { const b = this.props.get(pid); return b ? utf16(b) : null; }
  rational(pid: number): [number, number] | null { const v = this.view(pid, 8); return v ? [v.getInt32(0, true), v.getInt32(4, true)] : null; }
  /** An AUID value, or the AUID a weak reference points to. */
  auid(pid: number): string | null {
    const b = this.props.get(pid);
    if (!b) return null;
    if (this.formats.get(pid) === SF_WEAK) return b.length >= 21 && b[4] === 16 ? auid(b, 5) : null;
    return b.length >= 16 ? auid(b) : null;
  }
  /** A MobID value (or a weak reference to one) as hex. */
  mobId(pid: number): string | null {
    const b = this.props.get(pid);
    if (!b) return null;
    if (this.formats.get(pid) === SF_WEAK) return b.length >= 37 && b[4] === 32 ? hex(b.subarray(5, 37)) : null;
    return b.length >= 32 ? hex(b.subarray(0, 32)) : null;
  }
  u32s(pid: number): number[] {
    const b = this.props.get(pid);
    if (!b) return [];
    const v = new DataView(b.buffer, b.byteOffset, b.byteLength), out: number[] = [];
    for (let o = 0; o + 4 <= b.length; o += 4) out.push(v.getUint32(o, true));
    return out;
  }
  indirect(pid: number): Indirect | null {
    const b = this.props.get(pid);
    return b && b.length >= 17 ? { type: auid(b, 1), data: b.subarray(17) } : null;
  }

  /** The object a strong reference holds. */
  async ref(pid: number): Promise<AafObject | null> {
    const b = this.props.get(pid);
    if (!b || this.formats.get(pid) !== SF_STRONG) return null;
    const e = this.entry.children.get(utf16(b));
    return e ? this.file.object(e) : null;
  }
  /** The objects a strong reference vector or set holds, in order. */
  async list(pid: number): Promise<AafObject[]> {
    const b = this.props.get(pid), f = this.formats.get(pid);
    if (!b || (f !== SF_STRONG_VECTOR && f !== SF_STRONG_SET)) return [];
    const name = utf16(b), index = this.entry.children.get(`${name} index`);
    if (!index) return [];
    const ix = await this.file.cfb.read(index), v = new DataView(ix.buffer, ix.byteOffset, ix.byteLength);
    if (ix.length < 12) return [];
    const count = v.getUint32(0, true), keys: number[] = [];
    if (f === SF_STRONG_VECTOR) {
      for (let i = 0; i < count && 12 + i * 4 + 4 <= ix.length; i++) keys.push(v.getUint32(12 + i * 4, true));
    } else {
      if (ix.length < 15) return [];
      const keySize = ix[14], step = 8 + keySize;
      for (let i = 0; i < count && 15 + i * step + 4 <= ix.length; i++) keys.push(v.getUint32(15 + i * step, true));
    }
    const out: AafObject[] = [];
    for (const k of keys) {
      const e = this.entry.children.get(`${name}{${k.toString(16)}}`);
      if (e) out.push(await this.file.object(e));
    }
    return out;
  }
  /** A data stream property's stream. */
  stream(pid: number): Entry | null {
    const b = this.props.get(pid);
    if (!b || this.formats.get(pid) !== SF_STREAM || b.length < 1) return null;
    return this.entry.children.get(utf16(b.subarray(1))) ?? null;
  }
}

export class AafFile {
  private cache = new Map<Entry, AafObject>();
  private extra: Map<string, string> | null = null;
  header!: AafObject;
  private constructor(readonly cfb: Cfb) {}

  static async open(file: Blob): Promise<AafFile> {
    const f = new AafFile(await Cfb.open(file));
    const root = await f.object(f.cfb.root);
    const header = await root.ref(P.RootHeader);
    if (!header || !header.is("Header")) throw new Error("not an AAF file");
    f.header = header;
    // Classes the file defines itself (vendor extensions) find their parent here.
    const meta = await root.ref(P.RootMetaDictionary);
    f.extra = new Map();
    if (meta) {
      for (const c of await meta.list(P.ClassDefinitions)) {
        const id = c.auid(P.MetaIdentification), parent = c.auid(P.ParentClass);
        if (id && parent) f.extra.set(id, parent);
      }
    }
    return f;
  }

  /** The class name of a class id: the specification's, or the nearest one it derives from. */
  className(id: string): string {
    for (let i = 0, at = id; i < 32; i++) {
      const known = CLASSES[at];
      if (known) return known[0];
      const up = this.extra?.get(at);
      if (!up || up === at) break;
      at = up;
    }
    return "Unknown";
  }

  isA(cls: string, name: string): boolean {
    for (let at: string | null = cls, i = 0; at && i < 32; i++) {
      if (at === name) return true;
      at = PARENT.get(at) ?? null;
    }
    return false;
  }

  async object(e: Entry): Promise<AafObject> {
    const hit = this.cache.get(e);
    if (hit) return hit;
    const props = new Map<number, Uint8Array>(), formats = new Map<number, number>();
    const s = e.children.get("properties");
    if (s) {
      const b = await this.cfb.read(s);
      if (b.length >= 4 && b[0] === 0x4c) {
        const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
        const n = v.getUint16(2, true);
        let at = 4 + n * 6;
        for (let i = 0; i < n && 4 + i * 6 + 6 <= b.length; i++) {
          const pid = v.getUint16(4 + i * 6, true), format = v.getUint16(6 + i * 6, true), size = v.getUint16(8 + i * 6, true);
          if (at + size > b.length) break;
          props.set(pid, b.subarray(at, at + size));
          formats.set(pid, format);
          at += size;
        }
      }
    }
    const o = new AafObject(this, e, e === this.cfb.root ? "Root" : this.className(e.clsid), props, formats);
    this.cache.set(e, o);
    return o;
  }
}

const PARENT = new Map(Object.values(CLASSES).map(([name, parent]) => [name, parent]));
