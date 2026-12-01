//! The AAF object model's classes and types (AAF Object Specification v1.1) for the MetaDictionary an AAF file
//! carries (web aaf/metamodel.ts; `write.rs` writes the ones it uses). The tables are `metamodel.json`, generated
//! from the tables in pyaaf2:
//!
//!   pyaaf2 (https://github.com/markreidvfx/pyaaf2), MIT License, Copyright (c) 2017 Mark Reid. Permission is hereby
//!   granted, free of charge, to any person obtaining a copy of this software and associated documentation files
//!   (the "Software"), to deal in the Software without restriction, including without limitation the rights to use,
//!   copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
//!   to whom the Software is furnished to do so, subject to the following conditions: The above copyright notice and
//!   this permission notice shall be included in all copies or substantial portions of the Software. THE SOFTWARE IS
//!   PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

/// A property: name, AUID, local id (pid), type AUID, optional, unique key.
#[derive(Clone, Debug)]
pub struct PropDef { pub name: String, pub auid: String, pub pid: u16, pub ty: String, pub optional: bool, pub unique: bool }
/// A class: AUID, parent AUID (None at the root), concrete, its own properties.
#[derive(Clone, Debug)]
pub struct ClassDef { pub auid: String, pub parent: Option<String>, pub concrete: bool, pub props: Vec<PropDef> }

#[derive(Clone, Debug)]
pub enum Kind {
    Int { size: usize, signed: bool },
    Enum { base: String, els: Vec<(String, i64)> },
    Record { members: Vec<(String, String)> },
    Fixed { el: String, count: usize },
    VArray { el: String },
    Str { el: String },
    Set { el: String },
    Rename { base: String },
    Stream,
    Opaque,
    Char,
    Indirect,
    ExtEnum { els: Vec<(String, String)> },
    Strong { cls: String },
    Weak { cls: String, target: Vec<String> },
}
#[derive(Clone, Debug)]
pub struct TypeDef { pub name: String, pub kind: Kind }

pub struct Meta {
    /// Classes in the table's order, with the root's.
    pub classes: Vec<(String, ClassDef)>,
    pub class_ix: HashMap<String, usize>,
    pub by_auid: HashMap<String, String>,
    pub types: HashMap<String, TypeDef>,
    /// Every property's local id by its AUID.
    pub prop_pid: HashMap<String, u16>,
}

pub const ROOT_NAME: &str = "Root";

fn s(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }

fn parse_type(v: &Value) -> TypeDef {
    let name = s(&v["name"]);
    let strs = |k: &str| -> Vec<String> { v[k].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default() };
    let pairs = |k: &str| -> Vec<(String, String)> { v[k].as_array().map(|a| a.iter().map(|m| (s(&m[0]), s(&m[1]))).collect()).unwrap_or_default() };
    let kind = match v["k"].as_str().unwrap_or("") {
        "int" => Kind::Int { size: v["size"].as_u64().unwrap_or(1) as usize, signed: v["signed"].as_bool().unwrap_or(false) },
        "enum" => Kind::Enum { base: s(&v["base"]), els: v["els"].as_array().map(|a| a.iter().map(|e| (s(&e[0]), e[1].as_i64().unwrap_or(0))).collect()).unwrap_or_default() },
        "record" => Kind::Record { members: pairs("members") },
        "fixed" => Kind::Fixed { el: s(&v["el"]), count: v["count"].as_u64().unwrap_or(0) as usize },
        "varray" => Kind::VArray { el: s(&v["el"]) },
        "string" => Kind::Str { el: s(&v["el"]) },
        "set" => Kind::Set { el: s(&v["el"]) },
        "rename" => Kind::Rename { base: s(&v["base"]) },
        "stream" => Kind::Stream,
        "opaque" => Kind::Opaque,
        "char" => Kind::Char,
        "indirect" => Kind::Indirect,
        "extenum" => Kind::ExtEnum { els: pairs("els") },
        "strong" => Kind::Strong { cls: s(&v["cls"]) },
        "weak" => Kind::Weak { cls: s(&v["cls"]), target: strs("target") },
        other => panic!("metamodel.json: unknown type kind {other}"),
    };
    TypeDef { name, kind }
}

