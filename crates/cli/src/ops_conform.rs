//! `togeda conform <project> <new cut video> [--from <old cut video>]`: the comparison and the move are `project::edit::conform`,
//! shared with the editor. The new cut becomes the picture; every clip, automation point, section and comment moves
//! with the picture it was on. The cuts are compared frame by frame on togeda-picture's fingerprints (--prints).
use crate::args::Args;
use crate::ops_core::{Op, Out};
use crate::ops_picture::{home, nearest_rate, picture_bin, run_picture, NO_PICTURE};
use crate::project::Open;
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::Path;
use togeda_project::edit::conform::{compare_cuts, PRINT};

/// togeda-picture's `--prints` file (a time in seconds and 16 x 9 brightness bytes a frame) as fingerprints by frame.
fn read_prints(path: &Path, fps: f64) -> Result<Vec<(i64, [f32; PRINT])>> {
    let b = std::fs::read(path)?;
    let rec = 8 + PRINT;
    // A cut-off last frame would read as picture taken out: refuse the file instead.
    if b.len() % rec != 0 { bail!("{} is cut off: {} bytes, not whole frames of {rec}", path.display(), b.len()); }
    Ok(b.chunks_exact(rec).map(|r| {
        let at = f64::from_le_bytes(r[..8].try_into().unwrap());
        let mut p = [0f32; PRINT];
        for (d, s) in p.iter_mut().zip(&r[8..]) { *d = *s as f32; }
        (js_round(at * fps) as i64, p)
    }).collect())
}

fn picture_info(file: &Path, prints_to: &Path) -> Result<Value> {
    let exe = picture_bin().ok_or_else(|| anyhow!(NO_PICTURE))?;
    let raw = run_picture(&exe, &[file.to_string_lossy().to_string(), "--prints".into(), prints_to.to_string_lossy().to_string()]);
    let v: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(e) = v.get("error").filter(|e| !e.is_null() && *e != "") {
        bail!("{}: {}", file.file_name().map_or(String::new(), |f| f.to_string_lossy().to_string()), e.as_str().map_or_else(|| e.to_string(), str::to_string));
    }
    Ok(v)
}

