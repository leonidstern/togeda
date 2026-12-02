//! Writes AAF objects into a compound file the way the AAF SDK lays them out (as Premiere Pro, Media Composer and Pro
//! Tools write them; web aaf/objectsWrite.ts): one storage per object holding a "properties" stream, strong references
//! as child storages, sets and vectors with an index stream, weak references through the "referenced properties"
//! table, and a MetaDictionary with the classes and types the file uses. Objects are given by class and property name;
//! the object model (`metamodel.rs`) says how each is stored.
use super::cfbw::{write_cfb, WEntry};
use super::metamodel::{meta, Kind, PropDef, TypeDef, ROOT_NAME};
use anyhow::{anyhow, bail, Result};
use std::collections::HashSet;

/// A property's value, as the object model's type for it wants it.
#[derive(Clone, Debug)]
pub enum V {
    /// An integer (any size, signed or not).
    I(i128),
    B(bool),
    /// A string, an enum's element name or an AUID (as text).
    S(String),
    /// Raw bytes: a fixed or variable array of bytes, or a MobID (32 bytes).
    Bytes(Vec<u8>),
    /// An array or set of values, or the keys of a weak reference set.
    List(Vec<V>),
    /// A record's members in order.
    Rec(Vec<V>),
    Obj(Box<WObj>),
    Objs(Vec<WObj>),
    /// An indirect value (a parameter's value): its type's AUID and the bytes.
    Ind(String, Vec<u8>),
    /// A stream property's bytes.
    Stream(Vec<u8>),
}
impl From<i64> for V { fn from(x: i64) -> V { V::I(x as i128) } }
impl From<u16> for V { fn from(x: u16) -> V { V::I(x as i128) } }
impl From<i32> for V { fn from(x: i32) -> V { V::I(x as i128) } }
impl From<bool> for V { fn from(x: bool) -> V { V::B(x) } }
impl From<&str> for V { fn from(x: &str) -> V { V::S(x.into()) } }
impl From<String> for V { fn from(x: String) -> V { V::S(x) } }
impl From<WObj> for V { fn from(x: WObj) -> V { V::Obj(Box::new(x)) } }
impl From<Vec<WObj>> for V { fn from(x: Vec<WObj>) -> V { V::Objs(x) } }

/// An object to write: its class name and its properties by name, in order.
#[derive(Clone, Debug)]
pub struct WObj { pub cls: String, pub props: Vec<(String, V)> }
pub fn obj(cls: &str, props: Vec<(&str, V)>) -> WObj { WObj { cls: cls.into(), props: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect() } }
/// A rational as a record value.
pub fn rat(n: i64, d: i64) -> V { V::Rec(vec![V::I(n as i128), V::I(d as i128)]) }

const SF_DATA: u16 = 0x82;
const SF_STREAM: u16 = 0x42;
const SF_STRONG: u16 = 0x22;
const SF_VECTOR: u16 = 0x32;
const SF_SET: u16 = 0x3a;
const SF_WEAK: u16 = 0x02;
const SF_WEAK_VECTOR: u16 = 0x12;
const SF_WEAK_SET: u16 = 0x1a;

// ---------- Bytes ----------

/// An AUID's 16 bytes from its string (Windows GUID layout, as AAF stores it).
pub fn auid_bytes(s: &str) -> Result<[u8; 16]> {
    let h: String = s.chars().filter(|c| *c != '-').collect();
    if h.len() != 32 || !h.bytes().all(|b| b.is_ascii_hexdigit()) { bail!("not an AUID: {s}"); }
    let b: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap()).collect();
    Ok([b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]])
}
fn utf16z(s: &str) -> Vec<u8> {
    let mut out: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    out.extend([0, 0]);
    out
}
fn le(n: i128, size: usize) -> Vec<u8> { n.to_le_bytes()[..size].to_vec() }
fn as_i(v: &V) -> Result<i128> {
    match v { V::I(i) => Ok(*i), V::B(b) => Ok(*b as i128), _ => bail!("expected a number, got {v:?}") }
}
/// Storage names as the SDK mangles them: a long property name keeps its first 8 and last 7 letters.
fn storage_name(name: &str, pid: u16) -> String {
    let c: Vec<char> = name.chars().collect();
    let n = if c.len() > 15 { format!("{}-{}", c[..8].iter().collect::<String>(), c[c.len() - 7..].iter().collect::<String>()) } else { name.to_string() };
    format!("{n}-{pid:x}")
}

