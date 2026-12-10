//! The component lab (src/lab): every design-system control on its own page, in every state.
//! Usage:
//!   lab [--page NAME]                      a window: the page list on the left, try the controls
//!   lab --shots DIR [--page NAME] [--size WxH]   every page (or one) drawn offscreen as DIR/<page>.png at 2x, plus
//!                                          DIR/index.html, a gallery of them with each page's words
//!   lab --words [--page NAME]              what each page's cells are, as words, no pixels
//!   lab --shots DIR --no-parts             the kit's pages only (the timeline parts take a few seconds each)
//!   lab ... --theme KEY                    in a theme (graphite, mid-grey, daylight, high-contrast)
//!   lab --compare OLD NEW OUT              before and after: the pictures of NEW that differ from OLD's (two
//!                                          `--shots` runs, main and the branch), old above new with the change boxed
use gpui::{AppContext, Bounds, HeadlessAppContext, Keystroke, WindowBounds, WindowOptions, px, size};
use gpui_timeline::app::zoom::application;
use gpui_timeline::kit;
use gpui_timeline::lab::{Lab, PAGES};
use std::path::PathBuf;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    // The lab's parts set views and pick things: its own prefs and app state, never this Mac's.
    editor_core::session::use_scratch_data("lab");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut shots, mut words, mut page, mut wh) = (None::<PathBuf>, false, None::<String>, (1280.0f32, 860.0f32));
    let (mut sized, mut parts) = (false, true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--shots" => shots = it.next().map(PathBuf::from),
            "--words" => words = true,
            "--no-parts" => parts = false,
            "--compare" => {
                let mut d = || it.next().map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("--compare OLD NEW OUT"));
                let (old, new, out) = (d()?, d()?, d()?);
                return compare(&old, &new, &out);
            }
            "--page" => page = it.next().cloned(),
            // A theme by its key (graphite, mid-grey, daylight, high-contrast): the States page in every theme.
            "--theme" => if let Some(k) = it.next() { kit::theme::set_theme(k); },
            "--size" => if let Some((w, h)) = it.next().and_then(|s| s.split_once('x')) { wh = (w.parse()?, h.parse()?); sized = true; },
            "-h" | "--help" => { println!("lab [--page NAME] [--theme KEY] | lab --shots DIR [--page NAME] [--size WxH] [--theme KEY] | lab --words [--page NAME]"); return Ok(()); }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    // Pictures are drawn tall and cut under the page's last part, so a long page isn't cut off.
    if shots.is_some() || words { return offscreen(shots, words, page, parts, if sized { wh } else { (wh.0, 2400.0) }); }

    application().with_assets(kit::icon::Assets).run(move |cx| {
        kit::init(cx);
        gpui_timeline::info::Info::init(cx);
        // Tab reaches every control here, as with the Mac's Keyboard Navigation on.
        kit::focus::set_full_keyboard(cx, true);
        let bounds = Bounds::centered(None, size(px(wh.0), px(wh.1)), cx); // ds-ok: window size
        let opening = cx.open_window(kit::theme::p3_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }), move |_, cx| {
            cx.new(|cx| { let mut l = Lab::new(cx); if let Some(p) = &page { l.open(p, cx); } l })
        });
        // GPUI opens windows on the next turn of the loop (0.3.0).
        cx.foreground_executor().spawn(async move { opening.await.expect("open the lab window") }).detach();
        cx.activate(true);
    });
    Ok(())
}