fn conform(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = o.ed.song();
    let Some(old) = sg.picture.video.clone().filter(|v| v.is_object()) else { bail!("the project has no picture yet: togeda picture <video> --to <project> --attach") };
    let old_name = old["name"].as_str().unwrap_or("").to_string();
    let file = a.pos.first().map(|p| home(p)).unwrap_or_default();
    if file.as_os_str().is_empty() || !file.exists() { bail!("conform <project> <new cut video> [--from <old cut video>]"); }
    let from = match a.str("from") { Some(f) => home(&f), None => o.dir.join("Picture").join(&old_name) };
    if !from.exists() { bail!("the project's picture isn't on this computer ({}): --from <old cut video>", from.display()); }
    if crate::util::resolve(&from.to_string_lossy()) == crate::util::resolve(&file.to_string_lossy()) { bail!("that's the cut the project has now"); }
    let tmp = std::env::temp_dir().join(format!("togeda-conform-{}-{}", std::process::id(), o.ed.new_id()));
    std::fs::create_dir_all(&tmp)?;
    let r = (|| -> Result<Out> {
        let was = picture_info(&from, &tmp.join("old.prints"))?;
        let v = picture_info(&file, &tmp.join("new.prints"))?;
        let g = |x: &Value, k: &str| x.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let rate = nearest_rate(g(&v, "fps"), false);
        let fps = rate.fps;
        if (nearest_rate(g(&was, "fps"), false).fps - fps).abs() > 1e-6 { bail!("the cuts' frame rates differ ({} and {} fps): conform needs the same rate", crate::json::num(g(&was, "fps")), crate::json::num(g(&v, "fps"))); }
        let vcuts: Vec<f64> = v.get("cuts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let c = compare_cuts(&read_prints(&tmp.join("old.prints"), fps)?, &read_prints(&tmp.join("new.prints"), fps)?, fps, &vcuts).map_err(|e| anyhow!(e))?;
        let base = file.file_name().map_or(String::new(), |f| f.to_string_lossy().to_string());
        if c.unchanged() { o.read_only = true; return Ok(Out::Text(format!("{base} has the same picture as {old_name}, frame for frame: nothing to conform"))); }
        if o.ed.time_shut() { bail!("conform moves every track and the tempo map: a protected track or tempo track stops it (unprotect it first); nothing saved"); }
        let id = o.ed.new_id();
        let size = std::fs::metadata(&file).map(|m| m.len() as f64).unwrap_or(0.0);
        let video = serde_json::json!({ "id": id, "name": base, "size": size, "dur": g(&v, "dur"), "w": g(&v, "w"), "h": g(&v, "h"), "tc": js_round(g(&v, "tc") * fps), "by": if o.agent.is_empty() { "Agent".to_string() } else { o.agent.clone() } });
        o.ed.add_video_version(&video, Some((rate.fps, rate.df)));
        if !vcuts.is_empty() { o.ed.set_video_cuts(&id, &vcuts); }
        let at = o.ed.song().picture.at.max(0.0);
        if !o.ed.conform(&c, fps, at) { bail!("{}", o.ed.refused.take().map_or("a track is protected: conform waits until none is".to_string(), |r| format!("{} is protected by {}: conform changes every track, so it waits", r.track, r.by))); }
        o.ed.doc.commit();
        if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) {
            let dest = o.dir.join("Picture").join(&base);
            let same_file = crate::util::resolve(&file.to_string_lossy()) == crate::util::resolve(&dest.to_string_lossy());
            let same_size = dest.exists() && std::fs::metadata(&dest).map(|m| m.len()).ok() == std::fs::metadata(&file).map(|m| m.len()).ok();
            if !same_file && !same_size {
                std::fs::create_dir_all(dest.parent().unwrap())?;
                let part = format!("{}.part", dest.display());
                std::fs::copy(&file, &part)?;
                std::fs::rename(&part, &dest)?;
            }
        }
        let kept = c.runs.iter().filter(|r| !r.moved).count();
        let moved = c.runs.iter().filter(|r| r.moved).count();
        let pl = |n: usize| if n == 1 { "" } else { "es" };
        let mut lines = vec![format!("conformed to {base} from {old_name}: {kept} stretch{} in order, {moved} moved, {} new, {} taken out", pl(kept), c.added.len(), c.removed.len())];
        for x in &c.added { lines.push(format!("  new picture at {} s ({} frames): silence there", to_fixed(x.0 as f64 / fps, 2), x.1)); }
        for x in &c.removed { lines.push(format!("  taken out: {} frames from {} s of the old cut, with its audio", x.1, to_fixed(x.0 as f64 / fps, 2))); }
        for r in c.runs.iter().filter(|r| r.moved) { lines.push(format!("  moved: {} frames from {} s to {} s, its audio with it", r.len, to_fixed(r.o0 as f64 / fps, 2), to_fixed(r.n0 as f64 / fps, 2))); }
        Ok(Out::Text(lines.join("\n")))
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

pub const OPS_CONFORM: &[Op] = &[
    Op { name: "conform", usage: "conform <project> <new cut video> [--from <old cut video>]", write: true,
        help: "Add New Cut and Conform (Mac): compares the new cut with the project's picture frame by frame, moves clips, automation, sections and comments per shot, and makes the new cut the picture (Picture/)", run: conform },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prints_file_cut_off_mid_frame_is_refused() {
        let dir = std::env::temp_dir().join(format!("togeda-prints-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("cut.bin");
        let mut b = vec![];
        for i in 0..2 { b.extend((i as f64 / 24.0).to_le_bytes()); b.extend([7u8; PRINT]); }
        std::fs::write(&p, &b).unwrap();
        assert_eq!(read_prints(&p, 24.0).unwrap().len(), 2);
        b.truncate(b.len() - 5);
        std::fs::write(&p, &b).unwrap();
        assert!(read_prints(&p, 24.0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
