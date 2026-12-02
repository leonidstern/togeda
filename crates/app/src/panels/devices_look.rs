//! Configure (Live's term; web TrackView.tsx Configure): the picture a plug-in's card draws (Automatic, none, or one of
//! the twelve kinds) and which of its controls are the card's knobs, up to eight, saved in the project for everyone.
//! Automatic goes back to what the plug-in says it is and its first eight.
use super::*;
use crate::kit::{Checkbox, Select};
use editor_core::picture as pic;
use editor_core::plugparams::PlugParams;

/// The knobs a card can hold.
pub const MAX_KNOBS: usize = 8;

/// The ids ticked in Configure: the ones the slot saved, else the first eight of its parameters.
pub fn ticked(saved: Option<&[String]>, all: &[(String, String)]) -> Vec<String> {
    match saved { Some(k) if !k.is_empty() => k.to_vec(), _ => all.iter().take(MAX_KNOBS).map(|p| p.0.clone()).collect() }
}
/// The list after a box is ticked (at most eight, in the order picked) or cleared; None goes back to Automatic.
pub fn toggled(ids: &[String], id: &str, on: bool) -> Option<Vec<String>> {
    let mut v: Vec<String> = ids.iter().filter(|x| *x != id).cloned().collect();
    if on && ids.len() < MAX_KNOBS { v.push(id.to_string()); } else if on { v = ids.to_vec(); }
    (!v.is_empty()).then_some(v)
}