/// Draws the pages with GPUI's headless app (no window, no screen), as `shots` does.
fn offscreen(dir: Option<PathBuf>, words: bool, only: Option<String>, parts: bool, (w, h): (f32, f32)) -> anyhow::Result<()> {
    // The timeline parts first: they set up a home of their own before any thread starts.
    let parts = match (&dir, parts) {
        (Some(d), true) => gpui_timeline::app::lab_parts(d, only.as_deref())?,
        _ => vec![],
    };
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
    if !found && parts.is_empty() { anyhow::bail!("no page named {}", only.unwrap_or_default()); }
    if let Some(d) = &dir { std::fs::write(d.join("index.html"), html(&gallery, &parts, dir.as_deref()))?; }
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
fn html(pages: &[(&gpui_timeline::lab::Page, String, Vec<String>)], parts: &[gpui_timeline::app::PartPage], dir: Option<&std::path::Path>) -> String {
    use kit::theme::{self, Col};
    // The page's colors are the tokens, written as CSS.
    let css = |c: Col| format!("#{:06x}{:02x}", c.rgb, (c.a * 255.0).round() as u8);
    let (page, fg, fg2, fg3, edge, accent) = (css(theme::PAGE), css(theme::FG), css(theme::FG_2), css(theme::FG_3), css(theme::EDGE), css(theme::ACCENT));
    let mut s = format!(r#"<meta charset="utf-8"><title>Togeda component lab</title><meta name="viewport" content="width=device-width,initial-scale=1"><style>
body{{margin:0;background:{page};color:{fg};font:15px/1.45 -apple-system,BlinkMacSystemFont,Inter,sans-serif}}
main{{max-width:1280px;margin:0 auto;padding:24px 16px 64px}}h1{{font-weight:500;font-size:24px;margin:0 0 4px}}h2{{font-weight:500;font-size:17px;margin:32px 0 4px}}
p,summary{{color:{fg2};margin:4px 0}}img{{max-width:100%;height:auto;border:1px solid {edge};border-radius:2px;display:block;margin-top:8px}}
nav{{display:flex;flex-wrap:wrap;gap:6px 12px;margin:12px 0}}a{{color:{accent};text-decoration:none}}code{{font:12px ui-monospace,Menlo,monospace;color:{fg3}}}
ul{{color:{fg2};font-size:13px;columns:2 260px}}.cells{{display:flex;flex-wrap:wrap;gap:8px 24px;align-items:flex-start}}.cell{{max-width:100%}}.cell h3{{font-weight:500;font-size:14px;margin:12px 0 0}}.cell ul{{columns:1}}</style><main><h1>Component lab</h1>
<p>Every design-system control of the native app, drawn offscreen by <code>lab --shots</code>. Hover and press are live in the <code>lab</code> window.</p><nav>"#);
    for (p, f, _) in pages { s += &format!(r##"<a href="#{}">{}</a>"##, f.trim_end_matches(".png"), esc(p.name)); }
    for p in parts { s += &format!(r##"<a href="#part-{}">{}</a>"##, slug(p.name), esc(p.name)); }
    s += "</nav>";
    for (p, f, said) in pages {
        s += &format!(r#"<h2 id="{}">{}</h2><p>{}</p>"#, f.trim_end_matches(".png"), esc(p.name), esc(p.about));
        if !p.keys.is_empty() { s += &format!("<p>Keys: {}</p>", esc(p.keys)); }
        s += &format!(r#"<p><code>{}</code></p><img src="{f}" alt="{}">"#, p.covers.iter().map(|c| format!("kit/{c}.rs")).collect::<Vec<_>>().join(", "), esc(p.name));
        s += &format!("<details><summary>{} states in words</summary><ul>", said.len());
        for w in said { s += &format!("<li>{}</li>", esc(w)); }
        s += "</ul></details>";
    }
    let mut group = "";
    for p in parts {
        if p.group != group {
            group = p.group;
            s += &format!(r#"<h2 id="{}">{}</h2><p>Shot from the real editor with no screen (Night Drive, as the guide's pictures), cut to the part. Each state's words are what the window says.</p>"#, slug(group), esc(group));
        }
        s += &format!(r#"<h2 id="part-{}">{}</h2><p>{}</p>"#, slug(p.name), esc(p.name), esc(p.about));
        // Each state at its own size (the pictures are 2x), side by side as they fit (Leo 2026-12-02, "these screens to
        // big fit it pls on page").
        s += r#"<div class="cells">"#;
        for (label, f, words) in &p.cells {
            let wh = dir.and_then(|d| image::image_dimensions(d.join(f)).ok()).map(|(w, h)| format!(r#" width="{}" height="{}""#, w / 2, h / 2)).unwrap_or_default();
            s += &format!(r#"<div class="cell"><h3>{}</h3><img{wh} src="{f}" alt="{} · {}">"#, esc(label), esc(p.name), esc(label));
            s += &format!("<details><summary>What the window says</summary><ul>{}</ul></details></div>", words.iter().map(|w| format!("<li>{}</li>", esc(w))).collect::<String>());
        }
        s += "</div>";
    }
    s + "</main>"
}

fn slug(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// Before and after (outline pick 3): each picture in `new` that differs from `old`'s of the same name (or is new),
/// old above new, the changed pixels' box drawn on both, on one page `out/index.html`.
fn compare(old: &std::path::Path, new: &std::path::Path, out: &std::path::Path) -> anyhow::Result<()> {
    use image::{Rgba, RgbaImage};
    std::fs::create_dir_all(out)?;
    let mut names: Vec<String> = std::fs::read_dir(new)?.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".png")).collect();
    names.sort();
    let boxed = |img: &RgbaImage, (x0, y0, x1, y1): (u32, u32, u32, u32)| {
        let mut i = img.clone();
        let red = Rgba([255, 69, 58, 255]);
        for t in 0..4 {
            for x in x0.saturating_sub(t)..=(x1 + t).min(i.width() - 1) { for y in [y0.saturating_sub(t), (y1 + t).min(i.height() - 1)] { i.put_pixel(x, y, red); } }
            for y in y0.saturating_sub(t)..=(y1 + t).min(i.height() - 1) { for x in [x0.saturating_sub(t), (x1 + t).min(i.width() - 1)] { i.put_pixel(x, y, red); } }
        }
        i
    };
    let mut body = String::new();
    let mut changed = 0;
    for n in &names {
        let b = image::open(new.join(n))?.to_rgba8();
        let a = image::open(old.join(n)).ok().map(|i| i.to_rgba8());
        let stem = n.trim_end_matches(".png");
        match a {
            None => {
                b.save(out.join(format!("{stem}-new.png")))?;
                body += &format!(r#"<h2>{}</h2><p>New page</p><img src="{stem}-new.png">"#, esc(stem));
                changed += 1;
            }
            Some(a) => {
                let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
                let px = |i: &RgbaImage, x: u32, y: u32| if x < i.width() && y < i.height() { i.get_pixel(x, y).0 } else { [0; 4] };
                let mut bx: Option<(u32, u32, u32, u32)> = None;
                for y in 0..h { for x in 0..w {
                    if px(&a, x, y) != px(&b, x, y) {
                        bx = Some(match bx { None => (x, y, x, y), Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)) });
                    }
                } }
                let Some(bx) = bx else { continue };
                let clamp = |i: &RgbaImage| (bx.0.min(i.width() - 1), bx.1.min(i.height() - 1), bx.2.min(i.width() - 1), bx.3.min(i.height() - 1));
                boxed(&a, clamp(&a)).save(out.join(format!("{stem}-before.png")))?;
                boxed(&b, clamp(&b)).save(out.join(format!("{stem}-after.png")))?;
                body += &format!(r#"<h2>{}</h2><p>Before</p><img src="{stem}-before.png"><p>After</p><img src="{stem}-after.png">"#, esc(stem));
                changed += 1;
            }
        }
    }
    let gone: Vec<String> = std::fs::read_dir(old)?.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".png") && !names.contains(n)).collect();
    for n in &gone { body += &format!("<h2>{}</h2><p>Gone from the new run</p>", esc(n.trim_end_matches(".png"))); }
    let (page, fg, fg2, edge) = { use kit::theme::{self, Col}; let css = |c: Col| format!("#{:06x}{:02x}", c.rgb, (c.a * 255.0).round() as u8); (css(theme::PAGE), css(theme::FG), css(theme::FG_2), css(theme::EDGE)) };
    let html = format!(r#"<meta charset="utf-8"><title>Lab before and after</title><meta name="viewport" content="width=device-width,initial-scale=1"><style>
body{{margin:0;background:{page};color:{fg};font:15px/1.45 -apple-system,BlinkMacSystemFont,Inter,sans-serif}}main{{max-width:1280px;margin:0 auto;padding:24px 16px 64px}}
h1,h2{{font-weight:500}}p{{color:{fg2}}}img{{width:100%;height:auto;border:1px solid {edge};display:block}}</style><main><h1>Before and after</h1>
<p>{changed} pictures changed, {} gone. The box is where pixels differ.</p>{body}</main>"#, gone.len());
    std::fs::write(out.join("index.html"), html)?;
    println!("{changed} changed, {} gone: {}", gone.len(), out.join("index.html").display());
    Ok(())
}
