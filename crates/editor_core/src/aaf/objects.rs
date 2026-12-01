//! The AAF object model on top of the compound file (web aaf/objects.ts): each object is a storage whose class is its
//! class id and whose "properties" stream lists its properties by id; strong references are child storages, weak
//! references the AUID or MobID of what they point to. Property and class ids follow the AAF Object Specification
//! v1.1 (pyaaf2, MIT, as the reference).
use super::cfb::{auid, Cfb};
use anyhow::{anyhow, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Class AUID, name and parent name for the classes the specification defines.
const CLASSES: &[(&str, &str, Option<&str>)] = &[
    ("0d010101-0101-0100-060e-2b3402060101", "InterchangeObject", None),
    ("0d010101-0101-0200-060e-2b3402060101", "Component", Some("InterchangeObject")),
    ("0d010101-0101-0300-060e-2b3402060101", "Segment", Some("Component")),
    ("0d010101-0101-0400-060e-2b3402060101", "EdgeCode", Some("Segment")),
    ("0d010101-0101-0500-060e-2b3402060101", "EssenceGroup", Some("Segment")),
    ("0d010101-0101-0600-060e-2b3402060101", "Event", Some("Segment")),
    ("0d010101-0101-0700-060e-2b3402060101", "GPITrigger", Some("Event")),
    ("0d010101-0101-0800-060e-2b3402060101", "CommentMarker", Some("Event")),
    ("0d010101-0101-0900-060e-2b3402060101", "Filler", Some("Segment")),
    ("0d010101-0101-0a00-060e-2b3402060101", "OperationGroup", Some("Segment")),
    ("0d010101-0101-0b00-060e-2b3402060101", "NestedScope", Some("Segment")),
    ("0d010101-0101-0c00-060e-2b3402060101", "Pulldown", Some("Segment")),
    ("0d010101-0101-0d00-060e-2b3402060101", "ScopeReference", Some("Segment")),
    ("0d010101-0101-0e00-060e-2b3402060101", "Selector", Some("Segment")),
    ("0d010101-0101-0f00-060e-2b3402060101", "Sequence", Some("Segment")),
    ("0d010101-0101-1000-060e-2b3402060101", "SourceReference", Some("Segment")),
    ("0d010101-0101-1100-060e-2b3402060101", "SourceClip", Some("SourceReference")),
    ("0d010101-0101-1200-060e-2b3402060101", "TextClip", Some("SourceReference")),
    ("0d010101-0101-1300-060e-2b3402060101", "HTMLClip", Some("TextClip")),
    ("0d010101-0101-1400-060e-2b3402060101", "Timecode", Some("Segment")),
    ("0d010101-0101-1500-060e-2b3402060101", "TimecodeStream", Some("Segment")),
    ("0d010101-0101-1600-060e-2b3402060101", "TimecodeStream12M", Some("TimecodeStream")),
    ("0d010101-0101-1700-060e-2b3402060101", "Transition", Some("Component")),
    ("0d010101-0101-1800-060e-2b3402060101", "ContentStorage", Some("InterchangeObject")),
    ("0d010101-0101-1900-060e-2b3402060101", "ControlPoint", Some("InterchangeObject")),
    ("0d010101-0101-1a00-060e-2b3402060101", "DefinitionObject", Some("InterchangeObject")),
    ("0d010101-0101-1b00-060e-2b3402060101", "DataDefinition", Some("DefinitionObject")),
    ("0d010101-0101-1c00-060e-2b3402060101", "OperationDefinition", Some("DefinitionObject")),
    ("0d010101-0101-1d00-060e-2b3402060101", "ParameterDefinition", Some("DefinitionObject")),
    ("0d010101-0101-1e00-060e-2b3402060101", "PluginDefinition", Some("DefinitionObject")),
    ("0d010101-0101-1f00-060e-2b3402060101", "CodecDefinition", Some("DefinitionObject")),
    ("0d010101-0101-2000-060e-2b3402060101", "ContainerDefinition", Some("DefinitionObject")),
    ("0d010101-0101-2100-060e-2b3402060101", "InterpolationDefinition", Some("DefinitionObject")),
    ("0d010101-0101-2200-060e-2b3402060101", "Dictionary", Some("InterchangeObject")),
    ("0d010101-0101-2300-060e-2b3402060101", "EssenceData", Some("InterchangeObject")),
    ("0d010101-0101-2400-060e-2b3402060101", "EssenceDescriptor", Some("InterchangeObject")),
    ("0d010101-0101-2500-060e-2b3402060101", "FileDescriptor", Some("EssenceDescriptor")),
    ("0d010101-0101-2600-060e-2b3402060101", "AIFCDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-2700-060e-2b3402060101", "DigitalImageDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-2800-060e-2b3402060101", "CDCIDescriptor", Some("DigitalImageDescriptor")),
    ("0d010101-0101-2900-060e-2b3402060101", "RGBADescriptor", Some("DigitalImageDescriptor")),
    ("0d010101-0101-2a00-060e-2b3402060101", "HTMLDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-2b00-060e-2b3402060101", "TIFFDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-2c00-060e-2b3402060101", "WAVEDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-2d00-060e-2b3402060101", "FilmDescriptor", Some("EssenceDescriptor")),
    ("0d010101-0101-2e00-060e-2b3402060101", "TapeDescriptor", Some("EssenceDescriptor")),
    ("0d010101-0101-2f00-060e-2b3402060101", "Header", Some("InterchangeObject")),
    ("0d010101-0101-3000-060e-2b3402060101", "Identification", Some("InterchangeObject")),
    ("0d010101-0101-3100-060e-2b3402060101", "Locator", Some("InterchangeObject")),
    ("0d010101-0101-3200-060e-2b3402060101", "NetworkLocator", Some("Locator")),
    ("0d010101-0101-3300-060e-2b3402060101", "TextLocator", Some("Locator")),
    ("0d010101-0101-3400-060e-2b3402060101", "Mob", Some("InterchangeObject")),
    ("0d010101-0101-3500-060e-2b3402060101", "CompositionMob", Some("Mob")),
    ("0d010101-0101-3600-060e-2b3402060101", "MasterMob", Some("Mob")),
    ("0d010101-0101-3700-060e-2b3402060101", "SourceMob", Some("Mob")),
    ("0d010101-0101-3800-060e-2b3402060101", "MobSlot", Some("InterchangeObject")),
    ("0d010101-0101-3900-060e-2b3402060101", "EventMobSlot", Some("MobSlot")),
    ("0d010101-0101-3a00-060e-2b3402060101", "StaticMobSlot", Some("MobSlot")),
    ("0d010101-0101-3b00-060e-2b3402060101", "TimelineMobSlot", Some("MobSlot")),
    ("0d010101-0101-3c00-060e-2b3402060101", "Parameter", Some("InterchangeObject")),
    ("0d010101-0101-3d00-060e-2b3402060101", "ConstantValue", Some("Parameter")),
    ("0d010101-0101-3e00-060e-2b3402060101", "VaryingValue", Some("Parameter")),
    ("0d010101-0101-3f00-060e-2b3402060101", "TaggedValue", Some("InterchangeObject")),
    ("0d010101-0101-4000-060e-2b3402060101", "KLVData", Some("InterchangeObject")),
    ("0d010101-0101-4100-060e-2b3402060101", "DescriptiveMarker", Some("CommentMarker")),
    ("0d010101-0101-4200-060e-2b3402060101", "SoundDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-4300-060e-2b3402060101", "DataEssenceDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-4400-060e-2b3402060101", "MultipleDescriptor", Some("FileDescriptor")),
    ("0d010101-0101-4500-060e-2b3402060101", "DescriptiveClip", Some("SourceClip")),
    ("0d010101-0101-4700-060e-2b3402060101", "AES3PCMDescriptor", Some("PCMDescriptor")),
    ("0d010101-0101-4800-060e-2b3402060101", "PCMDescriptor", Some("SoundDescriptor")),
    ("0d010101-0101-4900-060e-2b3402060101", "PhysicalDescriptor", Some("EssenceDescriptor")),
    ("0d010101-0101-4a00-060e-2b3402060101", "ImportDescriptor", Some("PhysicalDescriptor")),
    ("0d010101-0101-4b00-060e-2b3402060101", "RecordingDescriptor", Some("PhysicalDescriptor")),
    ("0d010101-0101-4c00-060e-2b3402060101", "TaggedValueDefinition", Some("DefinitionObject")),
    ("0d010101-0101-4d00-060e-2b3402060101", "KLVDataDefinition", Some("DefinitionObject")),
    ("0d010101-0101-4e00-060e-2b3402060101", "AuxiliaryDescriptor", Some("PhysicalDescriptor")),
    ("0d010101-0101-4f00-060e-2b3402060101", "RIFFChunk", Some("InterchangeObject")),
    ("0d010101-0101-5000-060e-2b3402060101", "BWFImportDescriptor", Some("ImportDescriptor")),
    ("0d010101-0101-5100-060e-2b3402060101", "MPEGVideoDescriptor", Some("CDCIDescriptor")),
    ("0d010101-0201-0000-060e-2b3402060101", "ClassDefinition", Some("MetaDefinition")),
    ("0d010101-0202-0000-060e-2b3402060101", "PropertyDefinition", Some("MetaDefinition")),
    ("0d010101-0203-0000-060e-2b3402060101", "TypeDefinition", Some("MetaDefinition")),
    ("0d010101-0204-0000-060e-2b3402060101", "TypeDefinitionInteger", Some("TypeDefinition")),
    ("0d010101-0205-0000-060e-2b3402060101", "TypeDefinitionStrongObjectReference", Some("TypeDefinition")),
    ("0d010101-0206-0000-060e-2b3402060101", "TypeDefinitionWeakObjectReference", Some("TypeDefinition")),
    ("0d010101-0207-0000-060e-2b3402060101", "TypeDefinitionEnumeration", Some("TypeDefinition")),
    ("0d010101-0101-5900-060e-2b3402060101", "SubDescriptor", Some("InterchangeObject")),
    ("0d010101-0101-5a00-060e-2b3402060101", "JPEG2000SubDescriptor", Some("SubDescriptor")),
    ("0d010101-0101-5b00-060e-2b3402060101", "VBIDataDescriptor", Some("DataEssenceDescriptor")),
    ("0d010101-0101-5c00-060e-2b3402060101", "ANCDataDescriptor", Some("DataEssenceDescriptor")),
    ("0d010101-0101-6700-060e-2b3402060101", "ContainerConstraintsSubDescriptor", Some("SubDescriptor")),
    ("0d010101-0101-6800-060e-2b3402060101", "MPEG4VisualSubDescriptor", Some("SubDescriptor")),
    ("0d010101-0101-6a00-060e-2b3402060101", "MCALabelSubDescriptor", Some("SubDescriptor")),
    ("0d010101-0101-6b00-060e-2b3402060101", "AudioChannelLabelSubDescriptor", Some("MCALabelSubDescriptor")),
    ("0d010101-0101-6c00-060e-2b3402060101", "SoundfieldGroupLabelSubDescriptor", Some("MCALabelSubDescriptor")),
    ("0d010101-0101-6d00-060e-2b3402060101", "GroupOfSoundfieldGroupsLabelSubDescriptor", Some("MCALabelSubDescriptor")),
    ("0d010101-0101-6e00-060e-2b3402060101", "AVCSubDescriptor", Some("SubDescriptor")),
    ("0d010101-0101-5e00-060e-2b3402060101", "MPEGAudioDescriptor", Some("SoundDescriptor")),
    ("0d010101-0208-0000-060e-2b3402060101", "TypeDefinitionFixedArray", Some("TypeDefinition")),
    ("0d010101-0209-0000-060e-2b3402060101", "TypeDefinitionVariableArray", Some("TypeDefinition")),
    ("0d010101-020a-0000-060e-2b3402060101", "TypeDefinitionSet", Some("TypeDefinition")),
    ("0d010101-020b-0000-060e-2b3402060101", "TypeDefinitionString", Some("TypeDefinition")),
    ("0d010101-020c-0000-060e-2b3402060101", "TypeDefinitionStream", Some("TypeDefinition")),
    ("0d010101-020d-0000-060e-2b3402060101", "TypeDefinitionRecord", Some("TypeDefinition")),
    ("0d010101-020e-0000-060e-2b3402060101", "TypeDefinitionRename", Some("TypeDefinition")),
    ("0d010101-0220-0000-060e-2b3402060101", "TypeDefinitionExtendibleEnumeration", Some("TypeDefinition")),
    ("0d010101-0221-0000-060e-2b3402060101", "TypeDefinitionIndirect", Some("TypeDefinition")),
    ("0d010101-0222-0000-060e-2b3402060101", "TypeDefinitionOpaque", Some("TypeDefinitionIndirect")),
    ("0d010101-0223-0000-060e-2b3402060101", "TypeDefinitionCharacter", Some("TypeDefinition")),
    ("0e040101-0000-0000-060e-2b3402060101", "TypeDefinitionGenericCharacter", Some("TypeDefinition")),
    ("0d010101-0224-0000-060e-2b3402060101", "MetaDefinition", None),
    ("0d010101-0225-0000-060e-2b3402060101", "MetaDictionary", None),
    ("0d010400-0000-0000-060e-2b3402060101", "DescriptiveObject", Some("InterchangeObject")),
    ("0d010401-0000-0000-060e-2b3402060101", "DescriptiveFramework", Some("InterchangeObject")),
];

/// Property ids (pids) this reader uses.
#[allow(non_upper_case_globals)]
pub mod p {
    pub const RootMetaDictionary: u16 = 0x0001; pub const RootHeader: u16 = 0x0002;
    pub const ClassDefinitions: u16 = 0x0003; pub const MetaIdentification: u16 = 0x0005; pub const ParentClass: u16 = 0x0008;
    pub const HeaderContent: u16 = 0x3b03; pub const IdentificationList: u16 = 0x3b06;
    pub const CompanyName: u16 = 0x3c01; pub const ProductName: u16 = 0x3c02;
    pub const Mobs: u16 = 0x1901; pub const EssenceData: u16 = 0x1902;
    pub const MobID: u16 = 0x4401; pub const MobName: u16 = 0x4402; pub const Slots: u16 = 0x4403; pub const UsageCode: u16 = 0x4408;
    pub const SlotID: u16 = 0x4801; pub const SlotName: u16 = 0x4802; pub const Segment: u16 = 0x4803; pub const PhysicalTrackNumber: u16 = 0x4804;
    pub const EditRate: u16 = 0x4b01; pub const EventEditRate: u16 = 0x4901;
    pub const DataDefinition: u16 = 0x0201; pub const Length: u16 = 0x0202;
    pub const Components: u16 = 0x1001;
    pub const SourceID: u16 = 0x1101; pub const SourceMobSlotID: u16 = 0x1102; pub const ChannelIDs: u16 = 0x1103;
    pub const StartTime: u16 = 0x1201; pub const FadeInLength: u16 = 0x1202; pub const FadeInType: u16 = 0x1203; pub const FadeOutLength: u16 = 0x1204; pub const FadeOutType: u16 = 0x1205;
    pub const TransitionOperation: u16 = 0x1801; pub const CutPoint: u16 = 0x1802;
    pub const Operation: u16 = 0x0b01; pub const InputSegments: u16 = 0x0b02; pub const Parameters: u16 = 0x0b03;
    pub const TimecodeStart: u16 = 0x1501; pub const TimecodeFPS: u16 = 0x1502; pub const TimecodeDrop: u16 = 0x1503;
    pub const Choices: u16 = 0x0501; pub const Selected: u16 = 0x0f01; pub const Alternates: u16 = 0x0f02; pub const NestedSlots: u16 = 0x0c01;
    pub const ParameterDefinition: u16 = 0x4c01; pub const ConstantValue: u16 = 0x4d01; pub const Interpolation: u16 = 0x4e01; pub const PointList: u16 = 0x4e02;
    pub const PointValue: u16 = 0x1a02; pub const PointTime: u16 = 0x1a03;
    pub const EssenceDescription: u16 = 0x4701; pub const Locator: u16 = 0x2f01; pub const URLString: u16 = 0x4001;
    pub const SampleRate: u16 = 0x3001; pub const FileDescriptors: u16 = 0x3f01;
    pub const QuantizationBits: u16 = 0x3d01; pub const AudioSamplingRate: u16 = 0x3d03; pub const Channels: u16 = 0x3d07;
    pub const WaveSummary: u16 = 0x3801;
    pub const EssenceMobID: u16 = 0x2701; pub const EssenceStream: u16 = 0x2702;
    pub const EventPosition: u16 = 0x0601; pub const EventComment: u16 = 0x0602;
}

const T_RATIONAL: &str = "03010100-0000-0000-060e-2b3401040101";
const T_INT32: &str = "01010700-0000-0000-060e-2b3401040101";
const T_UINT32: &str = "01010300-0000-0000-060e-2b3401040101";
const T_INT64: &str = "01010800-0000-0000-060e-2b3401040101";

const SF_STRONG: u16 = 0x22;
const SF_STRONG_VECTOR: u16 = 0x32;
const SF_STRONG_SET: u16 = 0x3a;
const SF_WEAK: u16 = 0x02;
const SF_STREAM: u16 = 0x42;

/// A number from an indirect value (`type` AUID, bytes): Rational, integers or floats.
pub fn indirect_number(v: Option<(String, Vec<u8>)>) -> Option<f64> {
    let (t, d) = v?;
    let i32_at = |o: usize| d.get(o..o + 4).map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    if t == T_RATIONAL { let (n, q) = (i32_at(0)?, i32_at(4)?); return if q != 0 { Some(n as f64 / q as f64) } else { None }; }
    if t == T_INT32 { return i32_at(0).map(f64::from); }
    if t == T_UINT32 { return i32_at(0).map(|x| x as u32 as f64); }
    if t == T_INT64 { return Some(i64::from_le_bytes(d.get(0..8)?.try_into().ok()?) as f64); }
    if d.len() == 8 { return Some(f64::from_le_bytes(d[..8].try_into().ok()?)); }
    if d.len() == 4 { return Some(f32::from_le_bytes(d[..4].try_into().ok()?) as f64); }
    None
}

fn utf16(b: &[u8]) -> String {
    let mut u = vec![];
    for c in b.chunks_exact(2) { let x = u16::from_le_bytes([c[0], c[1]]); if x == 0 { break; } u.push(x); }
    String::from_utf16_lossy(&u)
}

/// What an object's "properties" stream holds.
struct Props { cls: String, props: HashMap<u16, Vec<u8>>, fmts: HashMap<u16, u16> }

pub struct Aaf {
    pub cfb: Cfb,
    extra: HashMap<String, String>,
    cache: RefCell<HashMap<usize, Rc<Props>>>,
}

#[derive(Clone)]
pub struct Obj<'a> { f: &'a Aaf, pub idx: usize, p: Rc<Props> }

