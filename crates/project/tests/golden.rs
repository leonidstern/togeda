//! The TypeScript model's answers, frozen as files in crates/fixtures/parity (see crates/fixtures/README.md): no Node needed.
//! - `<name>.dump.json`: the Rust reader's canonical dump of `<name>.togeda` must equal the page's (parity/compare.mjs).
//! - `edit/<name>.json`: the same script of edits run with the Rust Editor gives the file the page's Model wrote
//!   (parity/edit-parity.mjs), read back and compared.
//! - `scenario/*`: concurrent edits that merge to one result, Undo that keeps a collaborator's newer change, the 200-step cap
//!   (parity/edit-merge.mjs).
//! Numbers match within 1e-9 (relative), everything else exactly, as compare.mjs does.
use serde_json::Value;
use std::path::{Path, PathBuf};
use togeda_project::canon::canonical;
use togeda_project::edit::{script::Runner, Editor, Env};

fn fix() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity") }
fn json(p: &Path) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }
fn dump(p: &Path) -> Value { canonical(&togeda_project::open_song(p).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()))) }

/// Differences between two JSON values, as paths (the first few).
fn diff(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
    if out.len() >= 12 { return; }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > 1e-9 * 1f64.max(x.abs()).max(y.abs()) { out.push(format!("{path}: {x} vs {y}")); }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() { out.push(format!("{path}.length: {} vs {}", x.len(), y.len())); }
            for (i, (p, q)) in x.iter().zip(y).enumerate() { diff(p, q, &format!("{path}[{i}]"), out); }
        }
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => diff(p, q, &format!("{path}.{k}"), out),
                    (p, q) => out.push(format!("{path}.{k}: {} vs {}", p.map_or("(missing)".into(), |v| v.to_string()), q.map_or("(missing)".into(), |v| v.to_string()))),
                }
            }
        }
        _ => if a != b { out.push(format!("{path}: {a} vs {b}")); }
    }
}
fn same(what: &str, got: &Value, want: &Value) {
    let mut d = vec![];
    diff(got, want, "$", &mut d);
    assert!(d.is_empty(), "{what}: rust vs the TypeScript model\n  {}", d.join("\n  "));
}

const NOW: f64 = 1_700_000_000_000.0;

/// A Rust replica of `file` with the peer id the TypeScript run used (parity/apply-ts.mjs `applyFile`, bin `apply`).
struct Replica { ed: Editor, parts: togeda_project::Parts, name: String }
fn replica(file: &Path, peer: u64) -> Replica {
    let parts = togeda_project::read_parts(file).unwrap();
    let ed = Editor::open(file, "u1", Env::fixed_from(NOW, peer * 1000)).unwrap();
    ed.doc.set_peer_id(peer).unwrap();
    if let Some(c) = &ed.comments { c.set_peer_id(peer).unwrap(); }
    let name = file.file_stem().unwrap().to_string_lossy().to_string();
    Replica { ed, parts, name }
}
/// `import` steps name files next to the golden: point them at the real folder.
fn with_files(script: &Value, dir: &Path) -> Vec<Value> {
    script.as_array().unwrap().iter().map(|s| {
        let mut s = s.clone();
        if s["op"] == "import" { s["file"] = Value::String(dir.join(s["file"].as_str().unwrap()).to_string_lossy().into()); }
        s
    }).collect()
}
impl Replica {
    fn run(&mut self, script: &[Value]) -> Runner { let mut r = Runner::new(); r.run(&mut self.ed, script).unwrap(); r }
    /// Saves, then reads the file back with the Rust reader, as edit-parity.mjs does.
    fn dump(self, tmp: &Path, tag: &str) -> Value {
        let out = tmp.join(format!("{tag}.togeda"));
        let p = self.parts;
        self.ed.save(&out, Some(p.project.as_deref().unwrap_or("00000000-0000-0000-0000-000000000000")), p.name.as_deref().unwrap_or(&self.name), NOW, p.plugins, p.versions).unwrap();
        dump(&out)
    }
}
fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("togeda-golden-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Every fixture's dump is there, so a new fixture can't go without its golden.
#[test]
fn every_fixture_has_a_golden() {
    let mut n = 0;
    for e in std::fs::read_dir(fix()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "togeda") {
            n += 1;
            assert!(p.with_extension("dump.json").exists(), "{} has no golden dump: run `cargo xtask fixtures`", p.display());
        }
    }
    assert!(n >= 9, "expected the parity fixtures, found {n}");
}

#[test]
fn reader_matches_the_typescript_dump() {
    for name in ["automation", "bare", "comments", "demo", "hostile", "midi", "mix", "takes-session", "tempo"] {
        let got = dump(&fix().join(format!("{name}.togeda")));
        same(name, &got, &json(&fix().join(format!("{name}.dump.json"))));
    }
}

#[test]
fn edits_give_the_typescript_result() {
    let t = tmp("edit");
    for name in ["demo", "midi", "mix", "tempo", "takes-session", "bare", "comments"] {
        let g = json(&fix().join(format!("edit/{name}.json")));
        let mut r = replica(&fix().join(format!("{name}.togeda")), g["peer"].as_u64().unwrap());
        r.run(g["script"].as_array().unwrap());
        same(&format!("edit {name}"), &r.dump(&t, name), &g["dump"]);
    }
}

#[test]
fn concurrent_edits_merge_as_the_typescript_replicas_do() {
    let t = tmp("merge");
    let dir = fix().join("scenario");
    let g = json(&dir.join("merge.json"));
    let base = fix().join("demo.togeda");
    // Rust does B and takes TS's A in; Rust does A and takes TS's B in. Both must reach the merge TypeScript reached.
    for (mine, theirs, tag) in [("b", "a", "rust-b"), ("a", "b", "rust-a")] {
        let mut r = replica(&base, g[mine]["peer"].as_u64().unwrap());
        r.run(g[mine]["script"].as_array().unwrap());
        let import = serde_json::json!([{ "op": "import", "file": g[theirs]["file"] }]);
        r.run(&with_files(&import, &dir));
        same(&format!("merge ({tag})"), &r.dump(&t, tag), &g["dump"]);
    }
}

#[test]
fn undo_keeps_a_collaborators_change_like_the_typescript_model() {
    let t = tmp("undo");
    let dir = fix().join("scenario");
    let g = json(&dir.join("undo.json"));
    let mut r = replica(&fix().join("demo.togeda"), g["peer"].as_u64().unwrap());
    let run = r.run(&with_files(&g["script"], &dir));
    let vars: Value = serde_json::to_value(&run.vars).unwrap();
    same("undo results (names, kept counts)", &vars, &g["vars"]);
    same("undo file", &r.dump(&t, "undo"), &g["dump"]);
}

#[test]
fn history_cap_is_200_steps_like_the_typescript_model() {
    let t = tmp("many");
    let g = json(&fix().join("scenario/many.json"));
    let mut r = replica(&fix().join("demo.togeda"), g["peer"].as_u64().unwrap());
    let run = r.run(g["script"].as_array().unwrap());
    same("steps", &serde_json::to_value(&run.vars).unwrap(), &g["vars"]);
    same("many file", &r.dump(&t, "many"), &g["dump"]);
}
