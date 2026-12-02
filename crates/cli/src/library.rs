//! `togeda library` (togeda.ts `library`, libraries.ts): a plug-in's sounds mapped when asked, kept in
//! ~/.togeda/libraries (TOGEDA_LIBRARIES), searched, found by the library's own filters, exported and imported, and the
//! readers of the vendors whose sound lists are readable files (Spectrasonics, FabFilter; Arturia needs SQLite and
//! stays Node only). Plus the Spectrasonics file readers `fx … patch|fxrack|effect` use (omni.rs).
//! Not here: `fx-vibes`, `omni-units`, `sound-map`, `map-all` (they render through the plug-in host) and Freesound's
//! search (it needs an HTTPS client); they say so.
use crate::args::Args;
use crate::host::{self, Host};
use crate::json::*;
use crate::jsonparse::parse_ordered;
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::json;
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

// ---------- where things are kept ----------

pub fn home_dir() -> PathBuf { std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default() }
/// `LIB_DIR`: TOGEDA_LIBRARIES (even empty, as `??` does), else ~/.togeda/libraries.
pub fn lib_dir() -> PathBuf { match std::env::var("TOGEDA_LIBRARIES") { Ok(p) => PathBuf::from(p), Err(_) => host::keep_dir().join("libraries") } }
/// `libFile`: a plug-in's library file; anything but word characters, dots and dashes becomes `_` (runs once).
pub fn lib_file(id: &str) -> PathBuf {
    let mut o = String::new();
    let mut run = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') { o.push(c); run = false; } else if !run { o.push('_'); run = true; }
    }
    lib_dir().join(format!("{o}.json"))
}
fn map_dir() -> PathBuf { lib_dir().join("sound-map") }
fn map_all() -> PathBuf { lib_dir().join("sound-map.jsonl") }

// ---------- JavaScript's words ----------

/// `String(v)` of a value read from JSON (None: undefined).
pub fn js_str(j: Option<&J>) -> String {
    match j {
        None => "undefined".into(), Some(J::Null) => "null".into(), Some(J::Bool(b)) => b.to_string(), Some(J::Num(x)) => fmt_f(*x), Some(J::Str(t)) => t.clone(),
        Some(J::Arr(a)) => a.iter().map(|x| match x { J::Null => String::new(), x => js_str(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(J::Obj(_)) => "[object Object]".into(),
    }
}
/// `Number(v)`.
pub fn js_f(j: Option<&J>) -> f64 {
    match j { None => f64::NAN, Some(J::Null) => 0.0, Some(J::Bool(b)) => *b as u8 as f64, Some(J::Num(x)) => *x, Some(J::Str(t)) => js_number(t), Some(J::Arr(a)) if a.is_empty() => 0.0, Some(J::Arr(a)) if a.len() == 1 => js_f(a.first()), _ => f64::NAN }
}
/// A number in a template literal.
pub fn fmt_f(x: f64) -> String {
    if x.is_nan() { "NaN".into() } else if x == f64::INFINITY { "Infinity".into() } else if x == f64::NEG_INFINITY { "-Infinity".into() } else { num(x) }
}
/// `typeof v === "number" ? v : null`.
fn n_of(j: &J, k: &str) -> Option<f64> { match j.get(k) { Some(J::Num(x)) => Some(*x), _ => None } }
/// A JS truthy value.
fn truthy(j: Option<&J>) -> bool { match j { None | Some(J::Null) => false, Some(J::Bool(b)) => *b, Some(J::Num(x)) => *x != 0.0 && !x.is_nan(), Some(J::Str(t)) => !t.is_empty(), _ => true } }
/// An object as JavaScript builds it (`Object.fromEntries`): integer-like keys first, ascending; a repeated key keeps its first place.
pub fn js_obj(pairs: Vec<(String, J)>) -> J {
    let mut v: Vec<(String, J)> = vec![];
    for (k, x) in pairs { match v.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = x, None => v.push((k, x)) } }
    let idx = |k: &str| (k == "0" || (!k.starts_with('0') && !k.is_empty() && k.len() <= 10 && k.bytes().all(|c| c.is_ascii_digit()))).then(|| k.parse::<u64>().ok()).flatten().filter(|n| *n < u32::MAX as u64);
    let mut ints: Vec<(u64, (String, J))> = vec![];
    let mut rest = vec![];
    for e in v { match idx(&e.0) { Some(n) => ints.push((n, e)), None => rest.push(e) } }
    ints.sort_by_key(|x| x.0);
    J::Obj(ints.into_iter().map(|x| x.1).chain(rest).collect())
}
/// `a.slice(0, n)`.
pub fn take_n<T: Clone>(a: &[T], n: f64) -> Vec<T> {
    let len = a.len() as f64;
    let end = if n.is_nan() { 0.0 } else if n < 0.0 { (len + n.trunc()).max(0.0) } else { n.trunc().min(len) };
    a[..end as usize].to_vec()
}
/// A `--flag`'s value as JavaScript sees `a.flags.x`: None unset, Some(None) is `true`.
fn flag<'a>(a: &'a Args, k: &str) -> Option<&'a Option<String>> { a.flags.get(k) }
/// `a.flags.x` truthy.
fn flag_on(a: &Args, k: &str) -> bool { match flag(a, k) { None => false, Some(None) => true, Some(Some(v)) => !v.is_empty() } }
/// `num(a.flags.k, k)` (a flag with no value is `true`, which Number() makes 1).
pub fn flag_num(a: &Args, k: &str) -> Result<f64> { match flag(a, k) { Some(Some(v)) => num_of(v, k), _ => Ok(1.0) } }
/// `typeof a.flags.k === "string"`.
fn flag_str<'a>(a: &'a Args, k: &str) -> Option<&'a str> { flag(a, k).and_then(|v| v.as_deref()) }
/// `s.split(/\s+/)`.
pub fn js_split_ws(s: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut in_ws = false;
    for c in s.chars() {
        if c.is_whitespace() { if !in_ws { out.push(String::new()); in_ws = true; } } else { in_ws = false; out.last_mut().unwrap().push(c); }
    }
    out
}
fn utf16_len(s: &str) -> usize { s.encode_utf16().count() }
fn js_slice_chars(s: &str, n: usize) -> String { s.chars().take(n).collect() }

// ---------- entries ----------

#[derive(Clone, Debug)]
pub struct Entry {
    /// As written in the library file (key order kept).
    pub j: J,
    pub name: String, pub folder: String, pub tags: Vec<(String, Vec<String>)>, pub description: String, pub source: String, pub kind: Option<String>,
}
impl Entry {
    pub fn from_j(j: J) -> Entry {
        let name = js_str(j.get("name"));
        let folder = js_str(j.get("folder"));
        let tags = match j.get("tags") { Some(J::Obj(o)) => o.iter().map(|(k, v)| (k.clone(), match v { J::Arr(a) => a.iter().map(|x| js_str(Some(x))).collect(), x => vec![js_str(Some(x))] })).collect(), _ => vec![] };
        let description = match j.get("description") { Some(J::Null) | None => String::new(), d => js_str(d) };
        let source = js_str(j.get("source"));
        let kind = match j.get("kind") { Some(J::Str(k)) => Some(k.clone()), _ => None };
        Entry { j, name, folder, tags, description, source, kind }
    }
    fn make(name: &str, folder: &str, tags: Option<Vec<(String, Vec<String>)>>, description: Option<&str>, source: &str, kind: Option<&str>) -> Entry {
        let mut o: Vec<(&str, J)> = vec![("name", s(name)), ("folder", s(folder))];
        if let Some(t) = &tags { o.push(("tags", js_obj(t.iter().map(|(k, v)| (k.clone(), arr(v.iter().map(|x| s(x.clone())).collect()))).collect()))); }
        if let Some(d) = description { o.push(("description", s(d))); }
        o.push(("source", s(source)));
        if let Some(k) = kind { o.push(("kind", s(k))); }
        Entry::from_j(obj(o))
    }
}

pub struct Library { pub j: J, pub plugin: String, pub name: String, pub vendor: String, pub mapped_at: String, pub entries: Vec<Entry> }
fn library_of(j: J) -> Library {
    let entries = match j.get("entries") { Some(J::Arr(a)) => a.iter().cloned().map(Entry::from_j).collect(), _ => vec![] };
    Library { plugin: js_str(j.get("plugin")), name: js_str(j.get("name")), vendor: js_str(j.get("vendor")), mapped_at: js_str(j.get("mappedAt")), entries, j }
}
fn read_library(p: &Path) -> Result<Library> {
    let t = std::fs::read_to_string(p).map_err(|e| anyhow!("{}: {e}", p.display()))?;
    Ok(library_of(parse_ordered(&t).ok_or_else(|| anyhow!("Unexpected token in JSON ({})", p.display()))?))
}
/// The `.json` files of the library folder, by name.
fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json") && p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".json"))).collect()).unwrap_or_default();
    v.sort();
    v
}
fn all_libraries() -> Result<Vec<Library>> { json_files(&lib_dir()).iter().map(|p| read_library(p)).collect() }
/// A plug-in's mapped library, by its name or id.
pub fn mapped_library(name: &str) -> Result<Option<Library>> {
    let d = lib_dir();
    if !d.exists() { return Ok(None); }
    let n = name.to_lowercase();
    for f in json_files(&d) {
        let l = read_library(&f)?;
        if l.name.to_lowercase() == n || l.plugin.to_lowercase() == n { return Ok(Some(l)); }
    }
    Ok(None)
}

// ---------- facets and finding ----------

