//! File › Import Video…, File › Picture ▸ and View's picture items (web arrange/pictureEdit.ts): the Finder and the
//! small sheets that ask (Spot Video, Offset for You, Set Picture Timecode, pops, Delete). What each does to the project
//! and the picture window is in `timeline_picture.rs`; here are only the questions.
use super::*;
use crate::panels::conform::{ConformEvent, ConformSheet};
use crate::panels::picture_ask::{Ask, AskEvent, AskSheet};

type OnAsk = Box<dyn Fn(&mut Shell, Vec<String>, Entity<AskSheet>, &mut Window, &mut Context<Shell>)>;

impl Shell {
    fn has_picture(&self, cx: &App) -> bool {
        let yes = self.timeline.read(cx).facts(cx).is_some();
        if !yes { self.say(cx, "This project has no picture: Import Video… adds one"); }
        yes
    }

    /// A sheet with `ask`; its answer goes to `on`, which closes it (`close_sheet`) or says what to type again (`fail`).
    fn pic_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>, on: OnAsk) {
        if self.exporting() { return; } // an export's status keeps the sheet
        let v = cx.new(|cx| AskSheet::new(ask, cx));
        cx.subscribe_in(&v, window, move |this, v, ev: &AskEvent, window, cx| match ev {
            AskEvent::Close => this.close_sheet(window, cx),
            AskEvent::Submit(a) => on(this, a.clone(), v.clone(), window, cx),
        }).detach();
        window.focus(&v.read(cx).focus_handle(cx), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// Closes the sheet when the timeline took the answer, else puts the reason under the fields.
    fn answered(&mut self, r: Result<(), String>, sheet: Entity<AskSheet>, window: &mut Window, cx: &mut Context<Self>) {
        match r {
            Ok(()) => self.close_sheet(window, cx),
            Err(e) => sheet.update(cx, |s, cx| s.fail(e, cx)),
        }
    }

    /// File › Import Video… and Add New Cut…: the Finder picks a video. A project with a picture gets a new cut.
    pub(super) fn open_import_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_none() || self.export_cancel.is_some() { return; }
        // Tests and screenshots name the file instead of the Finder (as the playable copy's DAW_TEST_PLAYABLE_FROM did).
        if let Ok(f) = std::env::var("TOGEDA_TEST_VIDEO") { return self.timeline.update(cx, |t, cx| t.take_video(f.into(), cx)); }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import Video".into()) });
        let tl = self.timeline.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            if let Some(p) = paths.into_iter().next() { tl.update(cx, |t, cx| t.take_video(p, cx)); }
        }).detach();
    }

    /// Make Playable Copy…: the Finder picks the video, Togeda writes an H.264 copy of it into Picture/.
    pub(super) fn open_playable_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_none() || self.export_cancel.is_some() { return; }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Make Copy".into()) });
        let tl = self.timeline.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            if let Some(p) = paths.into_iter().next() { tl.update(cx, |t, cx| t.make_playable(p, cx)); }
        }).detach();
    }

    /// Video from Link… / New Cut from Link…: an https address of a video file, downloaded by the app.
    pub(super) fn ask_video_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_none() || self.export_cancel.is_some() { return; }
        let cut = self.timeline.read(cx).facts(cx).is_some();
        let ask = Ask {
            title: if cut { "New cut from a link" } else { "Video from a link" }.into(),
            message: "The address of an .mp4, .mov or .m4v file (https). Togeda downloads it into the project's Picture folder; everyone else in the project downloads it from the same link.".into(),
            fields: vec![("Address".into(), String::new())],
            ok: "Download".into(), ..Default::default()
        };
        self.pic_ask(ask, window, cx, Box::new(|this, a, sheet, window, cx| {
            let r = this.timeline.update(cx, |t, cx| t.video_from_link(&a[0], cx));
            this.answered(r, sheet, window, cx);
        }));
    }
    /// Share Picture Copy… (web Picture.tsx ShareSheet): what is about to be made and uploaded, then Share Copy.
    pub(super) fn ask_share_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.timeline.read(cx).facts(cx) else { return self.say(cx, "This project has no picture: Import Video… adds one") };
        if f.song.picture.copy.is_some() { return self.say(cx, "The picture is shared already: Stop Sharing the Picture… is in File › Picture"); }
        let (name, dur, h) = (f.video["name"].as_str().unwrap_or("The video").to_string(), f.video["dur"].as_f64().unwrap_or(0.0), f.video["h"].as_f64().unwrap_or(720.0));
        let ask = Ask {
            title: "Share the Picture with Collaborators?".into(),
            message: format!("{name}, {}. {}", editor_core::panels::timecode::rate_label(f.rate), editor_core::picture_edit::share_copy_text(dur, h)),
            ok: "Share Copy".into(), cancel: "Not Now".into(), ..Default::default()
        };
        self.pic_ask(ask, window, cx, Box::new(|this, _, _, window, cx| {
            this.timeline.update(cx, |t, cx| t.share_picture_copy(cx));
            this.close_sheet(window, cx);
        }));
    }
    pub(super) fn ask_stop_sharing_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shared = self.timeline.read(cx).facts(cx).is_some_and(|f| f.song.picture.copy.is_some());
        if !shared { return self.say(cx, "The picture isn't shared: Share Picture Copy… shares it"); }
        let ask = Ask { title: "Stop sharing the picture?".into(), message: "Collaborators who don't have the video file stop seeing the picture. Their audio plays as normal. You can share it again later.".into(), ok: "Stop Sharing".into(), danger: true, ..Default::default() };
        self.pic_ask(ask, window, cx, Box::new(|this, _, _, window, cx| {
            this.timeline.update(cx, |t, cx| t.stop_sharing_picture(cx));
            this.close_sheet(window, cx);
        }));
    }
    pub(super) fn ask_spot_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_picture(cx) { return; }
        let Some(now) = self.timeline.read(cx).spot_default(cx) else { return };
        let ask = Ask { title: "Start the picture at".into(), message: "A bar position (bars.beats.sixteenths) or a time (minutes:seconds).".into(), fields: vec![("Position".into(), now)], ok: "Spot".into(), ..Default::default() };
        self.pic_ask(ask, window, cx, Box::new(|this, a, sheet, window, cx| {
            let r = this.timeline.update(cx, |t, cx| t.spot_video(&a[0], cx));
            this.answered(r, sheet, window, cx);
        }));
    }
    pub(super) fn ask_picture_timecode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_picture(cx) { return; }
        let Some(now) = self.timeline.read(cx).picture_tc_default(cx) else { return };
        let ask = Ask { title: "Set Picture Timecode".into(), message: "The timecode of the picture's first frame (HH:MM:SS:FF). Nothing moves.".into(), fields: vec![("First frame".into(), now)], ok: "Set".into(), ..Default::default() };
        self.pic_ask(ask, window, cx, Box::new(|this, a, sheet, window, cx| {
            let r = this.timeline.update(cx, |t, cx| t.set_picture_tc(&a[0], cx));
            this.answered(r, sheet, window, cx);
        }));
    }
    pub(super) fn ask_picture_offset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_picture(cx) { return; }
        let now = self.timeline.read(cx).offset_default(cx);
        let ask = Ask { title: "Picture offset for you".into(), message: "Frames: positive shows the picture later, negative earlier. Only your own picture moves; nothing in the project changes.".into(), fields: vec![("Offset in frames".into(), now)], ok: "Set Offset".into(), ..Default::default() };
        self.pic_ask(ask, window, cx, Box::new(|this, a, sheet, window, cx| {
            let r = this.timeline.update(cx, |t, cx| t.set_offset(&a[0], cx));
            this.answered(r, sheet, window, cx);
        }));
    }
    pub(super) fn ask_pops(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_picture(cx) { return; }
        let Some((f, l)) = self.timeline.read(cx).pops_default(cx) else { return };
        let ask = Ask {
            title: "Add head and tail pops".into(),
            message: "One frame of 1 kHz tone at -20 dBFS two seconds before the first frame of action (the 2-pop) and two seconds after the last, on a track of their own, with sections at FFOA and LFOA. They play in every export.".into(),
            fields: vec![("First frame of action (FFOA)".into(), f), ("Last frame of action (LFOA)".into(), l)],
            ok: "Add Pops".into(), ..Default::default()
        };
        self.pic_ask(ask, window, cx, Box::new(|this, a, sheet, window, cx| {
            let r = this.timeline.update(cx, |t, cx| t.add_pops(&a[0], &a[1], cx));
            this.answered(r, sheet, window, cx);
        }));
    }
    pub(super) fn ask_delete_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.timeline.read(cx).facts(cx) else { return self.say(cx, "This project has no picture") };
        let name = f.video["name"].as_str().unwrap_or("The video").to_string();
        let ask = Ask { title: "Delete the picture track?".into(), message: format!("{name} leaves the project for everyone. Your audio stays as it is, and the file stays on your computer."), ok: "Delete".into(), danger: true, ..Default::default() };
        self.pic_ask(ask, window, cx, Box::new(|this, _, _, window, cx| {
            this.timeline.update(cx, |t, cx| t.delete_picture(cx));
            this.close_sheet(window, cx);
        }));
    }

    /// The Conform sheet: what changed between the earlier cut and this one; Conform runs it as one Undo step.
    pub(in crate::app) fn open_conform(&mut self, report: editor_core::picture_conform::Report, window: &mut Window, cx: &mut Context<Self>) {
        let v = cx.new(|cx| ConformSheet::new(report, cx));
        cx.subscribe_in(&v, window, |this, v, ev: &ConformEvent, window, cx| match ev {
            ConformEvent::Close => this.close_sheet(window, cx),
            ConformEvent::Conform => {
                let r = v.read(cx).report().clone();
                match this.timeline.update(cx, |t, cx| t.conform_now(&r, cx)) {
                    Ok(()) => this.close_sheet(window, cx),
                    Err(e) => v.update(cx, |s, cx| s.fail(e, cx)),
                }
            }
        }).detach();
        window.focus(&v.read(cx).focus_handle(cx), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
}
