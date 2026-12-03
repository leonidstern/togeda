//! The expr language (DEV-3): one-sample math, compiled to RPN tokens the engine's VM runs. No loops, no memory:
//! every expr is a fixed-cost formula.

/// A parsed expr.
#[derive(Clone, Debug, PartialEq)]
pub enum Ast {
    Num(f64),
    Name(String),
    Neg(Box<Ast>),
    Not(Box<Ast>),
    Bin(&'static str, Box<Ast>, Box<Ast>),
    Sel(Box<Ast>, Box<Ast>, Box<Ast>),
    Call(String, Vec<Ast>),
}

/// Functions and how many arguments each takes.
pub const FUNCS: &[(&str, usize)] = &[
    ("sin", 1), ("cos", 1), ("tan", 1), ("tanh", 1), ("exp", 1), ("log", 1), ("log2", 1), ("sqrt", 1), ("abs", 1),
    ("floor", 1), ("ceil", 1), ("fract", 1), ("db", 1), ("todb", 1), ("mtof", 1), ("ftom", 1), ("sign", 1),
    ("min", 2), ("max", 2), ("pow", 2), ("clamp", 3), ("cc", 1),
];

/// Longest expr, in tokens of the compiled form.
pub const MAX_TOKENS: usize = 256;
/// Deepest stack an expr may need.
pub const MAX_STACK: usize = 32;

#[derive(Clone, Debug, PartialEq)]
enum Tok { Num(f64), Name(String), Op(&'static str), LParen, RParen, LBracket, RBracket, Comma, Question, Colon }

const OPS: &[&str] = &["&&", "||", "<=", ">=", "==", "!=", "+", "-", "*", "/", "%", "^", "<", ">", "!"];

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_whitespace() { i += 1; continue; }
        if c.is_ascii_digit() || (c == '.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') { i += 1; }
            if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                let save = i;
                i += 1;
                if i < b.len() && (b[i] == b'+' || b[i] == b'-') { i += 1; }
                if i < b.len() && b[i].is_ascii_digit() { while i < b.len() && b[i].is_ascii_digit() { i += 1; } } else { i = save; }
            }
            let t = &s[st..i];
            let n: f64 = t.parse().map_err(|_| format!("`{t}` isn't a number"))?;
            if !n.is_finite() { return Err(format!("`{t}` is too big")); }
            out.push(Tok::Num(n));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1; }
            out.push(Tok::Name(s[st..i].to_string()));
            continue;
        }
        match c {
            '(' => { out.push(Tok::LParen); i += 1; continue; }
            ')' => { out.push(Tok::RParen); i += 1; continue; }
            '[' => { out.push(Tok::LBracket); i += 1; continue; }
            ']' => { out.push(Tok::RBracket); i += 1; continue; }
            ',' => { out.push(Tok::Comma); i += 1; continue; }
            '?' => { out.push(Tok::Question); i += 1; continue; }
            ':' => { out.push(Tok::Colon); i += 1; continue; }
            _ => {}
        }
        match OPS.iter().find(|o| s[i..].starts_with(**o)) {
            Some(o) => { out.push(Tok::Op(o)); i += o.len(); }
            None => return Err(format!("unexpected `{c}`")),
        }
    }
    Ok(out)
}

struct P { t: Vec<Tok>, i: usize, depth: usize }

