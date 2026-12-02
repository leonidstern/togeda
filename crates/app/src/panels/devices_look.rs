//! Configure (Live's term; web TrackView.tsx Configure): which of a plug-in's controls are its card's knobs, up to eight
//! (the card's two rows), saved in the project for everyone. Automatic goes back to the first eight.
use super::*;
use crate::kit::Checkbox;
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
    /// A card's Configure list in place of its knobs.
    pub(super) fn configure_body(&self, t: &Track, s: &FxSlot, cx: &mut Context<Self>) -> gpui::AnyElement {
        let all: Vec<(String, String)> = self.live.as_ref().and_then(|f| f(cx))
            .and_then(|l| { let pp: std::sync::MutexGuard<PlugParams> = l.plug_params.lock().unwrap(); pp.list(&t.id, &s.key).cloned() })
            .map(|l| l.into_iter().filter(|p| !p.id.is_empty()).map(|p| (p.id, p.name)).collect())
            .unwrap_or_else(|| s.info.as_ref().and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|p| Some((p.get("id")?.as_str()?.to_string(), p.get("name")?.as_str()?.to_string()))).collect()).unwrap_or_default());
        let ids = ticked(s.look.knobs.as_deref(), &all);
        let (this, tid, key, name) = (cx.entity().downgrade(), t.id.clone(), s.key.clone(), shown_name(s));
        let mut col = div().flex().flex_col().gap(theme::sp(1.))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("Knobs ({} of {MAX_KNOBS})", ids.len())));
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
            .child(Push::new(SharedString::from(format!("look-auto-{key}")), "Automatic").small().disabled(s.look.knobs.is_none())
                .on_click(move |_, _, cx| { let _ = th1.update(cx, |p, cx| p.set_look(&t1, &k1, &n1, None, cx)); }))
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
