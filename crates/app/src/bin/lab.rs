//! The component lab (src/lab): every design-system control on its own page, in every state.
//! Usage:
//!   lab [--page NAME]                      a window: the page list on the left, try the controls
//!   lab --shots DIR [--page NAME] [--size WxH]   every page (or one) drawn offscreen as DIR/<page>.png at 2x, plus
//!                                          DIR/index.html, a gallery of them with each page's words
//!   lab --words [--page NAME]              what each page's cells are, as words, no pixels
use gpui::{AppContext, Bounds, HeadlessAppContext, Keystroke, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;
use gpui_timeline::kit;
use gpui_timeline::lab::{Lab, PAGES};
use std::path::PathBuf;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut shots, mut words, mut page, mut wh) = (None::<PathBuf>, false, None::<String>, (1280.0f32, 860.0f32));
    let mut sized = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--shots" => shots = it.next().map(PathBuf::from),
            "--words" => words = true,
            "--page" => page = it.next().cloned(),
            "--size" => if let Some((w, h)) = it.next().and_then(|s| s.split_once('x')) { wh = (w.parse()?, h.parse()?); sized = true; },
            "-h" | "--help" => { println!("lab [--page NAME] | lab --shots DIR [--page NAME] [--size WxH] | lab --words [--page NAME]"); return Ok(()); }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    // Pictures are drawn tall and cut under the page's last part, so a long page isn't cut off.
    if shots.is_some() || words { return offscreen(shots, words, page, if sized { wh } else { (wh.0, 2400.0) }); }

    application().with_assets(kit::icon::Assets).run(move |cx| {
        kit::init(cx);
        gpui_timeline::info::Info::init(cx);
        // Tab reaches every control here, as with the Mac's Keyboard Navigation on.
        kit::focus::set_full_keyboard(cx, true);
        let bounds = Bounds::centered(None, size(px(wh.0), px(wh.1)), cx); // ds-ok: window size
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, move |_, cx| {
            cx.new(|cx| { let mut l = Lab::new(cx); if let Some(p) = &page { l.open(p, cx); } l })
        }).unwrap();
        cx.activate(true);
    });
    Ok(())
}

/// Draws the pages with GPUI's headless app (no window, no screen), as `shots` does.
fn offscreen(dir: Option<PathBuf>, words: bool, only: Option<String>, (w, h): (f32, f32)) -> anyhow::Result<()> {
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text, Arc::new(kit::icon::Assets), gpui_platform::current_headless_renderer);
    let win = cx.open_window(size(px(w), px(h)), |_, cx| {
        kit::init(cx);
        gpui_timeline::info::Info::init(cx);
        kit::focus::set_full_keyboard(cx, true);
        cx.new(|cx| { let mut l = Lab::new(cx); l.fit = true; l })
    })?;
    cx.run_until_parked();
    if let Some(d) = &dir { std::fs::create_dir_all(d)?; }
    let mut gallery = vec![];
    let mut found = false;
    for (i, p) in PAGES.iter().enumerate() {
        if only.as_ref().is_some_and(|o| o.to_lowercase() != p.slug() && o.to_lowercase() != p.name.to_lowercase()) { continue; }
        found = true;
        cx.update(|cx| win.update(cx, |l, window, cx| { l.page = i; cx.notify(); window.refresh(); }))?;
        cx.run_until_parked();
        cx.update_window(win.into(), |_, window, cx| { window.draw(cx).clear(cx); })?;
        if p.name == "Focus ring" {
            // The keyboard's ring: a Tab press (so the window knows the keyboard is in use), then on to the page's first control.
            let os = cx.update(|cx| cx.platform_info().os);
            let tab = Keystroke::parse_with_os("tab", os).map_err(|e| anyhow::anyhow!("{e}"))?;
            // Tab past the page list's rows to the page's first control.
            cx.update_window(win.into(), |_, window, cx| {
                window.dispatch_keystroke(tab.clone(), cx);
                if window.focused(cx).is_none() { window.focus_next(cx); }
            })?;
            for _ in 0..PAGES.len() {
                cx.run_until_parked();
                cx.update_window(win.into(), |_, window, cx| { window.draw(cx).clear(cx); window.dispatch_keystroke(tab.clone(), cx); })?;
            }
            cx.run_until_parked();
        }
        cx.update_window(win.into(), |_, window, cx| { window.refresh(); window.draw(cx).clear(cx); })?;
        let said = cx.update(|cx| win.read(cx).map(|l| l.said.clone()))?;
        if words {
            println!("{}", p.name);
            for s in &said { println!("  {s}"); }
        }
        if let Some(d) = &dir {
            let img = trim(cx.capture_screenshot(win.into())?);
            let file = format!("{}.png", p.slug());
            img.save(d.join(&file))?;
            eprintln!("{}", d.join(&file).display());
            gallery.push((p, file, said));
        }
    }
    if !found { anyhow::bail!("no page named {}", only.unwrap_or_default()); }
    if let Some(d) = &dir { std::fs::write(d.join("index.html"), html(&gallery))?; }
    Ok(())
}

