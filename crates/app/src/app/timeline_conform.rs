//! Compare with Earlier Cut… and Conform (web arrange/pictureEdit.ts compare, conformNow): the frames of the cut
//! before and the one playing now are fingerprinted off the window's thread, compared shot by shot
//! (`editor_core::picture_conform`), and the sheet in the shell lists what changed. Conform moves every clip,
//! automation point, section and comment with the picture it was on, as one Undo step (`Editor::conform`).
use super::*;
use editor_core::picture_conform::{self as pc, Report};

/// The two cuts to compare: (from file name, from label, to label), the cut before the playing one by default.
struct Pair { from_name: String, from_label: String, to_name: String, to_label: String }

impl Timeline {
    /// The cuts in the list, the playing one and the one before it; None says why there's nothing to compare.
    fn cut_pair(&self, from: Option<&str>, cx: &App) -> Result<Pair, String> {
        let d = self.doc.as_ref().ok_or("No project is open.")?.read(cx);
        let p = &d.song.picture;
        let (Some(now), true) = (p.video.as_ref(), p.versions.len() >= 2) else {
            return Err("There is no earlier cut to compare with. Add New Cut… brings in a new cut of the picture.".into());
        };
        let name = |v: &serde_json::Value| v["name"].as_str().unwrap_or("").to_string();
        let i = p.versions.iter().position(|x| x["v"]["id"] == now["id"]).unwrap_or(p.versions.len() - 1);
        let pick = from.and_then(|id| p.versions.iter().position(|x| x["v"]["id"] == id))
            .or_else(|| i.checked_sub(1))
            .or_else(|| p.versions.iter().position(|x| x["v"]["id"] != now["id"]))
            .filter(|j| p.versions[*j]["v"]["id"] != now["id"])
            .ok_or("There is no earlier cut to compare with.")?;
        let f = &p.versions[pick]["v"];
        Ok(Pair { from_name: name(f), from_label: pc::version_label(&name(f), pick), to_name: name(now), to_label: pc::version_label(&name(now), i) })
    }

