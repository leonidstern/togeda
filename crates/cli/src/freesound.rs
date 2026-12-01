//! A Freesound sound by id (togeda.ts `freesoundById`, `fsLicense`): its preview downloaded once into
//! ~/.togeda/freesound, its name, tempo and credit. The person's own API key (FREESOUND_API_KEY, else the key file
//! `togeda library freesound --key` keeps); the license is shown in the credit, and Freesound is the one outside sound
//! service agents may use. The download is the system's `curl`, as Node uses `fetch`.
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Fetched { pub file: String, pub name: String, pub bpm: Option<f64>, pub credit: String }

fn keep_dir() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".togeda") }

/// Licenses come as Creative Commons links (…/publicdomain/zero/1.0/, …/licenses/by/4.0/, …/licenses/by-nc/4.0/) or names.
pub fn license_words(l: &str) -> String {
    let low = l.to_lowercase();
    // /licenses\/by\b|Attribution/i
    let by = low.match_indices("licenses/by").any(|(i, m)| low[i + m.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_')));
    if low.contains("publicdomain/zero") || low.contains("creative commons 0") { "CC0 (no credit needed)".into() }
    else if low.contains("by-nc") || low.contains("noncommercial") { "CC BY-NC (credit; not for commercial use)".into() }
    else if by || low.contains("attribution") { "CC BY (credit required)".into() }
    else if low.contains("sampling+") { "Sampling+ (credit; old license, check its terms)".into() }
    else { l.to_string() }
}

/// GET with the person's token: the status and the body (to `to` when given, else returned).
fn get(url: &str, key: &str, to: Option<&Path>) -> Result<(u32, Vec<u8>)> {
    let mut c = Command::new("curl");
    c.args(["-sS", "-L", "-H"]).arg(format!("Authorization: Token {key}")).args(["-w", "\n%{http_code}"]);
    if let Some(p) = to { c.arg("-o").arg(p); }
    let out = c.arg(url).output().map_err(|_| anyhow!("fetch failed"))?;
    if !out.status.success() { bail!("fetch failed"); }
    let mut body = out.stdout;
    let at = body.iter().rposition(|b| *b == b'\n').unwrap_or(0);
    let code: u32 = String::from_utf8_lossy(&body[at..]).trim().parse().unwrap_or(0);
    body.truncate(at);
    Ok((code, body))
}

/// The API key: FREESOUND_API_KEY, else the key file.
fn api_key() -> Option<String> {
    if let Ok(k) = std::env::var("FREESOUND_API_KEY") { return Some(k); }
    let t = std::fs::read_to_string(keep_dir().join("freesound.json")).ok()?;
    serde_json::from_str::<serde_json::Value>(&t).ok()?.get("key")?.as_str().map(String::from)
}

fn strip_audio_ext(n: &str) -> String {
    let low = n.to_lowercase();
    for e in [".wav", ".aif", ".aiff", ".flac", ".mp3", ".ogg"] { if low.ends_with(e) { return n[..n.len() - e.len()].to_string(); } }
    n.to_string()
}

pub fn by_id(id: &str) -> Result<Fetched> {
    let key = api_key().filter(|k| !k.is_empty());
    let Some(key) = key else { bail!("no Freesound API key: get one at https://freesound.org/apiv2/apply, then togeda library freesound --key <key>") };
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) { bail!("freesound:{id}: a Freesound sound's number, like freesound:412233"); }
    let (code, body) = get(&format!("https://freesound.org/apiv2/sounds/{id}/?fields=id,name,license,username,url,previews,bpm"), &key, None)?;
    if !(200..300).contains(&code) { bail!("Freesound {id}: {code}{}", if code == 404 { " (no such sound)" } else { "" }); }
    let x: serde_json::Value = serde_json::from_slice(&body).map_err(|_| anyhow!("Unexpected end of JSON input"))?;
    let s = |k: &str| match &x[k] { serde_json::Value::String(t) => t.clone(), serde_json::Value::Null => "undefined".into(), v => v.to_string() };
    let dir = keep_dir().join("freesound");
    std::fs::create_dir_all(&dir)?;
    let clean: String = { let mut o = String::new(); let mut bad = false; for c in s("name").chars() { if "\\/:*?\"<>|".contains(c) { if !bad { o.push('_'); bad = true; } } else { o.push(c); bad = false; } } o };
    let file = dir.join(format!("{} {}.mp3", s("id"), strip_audio_ext(&clean)));
    if !file.exists() {
        let Some(url) = x["previews"]["preview-hq-mp3"].as_str().filter(|u| !u.is_empty()) else { bail!("{}: no preview to download", s("name")) };
        let (code, _) = get(url, &key, Some(&file))?;
        if !(200..300).contains(&code) { let _ = std::fs::remove_file(&file); bail!("{}: download failed ({code})", s("name")); }
    }
    let name = s("name");
    let (license, user, url) = (s("license"), s("username"), s("url"));
    Ok(Fetched { file: file.to_string_lossy().to_string(), name: strip_audio_ext(&name), bpm: x["bpm"].as_f64().filter(|b| *b != 0.0),
        credit: format!("Freesound: \"{name}\" by {user}, {license} ({}), {url}", license_words(&license)) })
}
