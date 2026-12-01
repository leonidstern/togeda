//! A small zod-mini work-alike: the checks the page makes on everything a collaborator can write
//! (web/src/arrange/peer.ts). `parse` returns the value zod would, with unknown object keys
//! stripped, or `None` when the page would fall back to its default. Values are `serde_json::Value`.
use serde_json::{Map, Value};

#[derive(Clone)]
pub enum S {
    Any,
    Str { max: Option<usize>, re: Option<fn(&str) -> bool> },
    Num { gte: Option<f64>, gt: Option<f64>, lte: Option<f64>, lt: Option<f64>, int: bool },
    Bool,
    Nullable(Box<S>),
    /// A key that may be missing (null is not accepted).
    Opt(Box<S>),
    /// On failure: the fallback (`None` means "undefined", the key is left out).
    Catch(Box<S>, Option<Value>),
    Obj(Vec<(&'static str, S)>),
    Arr { item: Box<S>, min: usize, max: usize },
    /// Fixed length; trailing `Opt` items may be missing.
    Tuple(Vec<S>),
    Rec(Box<S>),
    Enum(&'static [&'static str]),
    Union(Vec<S>),
    /// One of these literal values.
    Lit(Vec<Value>),
    /// An object with a `k` tag picking its schema.
    Disc(&'static str, Vec<(&'static str, S)>),
}

pub fn str_() -> S { S::Str { max: None, re: None } }
pub fn str_max(n: usize) -> S { S::Str { max: Some(n), re: None } }
pub fn str_re(re: fn(&str) -> bool) -> S { S::Str { max: None, re: Some(re) } }
pub fn num() -> S { S::Num { gte: None, gt: None, lte: None, lt: None, int: false } }
pub fn int() -> S { S::Num { gte: None, gt: None, lte: None, lt: None, int: true } }
pub fn num_r(gte: Option<f64>, lte: Option<f64>) -> S { S::Num { gte, gt: None, lte, lt: None, int: false } }
pub fn num_gt(gt: f64) -> S { S::Num { gte: None, gt: Some(gt), lte: None, lt: None, int: false } }
pub fn int_r(gte: Option<f64>, lte: Option<f64>) -> S { S::Num { gte, gt: None, lte, lt: None, int: true } }
pub fn opt(s: S) -> S { S::Opt(Box::new(s)) }
pub fn nullable(s: S) -> S { S::Nullable(Box::new(s)) }
pub fn catch(s: S, fallback: Option<Value>) -> S { S::Catch(Box::new(s), fallback) }
pub fn arr(item: S, max: usize) -> S { S::Arr { item: Box::new(item), min: 0, max } }
pub fn arr_min(item: S, min: usize, max: usize) -> S { S::Arr { item: Box::new(item), min, max } }
pub fn rec(s: S) -> S { S::Rec(Box::new(s)) }
pub fn lits(v: &[i64]) -> S { S::Lit(v.iter().map(|x| Value::from(*x)).collect()) }

pub fn is_sha(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) }

fn is_num(v: &Value) -> Option<f64> {
    match v { Value::Number(n) => n.as_f64().filter(|f| f.is_finite()), _ => None }
}

impl S {
    fn optional_in(&self) -> bool {
        match self { S::Opt(_) | S::Catch(..) => true, S::Nullable(x) => x.optional_in(), _ => false }
    }
    /// `Ok(None)` is "undefined" (a missing optional); `Err` is a failed check.
    pub fn parse(&self, v: Option<&Value>) -> Result<Option<Value>, ()> {
        match (self, v) {
            (S::Catch(inner, fb), _) => Ok(match inner.parse(v) { Ok(x) => x, Err(()) => fb.clone() }),
            (S::Opt(_), None) => Ok(None),
            (S::Opt(inner), Some(_)) => inner.parse(v),
            (S::Nullable(inner), None) if inner.optional_in() => Ok(None),
            (S::Nullable(_), Some(Value::Null)) => Ok(Some(Value::Null)),
            (S::Nullable(inner), _) => inner.parse(v),
            (_, None) => Err(()),
            (_, Some(x)) => self.parse_value(x).map(Some),
        }
    }
    fn parse_value(&self, v: &Value) -> Result<Value, ()> {
        match self {
            S::Opt(_) | S::Nullable(_) | S::Catch(..) => self.parse(Some(v)).map(|o| o.unwrap_or(Value::Null)),
            S::Any => Ok(v.clone()),
            S::Str { max, re } => match v {
                Value::String(s) if max.map_or(true, |m| s.encode_utf16().count() <= m) && re.map_or(true, |f| f(s)) => Ok(v.clone()),
                _ => Err(()),
            },
            S::Num { gte, gt, lte, lt, int } => {
                let f = is_num(v).ok_or(())?;
                if *int && f.fract() != 0.0 { return Err(()); }
                if gte.is_some_and(|x| f < x) || gt.is_some_and(|x| f <= x) || lte.is_some_and(|x| f > x) || lt.is_some_and(|x| f >= x) { return Err(()); }
                Ok(v.clone())
            }
            S::Bool => if v.is_boolean() { Ok(v.clone()) } else { Err(()) },
            S::Obj(fields) => {
                let m = v.as_object().ok_or(())?;
                let mut out = Map::new();
                for (k, s) in fields {
                    if let Some(x) = s.parse(m.get(*k))? { out.insert((*k).to_string(), x); }
                }
                Ok(Value::Object(out))
            }
            S::Arr { item, min, max } => {
                let a = v.as_array().ok_or(())?;
                if a.len() < *min || a.len() > *max { return Err(()); }
                a.iter().map(|x| item.parse_value(x)).collect::<Result<Vec<_>, _>>().map(Value::Array)
            }
            S::Tuple(items) => {
                let a = v.as_array().ok_or(())?;
                let required = items.iter().rposition(|s| !matches!(s, S::Opt(_))).map_or(0, |i| i + 1);
                if a.len() > items.len() || a.len() < required { return Err(()); }
                let mut out = vec![];
                for (i, s) in items.iter().enumerate() {
                    match s.parse(a.get(i))? { Some(x) => out.push(x), None => break }
                }
                Ok(Value::Array(out))
            }
            S::Rec(s) => {
                let m = v.as_object().ok_or(())?;
                let mut out = Map::new();
                for (k, x) in m { out.insert(k.clone(), s.parse_value(x)?); }
                Ok(Value::Object(out))
            }
            S::Enum(names) => match v { Value::String(s) if names.contains(&s.as_str()) => Ok(v.clone()), _ => Err(()) },
            S::Union(opts) => opts.iter().find_map(|s| s.parse_value(v).ok()).ok_or(()),
            S::Lit(vals) => if vals.iter().any(|x| same(x, v)) { Ok(v.clone()) } else { Err(()) },
            S::Disc(tag, opts) => {
                let m = v.as_object().ok_or(())?;
                let t = m.get(*tag).and_then(Value::as_str).ok_or(())?;
                let (_, s) = opts.iter().find(|(n, _)| *n == t).ok_or(())?;
                let mut out = match s.parse_value(v)? { Value::Object(o) => o, _ => return Err(()) };
                out.insert((*tag).to_string(), Value::String(t.to_string()));
                Ok(Value::Object(out))
            }
        }
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) { (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(), _ => a == b }
}

/// zod's `or`: the value if it matches, else the fallback.
pub fn or(s: &S, v: Option<&Value>) -> Option<Value> {
    match v { None | Some(Value::Null) => None, _ => s.parse(v).ok().flatten() }
}