impl Aaf {
    pub fn open(data: Vec<u8>) -> Result<Aaf> {
        let mut f = Aaf { cfb: Cfb::open(data)?, extra: HashMap::new(), cache: RefCell::new(HashMap::new()) };
        let root = f.object(0);
        let header = root.reference(p::RootHeader);
        if !header.as_ref().is_some_and(|h| h.is("Header")) { return Err(anyhow!("not an AAF file")); }
        // Classes the file defines itself (vendor extensions) find their parent here.
        let mut extra = HashMap::new();
        if let Some(meta) = root.reference(p::RootMetaDictionary) {
            for c in meta.list(p::ClassDefinitions) {
                if let (Some(id), Some(parent)) = (c.auid(p::MetaIdentification), c.auid(p::ParentClass)) { extra.insert(id, parent); }
            }
        }
        f.extra = extra;
        Ok(f)
    }
    pub fn root(&self) -> Obj<'_> { self.object(0) }

    /// The class name of a class id: the specification's, or the nearest one it derives from.
    fn class_name(&self, id: &str) -> String {
        let mut at = id.to_string();
        for _ in 0..32 {
            if let Some(k) = CLASSES.iter().find(|k| k.0 == at) { return k.1.to_string(); }
            match self.extra.get(&at) { Some(up) if *up != at => at = up.clone(), _ => break }
        }
        "Unknown".into()
    }
    fn is_a(cls: &str, name: &str) -> bool {
        let mut at = Some(cls);
        for _ in 0..32 {
            let Some(c) = at else { return false };
            if c == name { return true; }
            at = CLASSES.iter().find(|k| k.1 == c).and_then(|k| k.2);
        }
        false
    }

