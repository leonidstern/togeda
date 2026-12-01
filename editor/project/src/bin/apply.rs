//! cargo run --release --bin apply -- in.togeda script.json out.togeda [peer] [now]
//! Opens a project with the Editor, runs a JSON script of edits (parity/apply-ts.mjs runs the same with the TypeScript model) and saves.
use togeda_project::edit::{script::Runner, Editor, Env};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 3 { eprintln!("usage: apply in.togeda script.json out.togeda [peer] [now]"); std::process::exit(2) }
    let peer: u64 = a.get(3).and_then(|x| x.parse().ok()).unwrap_or(1000);
    let now: f64 = a.get(4).and_then(|x| x.parse().ok()).unwrap_or(1_700_000_000_000.0);
    let run = || -> anyhow::Result<()> {
        let t0 = std::time::Instant::now();
        let inp = std::path::Path::new(&a[0]);
        let parts = togeda_project::file::read_parts(inp)?;
        let mut ed = Editor::open(inp, "u1", Env::fixed_from(now, peer * 1000))?;
        ed.doc.set_peer_id(peer)?;
        if let Some(c) = &ed.comments { c.set_peer_id(peer)?; }
        let steps: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(&a[1])?)?;
        let t1 = std::time::Instant::now();
        let mut r = Runner::new();
        r.run(&mut ed, &steps)?;
        let t2 = std::time::Instant::now();
        std::fs::write(format!("{}.vars.json", a[2]), serde_json::to_string(&r.vars)?)?;
        let res = ed.save(std::path::Path::new(&a[2]), Some(parts.project.as_deref().unwrap_or("00000000-0000-0000-0000-000000000000")), parts.name.as_deref().unwrap_or_else(|| inp.file_stem().and_then(|x| x.to_str()).unwrap_or("")), now, parts.plugins, parts.versions);
        if std::env::var("APPLY_TIMES").is_ok() { eprintln!("{{\"open\":{:.1},\"run\":{:.1},\"save\":{:.1}}}", (t1 - t0).as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3, t2.elapsed().as_secs_f64() * 1e3); }
        res
    };
    if let Err(e) = run() { eprintln!("{e:#}"); std::process::exit(1) }
}