impl DevicePanel {
    pub(super) fn set_look(&mut self, track: &str, key: &str, plugin: &str, knobs: Option<Vec<String>>, cx: &mut Context<Self>) {
        let (t, k) = (track.to_string(), key.to_string());
        self.doc.update(cx, |d, cx| d.write(&format!("{plugin}: Knobs"), cx, |e| e.set_fx_look(&t, &k, None, Some(knobs.as_deref()))));
    }
    fn set_kind(&mut self, track: &str, key: &str, plugin: &str, kind: Option<String>, cx: &mut Context<Self>) {
        let (t, k) = (track.to_string(), key.to_string());
        self.doc.update(cx, |d, cx| d.write(&format!("{plugin}: Picture"), cx, |e| e.set_fx_look(&t, &k, Some(kind.as_deref()), None)));
    }
    fn reset_look(&mut self, track: &str, key: &str, plugin: &str, cx: &mut Context<Self>) {
        let (t, k) = (track.to_string(), key.to_string());
        self.doc.update(cx, |d, cx| d.write(&format!("{plugin}: Automatic Look"), cx, |e| e.set_fx_look(&t, &k, Some(None), Some(None))));
    }
    /// A card's Configure list in place of its knobs.
    pub(super) fn configure_body(&self, t: &Track, s: &FxSlot, look: &card::Look, cx: &mut Context<Self>) -> gpui::AnyElement {
        let all: Vec<(String, String)> = self.live.as_ref().and_then(|f| f(cx))
            .and_then(|l| { let pp: std::sync::MutexGuard<PlugParams> = l.plug_params.lock().unwrap(); pp.list(&t.id, &s.key).cloned() })
            .map(|l| l.into_iter().filter(|p| !p.id.is_empty()).map(|p| (p.id, p.name)).collect())
            .unwrap_or_else(|| s.info.as_ref().and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|p| Some((p.get("id")?.as_str()?.to_string(), p.get("name")?.as_str()?.to_string()))).collect()).unwrap_or_default());
        let ids = if s.look.knobs.as_ref().is_some_and(|k| !k.is_empty()) { ticked(s.look.knobs.as_deref(), &all) } else { look.knobs.iter().map(|k| k.id.clone()).collect() };
        let (this, tid, key, name) = (cx.entity().downgrade(), t.id.clone(), s.key.clone(), shown_name(s));
        // The picture: Automatic says what it found; a kind whose controls don't fit shows knobs only, and says so.
        let tags = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| p.id == s.plugin).and_then(|p| p.tags.clone())).unwrap_or_default();
        let detected = pic::kind_of(&tags, &name).or_else(|| if s.look.kind.is_none() { look.pic.as_ref().map(|p| p.kind()) } else { None });
        let chosen = s.look.kind.as_deref().and_then(pic::Kind::from_word);
        let fits = chosen.is_none_or(|k| k == pic::Kind::Eq || look.pic.as_ref().is_some_and(|p| p.kind() == k));
        let mut select = Select::new(SharedString::from(format!("look-kind-{key}")), SharedString::from(s.look.kind.clone().unwrap_or_default()))
            .width(f32::from(look.cols as f32 * card::COL_W))
            .option("", format!("Automatic ({})", detected.map_or("no picture", |k| k.label())))
            .option("none", "No picture");
        for (_, w, l) in pic::KINDS { select = select.option(w, l); }
        let (th0, t0, k0, n0) = (this.clone(), tid.clone(), key.clone(), name.clone());
        let select = select.on_change(move |v, _, cx| {
            let kind = (!v.is_empty()).then(|| v.to_string());
            let _ = th0.update(cx, |p, cx| p.set_kind(&t0, &k0, &n0, kind, cx));
        });
        let mut col = div().flex().flex_col().gap(theme::sp(1.5)).text_size(px(theme::T_XS))
            .child(div().flex().flex_col().gap(theme::sp(1.))
                .child(div().text_color(theme::c(theme::FG_2)).child("Picture"))
                .child(select)
                .when(!fits, |d| d.child(div().line_height(px(crate::panels::devices::LEAD_XS)).text_color(theme::c(theme::WARNING))
                    .child(format!("Its controls don't fit a {} picture, so it shows knobs only.", chosen.map_or("", |k| k.label()))))))
            .child(div().text_color(theme::c(theme::FG_2)).child(format!("Knobs ({} of {MAX_KNOBS})", ids.len())));
        for (id, label) in all {
            let on = ids.contains(&id);
            let (this, tid, key, name, ids) = (this.clone(), tid.clone(), key.clone(), name.clone(), ids.clone());
            let cid = id.clone();
            col = col.child(Checkbox::new(SharedString::from(format!("look-{key}-{id}")), label, on).on_toggle(move |v, _, cx| {
                if v && !on && ids.len() >= MAX_KNOBS { return; }
                let next = toggled(&ids, &cid, v);
                let (tid, key, name) = (tid.clone(), key.clone(), name.clone());
                let _ = this.update(cx, |p, cx| p.set_look(&tid, &key, &name, next, cx));
            }));
        }
        let (t1, k1, n1, th1) = (tid.clone(), key.clone(), name.clone(), this.clone());
        let k2 = key.clone();
        col.child(div().flex().gap(theme::sp(1.5)).justify_end()
            .child(Push::new(SharedString::from(format!("look-auto-{key}")), "Automatic").small().disabled(s.look.knobs.is_none() && s.look.kind.is_none())
                .on_click(move |_, _, cx| { let _ = th1.update(cx, |p, cx| p.reset_look(&t1, &k1, &n1, cx)); }))
            .child(Push::new(SharedString::from(format!("look-done-{key}")), "Done").small().tone(crate::kit::Tone::Main)
                .on_click(cx.listener(move |p, _, _, cx| { if p.configuring.as_deref() == Some(k2.as_str()) { p.configuring = None; } cx.notify(); }))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all() -> Vec<(String, String)> { (0..12).map(|i| (format!("p{i}"), format!("P{i}"))).collect() }
    #[test]
    fn eight_knobs_at_most() {
        let t = ticked(None, &all());
        assert_eq!(t.len(), 8);
        assert_eq!(toggled(&t, "p9", true).unwrap().len(), 8, "a ninth isn't added");
        assert_eq!(toggled(&t, "p0", false).unwrap().len(), 7);
        let one = vec!["p3".to_string()];
        assert_eq!(toggled(&one, "p3", false), None, "none left is Automatic");
        assert_eq!(toggled(&one, "p5", true).unwrap(), vec!["p3", "p5"]);
    }
}