    fn object(&self, idx: usize) -> Obj<'_> {
        if let Some(p) = self.cache.borrow().get(&idx) { return Obj { f: self, idx, p: p.clone() }; }
        let (mut props, mut fmts) = (HashMap::new(), HashMap::new());
        if let Some(s) = self.cfb.entries[idx].children.get("properties") {
            let b = self.cfb.read(*s).unwrap_or_default();
            if b.len() >= 4 && b[0] == 0x4c {
                let n = u16::from_le_bytes([b[2], b[3]]) as usize;
                let mut at = 4 + n * 6;
                for i in 0..n {
                    if 4 + i * 6 + 6 > b.len() { break; }
                    let g = |o: usize| u16::from_le_bytes([b[4 + i * 6 + o], b[5 + i * 6 + o]]);
                    let (pid, format, size) = (g(0), g(2), g(4) as usize);
                    if at + size > b.len() { break; }
                    props.insert(pid, b[at..at + size].to_vec());
                    fmts.insert(pid, format);
                    at += size;
                }
            }
        }
        let cls = if idx == 0 { "Root".to_string() } else { self.class_name(&self.cfb.entries[idx].clsid) };
        let p = Rc::new(Props { cls, props, fmts });
        self.cache.borrow_mut().insert(idx, p.clone());
        Obj { f: self, idx, p }
    }
}