/// A sound's attributes as its plug-in's own browser filters them.
pub fn facets(e: &Entry) -> Vec<(String, Vec<String>)> {
    let parts: Vec<&str> = e.folder.split('/').collect();
    let mut out: Vec<(String, Vec<String>)> = vec![];
    let mut put = |k: &str, v: Vec<String>| {
        if v.is_empty() { return; }
        match out.iter_mut().find(|x| x.0 == k) { Some(x) => x.1.extend(v), None => out.push((k.to_string(), v)) }
    };
    put("library", if parts[0].is_empty() { vec![] } else { vec![parts[0].to_string()] });
    put("category", match parts.get(1) { Some(p) if !p.is_empty() => vec![p.to_string()], _ => vec![] });
    put("subcategory", if parts.get(2).is_some_and(|p| !p.is_empty()) { vec![parts[2..].join("/")] } else { vec![] });
    put("directory", if e.folder.is_empty() { vec![] } else { vec![e.folder.clone()] });
    if let Some(k) = &e.kind { put("kind", vec![k.clone()]); }
    for (k, v) in &e.tags {
        let key: String = k.to_lowercase().split_whitespace().collect::<Vec<_>>().join("");
        put(&key, v.clone());
        if key == "keywords" { put("keyword", v.clone()); }
        if key == "osctype" { put("osc", v.clone()); }
    }
    out
}
fn fget<'a>(f: &'a [(String, Vec<String>)], k: &str) -> &'a [String] { f.iter().find(|x| x.0 == k).map_or(&[][..], |x| &x.1[..]) }

fn facet_alias(k: &str) -> Option<&'static str> {
    Some(match k { "source" | "sound" => "soundsource", "tag" | "tags" => "keyword", "lib" => "library", "dir" => "directory", "subcat" => "subcategory", "cat" => "category", _ => return None })
}
/// `k.toLowerCase().replace(/[\s_-]+/g, "")`.
fn facet_key(k: &str) -> String {
    let l = k.to_lowercase();
    if let Some(a) = facet_alias(&l) { return a.into(); }
    l.chars().filter(|c| !(c.is_whitespace() || *c == '_' || *c == '-')).collect()
}

/// Sounds by filters and words (libraries.ts `libFind`).
pub fn lib_find(entries: &[Entry], filters: &[(String, Vec<String>)], words: &[String]) -> Vec<Entry> {
    let want: Vec<(String, Vec<String>)> = filters.iter().map(|(k, v)| (facet_key(k), v.iter().map(|x| x.to_lowercase()).collect())).collect();
    let w: Vec<String> = words.iter().map(|x| x.to_lowercase()).filter(|x| !x.is_empty()).collect();
    let mut scored: Vec<(&Entry, f64)> = vec![];
    for e in entries {
        let f = facets(e);
        let (mut score, mut ok) = (0.0, true);
        for (k, vals) in &want {
            let have: Vec<String> = fget(&f, k).iter().map(|x| x.to_lowercase()).collect();
            let exact = vals.iter().any(|v| have.contains(v));
            if !exact && !vals.iter().any(|v| have.iter().any(|h| h.contains(v.as_str()))) { ok = false; break; }
            score += if exact { 2.0 } else { 1.0 };
        }
        if !ok { continue; }
        if !w.is_empty() {
            let name = e.name.to_lowercase();
            let tags: Vec<&str> = e.tags.iter().flat_map(|t| t.1.iter().map(String::as_str)).collect();
            let hay = format!("{name} {} {} {}", e.folder, tags.join(" "), e.description).to_lowercase();
            if !w.iter().all(|x| hay.contains(x.as_str())) { continue; }
            score += 3.0 * w.iter().filter(|x| name.contains(x.as_str())).count() as f64;
        }
        scored.push((e, score));
    }
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(utf16_len(&a.0.name).cmp(&utf16_len(&b.0.name))));
    scored.into_iter().map(|x| x.0.clone()).collect()
}

/// Sounds that suit a vibe (`libRank`): in one of `categories`, ranked by how many of the vibe's words their tags carry
/// (moods count most, then timbres, then genres), each with the words it matched.
pub fn lib_rank(entries: &[Entry], categories: &[&str], words: &crate::vibe::Words) -> Vec<(Entry, f64, Vec<String>)> {
    let cats: Vec<String> = categories.iter().map(|c| c.to_lowercase()).collect();
    let mut out: Vec<(Entry, f64, Vec<String>)> = vec![];
    for e in entries {
        let f = facets(e);
        let cat: Vec<String> = fget(&f, "category").iter().map(|x| x.to_lowercase()).collect();
        if !cats.is_empty() && !cat.iter().any(|c| cats.contains(c)) { continue; }
        let has = |k: &str, w: &str| fget(&f, k).iter().any(|x| x.to_lowercase() == w.to_lowercase());
        let mut matched: Vec<String> = vec![];
        let mut score = 0.0;
        for (k, wt, list) in [("mood", 2.0, &words.mood), ("timbre", 1.5, &words.timbre), ("genre", 1.0, &words.genre)] {
            for w in list { if has(k, w) { score += wt; matched.push(w.clone()); } }
        }
        if words.timbre.iter().any(|x| x == "Pure") {
            for w in ["Scraped", "Gritty", "Distorted", "Noisy", "Lo-Fi", "Crunchy", "Dissonant", "Overdriven", "Buzzy", "Chaotic"] { if has("timbre", w) { score -= 1.5; } }
        }
        if score > 0.0 { out.push((e.clone(), score, matched)); }
    }
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(utf16_len(&a.0.name).cmp(&utf16_len(&b.0.name))));
    out
}

/// Each filter's values and how many sounds have them, most first (insertion order kept for ties).
pub fn lib_facet_values(entries: &[Entry]) -> Vec<(String, Vec<(String, usize)>)> {
    let mut out: Vec<(String, Vec<(String, usize)>)> = vec![];
    for e in entries {
        for (k, vs) in facets(e) {
            if k == "directory" || k == "featuredorder" || k == "imageartisturl" { continue; }
            let i = match out.iter().position(|x| x.0 == k) { Some(i) => i, None => { out.push((k.clone(), vec![])); out.len() - 1 } };
            let mut seen: HashSet<&String> = HashSet::new();
            for v in &vs {
                if !seen.insert(v) { continue; }
                match out[i].1.iter_mut().find(|x| x.0 == *v) { Some(x) => x.1 += 1, None => out[i].1.push((v.clone(), 1)) }
            }
        }
    }
    out
}

/// `entryLine`.
pub fn entry_line(e: &Entry) -> String {
    let f = facets(e);
    let pick = |k: &str| fget(&f, k).iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    let bits: Vec<String> = [("type", pick("type")), ("mood", pick("mood")), ("genre", pick("genre")), ("timbre", pick("timbre"))].iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k} {v}")).collect();
    format!("{}  [{}]{}{}", e.name, e.folder, if e.kind.as_deref() == Some("multi") { " (multi)" } else { "" }, if bits.is_empty() { String::new() } else { format!("  {}", bits.join(" · ")) })
}

/// Filter flags (--category Strings --mood Dark,Tense): every flag but the command's own, values split at commas.
pub fn filter_flags(a: &Args) -> Vec<(String, Vec<String>)> {
    const NOT: [&str; 8] = ["max", "list", "json", "plugin", "agent", "part", "search", "filter"];
    let mut keys: Vec<String> = vec![];
    for (k, _) in &a.order { if !keys.contains(k) { keys.push(k.clone()); } }
    // (Object.entries lists integer-like keys first; a flag like --5 isn't one anyone uses.)
    keys.into_iter().filter(|k| !NOT.contains(&k.as_str()) && k != "dry-run" && k != "dryRun")
        .filter_map(|k| match a.flags.get(&k) { Some(Some(v)) => Some((k, v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())), _ => None }).collect()
}

// ---------- Spectrasonics' files ----------

fn un_xml(t: &str) -> String {
    // &#(\d+); as a UTF-16 unit, then the named ones, &amp; last
    let mut o = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("&#") {
        o.push_str(&rest[..i]);
        let tail = &rest[i + 2..];
        let d: usize = tail.bytes().take_while(u8::is_ascii_digit).count();
        if d > 0 && tail[d..].starts_with(';') {
            let n: u64 = tail[..d].parse().unwrap_or(0);
            o.push(char::from_u32((n % 65536) as u32).unwrap_or('\u{fffd}'));
            rest = &tail[d + 1..];
        } else { o.push_str("&#"); rest = tail; }
    }
    o.push_str(rest);
    o.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn steam_roots() -> [PathBuf; 2] { [home_dir().join("Library/Application Support/Spectrasonics/STEAM"), PathBuf::from("/Library/Application Support/Spectrasonics/STEAM")] }

#[derive(Debug, PartialEq)]
enum Tok { Dir(String), End, File { name: String, offset: u64, size: u64 } }
/// `/<DIR name="([^"]*)">|<\/DIR>|<FILE name="([^"]*)" offset="(\d+)" size="(\d+)"/g` over a file table.
fn table_tokens(head: &str) -> Vec<Tok> {
    let b = head.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while let Some(p) = head[i..].find('<') {
        let at = i + p;
        let rest = &head[at..];
        if let Some(r) = rest.strip_prefix("<DIR name=\"") {
            if let Some(q) = r.find('"') { if r[q..].starts_with("\">") { out.push(Tok::Dir(r[..q].to_string())); i = at + 11 + q + 2; continue; } }
        } else if rest.starts_with("</DIR>") { out.push(Tok::End); i = at + 6; continue; }
        else if let Some(r) = rest.strip_prefix("<FILE name=\"") {
            if let Some(q) = r.find('"') {
                let name = &r[..q];
                if let Some(r2) = r[q..].strip_prefix("\" offset=\"") {
                    let d1 = r2.bytes().take_while(u8::is_ascii_digit).count();
                    if d1 > 0 { if let Some(r3) = r2[d1..].strip_prefix("\" size=\"") {
                        let d2 = r3.bytes().take_while(u8::is_ascii_digit).count();
                        if d2 > 0 {
                            out.push(Tok::File { name: name.to_string(), offset: r2[..d1].parse().unwrap_or(u64::MAX), size: r3[..d2].parse().unwrap_or(u64::MAX) });
                            i = at + (rest.len() - r3.len()) + d2;
                            continue;
                        }
                    } }
                }
            }
        }
        i = at + 1;
        if i >= b.len() { break; }
    }
    out
}

/// A library `.db`: its file table (read until `</FileSystem>`, 4 MB at a time: a .db can be gigabytes) and where the bodies start.
pub struct Table { pub head: String, pub body_at: u64 }
pub fn read_table(p: &Path) -> Option<Table> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf: Vec<u8> = vec![];
    let key = b"</FileSystem>";
    let mut end = None;
    let mut chunk = vec![0u8; 4 << 20];
    while end.is_none() {
        let k = f.read(&mut chunk).ok()?;
        if k == 0 { break; }
        buf.extend_from_slice(&chunk[..k]);
        end = buf.windows(key.len()).position(|w| w == key);
    }
    let end = end?;
    if buf.len() < 12 || String::from_utf8_lossy(&buf[..12]) != "<FileSystem>" { return None; }
    Some(Table { head: String::from_utf8_lossy(&buf[..end]).to_string(), body_at: (end + key.len() + 1) as u64 })
}
pub fn read_at(p: &Path, at: u64, size: u64) -> Option<String> {
    let mut f = std::fs::File::open(p).ok()?;
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut b = vec![];
    f.take(size).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).to_string())
}
fn sorted_dir(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}
fn db_name(p: &Path) -> String { let n = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(); n.strip_suffix(".db").map_or(n.clone(), String::from) }
fn is_db(p: &Path) -> bool { p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".db")) }