impl P {
    fn peek(&self) -> Option<&Tok> { self.t.get(self.i) }
    fn op(&self) -> Option<&'static str> { match self.peek() { Some(Tok::Op(o)) => Some(o), _ => None } }
    fn eat(&mut self, t: &Tok) -> bool { if self.peek() == Some(t) { self.i += 1; true } else { false } }
    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > 64 { Err("too deeply nested".into()) } else { Ok(()) }
    }
    fn ternary(&mut self) -> Result<Ast, String> {
        self.deeper()?;
        let c = self.bin(0)?;
        let r = if self.eat(&Tok::Question) {
            let a = self.ternary()?;
            if !self.eat(&Tok::Colon) { return Err("`?` without `:`".into()); }
            let b = self.ternary()?;
            Ast::Sel(Box::new(c), Box::new(a), Box::new(b))
        } else { c };
        self.depth -= 1;
        Ok(r)
    }
    fn bin(&mut self, min: u8) -> Result<Ast, String> {
        let mut l = self.unary()?;
        while let Some(o) = self.op() {
            let (p, right) = match o { "||" => (1, false), "&&" => (2, false), "==" | "!=" => (3, false), "<" | ">" | "<=" | ">=" => (4, false),
                "+" | "-" => (5, false), "*" | "/" | "%" => (6, false), "^" => (8, true), _ => break };
            if p < min { break; }
            self.i += 1;
            self.deeper()?;
            let r = self.bin(if right { p } else { p + 1 })?;
            self.depth -= 1;
            l = Ast::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Ast, String> {
        match self.op() {
            Some("-") => { self.i += 1; self.deeper()?; let a = self.unary()?; self.depth -= 1; Ok(Ast::Neg(Box::new(a))) }
            Some("+") => { self.i += 1; self.deeper()?; let a = self.unary()?; self.depth -= 1; Ok(a) }
            Some("!") => { self.i += 1; self.deeper()?; let a = self.unary()?; self.depth -= 1; Ok(Ast::Not(Box::new(a))) }
            _ => self.atom(),
        }
    }
    fn atom(&mut self) -> Result<Ast, String> {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => { self.i += 1; Ok(Ast::Num(n)) }
            Some(Tok::Name(n)) => {
                self.i += 1;
                if self.eat(&Tok::LParen) {
                    let mut args = Vec::new();
                    if !self.eat(&Tok::RParen) {
                        loop {
                            args.push(self.ternary()?);
                            if self.eat(&Tok::RParen) { break; }
                            if !self.eat(&Tok::Comma) { return Err(format!("`{n}(`: missing `)`")); }
                        }
                    }
                    let Some((_, want)) = FUNCS.iter().find(|(f, _)| *f == n) else { return Err(format!("unknown function `{n}`")) };
                    if args.len() != *want { return Err(format!("`{n}` takes {want} value{}, got {}", if *want == 1 { "" } else { "s" }, args.len())); }
                    Ok(Ast::Call(n, args))
                } else if self.eat(&Tok::LBracket) {
                    // A table's value: `steps[k]` (the index wraps around the table). A call named `@steps`.
                    let i = self.ternary()?;
                    if !self.eat(&Tok::RBracket) { return Err(format!("`{n}[`: missing `]`")); }
                    Ok(Ast::Call(format!("@{n}"), vec![i]))
                } else { Ok(Ast::Name(n)) }
            }
            Some(Tok::LParen) => { self.i += 1; let a = self.ternary()?; if !self.eat(&Tok::RParen) { return Err("missing `)`".into()); } Ok(a) }
            Some(t) => Err(format!("unexpected {}", show(&t))),
            None => Err("ends too soon".into()),
        }
    }
}

fn show(t: &Tok) -> String {
    match t { Tok::Num(n) => format!("{n}"), Tok::Name(n) => format!("`{n}`"), Tok::Op(o) => format!("`{o}`"), Tok::LParen => "`(`".into(),
        Tok::RParen => "`)`".into(), Tok::LBracket => "`[`".into(), Tok::RBracket => "`]`".into(), Tok::Comma => "`,`".into(), Tok::Question => "`?`".into(), Tok::Colon => "`:`".into() }
}

pub fn parse(s: &str) -> Result<Ast, String> {
    if s.trim().is_empty() { return Err("empty".into()); }
    let t = lex(s)?;
    // A chain like a+b+c… builds a tree as deep as it is long; the VM takes at most MAX_TOKENS anyway.
    if t.len() > MAX_TOKENS * 2 { return Err(format!("too long (at most {MAX_TOKENS} parts)")); }
    let mut p = P { t, i: 0, depth: 0 };
    let a = p.ternary()?;
    if let Some(t) = p.peek() { return Err(format!("unexpected {} after the end", show(t))); }
    Ok(a)
}