// ---------- Writing ----------

#[derive(Default)]
pub struct AafWriter {
    /// "referenced properties": pid paths from the root, by first use.
    paths: Vec<String>,
    used: HashSet<String>,
    used_order: Vec<String>,
}

impl AafWriter {
    /// The whole file: `header` under the root, with its MetaDictionary.
    pub fn file(mut self, header: WObj, out: &mut impl std::io::Write) -> Result<()> {
        let head = self.storage(&header, "Header-2", vec![])?;
        let md = self.meta_dictionary()?;
        let metas = self.storage(&md, "MetaDictionary-1", vec![])?;
        let mut root = self.storage(&obj(ROOT_NAME, vec![]), "Root Entry", vec![(1, metas, "MetaDictionary-1".into()), (2, head, "Header-2".into())])?;
        let mut refs = vec![0x4c];
        refs.extend(le(self.paths.len() as i128, 2));
        refs.extend(le(self.paths.iter().map(|p| p.split('/').count() + 1).sum::<usize>() as i128, 4));
        for p in &self.paths {
            for x in p.split('/') { refs.extend(le(i128::from(u16::from_str_radix(x, 16)?), 2)); }
            refs.extend(le(0, 2));
        }
        root.children.push(WEntry::stream("referenced properties", refs));
        write_cfb(root, out)?;
        Ok(())
    }

    fn path_index(&mut self, target: &[String]) -> Result<usize> {
        let m = meta();
        let key = target.iter().map(|a| m.prop_pid.get(a).map(|p| format!("{p:x}")).ok_or_else(|| anyhow!("unknown property {a}"))).collect::<Result<Vec<_>>>()?.join("/");
        Ok(match self.paths.iter().position(|p| *p == key) { Some(i) => i, None => { self.paths.push(key); self.paths.len() - 1 } })
    }
    /// A weak reference to the object keyed `key` in its set: [index, key pid, key size] and the key.
    fn weak(&mut self, cls: &str, target: &[String], key: &V) -> Result<(Vec<u8>, Vec<u8>)> {
        let m = meta();
        let cname = m.by_auid.get(cls).ok_or_else(|| anyhow!("unknown class {cls}"))?;
        let up = m.unique_prop(cname).ok_or_else(|| anyhow!("{cname} has no unique key"))?;
        let k = self.data(m.ty(&up.ty).ok_or_else(|| anyhow!("unknown type"))?, key)?;
        let mut head = le(self.path_index(target)? as i128, 2);
        head.extend(le(up.pid as i128, 2));
        head.extend(le(k.len() as i128, 1));
        Ok((head, k))
    }

