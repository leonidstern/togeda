//! The picture's keys in the project's meta (model.ts setVideo, addVideoVersion, useVideoVersion, setVideoAt,
//! setVideoTc, setVideoRate, setVideoLocked, setVideoGuide, setVideoPops, setVideoCuts, setVideoCopy, updateVideo). Every call is
//! one commit, so one Undo step inside `tx`; found cut marks go in as `found` would (not an edit of the person's).
use super::*;
use serde_json::{json, Value};

const KEYS_OFF: [&str; 9] = ["video", "videoRate", "videoAt", "videoCuts", "videoCopy", "videoVersions", "videoLock", "videoGuide", "videoPops"];
/// The most cut marks a picture keeps (model.ts MAX_CUTS).
pub const MAX_CUTS: usize = 5000;

impl Editor {
    fn meta_put(&mut self, key: &str, v: &Value) { self.doc.get_map("meta").insert(key, lv(v)).unwrap(); }
    fn meta_del(&mut self, key: &str) { let m = self.doc.get_map("meta"); if m.get(key).is_some() { m.delete(key).unwrap(); } }
    fn rate_put(&mut self, rate: (f64, bool)) { self.doc.get_map("meta").insert("videoRate", llist(vec![lnum(rate.0), LoroValue::Bool(rate.1)])).unwrap(); }

    /// Adds or replaces the project's video (None removes the picture track and its keys).
    pub fn set_video(&mut self, v: Option<&Value>, rate: Option<(f64, bool)>) {
        match v {
            None => for k in KEYS_OFF { self.meta_del(k); },
            Some(v) => {
                self.meta_put("video", v);
                if let Some(r) = rate { self.rate_put(r); }
                for k in ["videoCuts", "videoCopy"] { self.meta_del(k); }
            }
        }
        self.commit();
    }

    /// Replace with New Cut: `v` plays from now on and the cut before it stays in the list (49 kept).
    pub fn add_video_version(&mut self, v: &Value, rate: Option<(f64, bool)>) {
        let all = self.song().picture.versions.clone();
        let skip = all.len().saturating_sub(49);
        let mut list: Vec<Value> = all.into_iter().skip(skip).collect();
        list.push(json!({ "v": v, "cuts": null, "copy": null }));
        self.meta_put("videoVersions", &Value::from(list));
        self.meta_put("video", v);
        if let Some(r) = rate { self.rate_put(r); }
        for k in ["videoCuts", "videoCopy"] { self.meta_del(k); }
        self.commit();
    }

    /// model.ts setVideoCode: an .svg or .html picture's text, kept in the project (`pictureCode`, a text per cut). No
    /// commit: it goes in with the `set_video` or `add_video_version` that names it.
    pub fn put_video_code(&mut self, id: &str, text: &str) {
        // As the web makes it (model.ts getOrCreateContainer), so both read the same text.
        #[allow(deprecated)]
        let Ok(t) = self.doc.get_map("pictureCode").get_or_create_container(id, loro::LoroText::new()) else { return };
        if t.to_string() != text { let _ = t.update(text, Default::default()); }
    }

    /// model.ts updateVideo: the same cut with new numbers. Commits.
    pub fn update_video(&mut self, v: &Value) {
        if self.song().picture.video.as_ref().and_then(|x| x["id"].as_str()) != v["id"].as_str() { return; }
        self.meta_put("video", v);
        self.commit();
    }
    /// model.ts setVideoCode on its own: `put_video_code` and a commit when the text changed.
    pub fn set_video_code(&mut self, id: &str, text: &str) {
        #[allow(deprecated)]
        let same = self.doc.get_map("pictureCode").get_or_create_container(id, loro::LoroText::new()).is_ok_and(|t| t.to_string() == text);
        if same { return; }
        self.put_video_code(id, text);
        self.commit();
    }

    /// Plays another cut from the list, with its own cut marks and shared copy.
    pub fn use_video_version(&mut self, id: &str) {
        let p = self.song().picture.clone();
        let Some(to) = p.versions.iter().find(|x| x["v"]["id"] == id).cloned() else { return };
        if p.video.as_ref().is_some_and(|v| v["id"] == id) { return; }
        self.meta_put("videoVersions", &Value::from(p.versions.clone()));
        self.meta_put("video", &to["v"]);
        if to["cuts"].is_array() { self.meta_put("videoCuts", &json!({ "id": id, "at": to["cuts"] })); } else { self.meta_del("videoCuts"); }
        if to["copy"].is_object() { self.meta_put("videoCopy", &to["copy"]); } else { self.meta_del("videoCopy"); }
        self.commit();
    }