/// How many parts an expr has (names, numbers and operators).
pub fn size(a: &Ast) -> usize {
    use Ast::*;
    match a {
        Num(_) | Name(_) => 1,
        Neg(x) | Not(x) => 1 + size(x),
        Bin(_, l, r) => 1 + size(l) + size(r),
        Sel(c, x, y) => 1 + size(c) + size(x) + size(y),
        Call(_, xs) => 1 + xs.iter().map(size).sum::<usize>(),
    }
}

/// Every name an expr reads.
/// The expr with every name in `defs` replaced by its expr (DEV defs: named parts, inlined; each use counts).
pub fn inline(a: &Ast, defs: &[(String, Ast)]) -> Ast {
    use Ast::*;
    if defs.is_empty() { return a.clone(); }
    match a {
        Num(_) => a.clone(),
        Name(n) => defs.iter().find(|d| &d.0 == n).map_or_else(|| a.clone(), |d| d.1.clone()),
        Neg(x) => Neg(Box::new(inline(x, defs))),
        Not(x) => Not(Box::new(inline(x, defs))),
        Bin(o, l, r) => Bin(o, Box::new(inline(l, defs)), Box::new(inline(r, defs))),
        Sel(c, x, y) => Sel(Box::new(inline(c, defs)), Box::new(inline(x, defs)), Box::new(inline(y, defs))),
        Call(f, xs) => Call(f.clone(), xs.iter().map(|x| inline(x, defs)).collect()),
    }
}

pub fn names(a: &Ast, out: &mut Vec<String>) {
    match a {
        Ast::Num(_) => {}
        Ast::Name(n) => out.push(n.clone()),
        Ast::Neg(x) | Ast::Not(x) => names(x, out),
        Ast::Bin(_, l, r) => { names(l, out); names(r, out); }
        Ast::Sel(c, x, y) => { names(c, out); names(x, out); names(y, out); }
        Ast::Call(_, xs) => xs.iter().for_each(|x| names(x, out)),
    }
}

/// The functions an expr calls.
pub fn calls(a: &Ast, out: &mut Vec<String>) {
    match a {
        Ast::Num(_) | Ast::Name(_) => {}
        Ast::Neg(x) | Ast::Not(x) => calls(x, out),
        Ast::Bin(_, l, r) => { calls(l, out); calls(r, out); }
        Ast::Sel(c, x, y) => { calls(c, out); calls(x, out); calls(y, out); }
        Ast::Call(f, xs) => { out.push(f.to_string()); xs.iter().for_each(|x| calls(x, out)); }
    }
}