    /// `extra`: references the caller made itself (the root's).
    fn storage(&mut self, o: &WObj, name: &str, extra: Vec<(u16, WEntry, String)>) -> Result<WEntry> {
        let m = meta();
        for n in m.lineage(&o.cls) { if self.used.insert(n.clone()) { self.used_order.push(n); } }
        let props = m.all_props(&o.cls);
        let cls = m.class(&o.cls).ok_or_else(|| anyhow!("unknown AAF class {}", o.cls))?;
        let mut entries: Vec<(u16, u16, Vec<u8>)> = vec![];
        let mut children: Vec<WEntry> = vec![];
        for (pid, child, cname) in extra { entries.push((pid, SF_STRONG, utf16z(&cname))); children.push(child); }
        for (pname, value) in &o.props {
            let p = props.get(pname).ok_or_else(|| anyhow!("{} has no property {pname}", o.cls))?;
            let (pid, t) = (p.pid, m.ty(&p.ty).ok_or_else(|| anyhow!("unknown AAF type {}", p.ty))?);
            let sname = storage_name(pname, pid);
            let el_kind = |t: &TypeDef| match &t.kind { Kind::VArray { el } | Kind::Set { el } => m.ty(el).map(|e| &e.kind), _ => None };
            match (&t.kind, value) {
                (Kind::Strong { .. }, V::Obj(x)) => {
                    entries.push((pid, SF_STRONG, utf16z(&sname)));
                    children.push(self.storage(x, &sname, vec![])?);
                }
                (Kind::VArray { .. } | Kind::Set { .. }, V::Objs(items)) if matches!(el_kind(t), Some(Kind::Strong { .. })) => {
                    let set = matches!(t.kind, Kind::Set { .. });
                    entries.push((pid, if set { SF_SET } else { SF_VECTOR }, utf16z(&sname)));
                    let mut index = vec![];
                    index.extend(le(items.len() as i128, 4)); index.extend(le(items.len() as i128, 4)); index.extend(le(0xffff_ffff, 4));
                    if set {
                        let Some(Kind::Strong { cls }) = el_kind(t) else { unreachable!() };
                        let cname = m.by_auid.get(cls).ok_or_else(|| anyhow!("unknown class"))?;
                        let up = m.unique_prop(cname).ok_or_else(|| anyhow!("{cname} has no unique key"))?;
                        let ut = m.ty(&up.ty).ok_or_else(|| anyhow!("unknown type"))?;
                        let keys = items.iter().map(|it| {
                            let v = it.props.iter().find(|(k, _)| *k == up.name).map(|(_, v)| v).ok_or_else(|| anyhow!("{} has no {}", it.cls, up.name))?;
                            self.data(ut, v)
                        }).collect::<Result<Vec<_>>>()?;
                        index.extend(le(up.pid as i128, 2));
                        index.extend(le(keys.first().map_or(16, |k| k.len()) as i128, 1));
                        for (i, k) in keys.iter().enumerate() { index.extend(le(i as i128, 4)); index.extend(le(1, 4)); index.extend(k); }
                    } else {
                        for i in 0..items.len() { index.extend(le(i as i128, 4)); }
                    }
                    for (i, it) in items.iter().enumerate() { children.push(self.storage(it, &format!("{sname}{{{i:x}}}"), vec![])?); }
                    children.push(WEntry::stream(format!("{sname} index"), index));
                }
                (Kind::Weak { cls, target }, v) => {
                    let (head, key) = self.weak(cls, target, v)?;
                    entries.push((pid, SF_WEAK, [head, key].concat()));
                }
                (Kind::VArray { .. } | Kind::Set { .. }, V::List(keys)) if matches!(el_kind(t), Some(Kind::Weak { .. })) => {
                    let Some(Kind::Weak { cls, target }) = el_kind(t) else { unreachable!() };
                    let ws = keys.iter().map(|k| self.weak(cls, target, k)).collect::<Result<Vec<_>>>()?;
                    entries.push((pid, if matches!(t.kind, Kind::Set { .. }) { SF_WEAK_SET } else { SF_WEAK_VECTOR }, utf16z(&sname)));
                    let head = match ws.first() {
                        Some(w) => w.0.clone(),
                        None => {
                            let cname = m.by_auid.get(cls).ok_or_else(|| anyhow!("unknown class"))?;
                            let up = m.unique_prop(cname).ok_or_else(|| anyhow!("no unique key"))?;
                            [le(self.path_index(target)? as i128, 2), le(up.pid as i128, 2), le(16, 1)].concat()
                        }
                    };
                    let mut idx = le(keys.len() as i128, 4);
                    idx.extend(head);
                    for w in &ws { idx.extend(&w.1); }
                    children.push(WEntry::stream(format!("{sname} index"), idx));
                }
                (Kind::Stream, V::Stream(b)) => {
                    entries.push((pid, SF_STREAM, [vec![0x55], utf16z(&sname)].concat()));
                    children.push(WEntry::stream(sname, b.clone()));
                }
                (_, v) => entries.push((pid, SF_DATA, self.data(t, v)?)),
            }
        }
        let mut stream = vec![0x4c, 0x20];
        stream.extend(le(entries.len() as i128, 2));
        if entries.iter().any(|e| e.2.len() > 0xffff) { bail!("a property of {} is too big", o.cls); }
        for (pid, f, d) in &entries { stream.extend(le(*pid as i128, 2)); stream.extend(le(*f as i128, 2)); stream.extend(le(d.len() as i128, 2)); }
        for (_, _, d) in &entries { stream.extend(d); }
        if stream.len() > 0xffff * 4 { bail!("{}'s properties are too big", o.cls); }
        let mut kids = vec![WEntry::stream("properties", stream)];
        kids.extend(children);
        Ok(WEntry::storage(name, Some(auid_bytes(&cls.auid)?), kids))
    }