impl<'a> Obj<'a> {
    /// Whether the object is of class `name` or a subclass of it.
    pub fn is(&self, name: &str) -> bool { Aaf::is_a(&self.p.cls, name) }
    pub fn same(&self, o: &Obj) -> bool { self.idx == o.idx }
    fn raw(&self, pid: u16, size: usize) -> Option<&[u8]> { self.p.props.get(&pid).filter(|b| b.len() >= size).map(|b| b.as_slice()) }
    pub fn raw_prop(&self, pid: u16) -> Option<&[u8]> { self.p.props.get(&pid).map(|b| b.as_slice()) }
    pub fn u8(&self, pid: u16) -> Option<u8> { self.raw(pid, 1).map(|b| b[0]) }
    pub fn u16(&self, pid: u16) -> Option<u16> { self.raw(pid, 2).map(|b| u16::from_le_bytes([b[0], b[1]])) }
    pub fn u32(&self, pid: u16) -> Option<u32> { self.raw(pid, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) }
    pub fn i64(&self, pid: u16) -> Option<i64> { self.raw(pid, 8).map(|b| i64::from_le_bytes(b[..8].try_into().unwrap())) }
    pub fn bool(&self, pid: u16) -> Option<bool> { self.u8(pid).map(|v| v != 0) }
    pub fn str(&self, pid: u16) -> Option<String> { self.p.props.get(&pid).map(|b| utf16(b)) }
    pub fn rational(&self, pid: u16) -> Option<(i32, i32)> {
        self.raw(pid, 8).map(|b| (i32::from_le_bytes(b[..4].try_into().unwrap()), i32::from_le_bytes(b[4..8].try_into().unwrap())))
    }
    /// An AUID value, or the AUID a weak reference points to.
    pub fn auid(&self, pid: u16) -> Option<String> {
        let b = self.p.props.get(&pid)?;
        if self.p.fmts.get(&pid) == Some(&SF_WEAK) { return if b.len() >= 21 && b[4] == 16 { Some(auid(&b[5..21])) } else { None }; }
        if b.len() >= 16 { Some(auid(b)) } else { None }
    }
    /// A MobID value (or a weak reference to one) as hex.
    pub fn mob_id(&self, pid: u16) -> Option<String> {
        let b = self.p.props.get(&pid)?;
        let hex = |x: &[u8]| x.iter().map(|v| format!("{v:02x}")).collect::<String>();
        if self.p.fmts.get(&pid) == Some(&SF_WEAK) { return if b.len() >= 37 && b[4] == 32 { Some(hex(&b[5..37])) } else { None }; }
        if b.len() >= 32 { Some(hex(&b[..32])) } else { None }
    }
    pub fn u32s(&self, pid: u16) -> Vec<u32> {
        self.p.props.get(&pid).map(|b| b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()).unwrap_or_default()
    }
    /// A value of the AAF type "indirect": the AUID of its type and its bytes.
    pub fn indirect(&self, pid: u16) -> Option<(String, Vec<u8>)> {
        let b = self.p.props.get(&pid)?;
        if b.len() >= 17 { Some((auid(&b[1..17]), b[17..].to_vec())) } else { None }
    }