fn load() -> Meta {
    let j: Value = serde_json::from_str(include_str!("metamodel.json")).expect("metamodel.json");
    let mut classes: Vec<(String, ClassDef)> = vec![];
    // Properties without a fixed pid (later additions to the model) get one from the top down, as the SDK does.
    let mut dynamic: u32 = 0xffff;
    for c in j["classes"].as_array().unwrap() {
        let (name, d) = (s(&c[0]), &c[1]);
        let props = d[3].as_array().unwrap().iter().map(|p| {
            let pid = match p[2].as_u64() { Some(x) => x as u16, None => { let x = dynamic; dynamic -= 1; x as u16 } };
            PropDef { name: s(&p[0]), auid: s(&p[1]), pid, ty: s(&p[3]), optional: p[4].as_bool().unwrap_or(false), unique: p[5].as_bool().unwrap_or(false) }
        }).collect();
        classes.push((name, ClassDef { auid: s(&d[0]), parent: d[1].as_str().map(str::to_string), concrete: d[2].as_bool().unwrap_or(false), props }));
    }
    // The file's root: its MetaDictionary and its Header.
    let root_prop = |name: &str, auid: &str, pid: u16, ty: &str| PropDef { name: name.into(), auid: auid.into(), pid, ty: ty.into(), optional: false, unique: false };
    classes.push((ROOT_NAME.into(), ClassDef { auid: "b3b398a5-1c90-11d4-8053-080036210804".into(), parent: None, concrete: true, props: vec![
        root_prop("MetaDictionary", "0d010301-0101-0100-060e-2b3401010102", 0x0001, "05022700-0000-0000-060e-2b3401040101"),
        root_prop("Header", "0d010301-0102-0100-060e-2b3401010102", 0x0002, "05022800-0000-0000-060e-2b3401040101"),
    ] }));
    let class_ix = classes.iter().enumerate().map(|(i, (n, _))| (n.clone(), i)).collect();
    let by_auid = classes.iter().map(|(n, c)| (c.auid.clone(), n.clone())).collect();
    let prop_pid = classes.iter().flat_map(|(_, c)| c.props.iter().map(|p| (p.auid.clone(), p.pid))).collect();
    let types = j["types"].as_array().unwrap().iter().map(|t| (s(&t[0]), parse_type(&t[1]))).collect();
    Meta { classes, class_ix, by_auid, types, prop_pid }
}

pub fn meta() -> &'static Meta {
    static M: OnceLock<Meta> = OnceLock::new();
    M.get_or_init(load)
}

impl Meta {
    pub fn class(&self, name: &str) -> Option<&ClassDef> { self.class_ix.get(name).map(|&i| &self.classes[i].1) }
    pub fn ty(&self, auid: &str) -> Option<&TypeDef> { self.types.get(auid) }
    /// A class and its ancestors, the class first.
    pub fn lineage(&self, name: &str) -> Vec<String> {
        let mut out = vec![name.to_string()];
        let mut c = self.class(name);
        while let Some(cd) = c {
            match &cd.parent {
                Some(p) if *p != cd.auid => { let Some(pn) = self.by_auid.get(p) else { break }; out.push(pn.clone()); c = self.class(pn); }
                _ => break,
            }
        }
        out
    }
    /// All of a class's properties, its own over its ancestors', by name.
    pub fn all_props(&self, name: &str) -> HashMap<String, &PropDef> {
        let mut m: HashMap<String, &PropDef> = HashMap::new();
        for n in self.lineage(name) { if let Some(c) = self.class(&n) { for p in &c.props { m.entry(p.name.clone()).or_insert(p); } } }
        m
    }
    /// The property a class's objects are keyed by in a set.
    pub fn unique_prop(&self, cls: &str) -> Option<&PropDef> {
        let props = self.all_props(cls);
        let mut ps: Vec<&&PropDef> = props.values().filter(|p| p.unique).collect();
        ps.sort_by_key(|p| p.pid);
        ps.first().map(|p| **p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_tables_load_and_link() {
        let m = meta();
        assert!(m.classes.len() > 100 && m.types.len() > 100);
        assert_eq!(m.lineage("SourceClip").first().map(String::as_str), Some("SourceClip"));
        assert!(m.lineage("SourceClip").contains(&"Component".to_string()));
        assert_eq!(m.unique_prop("MasterMob").map(|p| p.name.as_str()), Some("MobID"));
        assert_eq!(m.unique_prop("DataDefinition").map(|p| p.name.as_str()), Some("Identification"));
        assert!(m.all_props("CompositionMob").contains_key("Slots"));
    }
}
