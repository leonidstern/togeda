//! An ordered JSON value, written the way `JSON.stringify` writes it (keys in the order given, numbers without a
//! trailing ".0"). serde_json's own map sorts keys; the Node CLI's answers keep the order they were built in.
use serde_json::Value;
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

pub fn s(x: impl Into<String>) -> J { J::Str(x.into()) }
pub fn n(x: f64) -> J { J::Num(x) }
pub fn arr(x: Vec<J>) -> J { J::Arr(x) }
pub fn obj(x: Vec<(&str, J)>) -> J { J::Obj(x.into_iter().map(|(k, v)| (k.to_string(), v)).collect()) }

/// A number as JavaScript writes it.
pub fn num(x: f64) -> String {
    if !x.is_finite() { return "null".into(); }
    if x == 0.0 { return "0".into(); }
    if x.fract() == 0.0 && x.abs() < 1e21 { return format!("{}", x as i128); }
    let mut b = serde_json::Number::from_f64(x).map(|n| n.to_string()).unwrap_or_else(|| "null".into());
    // serde writes 1e-7 as "1e-7"; JS too. A "+" in an exponent is JS's: 1e+21.
    if let Some(p) = b.find('e') { if !b[p + 1..].starts_with('-') && !b[p + 1..].starts_with('+') { b.insert(p + 1, '+'); } }
    b
}

pub fn quote(t: &str, out: &mut String) {
    out.push('"');
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl J {
    pub fn compact(&self) -> String { let mut o = String::new(); self.write(&mut o, None, 0); o }
    /// `JSON.stringify(v, null, 2)`.
    pub fn pretty(&self) -> String { let mut o = String::new(); self.write(&mut o, Some(2), 0); o }
    /// `JSON.stringify(v, null, n)`.
    pub fn pretty_n(&self, n: usize) -> String { let mut o = String::new(); self.write(&mut o, Some(n), 0); o }
    fn write(&self, o: &mut String, ind: Option<usize>, depth: usize) {
        let nl = |o: &mut String, d: usize| { if let Some(i) = ind { o.push('\n'); for _ in 0..i * d { o.push(' '); } } };
        match self {
            J::Null => o.push_str("null"),
            J::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            J::Num(x) => o.push_str(&num(*x)),
            J::Str(t) => quote(t, o),
            J::Arr(a) if a.is_empty() => o.push_str("[]"),
            J::Arr(a) => {
                o.push('[');
                for (i, x) in a.iter().enumerate() { if i > 0 { o.push(','); } nl(o, depth + 1); x.write(o, ind, depth + 1); }
                nl(o, depth); o.push(']');
            }
            J::Obj(a) if a.is_empty() => o.push_str("{}"),
            J::Obj(a) => {
                o.push('{');
                for (i, (k, x)) in a.iter().enumerate() {
                    if i > 0 { o.push(','); }
                    nl(o, depth + 1); quote(k, o); o.push(':'); if ind.is_some() { o.push(' '); } x.write(o, ind, depth + 1);
                }
                nl(o, depth); o.push('}');
            }
        }
    }
    pub fn get(&self, k: &str) -> Option<&J> { if let J::Obj(a) = self { a.iter().find(|(x, _)| x == k).map(|(_, v)| v) } else { None } }
    pub fn from_value(v: &Value) -> J {
        match v {
            Value::Null => J::Null, Value::Bool(b) => J::Bool(*b),
            Value::Number(x) => J::Num(x.as_f64().unwrap_or(0.0)), Value::String(t) => J::Str(t.clone()),
            Value::Array(a) => J::Arr(a.iter().map(J::from_value).collect()),
            Value::Object(m) => J::Obj(m.iter().map(|(k, v)| (k.clone(), J::from_value(v))).collect()),
        }
    }
}

/// Object keys in the order JSON.parse gives them (integer keys ascending first, then the rest as written), which
/// serde_json's sorted map loses: `keys_at(&["parts"])` lists the keys of the object at that path.
pub struct JsKeys(KeyTree);
enum KeyTree { Leaf, Obj(Vec<(String, KeyTree)>) }
impl<'de> serde::Deserialize<'de> for KeyTree {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = KeyTree;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("JSON") }
            fn visit_bool<E>(self, _: bool) -> std::result::Result<KeyTree, E> { Ok(KeyTree::Leaf) }
            fn visit_i64<E>(self, _: i64) -> std::result::Result<KeyTree, E> { Ok(KeyTree::Leaf) }
            fn visit_u64<E>(self, _: u64) -> std::result::Result<KeyTree, E> { Ok(KeyTree::Leaf) }
            fn visit_f64<E>(self, _: f64) -> std::result::Result<KeyTree, E> { Ok(KeyTree::Leaf) }
            fn visit_str<E>(self, _: &str) -> std::result::Result<KeyTree, E> { Ok(KeyTree::Leaf) }
            fn visit_unit<E>(self) -> std::result::Result<KeyTree, E> { Ok(KeyTree::Leaf) }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut s: A) -> std::result::Result<KeyTree, A::Error> {
                while s.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(KeyTree::Leaf)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> std::result::Result<KeyTree, A::Error> {
                let mut v: Vec<(String, KeyTree)> = vec![];
                while let Some((k, x)) = m.next_entry::<String, KeyTree>()? { match v.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = x, None => v.push((k, x)) } }
                Ok(KeyTree::Obj(v))
            }
        }
        d.deserialize_any(V)
    }
}
impl JsKeys {
    pub fn parse(text: &str) -> JsKeys { JsKeys(serde_json::from_str(text).unwrap_or(KeyTree::Leaf)) }
    pub fn keys_at(&self, path: &[&str]) -> Vec<String> {
        let mut t = &self.0;
        for p in path {
            t = match t { KeyTree::Obj(v) => match v.iter().find(|e| e.0 == *p) { Some(e) => &e.1, None => return vec![] }, _ => return vec![] };
        }
        let KeyTree::Obj(v) = t else { return vec![] };
        let index = |k: &str| (k == "0" || (!k.starts_with('0') && !k.is_empty() && k.len() <= 10 && k.bytes().all(|c| c.is_ascii_digit()))).then(|| k.parse::<u64>().ok()).flatten().filter(|n| *n < u32::MAX as u64);
        let mut ints: Vec<(u64, String)> = v.iter().filter_map(|e| index(&e.0).map(|n| (n, e.0.clone()))).collect();
        ints.sort();
        ints.into_iter().map(|e| e.1).chain(v.iter().filter(|e| index(&e.0).is_none()).map(|e| e.0.clone())).collect()
    }
}
/// The entries of an object in JSON.parse's order (keys from `order`, any it doesn't name after them).
pub fn in_order<'a>(m: &'a serde_json::Map<String, Value>, order: &[String]) -> Vec<(&'a String, &'a Value)> {
    let mut out: Vec<(&String, &Value)> = order.iter().filter_map(|k| m.get_key_value(k)).collect();
    for e in m { if !order.contains(e.0) { out.push(e); } }
    out
}
