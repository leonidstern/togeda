//! `JSON.parse` into the ordered value `J`: object keys in JSON.parse's order (integer keys ascending first, a repeated
//! key keeps its first place with the last value), so a line read and written again keeps its shape.
use crate::json::J;

/// None when the text isn't JSON.
pub fn parse_ordered(text: &str) -> Option<J> {
    let mut p = P { b: text.as_bytes(), i: 0, depth: 0 };
    let v = p.value()?;
    p.ws();
    (p.i == p.b.len()).then_some(v)
}

struct P<'a> { b: &'a [u8], i: usize, depth: usize }

/// Nesting past this is refused (JSON.parse too has a limit, its stack's): a deep body must not overflow ours.
const MAX_DEPTH: usize = 512;

/// The JSON number grammar: -?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?
fn json_number(t: &[u8]) -> bool {
    let mut i = 0;
    if t.get(i) == Some(&b'-') { i += 1; }
    match t.get(i) { Some(b'0') => i += 1, Some(b'1'..=b'9') => { while t.get(i).is_some_and(u8::is_ascii_digit) { i += 1; } } _ => return false }
    if t.get(i) == Some(&b'.') { i += 1; let s = i; while t.get(i).is_some_and(u8::is_ascii_digit) { i += 1; } if i == s { return false; } }
    if matches!(t.get(i), Some(b'e' | b'E')) { i += 1; if matches!(t.get(i), Some(b'+' | b'-')) { i += 1; } let s = i; while t.get(i).is_some_and(u8::is_ascii_digit) { i += 1; } if i == s { return false; } }
    i == t.len()
}

fn index(k: &str) -> Option<u64> {
    (k == "0" || (!k.starts_with('0') && !k.is_empty() && k.len() <= 10 && k.bytes().all(|c| c.is_ascii_digit()))).then(|| k.parse::<u64>().ok()).flatten().filter(|n| *n < u32::MAX as u64)
}

impl P<'_> {
    fn ws(&mut self) { while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') { self.i += 1; } }
    fn lit(&mut self, w: &str, v: J) -> Option<J> { if self.b[self.i..].starts_with(w.as_bytes()) { self.i += w.len(); Some(v) } else { None } }
    fn string(&mut self) -> Option<String> {
        // serde_json reads the string itself (escapes, surrogates): find its end first
        let start = self.i;
        self.i += 1;
        while *self.b.get(self.i)? != b'"' { if self.b[self.i] == b'\\' { self.i += 1; } self.i += 1; }
        self.i += 1;
        serde_json::from_slice::<String>(self.b.get(start..self.i)?).ok()
    }
    fn value(&mut self) -> Option<J> {
        if self.depth >= MAX_DEPTH { return None; }
        self.depth += 1;
        let r = self.value_at();
        self.depth -= 1;
        r
    }
    fn value_at(&mut self) -> Option<J> {
        self.ws();
        match *self.b.get(self.i)? {
            b'n' => self.lit("null", J::Null),
            b't' => self.lit("true", J::Bool(true)),
            b'f' => self.lit("false", J::Bool(false)),
            b'"' => self.string().map(J::Str),
            b'[' => {
                self.i += 1;
                let mut v = vec![];
                self.ws();
                if self.b.get(self.i) == Some(&b']') { self.i += 1; return Some(J::Arr(v)); }
                loop {
                    v.push(self.value()?);
                    self.ws();
                    match *self.b.get(self.i)? { b',' => self.i += 1, b']' => { self.i += 1; return Some(J::Arr(v)); } _ => return None }
                }
            }
            b'{' => {
                self.i += 1;
                let mut v: Vec<(String, J)> = vec![];
                self.ws();
                if self.b.get(self.i) == Some(&b'}') { self.i += 1; return Some(J::Obj(v)); }
                loop {
                    self.ws();
                    if *self.b.get(self.i)? != b'"' { return None; }
                    let k = self.string()?;
                    self.ws();
                    if *self.b.get(self.i)? != b':' { return None; }
                    self.i += 1;
                    let x = self.value()?;
                    match v.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = x, None => v.push((k, x)) }
                    self.ws();
                    match *self.b.get(self.i)? { b',' => self.i += 1, b'}' => { self.i += 1; break; } _ => return None }
                }
                let mut ints: Vec<(u64, (String, J))> = vec![];
                let mut rest = vec![];
                for e in v { match index(&e.0) { Some(n) => ints.push((n, e)), None => rest.push(e) } }
                ints.sort_by_key(|e| e.0);
                Some(J::Obj(ints.into_iter().map(|e| e.1).chain(rest).collect()))
            }
            _ => {
                let start = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') { self.i += 1; }
                if !json_number(&self.b[start..self.i]) { return None; }
                std::str::from_utf8(&self.b[start..self.i]).ok()?.parse::<f64>().ok().map(J::Num)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_js_order() {
        let j = parse_ordered(r#"{"b":1,"2":true,"a":[null,"xé"],"1":{},"b":3}"#).unwrap();
        assert_eq!(j.compact(), r#"{"1":{},"2":true,"b":3,"a":[null,"xé"]}"#);
        assert!(parse_ordered("{").is_none());
        assert!(parse_ordered("1 2").is_none());
    }
    #[test]
    fn numbers_follow_the_grammar() {
        for ok in ["0", "-1", "1e+2", "1.5E-3", "10"] { assert!(parse_ordered(ok).is_some(), "{ok}"); }
        for bad in ["+1", "01", "1.", ".5", "-", "1e", "--1"] { assert!(parse_ordered(bad).is_none(), "{bad}"); }
    }
    #[test]
    fn deep_nesting_is_refused() {
        assert!(parse_ordered(&format!("{}1{}", "[".repeat(100), "]".repeat(100))).is_some());
        assert!(parse_ordered(&format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000))).is_none());
    }
}
