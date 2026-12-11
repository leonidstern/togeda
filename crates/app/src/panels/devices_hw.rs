//! The cards of outboard gear in the device chain (web arrange/ui/Hardware.tsx): Hardware Insert (Output, Input, Send,
//! Return, Mix, Invert, Delay with Ping) and Hardware Instrument (MIDI port and channel, Input, Return, MIDI Clock,
//! Invert, Delay with Ping). Pop-ups and switches set one parameter in one Undo step; the knobs are the card's usual.
use super::*;
use crate::kit::{Checkbox, Select};
use editor_core::hardware as hw;

impl DevicePanel {
    /// One parameter set to `v`: the gear plays it now and the project keeps it (one Undo step named like a knob's).
    #[allow(clippy::too_many_arguments)]
    fn hw_set(&self, track: &str, key: &str, plugin: &str, id: &str, label: &str, v: f64, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return };
        let i = {
            let mut pp = live.plug_params.lock().unwrap();
            let Some(i) = pp.list(track, key).and_then(|l| hw::param(l, id)).map(|p| p.i) else { return };
            pp.set(track, key, i, v);
            i
        };
        let _ = live.client.send(&ClientMsg::Set { track: track.into(), key: key.into(), i: Some(i), id: None, v });
        let (t, k, id, name) = (track.to_string(), key.to_string(), id.to_string(), format!("{plugin}: {label}"));
        self.doc.update(cx, |d, cx| d.write(&name, cx, |e| e.set_fx_param(&t, &k, &id, v, true)));
        cx.notify();
    }
    fn hw_send(&self, track: &str, key: &str, op: &str, port: Option<&str>, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            if op == "ping" { live.plug_params.lock().unwrap().pinging(track, key); }
            if op == "port" { live.plug_params.lock().unwrap().set_port(track, key, port.unwrap_or("")); }
            let _ = live.client.send(&ClientMsg::Hw { track: track.into(), key: key.into(), op: Some(op.into()), port: port.map(str::to_string) });
        }
        cx.notify();
    }
    /// Asks once where a hardware plug-in's gear is (the app answers `hw`).
    pub(super) fn ask_hw(&mut self, t: &Track, cx: &gpui::App) {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return };
        // Asked once per connection: a reconnect has an empty cache and asks again.
        if !self.asked_on.as_ref().is_some_and(|w| std::ptr::eq(w.as_ptr(), std::sync::Arc::as_ptr(&live.plug_params))) {
            self.asked.clear();
            self.asked_on = Some(std::sync::Arc::downgrade(&live.plug_params));
        }
        for s in t.fx.iter().filter(|s| hw::is_hardware(&s.plugin)) {
            let k = (t.id.clone(), format!("hw:{}", s.key));
            if self.asked.contains(&k) { continue; }
            let ok = live.chains.lock().unwrap().slot(&t.id, &s.key).is_some_and(|x| x.status == "ok");
            if !ok || live.plug_params.lock().unwrap().hw.contains_key(&(t.id.clone(), s.key.clone())) { continue; }
            if live.client.send(&ClientMsg::Hw { track: t.id.clone(), key: s.key.clone(), op: None, port: None }).is_ok() { self.asked.insert(k); }
        }
    }

    /// The controls above a hardware card's knobs.
    pub(super) fn hardware_body(&self, t: &Track, s: &FxSlot, cx: &mut Context<Self>) -> gpui::AnyElement {
        let instrument = hw::is_instrument(&s.plugin);
        let label = if instrument { "Hardware Instrument" } else { "Hardware Insert" };
        let words = |s: &str| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.to_string());
        let live = self.live.as_ref().and_then(|f| f(cx));
        let ok = live.as_ref().is_some_and(|l| l.chains.lock().unwrap().slot(&t.id, &s.key).is_some_and(|x| x.status == "ok"));
        let Some(live) = live.filter(|_| ok) else {
            return words(&format!("{label} runs in the Togeda app with your audio interface.")).into_any_element();
        };
        let (params, gear, ping) = {
            let pp = live.plug_params.lock().unwrap();
            let k = (t.id.clone(), s.key.clone());
            (pp.list(&t.id, &s.key).cloned(), pp.hw.get(&k).cloned(), pp.pings.get(&k).cloned())
        };
        let status = live.audio.lock().unwrap().hardware.clone();
        // On another Mac: what it is and where the gear is.
        if let Some(g) = gear.as_ref().filter(|g| !g.here) {
            let (tid, key) = (t.id.clone(), s.key.clone());
            return div().flex().flex_col().gap(theme::sp(1.5))
                .child(words(&format!("The gear is on {}. Here the track plays without it, in time. You hear the gear once its track is committed on that {}.", g.mac, hw::MACHINE.to_lowercase())))
                .child(Push::new(SharedString::from(format!("hw-here-{}", s.key)), format!("Use on This {}", hw::MACHINE)).small()
                    .on_click(cx.listener(move |p, _, _, cx| p.hw_send(&tid, &key, "here", None, cx))))
                .into_any_element();
        }
        let Some(params) = params else { return words("Loading…").into_any_element(); };
        let (tid, key, plugin) = (t.id.clone(), s.key.clone(), label.to_string());
        let this = cx.entity().downgrade();
        let pick = |id: &'static str, name: &'static str, options: Vec<(String, String)>| {
            let (this, tid, key, plugin) = (this.clone(), tid.clone(), key.clone(), plugin.clone());
            let cur = hw::step_of(&params, id).to_string();
            let p = hw::param(&params, id).cloned();
            let mut sel = Select::new(SharedString::from(format!("hw-{id}-{key}")), cur).width(96.);
            for (v, l) in options { sel = sel.option(v, l); }
            sel.on_change(move |v, _, cx| {
                let (Some(p), Ok(n)) = (p.clone(), v.parse::<usize>()) else { return };
                let (tid, key, plugin) = (tid.clone(), key.clone(), plugin.clone());
                let _ = this.update(cx, |d, cx| d.hw_set(&tid, &key, &plugin, id, name, hw::value_of_step(&p, n), cx));
            })
        };
        let dev = status.as_ref().and_then(|h| h.device.as_ref());
        let row = |name: &str, el: gpui::AnyElement| div().flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_XS))
            .child(div().w(theme::sp(13.)).flex_none().text_color(theme::c(theme::FG_2)).child(name.to_string())).child(el);
        let mut col = div().flex().flex_col().gap(theme::sp(1.));
        if let Some(line) = status.as_ref().and_then(|h| hw::closed_line(h.open, h.error.as_deref(), h.devices.len())) {
            col = col.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(line));
        }
        if instrument {
            let port = gear.as_ref().map(|g| g.port.clone()).unwrap_or_default();
            let ports = status.as_ref().map(|h| h.midi.clone()).unwrap_or_default();
            let mut sel = Select::new(SharedString::from(format!("hw-port-{key}")), port.clone()).width(96.);
            for (v, l) in hw::port_options(&ports, &port) { sel = sel.option(v, l); }
            let (this2, t2, k2) = (this.clone(), tid.clone(), key.clone());
            let sel = sel.on_change(move |v, _, cx| { let (t, k, v) = (t2.clone(), k2.clone(), v.to_string()); let _ = this2.update(cx, |d, cx| d.hw_send(&t, &k, "port", Some(&v), cx)); });
            col = col.child(row("MIDI", sel.into_any_element()))
                .child(row("Channel", pick("channel", "Channel", hw::channels()).into_any_element()));
        } else {
            col = col.child(row("Output", pick("out", "Output", hw::pairs("Out", dev.map_or(32, |d| d.outs))).into_any_element()));
        }
        col = col.child(row("Input", pick("in", "Input", hw::pairs("In", dev.map_or(32, |d| d.ins))).into_any_element()));
        for (id, name) in [("clock", "MIDI Clock"), ("invert", "Invert")] {
            if id == "clock" && !instrument { continue; }
            let (this, tid, key, plugin) = (this.clone(), tid.clone(), key.clone(), plugin.clone());
            let p = hw::param(&params, id).cloned();
            let on = hw::step_of(&params, id) == 1;
            col = col.child(Checkbox::new(SharedString::from(format!("hw-{id}-{key}")), name, on).on_toggle(move |on, _, cx| {
                let Some(_) = &p else { return };
                let (tid, key, plugin) = (tid.clone(), key.clone(), plugin.clone());
                let _ = this.update(cx, |d, cx| d.hw_set(&tid, &key, &plugin, id, name, if on { 1.0 } else { 0.0 }, cx));
            }));
        }
        let busy = ping == Some(hw::Ping::Busy);
        let can_ping = !busy && !(instrument && gear.as_ref().is_none_or(|g| g.port.is_empty()));
        let (t3, k3) = (tid.clone(), key.clone());
        col = col.child(div().flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_XS))
            .child(div().text_color(theme::c(theme::FG_2)).child("Delay"))
            .child(div().flex_1().child(hw::param(&params, "delay").map(hw::knob_text).unwrap_or_default()))
            .child(Push::new(SharedString::from(format!("hw-ping-{key}")), if busy { "Pinging…" } else { "Ping" }).small().disabled(!can_ping)
                .on_click(cx.listener(move |p, _, _, cx| p.hw_send(&t3, &k3, "ping", None, cx)))));
        if let Some(l) = ping.as_ref().and_then(hw::ping_line) {
            let bad = matches!(ping, Some(hw::Ping::Done { ok: false, .. }));
            col = col.child(div().text_size(px(theme::T_XS)).text_color(theme::c(if bad { theme::WARNING } else { theme::FG_2 })).child(l));
        }
        if instrument && gear.as_ref().is_none_or(|g| g.port.is_empty()) {
            col = col.child(words("Pick the synth's MIDI port: it plays its own pattern in the project's tempo while the project plays."));
        }
        col.into_any_element()
    }
}
