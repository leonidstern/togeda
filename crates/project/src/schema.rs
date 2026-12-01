//! A small zod-mini work-alike: the checks the page makes on everything a collaborator can write
//! (web/src/arrange/peer.ts). `parse` returns the value zod would, with unknown object keys
//! stripped, or `None` when the page would fall back to its default. Values are `serde_json::Value`.
use loro::LoroValue;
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
    // ---- Straight from a LoroValue: the same decisions and output as `json(v)` then `parse`, with one Value built. ----

    /// A value `json()` turns into something other than the plain JSON kinds (bytes, container ids)
    /// or into null (a non-finite float): these go through the old path.
    fn odd(v: &LoroValue) -> bool {
        match v {
            LoroValue::Binary(_) | LoroValue::Container(_) => true,
            LoroValue::Double(d) => !d.is_finite(),
            _ => false,
        }
    }
    fn lv_json(v: &LoroValue) -> Value { serde_json::to_value(v).unwrap_or(Value::Null) }

    /// `parse(Some(&json(v)))` without the intermediate Value.
    pub fn parse_lv(&self, v: Option<&LoroValue>) -> Result<Option<Value>, ()> {
        if let Some(x) = v { if Self::odd(x) { return self.parse(Some(&Self::lv_json(x))); } }
        match (self, v) {
            (S::Catch(inner, fb), _) => Ok(match inner.parse_lv(v) { Ok(x) => x, Err(()) => fb.clone() }),
            (S::Opt(_), None) => Ok(None),
            (S::Opt(inner), Some(_)) => inner.parse_lv(v),
            (S::Nullable(inner), None) if inner.optional_in() => Ok(None),
            (S::Nullable(_), Some(LoroValue::Null)) => Ok(Some(Value::Null)),
            (S::Nullable(inner), _) => inner.parse_lv(v),
            (_, None) => Err(()),
            (_, Some(x)) => self.parse_value_lv(x).map(Some),
        }
    }
    fn parse_value_lv(&self, v: &LoroValue) -> Result<Value, ()> {
        if Self::odd(v) { return self.parse_value(&Self::lv_json(v)); }
        match self {
            S::Opt(_) | S::Nullable(_) | S::Catch(..) => self.parse_lv(Some(v)).map(|o| o.unwrap_or(Value::Null)),
            S::Any => Ok(Self::lv_json(v)),
            S::Str { max, re } => match v {
                LoroValue::String(s) => {
                    let s: &str = s;
                    if max.map_or(true, |m| s.encode_utf16().count() <= m) && re.map_or(true, |f| f(s)) { Ok(Value::String(s.to_string())) } else { Err(()) }
                }
                _ => Err(()),
            },
            S::Num { gte, gt, lte, lt, int } => {
                let f = match v { LoroValue::Double(d) => *d, LoroValue::I64(i) => *i as f64, _ => return Err(()) };
                if *int && f.fract() != 0.0 { return Err(()); }
                if gte.is_some_and(|x| f < x) || gt.is_some_and(|x| f <= x) || lte.is_some_and(|x| f > x) || lt.is_some_and(|x| f >= x) { return Err(()); }
                Ok(Self::lv_json(v))
            }
            S::Bool => match v { LoroValue::Bool(b) => Ok(Value::Bool(*b)), _ => Err(()) },
            S::Obj(fields) => {
                let LoroValue::Map(m) = v else { return Err(()) };
                let mut out = Map::new();
                for (k, s) in fields {
                    if let Some(x) = s.parse_lv(m.get(*k))? { out.insert((*k).to_string(), x); }
                }
                Ok(Value::Object(out))
            }
            S::Arr { item, min, max } => {
                let LoroValue::List(a) = v else { return Err(()) };
                if a.len() < *min || a.len() > *max { return Err(()); }
                a.iter().map(|x| item.parse_value_lv(x)).collect::<Result<Vec<_>, _>>().map(Value::Array)
            }
            S::Tuple(items) => {
                let LoroValue::List(a) = v else { return Err(()) };
                let required = items.iter().rposition(|s| !matches!(s, S::Opt(_))).map_or(0, |i| i + 1);
                if a.len() > items.len() || a.len() < required { return Err(()); }
                let mut out = vec![];
                for (i, s) in items.iter().enumerate() {
                    match s.parse_lv(a.get(i))? { Some(x) => out.push(x), None => break }
                }
                Ok(Value::Array(out))
            }
            S::Rec(s) => {
                let LoroValue::Map(m) = v else { return Err(()) };
                let mut out = Map::new();
                for (k, x) in m.iter() { out.insert(k.clone(), s.parse_value_lv(x)?); }
                Ok(Value::Object(out))
            }
            S::Enum(names) => match v { LoroValue::String(s) if names.contains(&s.as_str()) => Ok(Value::String(s.to_string())), _ => Err(()) },
            S::Union(opts) => opts.iter().find_map(|s| s.parse_value_lv(v).ok()).ok_or(()),
            // Rare and cheap: the old path.
            S::Lit(_) => self.parse_value(&Self::lv_json(v)),
            S::Disc(tag, opts) => {
                let LoroValue::Map(m) = v else { return Err(()) };
                let Some(LoroValue::String(t)) = m.get(*tag) else { return self.parse_value(&Self::lv_json(v)) };
                let t: &str = t;
                let (_, s) = opts.iter().find(|(n, _)| *n == t).ok_or(())?;
                let mut out = match s.parse_value_lv(v)? { Value::Object(o) => o, _ => return Err(()) };
                out.insert((*tag).to_string(), Value::String(t.to_string()));
                Ok(Value::Object(out))
            }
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

/// `or` straight from a LoroValue: `or(s, Some(&json(v)))`, where null and non-finite floats give None.
pub fn or_lv(s: &S, v: Option<&LoroValue>) -> Option<Value> {
    match v { None | Some(LoroValue::Null) => None, Some(LoroValue::Double(d)) if !d.is_finite() => None, _ => s.parse_lv(v).ok().flatten() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lv(v: &Value) -> LoroValue {
        match v {
            Value::Null => LoroValue::Null,
            Value::Bool(b) => LoroValue::Bool(*b),
            Value::Number(n) => match n.as_i64() { Some(i) if !n.to_string().contains('.') => LoroValue::I64(i), _ => LoroValue::Double(n.as_f64().unwrap()) },
            Value::String(s) => LoroValue::from(s.as_str()),
            Value::Array(a) => LoroValue::from(a.iter().map(lv).collect::<Vec<_>>()),
            Value::Object(m) => LoroValue::from(m.iter().map(|(k, x)| (k.clone(), lv(x))).collect::<HashMap<_, _>>()),
        }
    }
    fn old(s: &S, v: &LoroValue) -> Option<Value> {
        match v { LoroValue::Null => None, x => or(s, Some(&serde_json::to_value(x).unwrap_or(Value::Null))) }
    }
    fn check(s: &S, v: &LoroValue) {
        let (a, b) = (old(s, v), or_lv(s, Some(v)));
        assert_eq!(a, b, "or differs for {v:?}");
        let j = serde_json::to_value(v).unwrap_or(Value::Null);
        let (a, b) = (s.parse(Some(&j)), s.parse_lv(Some(v)));
        assert_eq!(a, b, "parse differs for {v:?}");
        // Same number kind (int or float), not just the same value.
        fn kinds(v: &Value, out: &mut String) {
            match v {
                Value::Number(n) => out.push_str(if n.is_f64() { "f" } else if n.is_i64() { "i" } else { "u" }),
                Value::Array(a) => a.iter().for_each(|x| kinds(x, out)),
                Value::Object(m) => m.iter().for_each(|(k, x)| { out.push_str(k); kinds(x, out) }),
                _ => out.push('.'),
            }
        }
        let (mut ka, mut kb) = (String::new(), String::new());
        if let Ok(Some(x)) = s.parse(Some(&j)) { kinds(&x, &mut ka); }
        if let Ok(Some(x)) = s.parse_lv(Some(v)) { kinds(&x, &mut kb); }
        assert_eq!(ka, kb, "number kinds differ for {v:?}");
    }

    #[test]
    fn lv_matches_value_path() {
        let schemas: Vec<S> = vec![
            S::Any, str_(), str_max(3), str_re(is_sha), num(), int(), num_r(Some(0.0), Some(1.0)), num_gt(0.0), int_r(Some(0.0), Some(4.0)),
            S::Num { gte: None, gt: None, lte: None, lt: Some(10.0), int: true }, S::Bool,
            nullable(num()), opt(num()), nullable(opt(num())), catch(num(), Some(Value::from(7))), catch(opt(str_()), None),
            S::Obj(vec![("a", num()), ("b", opt(str_())), ("c", catch(opt(S::Enum(&["x", "y"])), None)), ("d", nullable(int()))]),
            arr(num(), 3), arr_min(str_(), 1, 2), S::Tuple(vec![num(), num(), opt(num())]), S::Tuple(vec![str_(), opt(int())]),
            rec(num()), S::Enum(&["lin", "eqp"]), S::Union(vec![S::Enum(&["lin", "eqp"]), num_r(Some(-1.0), Some(1.0))]),
            lits(&[1, 2]), S::Lit(vec![Value::from("a"), Value::Null]),
            S::Disc("k", vec![("a", S::Obj(vec![("x", num())])), ("b", S::Obj(vec![("y", opt(str_()))]))]),
            arr(S::Obj(vec![("id", str_()), ("steps", opt(int_r(Some(2.0), Some(9.0))))]), 5),
        ];
        let mut vals: Vec<LoroValue> = vec![
            LoroValue::Null, LoroValue::Bool(true), LoroValue::Double(f64::NAN), LoroValue::Double(f64::INFINITY),
            LoroValue::Double(0.5), LoroValue::Double(2.0), LoroValue::Double(-0.0), LoroValue::I64(0), LoroValue::I64(3), LoroValue::I64(-1),
            LoroValue::I64(i64::MAX), LoroValue::I64(1), LoroValue::from("a"), LoroValue::from("abcd"), LoroValue::from("x"), LoroValue::from("lin"),
            LoroValue::from("a".repeat(64).as_str()), LoroValue::from("\u{1F600}\u{1F600}"),
            LoroValue::Binary(vec![1u8, 2].into()),
            LoroValue::Container(loro::ContainerID::new_root("r", loro::ContainerType::Map)),
        ];
        for j in [
            serde_json::json!([]), serde_json::json!([1, 2.5, 3]), serde_json::json!([1, 2, 3, 4]), serde_json::json!(["a", "b"]), serde_json::json!(["a"]),
            serde_json::json!([1, 2]), serde_json::json!([1, 2, 3]), serde_json::json!([1, 2, null]), serde_json::json!(["s", 2]), serde_json::json!(["s", 2.5]),
            serde_json::json!({}), serde_json::json!({"a": 1}), serde_json::json!({"a": 1.5, "b": "q", "z": 1}), serde_json::json!({"a": 1, "b": null}),
            serde_json::json!({"a": 1, "c": "x", "d": null}), serde_json::json!({"a": 1, "c": "bad", "d": 2}), serde_json::json!({"a": "no"}),
            serde_json::json!({"k": "a", "x": 1, "q": 5}), serde_json::json!({"k": "b", "y": "s"}), serde_json::json!({"k": "b", "y": 3}),
            serde_json::json!({"k": "c"}), serde_json::json!({"k": 3}), serde_json::json!({"x": 1}),
            serde_json::json!([{"id": "a", "steps": 3}, {"id": "b"}]), serde_json::json!([{"id": "a", "steps": 1}]), serde_json::json!([{"id": 1}]),
            serde_json::json!({"p": 1, "q": 2.5}), serde_json::json!({"p": 1, "q": "z"}),
        ] { vals.push(lv(&j)); }
        // A map and a list holding the odd kinds.
        vals.push(LoroValue::from(vec![LoroValue::Double(f64::NAN), LoroValue::I64(1)]));
        vals.push(LoroValue::from(HashMap::from([("a".to_string(), LoroValue::Double(f64::NAN))])));
        vals.push(LoroValue::from(HashMap::from([("a".to_string(), LoroValue::I64(1)), ("b".to_string(), LoroValue::Binary(vec![1u8].into()))])));
        for s in &schemas { for v in &vals { check(s, v); } }
        for s in &schemas { assert_eq!(or(s, None), or_lv(s, None)); }
        // The real page schemas on the same values.
        let p = &*crate::peer::PEER;
        for s in [&p.span, &p.fades, &p.warp, &p.lane, &p.thread, &p.frames, &p.marker, &p.knobs, &p.param_info] { for v in &vals { check(s, v); } }
    }
}
