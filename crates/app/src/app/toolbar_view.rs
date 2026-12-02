//! The toolbar across the whole window, as the old app's (web Toolbar.tsx): over the browser, the timeline and the
//! side panel. Its controls are the timeline's (timeline_toolbar.rs draws them with the timeline's state); this view
//! only puts them at the window's top and draws them again when the timeline changes, every frame while it plays.
use super::timeline::Timeline;
use gpui::{prelude::*, Context, Entity, Window};

pub(super) struct ToolbarView {
    timeline: Entity<Timeline>,
}

impl ToolbarView {
    pub(super) fn new(timeline: Entity<Timeline>, cx: &mut Context<Self>) -> Self {
        cx.observe(&timeline, |_, _, cx| cx.notify()).detach();
        ToolbarView { timeline }
    }
}

impl Render for ToolbarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The position runs while playing: the timeline redraws each frame without a notify, so this asks for frames too.
        if self.timeline.read(cx).want_playing { window.request_animation_frame(); }
        self.timeline.update(cx, |t, cx| t.toolbar(window, cx))
    }
}
