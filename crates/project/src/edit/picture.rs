//! The picture's writes (model.ts setVideo, updateVideo, setVideoCode, addVideoVersion, setVideoRate, setVideoCuts):
//! the video is a plain value in the project's meta, a code picture's text a `pictureCode` text per cut.
use super::*;
use loro::{LoroText, UpdateOptions};

/// The most cut marks a picture keeps (model.ts MAX_CUTS).
pub const MAX_CUTS: usize = 5000;

fn rate_value(r: (f64, bool)) -> LoroValue { llist(vec![lnum(r.0), LoroValue::Bool(r.1)]) }

impl Editor {
    fn video_id(&self) -> Option<String> { self.song().picture.video.as_ref().and_then(|v| v["id"].as_str().map(str::to_string)) }
    /// model.ts setVideo (a video, not null): it plays from now on; its cut marks and shared copy are gone. Commits.
    pub fn set_video(&mut self, v: &Value, rate: Option<(f64, bool)>) {
        let meta = self.doc.get_map("meta");
        meta.insert("video", lv(v)).unwrap();
        if let Some(r) = rate { meta.insert("videoRate", rate_value(r)).unwrap(); }
        for k in ["videoCuts", "videoCopy"] { if meta.get(k).is_some() { meta.delete(k).unwrap(); } }
        self.commit();
    }
    /// model.ts updateVideo: the same cut with new numbers. Commits.
    pub fn update_video(&mut self, v: &Value) {
        if self.video_id().as_deref() != v["id"].as_str() { return; }
        self.doc.get_map("meta").insert("video", lv(v)).unwrap();
        self.commit();
    }
    /// model.ts setVideoCode: a code picture's text, written as the smallest edit. Commits.
    pub fn set_video_code(&mut self, id: &str, text: &str) {
        #[allow(deprecated)]
        let t = self.doc.get_map("pictureCode").get_or_create_container(id, LoroText::new()).unwrap();
        if t.to_string() == text { return; }
        let _ = t.update(text, UpdateOptions::default());
        self.commit();
    }
    /// model.ts addVideoVersion: `v` plays from now on and the cut before it stays in the list. Commits.
    pub fn add_video_version(&mut self, v: &Value, rate: Option<(f64, bool)>) {
        let all = self.song().picture.versions.clone();
        let from = all.len().saturating_sub(49);
        let mut list: Vec<Value> = all[from..].to_vec();
        list.push(serde_json::json!({ "v": v, "cuts": Value::Null, "copy": Value::Null }));
        let meta = self.doc.get_map("meta");
        meta.insert("videoVersions", lv(&Value::Array(list))).unwrap();
        meta.insert("video", lv(v)).unwrap();
        if let Some(r) = rate { meta.insert("videoRate", rate_value(r)).unwrap(); }
        for k in ["videoCuts", "videoCopy"] { if meta.get(k).is_some() { meta.delete(k).unwrap(); } }
        self.commit();
    }
    /// model.ts setVideoRate. Commits.
    pub fn set_video_rate(&mut self, r: (f64, bool)) {
        self.doc.get_map("meta").insert("videoRate", rate_value(r)).unwrap();
        self.commit();
    }
    /// model.ts setVideoCuts: the cut marks found for this video, to the microsecond (two commits, as the window's).
    pub fn set_video_cuts(&mut self, id: &str, at: &[f64]) {
        if self.video_id().as_deref() != Some(id) { return; }
        self.commit();
        let list: Vec<LoroValue> = at.iter().take(MAX_CUTS).map(|x| lnum(js_round(x * 1e6) / 1e6)).collect();
        self.doc.get_map("meta").insert("videoCuts", lobj(vec![("id", LoroValue::from(id)), ("at", llist(list))])).unwrap();
        self.commit();
    }
}