    /// A data property's bytes.
    fn data(&self, t: &TypeDef, v: &V) -> Result<Vec<u8>> {
        let m = meta();
        let ty = |a: &str| m.ty(a).ok_or_else(|| anyhow!("unknown AAF type {a}"));
        Ok(match &t.kind {
            Kind::Int { size, .. } => le(as_i(v)?, *size),
            Kind::Enum { base, els } => {
                let n = match v { V::S(s) => els.iter().find(|e| e.0 == *s).map(|e| e.1 as i128).ok_or_else(|| anyhow!("{s} isn't in {}", t.name))?, other => as_i(other)? };
                self.data(ty(base)?, &V::I(n))?
            }
            Kind::ExtEnum { .. } => match v { V::S(s) => auid_bytes(s)?.to_vec(), _ => bail!("an AUID is text") },
            Kind::Rename { base } => self.data(ty(base)?, v)?,
            Kind::Str { .. } => match v { V::S(s) => utf16z(s), V::List(l) => l.iter().map(|x| match x { V::S(s) => Ok(utf16z(s)), _ => bail!("names are text") }).collect::<Result<Vec<_>>>()?.concat(), _ => bail!("expected text") },
            Kind::Fixed { .. } => match v { V::Bytes(b) => b.clone(), _ => bail!("expected bytes") },
            Kind::Indirect | Kind::Opaque => match v { V::Ind(a, b) => { let mut o = vec![0x4c]; o.extend(auid_bytes(a)?); o.extend(b); o } _ => bail!("expected an indirect value") },
            Kind::VArray { el } => {
                if let V::Bytes(b) = v { return Ok(b.clone()); } // bytes (aafDataValue)
                let e = ty(el)?;
                let V::List(items) = v else { bail!("expected a list for {}", t.name) };
                if matches!(e.kind, Kind::Char) {
                    items.iter().map(|x| match x { V::S(s) => Ok(utf16z(s)), _ => bail!("names are text") }).collect::<Result<Vec<_>>>()?.concat()
                } else {
                    items.iter().map(|x| self.data(e, x)).collect::<Result<Vec<_>>>()?.concat()
                }
            }
            Kind::Set { el } => { let V::List(items) = v else { bail!("expected a list") }; items.iter().map(|x| self.data(ty(el)?, x)).collect::<Result<Vec<_>>>()?.concat() }
            Kind::Record { members } => {
                if t.name == "AUID" { return match v { V::S(s) => Ok(auid_bytes(s)?.to_vec()), _ => bail!("an AUID is text") }; }
                if t.name == "MobIDType" { return match v { V::Bytes(b) if b.len() == 32 => Ok(b.clone()), _ => bail!("a MobID is 32 bytes") }; }
                let V::Rec(vals) = v else { bail!("a {} is a record", t.name) };
                if vals.len() != members.len() { bail!("a {} has {} members", t.name, members.len()); }
                members.iter().zip(vals).map(|((_, mt), x)| self.data(ty(mt)?, x)).collect::<Result<Vec<_>>>()?.concat()
            }
            _ => bail!("can't write a {:?} ({}) as data", t.kind, t.name),
        })
    }

    // ---------- The MetaDictionary ----------