/// Cuts the picture under the page's last drawn part (the list on the left runs the whole height, so only the page's
/// side is read), keeping a margin.
fn trim(img: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    let x0 = (gpui_timeline::kit::theme::W_HEADER * 0.75 * 2.0) as u32 + 8;
    let bg = img.get_pixel(w - 4, h - 4).0;
    let last = (0..h).rev().find(|&y| (x0..w - 4).step_by(2).any(|x| img.get_pixel(x, y).0 != bg)).unwrap_or(h - 1);
    let keep = (last + 64).min(h).max(860);
    image::imageops::crop_imm(&img, 0, 0, w, keep).to_image()
}

fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }

/// A plain page of the pictures, readable on a phone, each with its words folded under it.
fn html(pages: &[(&gpui_timeline::lab::Page, String, Vec<String>)]) -> String {
    use kit::theme::{self, Col};
    // The page's colors are the tokens, written as CSS.
    let css = |c: Col| format!("#{:06x}{:02x}", c.rgb, (c.a * 255.0).round() as u8);
    let (page, fg, fg2, fg3, edge, accent) = (css(theme::PAGE), css(theme::FG), css(theme::FG_2), css(theme::FG_3), css(theme::EDGE), css(theme::ACCENT));
    let mut s = format!(r#"<title>Togeda component lab</title><meta name="viewport" content="width=device-width,initial-scale=1"><style>
body{{margin:0;background:{page};color:{fg};font:15px/1.45 -apple-system,BlinkMacSystemFont,Inter,sans-serif}}
main{{max-width:1280px;margin:0 auto;padding:24px 16px 64px}}h1{{font-weight:500;font-size:24px;margin:0 0 4px}}h2{{font-weight:500;font-size:17px;margin:32px 0 4px}}
p,summary{{color:{fg2};margin:4px 0}}img{{width:100%;height:auto;border:1px solid {edge};border-radius:2px;display:block;margin-top:8px}}
nav{{display:flex;flex-wrap:wrap;gap:6px 12px;margin:12px 0}}a{{color:{accent};text-decoration:none}}code{{font:12px ui-monospace,Menlo,monospace;color:{fg3}}}
ul{{color:{fg2};font-size:13px;columns:2 260px}}</style><main><h1>Component lab</h1>
<p>Every design-system control of the native app, drawn offscreen by <code>lab --shots</code>. Hover and press are live in the <code>lab</code> window.</p><nav>"#);
    for (p, f, _) in pages { s += &format!(r##"<a href="#{}">{}</a>"##, f.trim_end_matches(".png"), esc(p.name)); }
    s += "</nav>";
    for (p, f, said) in pages {
        s += &format!(r#"<h2 id="{}">{}</h2><p>{}</p>"#, f.trim_end_matches(".png"), esc(p.name), esc(p.about));
        if !p.keys.is_empty() { s += &format!("<p>Keys: {}</p>", esc(p.keys)); }
        s += &format!(r#"<p><code>{}</code></p><img src="{f}" alt="{}">"#, p.covers.iter().map(|c| format!("kit/{c}.rs")).collect::<Vec<_>>().join(", "), esc(p.name));
        s += &format!("<details><summary>{} states in words</summary><ul>", said.len());
        for w in said { s += &format!("<li>{}</li>", esc(w)); }
        s += "</ul></details>";
    }
    s + "</main>"
}