/// The RPN form: tokens joined by spaces. `name` turns a name into its token (`p3`, `n2`, `i`, `s`, `sr`, `beat`).
/// Returns the tokens and the deepest stack they need.
pub fn rpn(a: &Ast, name: &dyn Fn(&str) -> Option<String>) -> Result<(Vec<String>, usize), String> {
    fn go(a: &Ast, name: &dyn Fn(&str) -> Option<String>, out: &mut Vec<String>, d: &mut usize, max: &mut usize) -> Result<(), String> {
        let push = |d: &mut usize, max: &mut usize| { *d += 1; *max = (*max).max(*d); };
        match a {
            Ast::Num(n) => { out.push(format!("k{n}")); push(d, max); }
            Ast::Name(n) => {
                if n == "pi" { out.push(format!("k{}", std::f64::consts::PI)); } else { out.push(name(n).ok_or_else(|| format!("unknown name `{n}`"))?); }
                push(d, max);
            }
            Ast::Neg(x) => { go(x, name, out, d, max)?; out.push("neg".into()); }
            Ast::Not(x) => { go(x, name, out, d, max)?; out.push("not".into()); }
            Ast::Bin(o, l, r) => {
                go(l, name, out, d, max)?; go(r, name, out, d, max)?;
                out.push(match *o { "&&" => "and", "||" => "or", o => o }.to_string());
                *d -= 1;
            }
            Ast::Sel(c, x, y) => { go(c, name, out, d, max)?; go(x, name, out, d, max)?; go(y, name, out, d, max)?; out.push("sel".into()); *d -= 2; }
            Ast::Call(f, xs) => {
                for x in xs { go(x, name, out, d, max)?; }
                // A table read: the table's token from `name` (`t2`).
                out.push(if let Some(t) = f.strip_prefix('@') { name(f).ok_or_else(|| format!("no table `{t}` (a [tables] list)"))? } else { f.clone() });
                *d -= xs.len() - 1;
            }
        }
        Ok(())
    }
    let (mut out, mut d, mut max) = (Vec::new(), 0, 0);
    go(a, name, &mut out, &mut d, &mut max)?;
    if out.len() > MAX_TOKENS { return Err(format!("too long ({} parts, at most {MAX_TOKENS})", out.len())); }
    if max > MAX_STACK { return Err(format!("nested too deeply (needs {max} values at once, at most {MAX_STACK})")); }
    Ok((out, max))
}

/// Evaluates an expr with numbers for its names (tests, and constant inputs).
pub fn eval(a: &Ast, v: &dyn Fn(&str) -> f64) -> f64 {
    let e = |x: &Ast| eval(x, v);
    let b = |x: bool| if x { 1.0 } else { 0.0 };
    match a {
        Ast::Num(n) => *n,
        Ast::Name(n) => if n == "pi" { std::f64::consts::PI } else { v(n) },
        Ast::Neg(x) => -e(x),
        Ast::Not(x) => b(e(x) == 0.0),
        Ast::Bin(o, l, r) => { let (l, r) = (e(l), e(r)); op2(o, l, r) }
        Ast::Sel(c, x, y) => if e(c) != 0.0 { e(x) } else { e(y) },
        Ast::Call(f, xs) => { let a: Vec<f64> = xs.iter().map(e).collect(); call(f, &a) }
    }
}

pub fn op2(o: &str, l: f64, r: f64) -> f64 {
    let b = |x: bool| if x { 1.0 } else { 0.0 };
    match o { "+" => l + r, "-" => l - r, "*" => l * r, "/" => if r == 0.0 { 0.0 } else { l / r }, "%" => if r == 0.0 { 0.0 } else { l % r },
        "^" => l.powf(r), "<" => b(l < r), ">" => b(l > r), "<=" => b(l <= r), ">=" => b(l >= r), "==" => b(l == r), "!=" => b(l != r),
        "&&" => b(l != 0.0 && r != 0.0), "||" => b(l != 0.0 || r != 0.0), _ => 0.0 }
}