/// `\.(prt|mlt)_[a-z]+$` or `\.fx[rp]_rmx$`: the name's stem and what it is.
fn lib_kind(name: &str) -> Option<(String, &'static str)> {
    if let Some(i) = name.rfind('.') {
        let suf = &name[i + 1..];
        for (pre, kind) in [("prt_", "patch"), ("mlt_", "multi")] {
            if let Some(r) = suf.strip_prefix(pre) { if !r.is_empty() && r.bytes().all(|c| c.is_ascii_lowercase()) { return Some((name[..i].to_string(), kind)); } }
        }
        if suf == "fxr_rmx" { return Some((name[..i].to_string(), "rack")); }
        if suf == "fxp_rmx" { return Some((name[..i].to_string(), "effect")); }
    }
    None
}

/// Spectrasonics (Omnisphere, Keyscape, Trilian): STEAM/<product>/Settings Library/**.db.
fn spectrasonics_library(product: &str) -> Vec<Entry> {
    let Some(root) = steam_roots().iter().map(|r| r.join(product).join("Settings Library")).find(|p| p.exists()) else { return vec![] };
    let mut out = vec![];
    fn walk(dir: &Path, out: &mut Vec<Entry>) {
        for p in sorted_dir(dir) {
            if p.is_dir() { walk(&p, out); continue; }
            if !is_db(&p) { continue; }
            let Some(t) = read_table(&p) else { continue };
            let mut stack: Vec<String> = vec![];
            for tok in table_tokens(&t.head) {
                match tok {
                    Tok::Dir(d) => stack.push(d),
                    Tok::End => { stack.pop(); }
                    Tok::File { name, offset, size } => {
                        let Some((stem, kind)) = lib_kind(&name) else { continue };
                        let chunk = read_at(&p, t.body_at + offset, size.min(200_000)).unwrap_or_default();
                        let mut tags: Vec<(String, Vec<String>)> = vec![];
                        let mut description = String::new();
                        if let Some(i) = chunk.find("ATTRIB_VALUE_DATA=\"") {
                            let r = &chunk[i + 19..];
                            if let Some(q) = r.find('"') {
                                for kv in r[..q].split(';') {
                                    let Some(e) = kv.find('=') else { continue };
                                    let (k, v) = (&kv[..e], &kv[e + 1..]);
                                    if k.starts_with('_') || k == "size" || k == "URL" { continue; }
                                    if k == "Description" { description = un_xml(v); } else {
                                        match tags.iter_mut().find(|x| x.0 == k) { Some(x) => x.1.push(un_xml(v)), None => tags.push((k.to_string(), vec![un_xml(v)])) }
                                    }
                                }
                            }
                        }
                        let folder = un_xml(&std::iter::once(db_name(&p)).chain(stack.iter().cloned()).collect::<Vec<_>>().join("/"));
                        out.push(Entry::make(&un_xml(&stem), &folder, Some(tags), Some(&description), "files", Some(kind)));
                    }
                }
            }
        }
    }
    walk(&root, &mut out);
    out
}

/// FabFilter: ~/Documents/FabFilter/Presets/<plug-in>/**.ffp.
fn fabfilter_library(product: &str) -> Vec<Entry> {
    let root = home_dir().join("Documents/FabFilter/Presets").join(product);
    if !root.exists() { return vec![]; }
    let mut out = vec![];
    fn walk(dir: &Path, rel: &mut Vec<String>, product: &str, out: &mut Vec<Entry>) {
        for p in sorted_dir(dir) {
            let n = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            if p.is_dir() { rel.push(n); walk(&p, rel, product, out); rel.pop(); }
            else if let Some(stem) = n.strip_suffix(".ffp") {
                let folder = std::iter::once(product.to_string()).chain(rel.iter().cloned()).collect::<Vec<_>>().join("/");
                out.push(Entry::make(stem, &folder, None, None, "files", None));
            }
        }
    }
    walk(&root, &mut vec![], product, &mut out);
    out
}

const ARTURIA_DB: &str = "/Library/Arturia/Presets/db.db3";

/// The reader that matches a plug-in: (product, reader), as LIBRARY_READERS.
fn reader_for(vendor: &str, name: &str) -> Vec<(&'static str, String)> {
    let (v, n) = (vendor.to_lowercase(), name.to_lowercase());
    let mut out = vec![];
    if v.contains("spectrasonics") || n.contains("omnisphere") || n.contains("keyscape") || n.contains("trilian") {
        out.push(("spectrasonics", if n.contains("keyscape") { "Keyscape" } else if n.contains("trilian") { "Trilian" } else { "Omnisphere" }.to_string()));
    }
    if v.contains("arturia") || ["analog lab", "pigments", "efx ", "augmented "].iter().any(|p| n.starts_with(p)) { out.push(("arturia", name.to_string())); }
    if v.contains("fabfilter") {
        let t = name.trim_end();
        let low = t.to_lowercase();
        let cut = ["(mono)", "(stereo)", "(mono/stereo)"].iter().find(|s| low.ends_with(**s)).map(|s| t.len() - s.len());
        out.push(("fabfilter", cut.map_or(name.to_string(), |c| name[..c].trim_end().to_string())));
    }
    out
}

// ---------- a Spectrasonics patch, FX rack or effect by name ----------

pub struct Patch { pub name: String, pub folder: String, pub engine: String }
pub struct FxPreset { pub name: String, pub folder: String, pub modules: Vec<String> }

fn index_of_from(h: &str, needle: &str, from: usize) -> Option<usize> { if from > h.len() { None } else { h[from..].find(needle).map(|i| i + from) } }

fn take_engine(xml: &str) -> Option<String> {
    let a = xml.find("<SynthEngine")?;
    let b = xml.rfind("</SynthEngine>")?;
    if b < a { return None; }
    Some(xml[a..b + "</SynthEngine>".len()].to_string())
}

fn is_word(c: Option<char>) -> bool { c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') }
/// `/<(EFFMODULE|SAGEEffect)\b[\s\S]*?<\/\1>/g`.
pub fn effect_modules<'a>(xml: &'a str, tags: &[&str]) -> Vec<&'a str> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(p) = xml[i..].find('<') {
        let at = i + p;
        let mut hit = None;
        for tag in tags.iter().copied() {
            if let Some(r) = xml[at + 1..].strip_prefix(tag) {
                if is_word(r.chars().next()) { continue; }
                let close = format!("</{tag}>");
                if let Some(q) = r.find(&close) { hit = Some(at + 1 + tag.len() + q + close.len()); }
                break;
            }
        }
        match hit { Some(end) => { out.push(&xml[at..end]); i = end; } None => i = at + 1 }
    }
    out
}

fn fx_modules_of(xml: &str) -> Option<String> {
    let mods: Vec<String> = effect_modules(xml, &["EFFMODULE", "SAGEEffect"]).into_iter().map(|m| {
        let mut m = m.to_string();
        if m.starts_with("<SAGEEffect") { m = format!("<EFFMODULE{}", &m["<SAGEEffect".len()..]); }
        if m.ends_with("</SAGEEffect>") { m = format!("{}</EFFMODULE>", &m[..m.len() - "</SAGEEffect>".len()]); }
        // (<EFFMODULE\b(?![^>]*MixLock)[^>]*?)\s*>  →  $1  MixLock="0" >   (the first tag that has no MixLock)
        let mut from = 0;
        while let Some(i) = index_of_from(&m, "<EFFMODULE", from) {
            let after = i + "<EFFMODULE".len();
            from = i + 1;
            if is_word(m[after..].chars().next()) { continue; }
            let Some(gt) = m[after..].find('>').map(|x| x + after) else { continue };
            if m[after..gt].contains("MixLock") { continue; }
            let g1 = m[i..gt].trim_end();
            m = format!("{g1}  MixLock=\"0\" >{}", &m[gt + 1..]);
            break;
        }
        m
    }).collect();
    if mods.is_empty() { None } else { Some(mods.join("\u{0}")) }
}

struct FileHit { name: String, folder: String, body: String }