    /// The classes this file uses (with their ancestors) and the types their properties need, the classes those name included.
    fn meta_dictionary(&self) -> Result<WObj> {
        let m = meta();
        let mut classes: Vec<String> = vec![];
        let mut types: Vec<String> = vec![];
        let kind_class = |k: &Kind| match k {
            Kind::Int { .. } => "TypeDefinitionInteger", Kind::Enum { .. } => "TypeDefinitionEnumeration", Kind::Record { .. } => "TypeDefinitionRecord",
            Kind::Fixed { .. } => "TypeDefinitionFixedArray", Kind::VArray { .. } => "TypeDefinitionVariableArray", Kind::Str { .. } => "TypeDefinitionString",
            Kind::Set { .. } => "TypeDefinitionSet", Kind::Rename { .. } => "TypeDefinitionRename", Kind::Stream => "TypeDefinitionStream",
            Kind::Opaque => "TypeDefinitionOpaque", Kind::Char => "TypeDefinitionCharacter", Kind::Indirect => "TypeDefinitionIndirect",
            Kind::ExtEnum { .. } => "TypeDefinitionExtendibleEnumeration", Kind::Strong { .. } => "TypeDefinitionStrongObjectReference",
            Kind::Weak { .. } => "TypeDefinitionWeakObjectReference",
        };
        fn add_class(n: &str, classes: &mut Vec<String>, types: &mut Vec<String>, kc: &dyn Fn(&Kind) -> &'static str) {
            let m = meta();
            for x in m.lineage(n) {
                if classes.contains(&x) { continue; }
                classes.push(x.clone());
                if let Some(c) = m.class(&x) { for p in &c.props { add_type(&p.ty, classes, types, kc); } }
            }
        }
        fn add_type(a: &str, classes: &mut Vec<String>, types: &mut Vec<String>, kc: &dyn Fn(&Kind) -> &'static str) {
            let m = meta();
            if types.iter().any(|t| t == a) { return; }
            types.push(a.to_string());
            let Some(t) = m.ty(a) else { return };
            add_class(kc(&t.kind), classes, types, kc);
            match &t.kind {
                Kind::VArray { el } | Kind::Set { el } | Kind::Str { el } | Kind::Fixed { el, .. } => add_type(el, classes, types, kc),
                Kind::Enum { base, .. } | Kind::Rename { base } => add_type(base, classes, types, kc),
                Kind::Record { members } => for (_, mt) in members { add_type(mt, classes, types, kc); },
                Kind::Strong { cls } | Kind::Weak { cls, .. } => if let Some(n) = m.by_auid.get(cls) { add_class(n, classes, types, kc) },
                _ => {}
            }
        }
        for n in self.used_order.iter().filter(|n| *n != ROOT_NAME) { add_class(n, &mut classes, &mut types, &kind_class); }
        for n in ["ClassDefinition", "PropertyDefinition", "MetaDictionary"] { add_class(n, &mut classes, &mut types, &kind_class); }

        let prop = |p: &PropDef| {
            let mut v: Vec<(&str, V)> = vec![("Identification", p.auid.clone().into()), ("Name", p.name.clone().into()), ("Type", p.ty.clone().into()),
                ("IsOptional", p.optional.into()), ("LocalIdentification", p.pid.into())];
            if p.unique { v.push(("IsUniqueIdentifier", true.into())); }
            obj("PropertyDefinition", v)
        };
        let class_defs: Vec<WObj> = classes.iter().filter_map(|n| m.class(n).map(|c| (n, c))).map(|(n, c)| {
            let mut v: Vec<(&str, V)> = vec![("Identification", c.auid.clone().into()), ("Name", n.clone().into()), ("ParentClass", c.parent.clone().unwrap_or(c.auid.clone()).into())];
            if !c.props.is_empty() { v.push(("Properties", c.props.iter().map(prop).collect::<Vec<_>>().into())); }
            v.push(("IsConcrete", c.concrete.into()));
            obj("ClassDefinition", v)
        }).collect();
        let strs = |l: Vec<String>| V::List(l.into_iter().map(V::S).collect());
        let type_defs: Vec<WObj> = types.iter().filter_map(|a| m.ty(a).map(|t| (a, t))).map(|(a, t)| {
            let mut v: Vec<(&str, V)> = vec![("Identification", a.clone().into()), ("Name", t.name.clone().into())];
            match &t.kind {
                Kind::Int { size, signed } => { v.push(("Size", V::I(*size as i128))); v.push(("IsSigned", (*signed).into())); }
                Kind::Enum { base, els } => {
                    v.push(("ElementType", base.clone().into()));
                    v.push(("ElementNames", strs(els.iter().map(|e| e.0.clone()).collect())));
                    v.push(("ElementValues", V::List(els.iter().map(|e| V::I(e.1 as i128)).collect())));
                }
                Kind::ExtEnum { els } => {
                    v.push(("ElementNames", strs(els.iter().map(|e| e.0.clone()).collect())));
                    v.push(("ElementValues", strs(els.iter().map(|e| e.1.clone()).collect())));
                }
                Kind::Record { members } => {
                    v.push(("MemberTypes", strs(members.iter().map(|e| e.1.clone()).collect())));
                    v.push(("MemberNames", strs(members.iter().map(|e| e.0.clone()).collect())));
                }
                Kind::Fixed { el, count } => { v.push(("ElementType", el.clone().into())); v.push(("ElementCount", V::I(*count as i128))); }
                Kind::VArray { el } | Kind::Set { el } | Kind::Str { el } => v.push(("ElementType", el.clone().into())),
                Kind::Rename { base } => v.push(("RenamedType", base.clone().into())),
                Kind::Strong { cls } => v.push(("ReferencedType", cls.clone().into())),
                Kind::Weak { cls, target } => { v.push(("ReferencedType", cls.clone().into())); v.push(("TargetSet", strs(target.clone()))); }
                _ => {}
            }
            obj(kind_class(&t.kind), v)
        }).collect();
        Ok(obj("MetaDictionary", vec![("ClassDefinitions", class_defs.into()), ("TypeDefinitions", type_defs.into())]))
    }
}