pub fn call(f: &str, a: &[f64]) -> f64 {
    match f {
        "sin" => a[0].sin(), "cos" => a[0].cos(), "tan" => a[0].tan(), "tanh" => a[0].tanh(), "exp" => a[0].exp(),
        "log" => if a[0] > 0.0 { a[0].ln() } else { 0.0 }, "log2" => if a[0] > 0.0 { a[0].log2() } else { 0.0 },
        "sqrt" => a[0].max(0.0).sqrt(), "abs" => a[0].abs(), "floor" => a[0].floor(), "ceil" => a[0].ceil(),
        "fract" => a[0] - a[0].floor(), "db" => 10f64.powf(a[0] / 20.0), "todb" => if a[0] > 1e-10 { 20.0 * a[0].log10() } else { -200.0 },
        "mtof" => 440.0 * 2f64.powf((a[0] - 69.0) / 12.0), "ftom" => if a[0] > 0.0 { 69.0 + 12.0 * (a[0] / 440.0).log2() } else { 0.0 },
        "sign" => if a[0] > 0.0 { 1.0 } else if a[0] < 0.0 { -1.0 } else { 0.0 },
        "min" => a[0].min(a[1]), "max" => a[0].max(a[1]), "pow" => a[0].powf(a[1]), "clamp" => a[0].max(a[1]).min(a[2]),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(s: &str) -> f64 { eval(&parse(s).unwrap(), &|n| if n == "x" { 2.0 } else { 0.0 }) }
    #[test]
    fn precedence_follows_math() {
        assert_eq!(ev("1 + 2 * 3"), 7.0);
        assert_eq!(ev("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(ev("-x ^ 2"), 4.0);
        assert_eq!(ev("x > 1 && x < 3 ? 10 : 20"), 10.0);
        assert_eq!(ev("clamp(x * 10, 0, 5)"), 5.0);
        assert!((ev("db(-6)") - 0.501).abs() < 1e-3);
    }
    #[test]
    fn bad_exprs_say_why() {
        assert_eq!(parse("1 +").unwrap_err(), "ends too soon");
        assert_eq!(parse("foo(1)").unwrap_err(), "unknown function `foo`");
        assert_eq!(parse("min(1)").unwrap_err(), "`min` takes 2 values, got 1");
        assert!(parse("1 $ 2").unwrap_err().contains("unexpected"));
        assert!(parse(&"(".repeat(100)).is_err());
    }
    #[test]
    fn deep_chains_under_the_token_limit_are_refused_or_read_safely() {
        // Right-leaning chains (`^`, unary `+`, `-`, `!`) deeper than 64 stop with a reason, not a stack overflow.
        assert_eq!(parse(&vec!["2"; 70].join(" ^ ")).unwrap_err(), "too deeply nested");
        assert_eq!(parse(&format!("{}1", "+".repeat(70))).unwrap_err(), "too deeply nested");
        assert_eq!(parse(&format!("{}1", "-".repeat(70))).unwrap_err(), "too deeply nested");
        // A left-leaning chain near the parser's token limit reads and names; past the VM's 256 parts rpn says so.
        let long = vec!["x"; 250].join(" + ");
        let a = parse(&long).unwrap();
        let mut seen = Vec::new();
        names(&a, &mut seen);
        assert!(seen.iter().all(|n| n == "x") && !seen.is_empty());
        assert!(rpn(&a, &|_| Some("i".into())).unwrap_err().starts_with("too long"));
        let (t, d) = rpn(&parse(&vec!["x"; 128].join(" + ")).unwrap(), &|_| Some("i".into())).unwrap();
        assert_eq!(t.len(), 255);
        assert_eq!(d, 2);
    }
    #[test]
    fn a_table_is_read_by_index() {
        let a = parse("steps[k + 1] * 2").unwrap();
        let mut c = Vec::new();
        calls(&a, &mut c);
        assert_eq!(c, vec!["@steps".to_string()]);
        let (t, _) = rpn(&a, &|n| match n { "@steps" => Some("t0".into()), "k" => Some("vk".into()), _ => None }).unwrap();
        assert_eq!(t.join(" "), "vk k1 + t0 k2 *");
        assert!(rpn(&a, &|n| if n == "k" { Some("vk".into()) } else { None }).unwrap_err().contains("no table `steps`"));
        assert!(parse("steps[k").unwrap_err().contains("missing `]`"));
    }
    #[test]
    fn rpn_counts_its_stack() {
        let (t, d) = rpn(&parse("a * (b + 1)").unwrap(), &|n| Some(format!("p{}", if n == "a" { 0 } else { 1 }))).unwrap();
        assert_eq!(t.join(" "), "p0 p1 k1 + *");
        assert_eq!(d, 3);
        let (t, _) = rpn(&parse("x ? 1 : -2").unwrap(), &|_| Some("i".into())).unwrap();
        assert_eq!(t.join(" "), "i k1 k2 neg sel");
    }
}