    /// Compare with Earlier Cut…: reads both files' frames, then asks the shell to open the sheet (a line in the status
    /// when nothing changed). `from` is the cut's id, the one before by default. Asked while one runs, the newest ask
    /// waits and starts when it ends.
    pub(in crate::app) fn compare_cuts(&mut self, from: Option<String>, cx: &mut Context<Self>) {
        if self.comparing { self.compare_next = Some(from); return; }
        let pair = match self.cut_pair(from.as_deref(), cx) { Ok(p) => p, Err(e) => return self.status(e) };
        let (Some(f), Some(doc)) = (self.facts(cx), self.doc.clone()) else { return self.status("This project has no picture: Import Video… adds one") };
        let folder = doc.read(cx).folder();
        let (a, b) = (pm::find_picture(&folder, Some(&pair.from_name)), pm::find_picture(&folder, Some(&pair.to_name)));
        let missing = |p: &Option<std::path::PathBuf>, name: &str, label: &str| p.as_ref().filter(|p| p.file_name().and_then(|n| n.to_str()) == Some(name)).is_none().then(|| format!("{label} ({name})"));
        if let Some(m) = missing(&a, &pair.from_name, &pair.from_label).or_else(|| missing(&b, &pair.to_name, &pair.to_label)) {
            return self.status(format!("To compare the cuts, Togeda needs both files in the project's Picture folder: {m} is missing"));
        }
        let (a, b) = (a.unwrap(), b.unwrap());
        let (cuts, fps, rate, tc_to, to_id, at) = (f.song.picture.cuts.clone(), f.rate.fps, f.rate, f.tc, f.video["id"].as_str().unwrap_or("").to_string(), f.at);
        let tc_from = f.song.picture.versions.iter().find(|x| x["v"]["name"].as_str() == Some(pair.from_name.as_str())).and_then(|x| x["v"]["tc"].as_f64()).unwrap_or(0.0);
        self.comparing = true;
        self.status(format!("Reading the frames of {} and {}…", pair.from_label, pair.to_label));
        let job = cx.background_spawn(async move {
            let (old, old_fps) = read_prints(&a)?;
            let (new, new_fps) = read_prints(&b)?;
            // Frames are compared by their number, so both cuts must run at one rate (24 and 25 fps would drift apart).
            if (old_fps - new_fps).abs() > 1e-3 {
                return Err(format!("the cuts run at different frame rates ({} and {} fps); Conform needs both at the same rate", fps_text(old_fps), fps_text(new_fps)));
            }
            pc::compare_cuts(&old, &new, fps, &cuts)
        });
        cx.spawn(async move |this, cx| {
            let r = job.await;
            let _ = this.update(cx, |t, cx| {
                t.comparing = false;
                // A newer ask (a new cut's marks were found meanwhile) replaces this result.
                if let Some(next) = t.compare_next.take() { return t.compare_cuts(next, cx); }
                let still = t.facts(cx).is_some_and(|f| f.video["id"].as_str() == Some(to_id.as_str()));
                match r {
                    _ if !still => t.status("The picture changed while the cuts were read: compare them again"),
                    Err(e) => t.status(format!("Couldn't compare the cuts: {e}")),
                    Ok(c) if c.unchanged() => t.status(format!("{} has the same picture as {}, frame for frame: nothing to conform.", pair.to_label, pair.from_label)),
                    Ok(c) => {
                        let changes = pc::changes_of(&c, rate, tc_from, tc_to, &pair.from_label);
                        t.status(format!("{} changes from {}: Conform moves the project to match", changes.len(), pair.from_label));
                        cx.emit(ToolbarEvent::Conform(Box::new(Report { from_label: pair.from_label, to_label: pair.to_label, to_id, fps, at, comparison: c, changes })));
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    /// Conform, from the sheet: one Undo step. Err says why it can't (the sheet shows it).
    pub(in crate::app) fn conform_now(&mut self, r: &Report, cx: &mut Context<Self>) -> Result<(), String> {
        let f = self.facts(cx).ok_or("This project has no picture.")?;
        if f.video["id"].as_str() != Some(r.to_id.as_str()) { return Err("The picture changed since the comparison. Compare the cuts again.".into()); }
        if (f.rate.fps - r.fps).abs() > 1e-9 { return Err("The cut's frame rate changed after the comparison. Compare the cuts again, then conform.".into()); }
        if (f.at - r.at).abs() > 1e-9 { return Err("The picture was spotted to another time since the comparison. Compare the cuts again, then conform.".into()); }
        if f.locked { return Err("The picture is locked: choose Lock Picture in File › Picture to unlock it first.".into()); }
        let (c, at) = (r.comparison.clone(), f.at);
        // A protected track holds every song-wide time edit: Conform refuses as a whole and says who protected it.
        if let Some(Some(refused)) = self.write(&format!("Conform to {}", r.to_label), cx, |e| if e.conform(&c, r.fps, at) { None } else { e.refused.take() }) {
            return Err(format!("{} Conform changes every track, so it waits too.", crate::header::refused_said(&refused.track, &refused.by)));
        }
        let n = r.changes.len();
        self.status(format!("Conformed to {}: {n} change{} from {}. One Undo puts everything back.", r.to_label, if n == 1 { "" } else { "s" }, r.from_label));
        cx.notify();
        Ok(())
    }
}

fn fps_text(fps: f64) -> String { let r = (fps * 1000.0).round() / 1000.0; format!("{r}") }

/// Every frame of a picture file as a fingerprint (`print_of`), read frame by frame at its middle, and the file's rate.
fn read_prints(path: &std::path::Path) -> Result<(Vec<(i64, [f32; pc::PRINT])>, f64), String> {
    let mut src = pm::open_source(path).map_err(|e| e.to_string())?;
    let info = src.info().clone();
    let mut out = Vec::with_capacity(info.frames().max(0) as usize);
    for i in 0..info.frames() {
        let f = src.frame_at(info.time_of(i) + 0.5 / info.fps).map_err(|e| e.to_string())?;
        out.push((i, pm::print_of(&f)));
    }
    Ok((out, info.fps))
}