/// `spectrasonicsFile`: the first library file entry named `want` (exact, else the first that contains it).
fn spectrasonics_file(product: &str, under: &str, ext: &dyn Fn(&str) -> Option<String>, want: &str, take: &dyn Fn(&str) -> Option<String>, folder_has: Option<&str>) -> Option<FileHit> {
    let root = steam_roots().iter().map(|r| r.join(product).join("Settings Library").join(under)).find(|p| p.exists())?;
    let w = want.to_lowercase();
    let fh = folder_has.map(str::to_lowercase);
    let mut near: Option<FileHit> = None;
    fn walk(dir: &Path, ext: &dyn Fn(&str) -> Option<String>, w: &str, fh: &Option<String>, take: &dyn Fn(&str) -> Option<String>, near: &mut Option<FileHit>) -> Option<FileHit> {
        for p in sorted_dir(dir) {
            if p.is_dir() { if let Some(r) = walk(&p, ext, w, fh, take, near) { return Some(r); } continue; }
            if !is_db(&p) { continue; }
            let Some(t) = read_table(&p) else { continue };
            let mut stack: Vec<String> = vec![];
            for tok in table_tokens(&t.head) {
                match tok {
                    Tok::Dir(d) => stack.push(d),
                    Tok::End => { stack.pop(); }
                    Tok::File { name: file, offset, size } => {
                        let Some(stem) = ext(&file) else { continue };
                        let folder = un_xml(&std::iter::once(db_name(&p)).chain(stack.iter().cloned()).collect::<Vec<_>>().join("/"));
                        if let Some(fh) = fh { if !folder.to_lowercase().contains(fh.as_str()) { continue; } }
                        let name = un_xml(&stem);
                        let lower = name.to_lowercase();
                        let plain = plain_name(&name).to_lowercase();
                        let exact = lower == w || plain == w;
                        if !exact && (near.is_some() || !lower.contains(w)) { continue; }
                        let Some(body) = read_at(&p, t.body_at + offset, size).and_then(|x| take(&x)) else { continue };
                        let hit = FileHit { name, folder, body };
                        if exact { return Some(hit); }
                        *near = Some(hit);
                    }
                }
            }
        }
        None
    }
    walk(&root, ext, &w, &fh, take, &mut near).or(near)
}
/// `name.replace(/^[A-Z]+ │ /, "").replace(/║.*$/, "").replace(/^\d+\. /, "")`.
fn plain_name(name: &str) -> String {
    let mut t = name.to_string();
    let up = t.bytes().take_while(u8::is_ascii_uppercase).count();
    if up > 0 && t[up..].starts_with(" │ ") { t = t[up + " │ ".len()..].to_string(); }
    if let Some(i) = t.find('║') { if !t[i..].contains(['\n', '\r']) { t.truncate(i); } }
    let d = t.bytes().take_while(u8::is_ascii_digit).count();
    if d > 0 && t[d..].starts_with(". ") { t = t[d + 2..].to_string(); }
    t
}

/// One Spectrasonics patch's sound (its `<SynthEngine>` element) from the person's own library files.
pub fn spectrasonics_patch(product: &str, want: &str) -> Option<Patch> {
    let ext = |n: &str| -> Option<String> { n.rfind('.').and_then(|i| { let r = n[i + 1..].strip_prefix("prt_")?; (!r.is_empty() && r.bytes().all(|c| c.is_ascii_lowercase())).then(|| n[..i].to_string()) }) };
    spectrasonics_file(product, "Patches", &ext, want, &take_engine, None).map(|h| Patch { name: h.name, folder: h.folder, engine: h.body })
}
/// An Omnisphere FX preset: a rack (.fxr_rmx, its units in order) or one effect's preset (.fxp_rmx, in the folder of its effect).
pub fn spectrasonics_fx(product: &str, rack: bool, want: &str, effect: Option<&str>) -> Option<FxPreset> {
    let suffix = if rack { ".fxr_rmx" } else { ".fxp_rmx" };
    let ext = move |n: &str| -> Option<String> { n.strip_suffix(suffix).map(String::from) };
    spectrasonics_file(product, "Presets", &ext, want, &fx_modules_of, effect).map(|h| FxPreset { name: h.name, folder: h.folder, modules: h.body.split('\u{0}').map(String::from).collect() })
}

/// `Math.max(0, x)`: NaN stays NaN (Rust's `f64::max` would drop it).
trait JsMax { fn jmax0(self) -> f64; }
impl JsMax for f64 { fn jmax0(self) -> f64 { if self.is_nan() { self } else { self.max(0.0) } } }

// ---------- the command ----------

pub fn library(rest: &[String], as_json: bool, agent: &str) -> Result<String> {
    let a = Args::parse(rest);
    let (op, words) = match a.pos.split_first() { Some((o, w)) => (Some(o.as_str()), w.to_vec()), None => (None, vec![]) };
    std::fs::create_dir_all(lib_dir())?;
    let Some(op) = op else {
        let libs = all_libraries()?;
        return Ok(if as_json {
            arr(libs.iter().map(|l| obj(vec![("plugin", s(l.plugin.clone())), ("name", s(l.name.clone())), ("entries", n(l.entries.len() as f64)), ("mappedAt", l.j.get("mappedAt").cloned().unwrap_or(J::Null))])).collect()).pretty()
        } else if libs.is_empty() { "no libraries mapped yet: togeda library map <plug-in>".into() } else {
            libs.iter().map(|l| format!("{} ({})  {} sounds  mapped {}", l.name, l.vendor, l.entries.len(), js_slice_chars(&l.mapped_at, 10))).collect::<Vec<_>>().join("\n")
        });
    };
    match op {
        "map" => map(&words, as_json),
        "search" => search(&a, &words, as_json),
        "find" | "filters" => find(&a, &words, op == "filters", as_json),
        "fx-vibes" | "omni-units" | "sound-map" | "map-all" => {
            if op == "fx-vibes" || op == "sound-map" {
                let product = words.first().map_or("Omnisphere", String::as_str);
                if mapped_library(product)?.is_none() { bail!("togeda library map {product} first"); }
            }
            bail!("library {op} isn't ported to the Rust CLI yet (it plays every sound or effect through the plug-in host and measures it; use the Node togeda)")
        }
        "sounds" => sounds(&a, words.first().map_or("Omnisphere", String::as_str), &words[words.len().min(1)..], as_json),
        "export" => map_export(words.first().map_or("Omnisphere", String::as_str), &a),
        "import" => map_import(&words, &a),
        "fx-sounds" => {
            let max = if flag_on(&a, "max") { flag_num(&a, "max")? } else { 5.0 };
            let top = fx_by_words(&words[words.len().min(1)..].join(" "), max);
            if as_json { return Ok(arr(top.iter().map(|r| r.row.clone()).collect()).compact()); }
            Ok(if top.is_empty() { "the FX map has nothing yet (togeda library fx-vibes Omnisphere)".into() } else {
                top.iter().enumerate().map(|(i, r)| {
                    let d = |k: &str| match r.row.get("delta").and_then(|d| d.get(k)) { None | Some(J::Null) => "—".to_string(), x => js_str(x) };
                    format!("{}. {}  [{}]  decay {} ms · width {} · tone {} oct · grit {} · level {} dB", i + 1, js_str(r.row.get("name")), js_str(r.row.get("folder")), d("decay"), d("wm"), d("cen"), d("grit"), d("level"))
                }).collect::<Vec<_>>().join("\n")
            })
        }
        "freesound" => freesound(&words, &a),
        "forget" => {
            let w = words.join(" ").to_lowercase();
            let Some(l) = all_libraries()?.into_iter().find(|l| l.name.to_lowercase() == w) else { bail!("no such library") };
            std::fs::remove_file(lib_file(&l.plugin))?;
            Ok(format!("forgot {}", l.name))
        }
        _ => { let _ = agent; bail!("library [map <plug-in> | export <plug-in> --private [--with-tags] [--out dir] | import <file.jsonl.gz>… | fx-sounds <plug-in> <words…> | sound-map <plug-in> [--first] [--only words] [--max n] [--batch 6] | sounds <plug-in> <words…> [--role pad] [--max 5] | map-all <plug-in> | fx-vibes <plug-in> [--only words] | search <words> [--plugin p] [--max n] | find <plug-in> [words] [--category … --mood … --genre … …] [--max n] | filters <plug-in> [--filter <name>] | forget <plug-in> | freesound <words> [--bpm n] [--key \"C minor\"] [--loop] [--cc0] [--max n] [--import <project> --pick 1,2] | freesound --key <api key>]") }
    }
}

fn is_numbered_name(t: &str) -> bool {
    let t = t.trim().to_lowercase();
    let r = t.strip_prefix("program").map_or(t.as_str(), |x| x.trim_start());
    !r.is_empty() && r.bytes().all(|c| c.is_ascii_digit())
}

