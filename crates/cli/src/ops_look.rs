//! `togeda look`: a plug-in card's look file (Leo 2026-12-03, CD and AA). The Togeda app's Ask Agent for a Look starts
//! Claude Code in a desk folder holding `params.json` (the plug-in's parameter data) and `look.toml` (the look now);
//! this is the agent's only tool there: show the parameters and the look, write a look (checked, else refused with
//! why), check one. The format and its checker are togeda_device::look, shared with the app.
use crate::args::Args;
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use togeda_device::look::{self, ParamData};

pub const LOOK_LINE: &str = "togeda look show <desk> | write <desk> (--toml '<look>' | --file <f>) | check <desk> [--toml '<look>' | --file <f>] | format   a plug-in card's look file: the parameters and the look in a desk folder (params.json, look.toml) the Togeda app made for Ask Agent for a Look; write checks it and keeps it as look.toml";

/// The desk's plug-in: its name, whether it is a kit, and its parameters.
fn desk(dir: &Path) -> Result<(String, bool, Vec<ParamData>)> {
    let f = dir.join("params.json");
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).with_context(|| format!("no params.json in {}: run it in the folder Togeda made", dir.display()))?)?;
    let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let params = j.get("params").and_then(|p| p.as_array()).ok_or_else(|| anyhow!("params.json has no params"))?.iter().map(|p| ParamData {
        id: s(p, "id"), name: s(p, "name"), unit: s(p, "unit"), steps: p.get("steps").and_then(|x| x.as_i64()).unwrap_or(0),
        range: p.get("range").and_then(|r| r.as_array()).and_then(|r| Some((r.first()?.as_f64()?, r.get(1)?.as_f64()?))),
        choices: p.get("choices").and_then(|c| c.as_array()).map(|c| c.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        group: p.get("group").and_then(|g| g.as_str()).map(str::to_string), button: p.get("button").and_then(|b| b.as_bool()).unwrap_or(false),
    }).collect();
    Ok((s(&j, "name"), j.get("kit").and_then(|k| k.as_bool()).unwrap_or(false), params))
}

/// The look given (--toml or --file), else the desk's look.toml.
fn given(dir: &Path, a: &Args) -> Result<String> {
    if let Some(t) = a.flags.get("toml").cloned().flatten() { return Ok(t.replace("\\n", "\n")); }
    if let Some(f) = a.flags.get("file").cloned().flatten() { return std::fs::read_to_string(&f).with_context(|| format!("can't read {f}")); }
    std::fs::read_to_string(dir.join("look.toml")).map_err(|_| anyhow!("no look: give --toml '<look>' or --file <f>"))
}

fn checked(src: &str, params: &[ParamData], kit: bool) -> Result<look::Look> {
    if src.len() > look::MAX_LOOK { bail!("the look is over 16 KB"); }
    let l = look::parse(src).map_err(|e| anyhow!("{e}"))?;
    look::check(&l, params, kit).map_err(|e| anyhow!("{e}"))?;
    Ok(l)
}

fn show(dir: &Path) -> Result<String> {
    let (name, kit, params) = desk(dir)?;
    let mut o = format!("{name}{}: {} parameters (id | name | unit | steps | group)\n", if kit { " (a kit)" } else { "" }, params.len());
    for p in &params {
        o += &format!("{} | {} | {} | {} | {}{}\n", p.id, p.name, p.unit, p.steps, p.group.as_deref().unwrap_or(""),
            if p.choices.is_empty() { String::new() } else { format!(" | {}", p.choices.join("/")) });
    }
    o += &match std::fs::read_to_string(dir.join("look.toml")) {
        Ok(l) => format!("\nThe look now (look.toml):\n{l}"),
        Err(_) => "\nThe look now: Auto (no look file)\n".into(),
    };
    Ok(o)
}

/// `togeda look …` (no project: it works in a desk folder).
pub fn global(rest: &[String]) -> Option<Result<String>> {
    let sub = rest.first()?.as_str();
    let a = Args::parse(&rest[1..]);
    let dir = || a.pos.first().map(PathBuf::from).ok_or_else(|| anyhow!("usage: {LOOK_LINE}"));
    Some((|| -> Result<String> {
        match sub {
            "format" => Ok(look::format_help()),
            "show" => show(&dir()?),
            "check" => { let d = dir()?; let (_, kit, ps) = desk(&d)?; let l = checked(&given(&d, &a)?, &ps, kit)?; Ok(format!("ok: {} slots on a {} x 3 card", l.slots.len(), l.w)) }
            "write" => {
                let d = dir()?;
                let (_, kit, ps) = desk(&d)?;
                if !a.has("toml") && !a.has("file") { bail!("usage: togeda look write <desk> --toml '<look>' (or --file <f>)"); }
                let l = checked(&given(&d, &a)?, &ps, kit)?;
                std::fs::write(d.join("look.toml"), look::to_toml(&l))?;
                Ok(format!("kept: {} slots on a {} x 3 card (look.toml)", l.slots.len(), l.w))
            }
            _ => bail!("usage: {LOOK_LINE}"),
        }
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(v: &[&str]) -> Result<String> { global(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap() }

    #[test]
    fn an_agent_shows_writes_and_checks_a_look_in_its_desk() {
        let d = std::env::temp_dir().join(format!("togeda-look-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.to_string_lossy().to_string();
        std::fs::write(d.join("params.json"), r#"{"plugin":"AU:x","name":"Comp","kit":false,"params":[{"id":"gain","name":"Gain","unit":"dB","steps":0},{"id":"mode","name":"Mode","steps":2,"choices":["Comp","Limit"]}]}"#).unwrap();
        let s = run(&["show", &p]).unwrap();
        assert!(s.contains("Comp: 2 parameters") && s.contains("gain | Gain | dB | 0") && s.contains("Comp/Limit") && s.contains("Auto (no look file)"));
        let bad = run(&["write", &p, "--toml", "size = [2, 3]\n[[slot]]\nat = [0, 0]\ncontrol = \"toggle\"\nparam = \"gain\""]).unwrap_err().to_string();
        assert!(bad.contains("toggle holds"), "{bad}");
        assert!(!d.join("look.toml").exists(), "a refused look isn't kept");
        let ok = run(&["write", &p, "--toml", "size = [2, 3]\\n[[slot]]\\nat = [0, 0, 2, 2]\\ncontrol = \"large-knob\"\\nparam = \"gain\"\\n[[slot]]\\nat = [0, 2.25, 2, 0.5]\\ncontrol = \"two-step\"\\nparam = \"Mode\""]).unwrap();
        assert!(ok.starts_with("kept: 2 slots"), "{ok}");
        assert!(run(&["check", &p]).unwrap().starts_with("ok: 2 slots"));
        assert!(run(&["show", &p]).unwrap().contains("control = \"large-knob\""));
        assert!(run(&["format"]).unwrap().contains("large-knob"));
        assert!(run(&["show", "/nonexistent-desk"]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
