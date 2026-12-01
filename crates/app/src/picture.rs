//! The picture view (M7 spike): the current frame of the project's video as a GPUI image under the playhead clock, with
//! the timecode burned over it and a layer for pins. Replaces the web view's <video>. Audio is not here: Togeda plays
//! the picture's sound through the engine (docs: crates/video/README.md).
//!
//! The decoder lives in `togeda-video` on its own thread; `PictureModel::at` only asks the ring for the best decoded
//! frame, so painting never waits on AVFoundation. The hook for the app is `mount` plus `PictureView::set_position`
//! (call it where the position arrives, about 20 times a second as `nativeState`, and on every paint while playing).
use gpui::{App, Context, Entity, FontWeight, IntoElement, ObjectFit, Render, RenderImage, SharedString, Window, div, img, prelude::*, px, relative};
use std::sync::Arc;
use togeda_video::{Frame, FrameCache, FrameSource, Info};

/// A decoded frame turned into what the GPU takes (BGRA, as GPUI wants it), made on the decoder thread.
pub struct Ready {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
}

fn ready(f: Frame) -> Ready {
    let (width, height) = (f.width, f.height);
    let mut px = f.rgba;
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(width, height, px).expect("frame size matches its pixels");
    Ready { image: Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])), width, height }
}

/// A comment pinned to a point of a frame (M7 fills this from the comments doc; here it only shows where it would go).
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub id: String,
    /// Picture frame index the pin belongs to, and its place in the frame, 0..1 from the top left.
    pub frame: i64,
    pub x: f32,
    pub y: f32,
}

/// What to draw for a position: no GPUI types except the image, so tests run headless.
pub struct Look {
    pub image: Option<Arc<RenderImage>>,
    /// Frame index on screen and whether it's the one the clock asked for (false while the decoder catches up).
    pub index: i64,
    pub exact: bool,
    pub timecode: String,
    pub aspect: f32,
}

pub struct PictureModel {
    cache: FrameCache<Ready>,
    /// Where the picture's first frame sits on the project's timeline, seconds.
    pub offset: f64,
}

impl PictureModel {
    pub fn new(source: Box<dyn FrameSource>, offset_secs: f64) -> Self {
        // A second of frames at 24 fps, 6 decoded ahead; a 4K frame is 33 MB, so the app may lower the ring there.
        PictureModel { cache: FrameCache::with_map(source, 24, 6, ready), offset: offset_secs }
    }
    pub fn info(&self) -> &Info {
        self.cache.info()
    }
    /// The project's clock in seconds (the app's `nativeState` position divided by the engine rate) to a look.
    pub fn at(&self, project_secs: f64, playing: bool) -> Look {
        let info = self.cache.info();
        let t = project_secs - self.offset;
        let idx = info.index_at(t);
        match self.cache.want(t, playing) {
            Some(s) => Look { aspect: s.value.width as f32 / s.value.height as f32, image: Some(s.value.image.clone()), index: s.index, exact: s.exact, timecode: info.timecode(idx) },
            None => Look { image: None, index: idx, exact: false, timecode: info.timecode(idx), aspect: info.width as f32 / info.height.max(1) as f32 },
        }
    }
    pub fn error(&self) -> Option<String> {
        self.cache.error()
    }
}

pub struct PictureView {
    model: PictureModel,
    pos: f64,
    playing: bool,
    pins: Vec<Pin>,
}

/// Makes the view. The caller keeps the entity, puts it in its layout and feeds it the clock.
pub fn mount(cx: &mut App, source: Box<dyn FrameSource>, offset_secs: f64) -> Entity<PictureView> {
    cx.new(|_| PictureView { model: PictureModel::new(source, offset_secs), pos: offset_secs, playing: false, pins: Vec::new() })
}

impl PictureView {
    pub fn set_position(&mut self, project_secs: f64, playing: bool, cx: &mut Context<Self>) {
        if project_secs != self.pos || playing != self.playing {
            self.pos = project_secs;
            self.playing = playing;
            cx.notify();
        }
    }
    pub fn set_pins(&mut self, pins: Vec<Pin>, cx: &mut Context<Self>) {
        self.pins = pins;
        cx.notify();
    }
    pub fn model(&self) -> &PictureModel {
        &self.model
    }
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use crate::kit::theme;
        let look = self.model.at(self.pos, self.playing);
        if !look.exact && look.image.is_some() || look.image.is_none() && self.model.error().is_none() {
            window.request_animation_frame(); // the decoder is still on its way: look again next frame
        }
        let tc: SharedString = look.timecode.clone().into();
        let mut frame = div().relative().h_full().max_w_full().aspect_ratio(look.aspect).bg(theme::c(theme::EDGE));
        if let Some(image) = look.image {
            frame = frame.child(img(image).size_full().object_fit(ObjectFit::Contain));
        }
        // Pins on this frame (a pin shows from its frame until the next one in M7; the spike matches the frame only).
        for p in self.pins.iter().filter(|p| p.frame == look.index) {
            frame = frame.child(div().absolute().left(relative(p.x)).top(relative(p.y)).size(theme::sp(3.)).rounded_full().bg(theme::c(theme::ACCENT)).border_1().border_color(theme::c(theme::WHITE)));
        }
        frame = frame.child(
            div()
                .absolute()
                .left(theme::sp(2.))
                .bottom(theme::sp(2.))
                .px(theme::sp(1.5))
                .py(theme::sp(0.5))
                .rounded(px(theme::R2))
                .bg(theme::ca(theme::EDGE, 0.6))
                .text_color(theme::c(theme::WHITE))
                .text_size(px(theme::T_BASE))
                .font_weight(FontWeight::MEDIUM)
                .child(tc),
        );
        if let Some(e) = self.model.error() {
            frame = frame.child(div().absolute().top(theme::sp(2.)).left(theme::sp(2.)).text_color(theme::c(theme::WARNING)).text_size(px(theme::T_SM)).child(SharedString::from(e)));
        }
        div().flex().items_center().justify_center().size_full().bg(theme::c(theme::SUNK)).child(frame)
    }
}