fn map(words: &[String], as_json: bool) -> Result<String> {
    let q = words.join(" ");
    if q.is_empty() { bail!("library map <plug-in>"); }
    let info = crate::ops_fx::find_plugin(&q).ok();
    let name = info.as_ref().map_or(q.clone(), |i| i.name.clone());
    let vendor = info.as_ref().map_or(String::new(), |i| i.vendor.clone());
    let mut entries: Vec<Entry> = vec![];
    if let (Some(info), Some(_)) = (&info, host::host_bin()) {
        // What it lists to the host: loaded once, its presets asked for.
        let turn = host::takes_turns(&info.id, &name, &vendor);
        let ask = |entries: &mut Vec<Entry>| -> Result<()> {
        let mut h = Host::open(turn)?;
        let r = (|| -> Result<()> {
            host::open_chain(&mut h.ws, "map", "map", "library", "library", vec![json!({"key": "m", "plugin": info.id, "bypass": true})])?;
            let ok;
            loop {
                let c = h.ws.next(&|x| (x["t"] == "chain" && x["track"] == "map") || x["t"] == "error", 120_000)?;
                let st = c["slots"][0]["status"].as_str().map(String::from);
                if c["t"] == "error" || st.as_deref().is_some_and(|s| !s.is_empty() && s != "loading") { ok = st.as_deref() == Some("ok"); break; }
            }
            if ok {
                h.ws.send(&json!({"t": "presets", "track": "map", "key": "m"}))?;
                let l = h.ws.next(&|x| x["t"] == "presets" && x["track"] == "map", 60_000)?;
                for p in l["list"].as_array().cloned().unwrap_or_default() {
                    entries.push(Entry::make(p["name"].as_str().unwrap_or(""), p["folder"].as_str().unwrap_or(""), None, None, "host", None));
                }
            }
            Ok(())
        })();
        h.close();
        r
        };
        // A host that went away or never answered ("timeout waiting", "closed"): a new one, once, as Node's sound map does.
        if let Err(e) = ask(&mut entries) {
            let m = e.to_string().to_lowercase();
            if !(m.contains("unreachable") || m.contains("timeout waiting") || m.contains("closed")) { return Err(e); }
            entries.clear();
            std::thread::sleep(std::time::Duration::from_secs(5));
            ask(&mut entries)?;
        }
    }
    // A host list that is one name over and over ("ProgramChan", "Default") is a placeholder, not presets.
    // So is a list of numbers ("0" to "127", "Program 12"): empty program slots.
    let counts = |entries: &[Entry], nm: &str| entries.iter().filter(|e| e.name == nm).count();
    let numbered = entries.len() > 8 && entries.iter().filter(|e| is_numbered_name(&e.name)).count() as f64 > entries.len() as f64 / 2.0;
    let snapshot: Vec<usize> = entries.iter().map(|e| counts(&entries, &e.name)).collect();
    let keep: Vec<bool> = entries.iter().enumerate().map(|(i, e)| !(snapshot[i] > 3 || (numbered && is_numbered_name(&e.name)))).collect();
    let mut k = keep.iter();
    entries.retain(|_| *k.next().unwrap());
    for (kind, product) in reader_for(&vendor, &name) {
        let host_names: HashSet<String> = entries.iter().map(|e| e.name.to_lowercase()).collect();
        let read: Vec<Entry> = match kind {
            "spectrasonics" => spectrasonics_library(&product),
            "arturia" => { if Path::new(ARTURIA_DB).exists() { bail!("library map {name}: Arturia's preset database ({ARTURIA_DB}) isn't read by the Rust CLI yet (use the Node togeda)"); } vec![] }
            _ => fabfilter_library(&product),
        };
        for e in read {
            // A library sound the plug-in also lists to the host loads by name: kept once, as the host's.
            let same = if host_names.contains(&e.name.to_lowercase()) { entries.iter().position(|x| x.source == "host" && x.name.to_lowercase() == e.name.to_lowercase()) } else { None };
            match same {
                Some(i) => {
                    let x = &mut entries[i];
                    let folder = if e.folder.is_empty() { x.folder.clone() } else { e.folder.clone() };
                    let mut j = match &x.j { J::Obj(o) => o.clone(), _ => vec![] };
                    let mut set = |k: &str, v: Option<J>| { if let Some(v) = v { match j.iter_mut().find(|p| p.0 == k) { Some(p) => p.1 = v, None => j.push((k.to_string(), v)) } } else { j.retain(|p| p.0 != k); } };
                    set("folder", Some(s(folder)));
                    set("tags", e.j.get("tags").cloned());
                    set("description", e.j.get("description").cloned());
                    *x = Entry::from_j(J::Obj(j));
                }
                None => entries.push(e),
            }
        }
    }
    if entries.is_empty() { bail!("{name}: nothing to map (it lists no presets to the host, and Togeda can't read its library files)"); }
    let first = |idx: usize| reader_for(&vendor, &name).iter().any(|r| r.0 == ["spectrasonics", "arturia"][idx]);
    let lib_vendor = if !vendor.is_empty() { vendor.clone() } else if first(0) { "Spectrasonics".into() } else if first(1) { "Arturia".into() } else { String::new() };
    let plugin = info.as_ref().map_or(name.clone(), |i| i.id.clone());
    let lib = obj(vec![("plugin", s(plugin.clone())), ("name", s(name.clone())), ("vendor", s(lib_vendor.clone())), ("mappedAt", s(iso(now_ms()))), ("entries", arr(entries.iter().map(|e| e.j.clone()).collect()))]);
    std::fs::write(lib_file(&plugin), lib.compact())?;
    let mut by_folder: Vec<(String, usize)> = vec![];
    for e in &entries {
        let top = e.folder.split('/').next().unwrap_or("");
        let top = if top.is_empty() { "(presets)" } else { top };
        match by_folder.iter_mut().find(|x| x.0 == top) { Some(x) => x.1 += 1, None => by_folder.push((top.to_string(), 1)) }
    }
    let host_n = entries.iter().filter(|e| e.source == "host").count();
    if as_json {
        return Ok(obj(vec![("plugin", s(plugin)), ("name", s(name)), ("entries", n(entries.len() as f64)), ("loadableByName", n(host_n as f64)), ("folders", js_obj(by_folder.iter().map(|(k, v)| (k.clone(), n(*v as f64))).collect()))]).compact());
    }
    let mut sorted = by_folder.clone();
    sorted.sort_by(|x, y| y.1.cmp(&x.1));
    let mut out = vec![format!("{name}: {} sounds mapped ({host_n} load by name with fx … preset; {} from its library files, {})", entries.len(), entries.len() - host_n,
        if lib_vendor == "Spectrasonics" { "loaded with fx … patch, fxrack or effect" } else { "picked in its own browser" })];
    out.extend(sorted.iter().take(30).map(|(f, c)| format!("  {:>5}  {f}", c)));
    Ok(out.join("\n"))
}

fn search(a: &Args, words: &[String], as_json: bool) -> Result<String> {
    let w: Vec<String> = words.iter().map(|x| x.to_lowercase()).collect();
    let only = if flag_on(a, "plugin") { a.str("plugin").map(|p| p.to_lowercase()) } else { None };
    let limit = if flag_on(a, "max") { flag_num(a, "max")? } else { 40.0 };
    let mut hits: Vec<(Entry, String)> = vec![];
    for l in all_libraries()? {
        if let Some(o) = &only { if !l.name.to_lowercase().contains(o.as_str()) { continue; } }
        for e in &l.entries {
            let tags = e.j.get("tags").map_or("{}".to_string(), |t| t.compact());
            let hay = format!("{} {} {} {}", e.name, e.folder, tags, e.description).to_lowercase();
            if w.iter().all(|x| hay.contains(x.as_str())) { hits.push((e.clone(), l.name.clone())); }
        }
    }
    let shown = take_n(&hits, limit);
    if as_json {
        return Ok(obj(vec![("found", n(hits.len() as f64)), ("sounds", arr(shown.iter().map(|(e, p)| { let mut j = match &e.j { J::Obj(o) => o.clone(), _ => vec![] }; match j.iter_mut().find(|x| x.0 == "plugin") { Some(x) => x.1 = s(p.clone()), None => j.push(("plugin".into(), s(p.clone()))) } J::Obj(j) }).collect()))]).compact());
    }
    let mut lines: Vec<String> = shown.iter().map(|(e, p)| format!("{p}: {}  [{}]{}{}", e.name, e.folder, if e.source == "host" { "  (loads by name)" } else { "" }, if e.description.is_empty() { String::new() } else { format!("  {}", js_slice_chars(&e.description, 100)) })).collect();
    lines.push(format!("{} found", hits.len()));
    Ok(lines.join("\n"))
}

fn find(a: &Args, words: &[String], filters: bool, as_json: bool) -> Result<String> {
    let q = words.first().map_or("", String::as_str);
    let Some(lib) = mapped_library(q)? else { bail!("no mapped library \"{q}\": togeda library map <plug-in> first") };
    if filters {
        let vals = lib_facet_values(&lib.entries);
        let only = if flag_on(a, "filter") { a.str("filter").map(|f| f.to_lowercase()) } else { None };
        let keys: Vec<&(String, Vec<(String, usize)>)> = vals.iter().filter(|(k, _)| only.as_ref().is_none_or(|o| k == o)).collect();
        let sorted = |m: &Vec<(String, usize)>| { let mut v = m.clone(); v.sort_by(|x, y| y.1.cmp(&x.1)); v };
        if as_json { return Ok(js_obj(keys.iter().map(|(k, m)| (k.clone(), js_obj(sorted(m).into_iter().map(|(v, c)| (v, n(c as f64))).collect()))).collect()).compact()); }
        let max = if flag_on(a, "max") { flag_num(a, "max")? } else if only.is_some() { 10_000.0 } else { 12.0 };
        let mut out = vec![format!("{}: {} sounds; filters (values, most used first):", lib.name, lib.entries.len())];
        for (k, m) in keys {
            let m = sorted(m);
            out.push(format!("  --{k} ({}): {}{}", m.len(), take_n(&m, max).iter().map(|(v, c)| format!("{v} {c}")).collect::<Vec<_>>().join(" · "), if m.len() as f64 > max { " …" } else { "" }));
        }
        return Ok(out.join("\n"));
    }
    let hits = lib_find(&lib.entries, &filter_flags(a), &words[1..]);
    let max = if flag_on(a, "max") { flag_num(a, "max")? } else { 40.0 };
    let shown = take_n(&hits, max);
    if as_json { return Ok(obj(vec![("found", n(hits.len() as f64)), ("sounds", arr(shown.iter().map(|e| e.j.clone()).collect()))]).compact()); }
    let mut lines: Vec<String> = shown.iter().enumerate().map(|(i, e)| format!("{} {}", i + 1, entry_line(e))).collect();
    lines.push(format!("{} found", hits.len()));
    Ok(lines.join("\n"))
}

// ---------- the sound map, read as a lookup ----------

/// A drum sound's kind: from its name and folder first, else from its numbers.
const DRUM_WORDS: [&str; 8] = ["kick", "hat", "snare", "clap", "cymbal", "tom", "shaker", "perc"];
/// `\b` before `lit` (when `left`), an optional plural `s`, `\b` after (when `right`), anywhere in the lower-case `l`.
fn rx(l: &str, lit: &str, left: bool, plural: bool, right: bool) -> bool {
    let b = l.as_bytes();
    let wordc = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    let mut from = 0;
    while let Some(p) = l[from..].find(lit) {
        let i = from + p;
        let e = i + lit.len();
        let lb = !left || i == 0 || !wordc(i - 1);
        if lb {
            if !right { return true; }
            if !wordc(e) || (plural && b.get(e) == Some(&b's') && !wordc(e + 1)) { return true; }
        }
        from = i + 1;
        if from >= l.len() { break; }
    }
    false
}
fn drum_re(kind: &str, t: &str) -> bool {
    let l = t.to_lowercase();
    let c = |x: &str| l.contains(x);
    match kind {
        "kick" => rx(&l, "kick", true, true, true) || rx(&l, "bd", true, false, true) || c("bass drum") || c("bassdrum"),
        "hat" => rx(&l, "hat", true, true, true) || rx(&l, "hihat", false, true, true) || rx(&l, "hi-hat", false, true, true) || rx(&l, "hh", true, false, true) || rx(&l, "hihat", true, false, false),
        "snare" => rx(&l, "snare", true, true, true) || rx(&l, "rimshot", true, true, true) || rx(&l, "rim shot", true, true, true) || rx(&l, "rim", true, true, true),
        "clap" => rx(&l, "clap", true, true, true) || c("hand clap") || c("handclap") || rx(&l, "snap", true, true, true),
        "cymbal" => c("cymbal") || rx(&l, "crash", true, false, false) || rx(&l, "ride", true, false, true) || rx(&l, "splash", true, false, true),
        "tom" => rx(&l, "tom", true, true, true),
        "shaker" => c("shaker") || c("tambourine") || rx(&l, "tamb", true, false, true) || c("maraca"),
        _ => rx(&l, "perc", true, true, true) || c("percussion") || rx(&l, "hit", true, true, true) || rx(&l, "drum", true, true, true),
    }
}