    /// The object a strong reference holds.
    pub fn reference(&self, pid: u16) -> Option<Obj<'a>> {
        let b = self.p.props.get(&pid)?;
        if self.p.fmts.get(&pid) != Some(&SF_STRONG) { return None; }
        let e = *self.f.cfb.entries[self.idx].children.get(&utf16(b))?;
        Some(self.f.object(e))
    }
    /// The objects a strong reference vector or set holds, in order.
    pub fn list(&self, pid: u16) -> Vec<Obj<'a>> {
        let (Some(b), Some(&f)) = (self.p.props.get(&pid), self.p.fmts.get(&pid)) else { return vec![] };
        if f != SF_STRONG_VECTOR && f != SF_STRONG_SET { return vec![]; }
        let name = utf16(b);
        let ent = &self.f.cfb.entries[self.idx];
        let Some(&index) = ent.children.get(&format!("{name} index")) else { return vec![] };
        let Ok(ix) = self.f.cfb.read(index) else { return vec![] };
        if ix.len() < 12 { return vec![]; }
        let u32_at = |o: usize| u32::from_le_bytes([ix[o], ix[o + 1], ix[o + 2], ix[o + 3]]);
        let count = u32_at(0) as usize;
        let mut keys = vec![];
        if f == SF_STRONG_VECTOR {
            for i in 0..count { if 12 + i * 4 + 4 > ix.len() { break; } keys.push(u32_at(12 + i * 4)); }
        } else {
            if ix.len() < 15 { return vec![]; }
            let step = 8 + ix[14] as usize;
            for i in 0..count { if 15 + i * step + 4 > ix.len() { break; } keys.push(u32_at(15 + i * step)); }
        }
        keys.into_iter().filter_map(|k| ent.children.get(&format!("{name}{{{k:x}}}")).map(|e| self.f.object(*e))).collect()
    }
    /// A data stream property's stream (a directory entry of the compound file).
    pub fn stream(&self, pid: u16) -> Option<usize> {
        let b = self.p.props.get(&pid)?;
        if self.p.fmts.get(&pid) != Some(&SF_STREAM) || b.is_empty() { return None; }
        self.f.cfb.entries[self.idx].children.get(&utf16(&b[1..])).copied()
    }
    pub fn read_stream(&self, e: usize) -> Result<Vec<u8>> { self.f.cfb.read(e) }
    pub fn stream_size(&self, e: usize) -> u64 { self.f.cfb.size(e) }
}
