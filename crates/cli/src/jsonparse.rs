//! `JSON.parse` into the ordered value `J`: object keys in JSON.parse's order (integer keys ascending first, a repeated
//! key keeps its first place with the last value), so a line read and written again keeps its shape.
use crate::json::J;

/// None when the text isn't JSON.
pub fn parse_ordered(text: &str) -> Option<J> {
    let mut p = P { b: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.ws();
    (p.i == p.b.len()).then_some(v)
}

struct P<'a> { b: &'a [u8], i: usize }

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
}