    /// Spot Video: where the picture's first frame plays, in seconds of the project.
    pub fn set_video_at(&mut self, secs: f64) {
        self.doc.get_map("meta").insert("videoAt", lnum(secs.max(0.0))).unwrap();
        self.commit();
    }
    /// Set Picture Timecode: the picture's first frame is timecode `tc` (a frame count). Nothing moves.
    pub fn set_video_tc(&mut self, tc: f64) {
        let Some(mut v) = self.song().picture.video.clone() else { return };
        v["tc"] = json!(tc.round().max(0.0));
        self.meta_put("video", &v);
        self.commit();
    }
    pub fn set_video_rate(&mut self, rate: (f64, bool)) { self.rate_put(rate); self.commit(); }
    /// Lock: the picture can't be moved or re-timed until it is unlocked. Shared.
    pub fn set_video_locked(&mut self, on: bool) {
        if on { self.doc.get_map("meta").insert("videoLock", true).unwrap(); } else { self.meta_del("videoLock"); }
        self.commit();
    }
    /// The track with the playing video's own sound; an earlier cut's guide clips count as spotted from now on.
    pub fn set_video_guide(&mut self, track: &str) {
        let song = self.song();
        let Some(id) = song.picture.video.as_ref().and_then(|v| v["id"].as_str()).map(str::to_string) else { return };
        if let Some(was) = song.picture.guide.as_deref().filter(|w| *w != track) {
            let ids: Vec<String> = song.clips.iter().filter(|c| c.span.t == was).map(|c| c.id.clone()).collect();
            for i in ids { if let Some(m) = self.clip(&i) { m.insert("spot", true).unwrap(); } }
        }
        self.meta_put("videoGuide", &json!({ "id": id, "track": track }));
        self.commit();
    }
    /// The track holding the head and tail pops.
    pub fn set_video_pops(&mut self, track: &str) { self.meta_put("videoPops", &json!({ "track": track })); self.commit(); }
    /// Cut marks found for the video `id`, seconds of the video, to the microsecond (model.ts setVideoCuts: two
    /// commits, as the window's, so the marks are a step of their own).
    pub fn set_video_cuts(&mut self, id: &str, at: &[f64]) {
        if self.song().picture.video.as_ref().is_none_or(|v| v["id"] != id) { return; }
        self.commit();
        let at: Vec<f64> = at.iter().take(MAX_CUTS).map(|x| js_round(x * 1e6) / 1e6).collect();
        self.meta_put("videoCuts", &json!({ "id": id, "at": at }));
        self.commit();
    }
    /// Share Copy (Some) or Stop Sharing (None).
    pub fn set_video_copy(&mut self, c: Option<&Value>) {
        let cur = self.song().picture.video.clone();
        match c {
            Some(c) => { if cur.is_none_or(|v| v["id"] != c["id"]) { return; } self.meta_put("videoCopy", c); }
            None => self.meta_del("videoCopy"),
        }
        self.commit();
    }
    /// Clips counted as spotted to the picture: they keep their time when the tempo changes.
    pub fn set_clips_spot(&mut self, ids: &[String]) {
        for i in ids { if let Some(m) = self.clip(i) { m.insert("spot", true).unwrap(); } }
        self.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Editor {
        let doc = loro::LoroDoc::new();
        doc.set_peer_id(1).unwrap();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
    }
    fn vid(id: &str) -> Value { json!({ "id": id, "name": format!("{id}.mov"), "size": 10, "dur": 60.0, "w": 1920, "h": 1080, "tc": 86400, "by": "u1" }) }

    #[test]
    fn a_page_keeps_its_text_in_the_project() {
        let mut e = fresh();
        let v = json!({ "id": "p", "name": "t.svg", "size": 20, "dur": 4.0, "w": 640, "h": 360, "tc": 0, "by": "u1", "code": "svg" });
        e.tx("Add Video", |e| { e.put_video_code("p", "<svg></svg>"); e.set_video(Some(&v), Some((30.0, false))) });
        assert_eq!(e.song().picture.code_text.get("p").map(String::as_str), Some("<svg></svg>"));
    }

    #[test]
    fn a_video_is_added_spotted_and_removed() {
        let mut e = fresh();
        e.tx("Add Video", |e| e.set_video(Some(&vid("a")), Some((24.0, false))));
        let p = e.song().picture.clone();
        assert_eq!(p.video.unwrap()["name"], "a.mov");
        assert_eq!(p.rate.unwrap()[0], 24.0);
        e.tx("Spot", |e| e.set_video_at(4.5));
        e.tx("Timecode", |e| e.set_video_tc(90000.0));
        e.tx("Lock", |e| e.set_video_locked(true));
        let p = e.song().picture.clone();
        assert_eq!(p.at, 4.5);
        assert_eq!(p.video.as_ref().unwrap()["tc"], 90000);
        assert!(p.locked);
        e.tx("Delete Picture", |e| e.set_video(None, None));
        let p = e.song().picture.clone();
        assert!(p.video.is_none() && !p.locked && p.at == 0.0);
        e.undo();
        assert!(e.song().picture.video.is_some());
    }

    #[test]
    fn a_new_cut_keeps_the_old_one_in_the_list_and_cuts_follow_their_video() {
        let mut e = fresh();
        e.tx("Add Video", |e| e.set_video(Some(&vid("a")), Some((24.0, false))));
        e.tx("Cuts", |e| e.set_video_cuts("a", &[1.5, 3.25]));
        assert_eq!(e.song().picture.cuts, vec![1.5, 3.25]);
        e.tx("New Cut", |e| e.add_video_version(&vid("b"), None));
        let p = e.song().picture.clone();
        assert_eq!(p.video.as_ref().unwrap()["id"], "b");
        assert!(p.cuts.is_empty());
        assert_eq!(p.versions.len(), 2);
        e.tx("Use", |e| e.use_video_version("a"));
        let p = e.song().picture.clone();
        assert_eq!(p.video.as_ref().unwrap()["id"], "a");
        assert_eq!(p.cuts, vec![1.5, 3.25]);
    }

    #[test]
    fn pops_and_guide_tracks_are_kept_while_they_exist() {
        let mut e = fresh();
        let t = e.add_track("Pops", None, None);
        e.tx("Add Video", |e| e.set_video(Some(&vid("a")), Some((25.0, false))));
        e.tx("Pops", |e| e.set_video_pops(&t));
        e.tx("Guide", |e| e.set_video_guide(&t));
        let p = e.song().picture.clone();
        assert_eq!(p.pops.as_deref(), Some(t.as_str()));
        assert_eq!(p.guide.as_deref(), Some(t.as_str()));
    }
}