pub struct SoundRow { pub row: J, pub score: f64 }
pub struct Lookup { pub rows_total: usize, pub top: Vec<SoundRow>, pub role: Option<String>, pub drum: Option<String>, pub w: String }

fn drum_kind(r: &J) -> Option<String> {
    let name = js_str(r.get("name"));
    let t = format!("{name} {}", js_str(r.get("folder")));
    for k in DRUM_WORDS { if k != "perc" && drum_re(k, &name) { return Some(k.into()); } }
    for k in DRUM_WORDS { if k != "perc" && drum_re(k, &t) { return Some(k.into()); } }
    let z = |k: &str| { let x = js_f(r.get(k)); if x.is_nan() || x == 0.0 { 0.0 } else { x } };
    let (att, tail, cen, low, noisy) = (z("attackMs"), z("tailMs"), z("cen"), z("lowShare"), z("noisy"));
    if !(att <= 30.0 && tail <= 600.0) { return if drum_re("perc", &t) { Some("perc".into()) } else { None }; }
    if low >= 0.3 && cen < 900.0 { return Some("kick".into()); }
    if cen >= 4500.0 { return Some("hat".into()); }
    if noisy >= 0.4 && cen >= 900.0 { return Some("snare".into()); }
    Some("perc".into())
}

/// `/\b(kick|snare|clap|hat|hihat|hi-hat|cymbal|tom|shaker)s?\b/` first match's kind, in `w`.
fn find_drum(w: &str) -> Option<String> {
    let b = w.as_bytes();
    let alts = ["kick", "snare", "clap", "hat", "hihat", "hi-hat", "cymbal", "tom", "shaker"];
    let wordc = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    for i in 0..b.len() {
        if !w.is_char_boundary(i) || (i > 0 && wordc(b[i - 1])) { continue; }
        for al in alts {
            if w[i..].starts_with(al) {
                let e = i + al.len();
                for e2 in [e + 1, e] {
                    if e2 == e + 1 && !(b.get(e) == Some(&b's')) { continue; }
                    if e2 >= b.len() || !wordc(b[e2]) {
                        let k = if al == "hihat" || al == "hi-hat" { "hat" } else { al };
                        return Some(k.to_string());
                    }
                }
            }
        }
    }
    None
}
fn find_role(w: &str) -> Option<String> {
    let b = w.as_bytes();
    let wordc = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    for i in 0..b.len() {
        if !w.is_char_boundary(i) || (i > 0 && wordc(b[i - 1])) { continue; }
        for al in ["pad", "bass", "pluck", "keys", "lead", "percussion", "texture"] {
            if w[i..].starts_with(al) { let e = i + al.len(); if e >= b.len() || !wordc(b[e]) { return Some(al.to_string()); } }
        }
    }
    None
}

const KNOWN: &[&str] = &["clean", "pure", "no", "dirt", "mud", "clear", "dark", "bright", "airy", "warm", "slow", "fast", "tight", "punchy", "wide", "mono", "narrow", "still", "steady", "moving", "evolving", "dry", "wet", "spacious", "big", "long", "short", "tail", "release", "slowly", "swell", "pulsing", "static", "atmosphere", "ambient", "soundscape", "attack", "closed", "open", "soft", "hard", "deep", "snappy", "kick", "snare", "clap", "hat", "hats", "cymbal", "tom", "shaker", "pad", "bass", "pluck", "keys", "lead", "percussion", "texture", "and", "with", "a", "the", "of", "sound", "sounds", "very", "much"];

fn has_any(w: &str, alts: &[&str]) -> bool { alts.iter().any(|a| w.contains(a)) }

