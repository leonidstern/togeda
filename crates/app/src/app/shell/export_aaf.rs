//! File › Export › AAF (web ExportDialog.tsx goAaf): the project's clips as they sit, with their audio inside, for Pro
//! Tools, Media Composer, Premiere Pro and Resolve. The Togeda app decodes each file the clips play (and renders the warped
//! ones along their warp map); `editor_core::aaf` decides what plays where and writes `<project>.aaf` into Bounced Files.
use super::*;
use crate::panels::export::{ExportOpts, ExportStatus, Status};
use editor_core::aaf::{self, sequence::Media};
use std::sync::atomic::Ordering;

impl Shell {
    pub(super) fn run_aaf(&mut self, o: ExportOpts, status: Entity<ExportStatus>, live: Arc<editor_core::session::Live>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (song, folder, project) = { let d = doc.read(cx); ((*d.song).clone(), d.folder(), d.name().to_string()) };
        let typed = crate::export_job::safe_name(o.name.trim().trim_end_matches(".aaf"), "");
        let file = format!("{}.aaf", if typed.is_empty() { crate::export_job::safe_name(&project, "Project") } else { typed });
        // Where the save panel said (#905), else Bounced Files. The panel already asked before replacing.
        let (dir, file, place) = match o.to.as_ref().and_then(|t| Some((t.parent()?.to_path_buf(), t.file_name()?.to_string_lossy().to_string()))) {
            Some((d, f)) => { let p = crate::export_job::place_words(&d, false); (d, f, p) }
            None => (folder.join("Bounced Files"), file, "Bounced Files".to_string()),
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.export_cancel = Some(cancel.clone());
        cx.spawn(async move |this, cx| {
            let canceled = || cancel.load(Ordering::Relaxed);
            let progress = |p: f64, cx: &mut gpui::AsyncApp| { status.update(cx, |s, cx| s.set(Status::Running(p), cx)); };
            let rate = song.rate as u32;
            // The samples of every file the clips play, then the warped clips' renders.
            let mut media = Media::default();
            let files = aaf::sequence::needs_files(&song);
            for (i, h) in files.iter().enumerate() {
                if canceled() { break; }
                if let Ok(pcm) = live.clone().pcm(h.clone(), rate).await { media.pcm.insert(h.clone(), Arc::new(pcm)); }
                progress(0.6 * (i + 1) as f64 / files.len().max(1) as f64, cx);
            }
            let frames_of = |h: &str| media.pcm.get(h).and_then(|p| p.first()).map(|c| c.len() as f64);
            let warps = aaf::sequence::needs_warps(&song, &frames_of);
            for (i, w) in warps.iter().enumerate() {
                if canceled() { break; }
                if let Ok(pcm) = live.clone().warp_pcm(w.blob.clone(), w.name.clone(), rate, w.map.clone(), (w.mode, w.transpose, w.formants)).await { media.pcm.insert(w.key.clone(), Arc::new(pcm)); }
                progress(0.6 + 0.1 * (i + 1) as f64 / warps.len().max(1) as f64, cx);
            }
            let done: Result<String, String> = if canceled() { Err("cancel".into()) } else {
                progress(0.7, cx);
                // The WAVs and the file are made off the window's thread.
                let (title, file2, cancel) = (project.clone(), file.clone(), cancel.clone());
                cx.background_executor().spawn(async move {
                    let seq = aaf::sequence::sequence(&song, &media, &title);
                    if seq.out.tracks.is_empty() { return Err("There is no audio to export.".to_string()); }
                    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't write the AAF: {e}"))?;
                    let size = aaf::write_file(&seq, &dir.join(&file2), &|| cancel.load(Ordering::Relaxed))
                        .map_err(|e| if e.to_string() == "cancel" { "cancel".to_string() } else { format!("Couldn't write the AAF: {e}") })?;
                    Ok(aaf::export_line(&seq, &file2, size).replacen(" in Bounced Files:", &format!(" in {place}:"), 1))
                }).await
            };
            let _ = this.update(cx, |this, _| this.export_cancel = None);
            status.update(cx, |s, cx| s.set(match done {
                Ok(line) => Status::Done { line, token: None },
                Err(e) if e.starts_with("cancel") => Status::Failed("Export canceled. Nothing was kept.".into()),
                Err(e) => Status::Failed(e),
            }, cx));
        }).detach();
    }
}