/// togeda.ts `soundLookup`'s ranking: the map's rows nearest the words.
pub fn lookup(product: &str, words: &[String], role_flag: Option<&str>, max: f64) -> Result<Lookup> {
    if !map_dir().exists() { bail!("togeda library sound-map {product} first"); }
    let w = words.join(" ").to_lowercase();
    let drum = find_drum(&w);
    let role: Option<String> = match role_flag { Some(r) => Some(r.to_string()), None => if drum.is_some() { None } else { find_role(&w) } };
    let free: Vec<&str> = {
        let mut v = vec![];
        for x in w.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')) { if x.chars().count() >= 3 && !KNOWN.contains(&x) { v.push(x); } }
        v
    };
    let raw: Vec<String> = if map_all().exists() { std::fs::read_to_string(map_all())?.split('\n').map(String::from).collect() } else {
        let mut v = vec![];
        for p in sorted_dir(&map_dir()) { v.push(std::fs::read_to_string(&p).map_err(|e| anyhow!("{}: {e}", p.display()))?); }
        v
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut rows: Vec<J> = vec![];
    for l in raw.iter().rev() {
        let Some(r) = parse_ordered(l) else { continue };
        let k = format!("{}|{}", js_str(r.get("folder")), js_str(r.get("name")));
        if !seen.insert(k) { continue; }
        let prod = r.get("product");
        if truthy(r.get("error")) || truthy(r.get("copyOf")) || (truthy(prod) && js_str(prod).to_lowercase() != product.to_lowercase()) { continue; }
        rows.push(r);
    }
    let score = |r: &J| -> f64 {
        let mut sc = 0.0;
        let rough: Vec<f64> = r.get("rough").map_or("0/0/0".to_string(), |x| js_str(Some(x))).split('/').map(js_number).collect();
        let (rm, rt) = (rough.get(1).copied().unwrap_or(f64::NAN), rough.get(2).copied().unwrap_or(f64::NAN));
        let cen = n_of(r, "cen").unwrap_or(1000.0);
        let nn = |k: &str| n_of(r, k);
        if let Some(ro) = role.as_ref().filter(|r| !r.is_empty()) { if !js_str(r.get("roles")).split(',').any(|x| x == ro) { sc += 5.0; } }
        if let Some(dr) = &drum {
            let kind = drum_kind(r);
            let (att, tail) = (nn("attackMs").unwrap_or(50.0), nn("tailMs").unwrap_or(500.0));
            sc += match kind.as_deref() { Some(k) if k == dr => 0.0, Some("perc") => 3.0, Some(_) => 4.0, None => 8.0 };
            // Named for it outright ("Distant Kick") beats a hit that only sounds like one.
            if drum_re(dr, &js_str(r.get("name"))) { sc -= 1.0; }
            for x in ["closed", "open", "acoustic", "electric", "808", "909", "vinyl"] { if w.contains(x) && js_str(r.get("name")).to_lowercase().contains(x) { sc -= 1.0; } }
            if has_any(&w, &["punch", "snappy", "tight", "short", "closed"]) { sc += ((tail - 150.0) / 300.0).jmax0() + ((att - 10.0) / 20.0).jmax0(); }
            if has_any(&w, &["open", "long", "boom"]) { sc += ((400.0 - tail) / 300.0).jmax0(); }
            if has_any(&w, &["deep", "sub", "low"]) { sc += (0.5 - nn("lowShare").unwrap_or(0.0)).jmax0() * 3.0; }
        }
        let nf = format!("{} {}", js_str(r.get("name")), js_str(r.get("folder"))).to_lowercase();
        for x in &free { if nf.contains(x) { sc -= 1.5; } }
        if has_any(&w, &["clean", "pure", "no dirt"]) { sc += (rm - 1.0).jmax0() + (rt - 1.2).jmax0() + nn("rich").unwrap_or(0.0) * 2.0 + if !match r.get("problems") { None | Some(J::Null) => String::new(), x => js_str(x) }.is_empty() { 2.0 } else { 0.0 }; }
        if has_any(&w, &["no mud", "clear"]) { sc += (nn("mud").unwrap_or(0.0) - 0.3).jmax0() * 6.0; }
        if w.contains("dark") { sc += (cen / 600.0).log2().jmax0(); }
        if has_any(&w, &["bright", "airy"]) { sc += (2500.0 / cen).log2().jmax0(); }
        if w.contains("warm") { sc += (cen / 800.0).log2().abs(); }
        if w.contains("slow") { sc += ((150.0 - nn("attackMs").unwrap_or(0.0)) / 100.0).jmax0(); }
        if has_any(&w, &["fast", "tight", "punchy"]) { sc += ((nn("attackMs").unwrap_or(0.0) - 20.0) / 50.0).jmax0(); }
        let width = js_str(r.get("width"));
        if w.contains("wide") { sc += if width == "wide" { 0.0 } else if width == "some" { 0.5 } else { 1.5 }; }
        if has_any(&w, &["mono", "narrow"]) { sc += if width == "mono" { 0.0 } else { 1.0 }; }
        if has_any(&w, &["still", "steady"]) { sc += nn("motion").unwrap_or(0.0) * 2.0; }
        if has_any(&w, &["moving", "evolving"]) { sc += 1.0 - nn("motion").unwrap_or(0.0); }
        // The long take (rows with `long`): how it changes over 20 s and how long it rings; a row without one counts as unsure.
        let lg = r.get("long").filter(|x| truthy(Some(x)));
        let evo = lg.map(|l| js_str(l.get("evolution")));
        if w.contains("evolv") { sc += match &evo { None => 1.5, Some(e) => if e == "evolving" || e == "slow swell" { 0.0 } else { 1.0 } }; }
        if w.contains("swell") { sc += match &evo { None => 1.5, Some(e) => if e == "slow swell" { 0.0 } else { 1.0 } }; }
        if has_any(&w, &["puls", "throb"]) { sc += match &evo { None => 1.5, Some(e) => if e == "pulsing" { 0.0 } else { 1.0 } }; }
        if (w.contains("static") || w.contains("steady")) && lg.is_some() { sc += if evo.as_deref() == Some("static") { 0.0 } else { 0.7 }; }
        if long_tail_words(&w) {
            sc += match lg { None => 1.5, Some(l) => { let t = if truthy(l.get("tailCapped")) { 10000.0 } else { let x = js_f(l.get("tailMs")); if x.is_nan() || x == 0.0 { 0.0 } else { x } }; ((6000.0 - t) / 3000.0).jmax0() } };
        }
        if has_any(&w, &["atmo", "ambien", "soundscape"]) {
            let h = format!("{} {}", js_str(r.get("folder")), js_str(r.get("roles"))).to_lowercase();
            sc += if has_any(&h, &["textur", "atmo", "ambien", "soundscape", "pad"]) { 0.0 } else { 1.0 };
        }
        if w.contains("dry") { sc += nn("wet").unwrap_or(0.0) * 2.0; }
        if has_any(&w, &["wet", "spacious", "big"]) { sc += 1.0 - nn("wet").unwrap_or(0.0); }
        sc
    };
    let mut ranked: Vec<SoundRow> = rows.iter().map(|r| SoundRow { score: score(r), row: r.clone() }).collect();
    ranked.sort_by(|x, y| (x.score - y.score).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(Lookup { rows_total: rows.len(), top: take_n(&ranked, max).into_iter().collect(), role, drum, w })
}
impl Clone for SoundRow { fn clone(&self) -> Self { SoundRow { row: self.row.clone(), score: self.score } } }
/// `/long (tail|release)|rings? (on|long)/`.
fn long_tail_words(w: &str) -> bool { has_any(w, &["long tail", "long release", "ring on", "ring long", "rings on", "rings long"]) }

fn sounds(a: &Args, product: &str, words: &[String], as_json: bool) -> Result<String> {
    let t0 = std::time::Instant::now();
    let max = if flag_on(a, "max") { flag_num(a, "max")? } else { 5.0 };
    let l = lookup(product, words, flag_str(a, "role"), max)?;
    let ms = t0.elapsed().as_millis() as f64;
    if as_json { return Ok(obj(vec![("ms", n(ms)), ("of", n(l.rows_total as f64)), ("top", arr(l.top.iter().map(|x| x.row.clone()).collect()))]).pretty()); }
    let mut out = vec![format!("{} of {} mapped {product} sounds for \"{}\"{}, in {} ms:", l.top.len(), l.rows_total, l.w, match (&l.role, &l.drum) { (Some(r), _) if !r.is_empty() => format!(" ({r})"), (_, Some(d)) => format!(" ({d})"), _ => String::new() }, num(ms))];
    for (i, x) in l.top.iter().enumerate() {
        let r = &x.row;
        let g = |k: &str| js_str(r.get(k));
        let lg = r.get("long").filter(|y| truthy(Some(y)));
        let long = match lg { Some(y) if !truthy(y.get("error")) => format!(" · over 20 s: {}, tail {}", js_str(y.get("evolution")), if truthy(y.get("tailCapped")) { "10 s+".to_string() } else { format!("{} s", fmt_f(js_round(js_f(y.get("tailMs")) / 100.0) / 10.0)) }), _ => String::new() };
        let kind = if l.drum.is_some() { format!("{} · tail {} ms", drum_kind(r).unwrap_or_else(|| "not a hit".into()), g("tailMs")) } else { g("roles") };
        out.push(format!("{}. {}  [{}]  {} · attack {} ms · tone {} Hz · {} · mud {} · range {}{}{}", i + 1, g("name"), g("folder"), kind, g("attackMs"), fmt_f(js_round(js_f(r.get("cen")))),
            g("width"), g("mud"), match r.get("range") { None | Some(J::Null) => "—".to_string(), x if !truthy(x) => "—".to_string(), x => js_str(x) },
            if truthy(r.get("problems")) { format!(" · {}", g("problems")) } else { String::new() }, long));
    }
    Ok(out.join("\n"))
}

// ---------- the FX map read by words ----------

struct FxRow { row: J }
fn fx_by_words(words: &str, max: f64) -> Vec<FxRow> {
    let w = words.to_lowercase();
    let dir = lib_dir().join("fx-vibes");
    if !dir.exists() { return vec![]; }
    let rows: Vec<J> = sorted_dir(&dir).iter().filter_map(|f| std::fs::read_to_string(f).ok().and_then(|t| parse_ordered(&t))).filter(|r| r.get("delta").is_some_and(|d| truthy(Some(d))) && js_str(r.get("source")) == "pad").collect();
    let d = |r: &J, k: &str| -> f64 { match r.get("delta").and_then(|x| x.get(k)) { None | Some(J::Null) => 0.0, x => js_f(x) } };
    let score = |r: &J| -> f64 {
        let mut sc = 0.0;
        // (Each in about its range across the map: decay to 1 s, width to 300, tone an octave or two.)
        if has_any(&w, &["long", "tail", "space", "verb", "wet"]) { sc += (if matches!(r.get("delta").and_then(|x| x.get("decay")), Some(J::Null)) { -1.0 } else { d(r, "decay") / 300.0 }) + d(r, "wet") * 5.0; }
        if w.contains("wide") { sc += (d(r, "wm") / 300.0).min(1.0); }
        if w.contains("dark") { sc -= d(r, "cen"); }
        if has_any(&w, &["bright", "air"]) { sc += d(r, "cen"); }
        if has_any(&w, &["mov", "motion", "chorus", "wobble"]) { sc += d(r, "motion") * 3.0; }
        if !has_any(&w, &["dirt", "grit", "lofi", "lo-fi", "tape", "crush"]) { sc -= d(r, "grit").jmax0() * 6.0 + d(r, "harsh").jmax0() * 6.0; }
        if w.contains("clean") { sc -= d(r, "grit").abs() * 6.0; }
        sc -= d(r, "level").abs() / 4.0 + (d(r, "cen").abs() - 0.3).jmax0() * (if has_any(&w, &["dark", "bright", "air"]) { 0.0 } else { 2.0 });
        sc
    };
    let mut v: Vec<(f64, J)> = rows.into_iter().map(|r| (score(&r), r)).collect();
    v.sort_by(|x, y| (y.0 - x.0).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    take_n(&v, max).into_iter().map(|x| FxRow { row: x.1 }).collect()
}

// ---------- the map's private copy ----------

const MAP_OUT_DROP: [&str; 4] = ["tags", "description", "descr", "keywords"];
fn map_key(product: &str, folder: &str, name: &str) -> String { sha1_hex(format!("{product}|{folder}|{name}|map1").as_bytes())[..20].to_string() }
fn map_rows(file: &Path) -> Vec<(String, J)> {
    let mut by: Vec<(String, J)> = vec![];
    let Ok(t) = std::fs::read_to_string(file) else { return by };
    for l in t.split('\n') {
        let Some(r) = parse_ordered(l) else { continue };
        let k = format!("{}|{}", js_str(r.get("folder")), js_str(r.get("name")));
        match by.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 = r, None => by.push((k, r)) }
    }
    by
}
fn set_key(o: &mut Vec<(String, J)>, k: &str, v: J) { match o.iter_mut().find(|p| p.0 == k) { Some(p) => p.1 = v, None => o.push((k.to_string(), v)) } }

fn gzip(data: &[u8]) -> Vec<u8> {
    use flate2::{write::GzEncoder, Compression};
    let mut e = GzEncoder::new(vec![], Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}
fn gunzip(data: &[u8]) -> Result<Vec<u8>> {
    use flate2::read::GzDecoder;
    if data.len() < 2 || data[0] != 0x1f || data[1] != 0x8b { bail!("incorrect header check"); }
    let mut out = vec![];
    GzDecoder::new(data).read_to_end(&mut out).map_err(|_| anyhow!("unexpected end of file"))?;
    Ok(out)
}
fn enoent(p: &Path, e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::NotFound { anyhow!("ENOENT: no such file or directory, open '{}'", p.display()) } else { anyhow!("{}: {e}", p.display()) }
}

fn map_export(product: &str, a: &Args) -> Result<String> {
    if !flag_on(a, "private") { bail!("library export <plug-in> --private [--with-tags] [--out dir]: the map stays private (Leo 2026-11-30), so say so"); }
    let with_tags = flag_on(a, "with-tags");
    let mut index: Vec<(String, Entry)> = vec![];
    if with_tags {
        for f in json_files(&lib_dir()) {
            let Ok(t) = std::fs::read_to_string(&f) else { continue };
            let Some(l) = parse_ordered(&t) else { continue };
            if js_str(l.get("name")).to_lowercase() == product.to_lowercase() {
                if let Some(J::Arr(es)) = l.get("entries") { for e in es { let e = Entry::from_j(e.clone()); let k = format!("{}|{}", e.folder, e.name).to_lowercase(); match index.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 = e, None => index.push((k, e)) } } }
            }
        }
    }
    let out = resolve(flag_str(a, "out").unwrap_or("."));
    let clean = |r: &J| -> J {
        let mut o: Vec<(String, J)> = match r { J::Obj(o) => o.iter().filter(|(k, _)| !MAP_OUT_DROP.contains(&k.as_str())).cloned().collect(), x => return x.clone() };
        if with_tags {
            let k = format!("{}|{}", js_str(r.get("folder")), js_str(r.get("name"))).to_lowercase();
            if let Some((_, e)) = index.iter().find(|x| x.0 == k) {
                if let Some(J::Obj(t)) = e.j.get("tags") { if !t.is_empty() { set_key(&mut o, "tags", e.j.get("tags").unwrap().clone()); } }
                if let Some(c) = fget(&facets(e), "category").first() { set_key(&mut o, "category", s(c.clone())); }
                if !e.description.is_empty() { set_key(&mut o, "description", s(e.description.clone())); }
            }
        }
        J::Obj(o)
    };
    std::fs::create_dir_all(&out)?;
    let product_ok = |r: &J| !truthy(r.get("product")) || js_str(r.get("product")).to_lowercase() == product.to_lowercase();
    let sounds: Vec<J> = map_rows(&map_all()).into_iter().map(|x| x.1).filter(|r| product_ok(r)).map(|r| clean(&r)).collect();
    let fx_dir = lib_dir().join("fx-vibes");
    let fx: Vec<J> = if fx_dir.exists() { sorted_dir(&fx_dir).iter().filter_map(|f| std::fs::read_to_string(f).ok().and_then(|t| parse_ordered(&t))).filter(|r| product_ok(r)).map(|r| clean(&r)).collect() } else { vec![] };
    let mut said = vec![];
    for (name, rows) in [("sound-map.jsonl.gz", &sounds), ("fx-map.jsonl.gz", &fx)] {
        let f = out.join(format!("{}-{name}", product.to_lowercase()));
        let body = rows.iter().map(|r| r.compact()).collect::<Vec<_>>().join("\n") + "\n";
        std::fs::write(&f, gzip(body.as_bytes()))?;
        let kb = js_round(std::fs::metadata(&f)?.len() as f64 / 1024.0);
        said.push(format!("{}: {} rows, {} KB{}", f.display(), rows.len(), num(kb), if with_tags { format!(", {} with tags, {} with descriptions", rows.iter().filter(|r| truthy(r.get("tags"))).count(), rows.iter().filter(|r| truthy(r.get("description"))).count()) } else { String::new() }));
    }
    let mut lines = vec![format!("{product} map exported (private: your own licensed library, not for redistribution; {}):", if with_tags { "with its tags, categories and descriptions, Spectrasonics' text" } else { "no tags or descriptions" })];
    lines.extend(said.iter().map(|x| format!("  {x}")));
    Ok(lines.join("\n"))
}

/// Files from `library export` into this computer's map: rows it doesn't have yet (or --replace).
fn map_import(files: &[String], a: &Args) -> Result<String> {
    if files.is_empty() { bail!("library import <file.jsonl.gz>… [--replace]"); }
    std::fs::create_dir_all(map_dir())?;
    let fx_dir = lib_dir().join("fx-vibes");
    std::fs::create_dir_all(&fx_dir)?;
    let have = map_rows(&map_all());
    let replace = flag_on(a, "replace");
    let mut said = vec![];
    for file in files {
        let p = resolve(file);
        let raw = std::fs::read(&p).map_err(|e| enoent(&p, e))?;
        let text = String::from_utf8_lossy(&gunzip(&raw)?).to_string();
        let mut rows = vec![];
        for l in text.split('\n').filter(|l| !l.is_empty()) { rows.push(parse_ordered(l).ok_or_else(|| anyhow!("Unexpected token in JSON at position 0"))?); }
        let (mut added, mut kept) = (0, 0);
        for r in rows {
            let product = match r.get("product") { None | Some(J::Null) => "Omnisphere".to_string(), x => js_str(x) };
            if r.get("delta").is_some() || r.get("dry").is_some() {
                let key = sha1_hex(format!("{product}|{}|{}|{}|{}", js_str(r.get("kind")), js_str(r.get("folder")), js_str(r.get("name")), js_str(r.get("source"))).as_bytes())[..20].to_string();
                let f = fx_dir.join(format!("{key}.json"));
                if f.exists() && !replace { kept += 1; continue; }
                std::fs::write(&f, r.compact())?;
                added += 1;
            } else {
                let k = format!("{}|{}", js_str(r.get("folder")), js_str(r.get("name")));
                let f = map_dir().join(format!("{}.json", map_key(&product, &js_str(r.get("folder")), &js_str(r.get("name")))));
                if (have.iter().any(|x| x.0 == k) || f.exists()) && !replace { kept += 1; continue; }
                std::fs::write(&f, r.compact())?;
                let mut all = std::fs::OpenOptions::new().append(true).create(true).open(map_all())?;
                writeln!(all, "{}", r.compact())?;
                added += 1;
            }
        }
        said.push(format!("{}: {added} added, {kept} already here", p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()));
    }
    Ok(said.join("\n"))
}

// ---------- Freesound ----------

fn freesound(words: &[String], a: &Args) -> Result<String> {
    let key_file = host::keep_dir().join("freesound.json");
    if let (Some(k), true) = (flag_str(a, "key"), words.is_empty()) {
        if let Some(d) = key_file.parent() { std::fs::create_dir_all(d)?; }
        // Mode 0600 from the first byte: the key is never readable by others, even for an instant.
        #[cfg(unix)] {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&key_file)?;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            f.write_all(obj(vec![("key", s(k))]).compact().as_bytes())?;
        }
        #[cfg(not(unix))] { std::fs::write(&key_file, obj(vec![("key", s(k))]).compact())?; }
        return Ok("Freesound key saved (only this computer has it)".into());
    }
    let key = match std::env::var("FREESOUND_API_KEY") {
        Ok(k) => Some(k),
        Err(_) => if key_file.exists() { parse_ordered(&std::fs::read_to_string(&key_file)?).and_then(|j| match j.get("key") { Some(J::Str(k)) => Some(k.clone()), _ => None }) } else { None },
    };
    if key.as_deref().is_none_or(str::is_empty) { bail!("no Freesound API key: get one at https://freesound.org/apiv2/apply, then togeda library freesound --key <key>"); }
    if words.is_empty() { bail!("library freesound <words> [--bpm n] [--key \"C minor\"] [--loop] [--cc0] [--max n] [--import <project> --pick 1,2]"); }
    bail!("library freesound <words> isn't ported to the Rust CLI yet (it searches freesound.org over HTTPS; use the Node togeda)")
}

// ---------- `fx … preset` against the mapped library ----------

/// The error `pluginPresets` gives for a name the plug-in doesn't list when its mapped library has it in its files
/// (None: no such sound, or no library file for this plug-in).
pub fn preset_in_library(plugin_id: &str, plugin_name: &str, vendor: &str, want: &str, nth: usize) -> Result<Option<String>> {
    let f = lib_file(plugin_id);
    if !f.exists() { return Ok(None); }
    let lib = read_library(&f)?;
    let w = want.to_lowercase();
    let Some(hit) = lib.entries.iter().find(|e| e.source == "files" && e.name.to_lowercase().contains(&w)) else { return Ok(None) };
    Ok(Some(if vendor.to_lowercase().contains("spectrasonics") { format!("\"{}\" is in {plugin_name}'s library files: fx … patch {nth} \"{}\" loads it", hit.name, hit.name) } else { format!("{plugin_name} loads \"{}\" only from its own browser ({}): ask the person to pick it there", hit.name, hit.folder) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xml_words() {
        assert_eq!(un_xml("A &amp;amp; B &#65;&quot;"), "A &amp; B A\"");
        assert_eq!(un_xml("&lt;x&gt; &#; &#12"), "<x> &#; &#12");
    }
    #[test]
    fn file_table() {
        let t = table_tokens(r#"<DIR name="Pads"><FILE name="Glass.prt_omn" offset="0" size="12"/><DIR name="Deep"></DIR></DIR><FILE name="x" offset="5" size="6"/>"#);
        assert_eq!(t, vec![Tok::Dir("Pads".into()), Tok::File { name: "Glass.prt_omn".into(), offset: 0, size: 12 }, Tok::Dir("Deep".into()), Tok::End, Tok::End, Tok::File { name: "x".into(), offset: 5, size: 6 }]);
    }
    #[test]
    fn kinds() {
        assert_eq!(lib_kind("A.prt_omn"), Some(("A".into(), "patch")));
        assert_eq!(lib_kind("A.mlt_omn"), Some(("A".into(), "multi")));
        assert_eq!(lib_kind("A.fxr_rmx"), Some(("A".into(), "rack")));
        assert_eq!(lib_kind("A.fxp_rmx"), Some(("A".into(), "effect")));
        assert_eq!(lib_kind("A.prt_"), None);
        assert_eq!(lib_kind("A.txt"), None);
    }
    #[test]
    fn plain() {
        assert_eq!(plain_name("PAD │ 12. Glass║extra"), "Glass");
        assert_eq!(plain_name("3. Warm"), "Warm");
    }
    #[test]
    fn modules() {
        let x = r#"<FX><EFFMODULE Type="PRO-Verb" P0="1">a</EFFMODULE> <SAGEEffect Type="X" MixLock="1">b</SAGEEffect></FX>"#;
        let m = fx_modules_of(x).unwrap();
        let v: Vec<&str> = m.split('\u{0}').collect();
        assert_eq!(v[0], r#"<EFFMODULE Type="PRO-Verb" P0="1"  MixLock="0" >a</EFFMODULE>"#);
        assert_eq!(v[1], r#"<EFFMODULE Type="X" MixLock="1">b</EFFMODULE>"#);
    }
    #[test]
    fn words_and_files() {
        assert_eq!(js_split_ws(" a  b "), vec!["", "a", "b", ""]);
        assert_eq!(lib_file("AU:aumu:Ambr:GOSW").file_name().unwrap().to_string_lossy(), "AU_aumu_Ambr_GOSW.json");
        assert!(drum_re("kick", "Distant Kick") && !drum_re("kick", "kickstart") && drum_re("hat", "Open HiHat") && drum_re("snare", "Rim Shots"));
        assert_eq!(find_drum("a dark hihat please").as_deref(), Some("hat"));
        assert_eq!(find_role("dark pads").as_deref(), None);
        assert_eq!(find_role("a dark pad").as_deref(), Some("pad"));
        assert_eq!(take_n(&[1, 2, 3], -1.0), vec![1, 2]);
    }
}
