// Builds the user guide (docs/guide/*.md) into a static site for
// https://togeda.app/docs: one page per file, the screenshots, our own
// stylesheet. No dependencies: the guide sticks to the Markdown below
// (headings, paragraphs, lists, tables, images, links, bold, code, fenced code blocks).
//
//   node docs/site/build.mjs [out]      # default out: docs/site/dist
//
// Pages: README.md -> /docs/, 05-arrangement.md -> /docs/arrangement.
// A picture whose file is an .mp4 (docs/guide/videos) becomes a
// silent looping video with its .jpg beside it as the poster, and a Pause button under it.
// `/` sends people to /docs/ until togeda.app has a home page of its own.
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const guide = resolve(here, "../guide");
const out = resolve(process.argv[2] ?? join(here, "dist"));
const docs = join(out, "docs");

const files = readdirSync(guide).filter((f) => f.endsWith(".md")).sort((a, b) => (a === "README.md" ? -1 : b === "README.md" ? 1 : a.localeCompare(b)));
const slug = (file) => (file === "README.md" ? "./" : file.replace(/^\d+-/, "").replace(/\.md$/, ""));
const anchor = (text) => text.toLowerCase().replace(/<[^>]+>/g, "").replace(/[^a-z0-9 -]/g, "").trim().replace(/\s+/g, "-");
// Screenshots are cached for hours, so each URL carries a hash of the file: a new picture gets a new URL.
const version = (src) => {
  try { return `${src}?v=${createHash("sha1").update(readFileSync(join(guide, src))).digest("hex").slice(0, 8)}`; } catch { return src; }
};
// The pictures are taken at 2x, so a menu or dialog shows at the size it has in the app and only wide shots fill the column.
const size = (src) => {
  try {
    const png = readFileSync(join(guide, src));
    if (png.toString("ascii", 12, 16) !== "IHDR") return "";
    return ` width="${Math.round(png.readUInt32BE(16) / 2)}" height="${Math.round(png.readUInt32BE(20) / 2)}"`;
  } catch { return ""; }
};
// The videos are recorded at 2x too; their size comes from the poster (a JPEG's SOF marker).
const posterSize = (src) => {
  try {
    const jpg = readFileSync(join(guide, src.replace(/\.mp4$/, ".jpg")));
    for (let o = 2; o < jpg.length; o += 2 + jpg.readUInt16BE(o + 2)) {
      if (jpg[o + 1] >= 0xc0 && jpg[o + 1] <= 0xc2) return ` width="${Math.round(jpg.readUInt16BE(o + 7) / 2)}" height="${Math.round(jpg.readUInt16BE(o + 5) / 2)}"`;
    }
  } catch {}
  return "";
};
const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** Bold, code, images and links inside one line. Links to other guide files become page links. */
function inline(s) {
  const code = [];
  s = s.replace(/`([^`]+)`/g, (_, c) => `\u0000${code.push(c) - 1}\u0000`);
  s = esc(s);
  s = s.replace(/!\[([^\]]*)\]\(([^)]+\.mp4)\)/g, (_, alt, src) =>
    `<video src="${version(src)}" poster="${version(src.replace(/\.mp4$/, ".jpg"))}"${posterSize(src)} muted loop playsinline webkit-playsinline disablepictureinpicture disableremoteplayback x-webkit-airplay="deny" preload="metadata" aria-label="${alt}"></video>`);
  s = s.replace(/!\[([^\]]*)\]\(([^)]+)\)/g, (_, alt, src) => `<img src="${version(src)}" alt="${alt}"${size(src)} loading="lazy">`);
  s = s.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, text, href) => {
    const m = href.match(/^([\w-]+\.md)(#.*)?$/);
    if (m) href = slug(m[1]) + (m[2] ?? "");
    const ext = /^https?:/.test(href) ? ' rel="noopener"' : "";
    return `<a href="${href}"${ext}>${text}</a>`;
  });
  s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  s = s.replace(/https?:\/\/[^\s<]+(?![^<]*<\/a>)(?![^<]*">)/g, (u) => {
    const tail = u.match(/[.,;:)]+$/)?.[0] ?? ""; // sentence punctuation after a bare URL is not part of it
    u = u.slice(0, u.length - tail.length);
    return `<a href="${u}">${u}</a>${tail}`;
  });
  return s.replace(/\u0000(\d+)\u0000/g, (_, i) => `<code>${esc(code[+i])}</code>`);
}

function render(md) {
  const lines = md.split("\n");
  const html = [];
  let title = "", heading = "";
  for (let i = 0; i < lines.length; ) {
    const line = lines[i];
    if (!line.trim()) { i++; continue; }
    const h = line.match(/^(#{1,3}) (.*)$/);
    if (h) {
      const n = h[1].length, text = inline(h[2]);
      if (n === 1) title = h[2];
      heading = h[2].toLowerCase();
      html.push(n === 1 ? `<h1>${text}</h1>` : `<h${n} id="${anchor(h[2])}">${text}</h${n}>`);
      i++; continue;
    }
    if (line.startsWith("```")) {
      const code = [];
      for (i++; i < lines.length && !lines[i].startsWith("```"); ) code.push(lines[i++]);
      i++;
      html.push(`<pre><code>${esc(code.join("\n"))}</code></pre>`);
      continue;
    }
    if (line.startsWith("|")) {
      const rows = [];
      while (i < lines.length && lines[i].startsWith("|")) rows.push(lines[i++]);
      const cells = (r) => r.replace(/^\||\|$/g, "").split("|").map((c) => inline(c.trim()));
      const head = cells(rows[0]), body = rows.slice(2).map(cells);
      const th = head.some((c) => c) ? `<thead><tr>${head.map((c) => `<th>${c}</th>`).join("")}</tr></thead>` : "";
      html.push(`<div class="table"><table>${th}<tbody>${body.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`);
      continue;
    }
    const list = line.match(/^(\d+\.|-) /);
    if (list) {
      const tag = list[1] === "-" ? "ul" : "ol", items = [];
      while (i < lines.length && /^(\d+\.|-) /.test(lines[i])) {
        let item = lines[i++].replace(/^(\d+\.|-) /, "");
        while (i < lines.length && /^ {2,}\S/.test(lines[i])) item += " " + lines[i++].trim();
        items.push(`<li>${inline(item)}</li>`);
      }
      html.push(`<${tag}>${items.join("")}</${tag}>`);
      continue;
    }
    let para = line;
    i++;
    while (i < lines.length && lines[i].trim() && !/^(#{1,3} |\||(\d+\.|-) |```)/.test(lines[i])) para += " " + lines[i++].trim();
    const one = inline(para);
    // A picture opens full size when tapped: on a phone the app's screenshots are too small to read in the page.
    const pic = one.match(/^<img src="([^"]+)" alt="([^"]*)"[^>]*>$/);
    // The caption is the picture's alt text, left out when it only repeats the heading above it.
    const caption = pic && pic[2] && pic[2].toLowerCase() !== heading ? `<figcaption>${pic[2]}</figcaption>` : "";
    // A video plays while it's on screen; Pause (always shown, never on hover) stops it for good.
    const vid = one.match(/^<video [^>]*aria-label="([^"]*)"[^>]*><\/video>$/);
    const said = vid && vid[1] && vid[1].toLowerCase() !== heading ? ` ${vid[1]}` : "";
    html.push(vid ? `<figure class="video">${one}<figcaption><button type="button" class="pause">Play</button>${said}</figcaption></figure>`
      : pic ? `<figure><a href="${pic[1]}">${one}</a>${caption}</figure>` : `<p>${one}</p>`);
  }
  return { title, body: html.join("\n") };
}

const pages = files.map((f) => ({ file: f, slug: slug(f), ...render(readFileSync(join(guide, f), "utf8")) }));
// The name above already says "Togeda guide", so the Overview page is headed by its name in the page list.
for (const p of pages) if (p.file === "README.md") p.body = p.body.replace(/^<h1>.*?<\/h1>/, "<h1>Overview</h1>");
const nav = (cur) => pages.map((p) => `<a href="${p.slug}"${p === cur ? ' aria-current="page"' : ""}>${p.file === "README.md" ? "Overview" : esc(p.title)}</a>`).join("");

rmSync(out, { recursive: true, force: true });
mkdirSync(docs, { recursive: true });
cpSync(join(guide, "images"), join(docs, "images"), { recursive: true });
cpSync(join(guide, "videos"), join(docs, "videos"), { recursive: true });
cpSync(join(here, "style.css"), join(docs, "style.css"));
for (const f of ["favicon.svg", "apple-touch-icon.png"]) cpSync(join(here, f), join(out, f));
// "Updated" under the name: the day the guide last changed, else today.
const updated = (() => {
  let day = "";
  try { day = execFileSync("git", ["log", "-1", "--format=%cs", "--", guide, here], { encoding: "utf8" }).trim(); } catch {}
  const d = new Date(/^\d{4}-\d\d-\d\d$/.test(day) ? `${day}T12:00:00Z` : Date.now());
  return d.toLocaleDateString("en-US", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
})();

// Browsers keep style.css for hours, so its URL carries a hash too: a new look must not meet an old stylesheet.
const cssVersion = createHash("sha1").update(readFileSync(join(here, "style.css"))).digest("hex").slice(0, 8);

// One page of the site, laid out like daryl.cv (Leo 2026-10-28): the name and date, a plain page
// list on the left, one column of text. On phones the list moves under the page and Contents jumps
// to it. Every page sits under <base href="/docs/">, so the stylesheet and pictures resolve from /docs/.
// The Togeda mark (native/tools/make-icon.py draws the same shape).
const LOGO = '<svg class="logo" viewBox="0 4 20 12" aria-hidden="true"><path d="M0 4.4H20V16H15.23A5.6 5.6 0 1 0 4.77 16H0Z"/></svg>';
// Videos play only while on screen and not with Reduce Motion on; Pause/Play under each one. The
// button says what the video really does: iPhone Safari in Low Power Mode refuses to autoplay, and
// then a tap (a user gesture) starts it.
const VIDEOS = `<script>
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
for (const f of document.querySelectorAll("figure.video")) {
  const v = f.querySelector("video"), b = f.querySelector(".pause");
  let off = still, seen = false;
  const label = () => { b.textContent = v.paused ? "Play" : "Pause"; };
  const show = () => { if (seen && !off) v.play().catch(label); else v.pause(); label(); };
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; show(); }).observe(v);
  const flip = () => { off = !v.paused; if (!off) seen = true; show(); };
  b.addEventListener("click", flip);
  v.addEventListener("click", flip);
  v.addEventListener("play", label);
  v.addEventListener("pause", label);
  show();
}
</script>`;
// The moving logo (Leo 2026-10-30, round 2 of the moving logo page: "R2 They take turns", timing
// B+). The logo plays once when a page opens (Together), and again each time the mouse points at
// it and about every 2 minutes on its own (only with the tab in front, never within 1.5 s of a
// scroll); each play is the next one in turn: Playhead, Meter, Speaker, Together... One plays at a
// time: pointing while one plays does nothing. Reduced motion: nothing plays. The motions are the
// project loader's own (web/src/ui/slabMotion.js), written in here; without script the plain
// logo stays.
const MOTIONS = readFileSync(resolve(here, "../../web/src/ui/slabMotion.js"), "utf8").replace(/^\s*\/\/.*\n/gm, "").replace(/^export /gm, "");
const LOGO_MOTION = `<script>
(() => {
${MOTIONS}
const svg = document.querySelector(".brand .logo"), calm = matchMedia("(prefers-reduced-motion: reduce)");
if (!svg || !svg.animate) return;
const LOOK = { dim: { "fill-opacity": ".22" }, lit: {}, cut: { style: "fill: var(--bg)" }, px: 1 };
let turn = 0, busy = false, scrolled = 0;
const play = () => {
  if (busy || calm.matches) return;
  busy = true;
  const done = () => { busy = false; };
  Promise.all(playSlab(svg, TURNS[turn++ % TURNS.length], LOOK).map((a) => a.finished)).then(done, done);
};
play();
svg.parentNode.addEventListener("pointerenter", (e) => { if (e.pointerType === "mouse") play(); });
addEventListener("scroll", () => { scrolled = Date.now(); }, { passive: true });
setInterval(() => { if (!document.hidden && Date.now() - scrolled >= 1500) play(); }, 120000);
})();
</script>`;
const shell = (title, cur, body, head = "") => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
${head}<base href="/docs/">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500&display=swap">
<link rel="stylesheet" href="style.css?v=${cssVersion}">
</head>
<body>
<div class="wrap">
<aside>
<header><div class="names"><a class="brand" href="./">${LOGO}Togeda guide</a><span>Updated ${updated}</span></div><a class="jump" href="${cur ? cur.slug : "/privacy"}#contents">Contents</a></header>
<nav id="contents" aria-label="Guide"><span class="title">Contents</span>${nav(cur)}<a class="open" href="https://studio.togeda.app">Open Togeda</a></nav>
</aside>
<main>
${body}
</main>
<footer><a href="./">User guide</a><a href="/privacy">Privacy Policy</a></footer>
</div>
${body.includes("<video") ? VIDEOS : ""}
${LOGO_MOTION}
</body>
</html>
`;
// Under <base href="/docs/"> a bare "#spot" means /docs/#spot (the overview): name the page too.
const onPage = (body, page) => body.replace(/href="#/g, `href="${page}#`);
// ---------- Search engines and link previews ----------
// Each page gets a description (its first paragraph), a canonical address, a picture for link
// previews (its first video's poster or picture), structured data (the app, the page, its videos)
// and a place in sitemap.xml.
const SITE = "https://togeda.app";
// What people search for (Leo 2026-10-29, "add words like DAW, digital audio workstation").
const KEYWORDS = "DAW, digital audio workstation, online DAW, browser DAW, collaborative DAW, music production, mixing, sound for picture, film scoring, post-production";
const pageUrl = (slug) => (slug.startsWith("/") ? SITE + slug : `${SITE}/docs/${slug === "./" ? "" : slug}`);
const gitDate = (file) => { try { return execFileSync("git", ["log", "-1", "--format=%cI", "--", file], { encoding: "utf8" }).trim(); } catch { return ""; } };
const text = (html) => html.replace(/<[^>]+>/g, "").replace(/&quot;/g, '"').replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/\s+/g, " ").trim();
/** The first real paragraph, whole sentences up to about 160 characters (a long first sentence is cut at a word). */
function describe(body) {
  const first = [...body.matchAll(/<p>([\s\S]*?)<\/p>/g)].map((m) => text(m[1])).find((t) => t.length >= 60) ?? "";
  let d = "";
  for (const s of first.match(/.+?[.!?](?=\s|$)/g) ?? [first]) {
    if (d.length >= 110 || (d + s).length > 200) break;
    d += s;
  }
  d = d.trim() || first;
  return d.length <= 200 ? d : `${d.slice(0, 157).replace(/\s+\S*$/, "")}…`;
}
/** A JPEG's size from its SOF marker. */
const jpegSize = (file) => {
  try {
    const jpg = readFileSync(file);
    for (let o = 2; o < jpg.length; o += 2 + jpg.readUInt16BE(o + 2)) if (jpg[o + 1] >= 0xc0 && jpg[o + 1] <= 0xc2) return [jpg.readUInt16BE(o + 7), jpg.readUInt16BE(o + 5)];
  } catch {}
  return null;
};
/** An MP4's length in seconds, from its movie header. */
const mp4Seconds = (file) => {
  try {
    const b = readFileSync(file), i = b.indexOf("mvhd");
    return b[i + 4] === 1 ? Number(b.readBigUInt64BE(i + 28)) / b.readUInt32BE(i + 24) : b.readUInt32BE(i + 20) / b.readUInt32BE(i + 16);
  } catch { return 0; }
};
const ld = (data) => `<script type="application/ld+json">${JSON.stringify(data).replace(/</g, "\\u003c")}</script>\n`;
function head(p, title, file) {
  const url = pageUrl(p.slug), description = describe(p.body), modified = gitDate(file);
  const src = (p.body.match(/poster="([^"?]+)/) ?? p.body.match(/<img src="([^"?]+)/))?.[1] ?? "videos/together.jpg";
  const size = jpegSize(join(guide, src));
  const image = `${SITE}/docs/${src}`;
  const og = { "og:site_name": "Togeda", "og:type": p.file === "README.md" ? "website" : "article", "og:title": title, "og:description": description, "og:url": url, "og:image": image,
    ...(size ? { "og:image:width": size[0], "og:image:height": size[1] } : {}), "og:locale": "en_US" };
  let h = `<meta name="description" content="${esc(description)}">\n<link rel="canonical" href="${url}">\n`;
  if (p.file === "README.md") h += `<meta name="keywords" content="${esc(KEYWORDS)}">\n`;
  h += Object.entries(og).map(([k, v]) => `<meta property="${k}" content="${esc(String(v))}">\n`).join("");
  h += `<meta name="twitter:card" content="summary_large_image">\n`;
  const graph = [];
  if (p.file === "README.md") {
    graph.push({ "@type": "WebSite", name: "Togeda DAW guide", url },
      { "@type": "SoftwareApplication", name: "Togeda", alternateName: "Togeda DAW", url: "https://studio.togeda.app", applicationCategory: "MultimediaApplication",
        applicationSubCategory: "Digital audio workstation (DAW)", keywords: KEYWORDS, operatingSystem: "Web browser", description, image });
  } else if (p.file) {
    graph.push({ "@type": "TechArticle", headline: p.title, description, url, image, ...(modified ? { dateModified: modified } : {}), publisher: { "@type": "Organization", name: "Togeda", url: SITE } },
      { "@type": "BreadcrumbList", itemListElement: [{ "@type": "ListItem", position: 1, name: "Togeda DAW guide", item: pageUrl("./") }, { "@type": "ListItem", position: 2, name: p.title, item: url }] });
  }
  for (const [, mp4, name] of p.body.matchAll(/<video src="([^"?]+)[^>]*aria-label="([^"]*)"/g)) {
    const secs = Math.round(mp4Seconds(join(guide, mp4)));
    graph.push({ "@type": "VideoObject", name: text(name), description: text(name), thumbnailUrl: `${SITE}/docs/${mp4.replace(/\.mp4$/, ".jpg")}`, contentUrl: `${SITE}/docs/${mp4}`,
      uploadDate: gitDate(join(guide, mp4)) || modified, ...(secs ? { duration: `PT${secs}S` } : {}) });
  }
  if (graph.length) h += ld({ "@context": "https://schema.org", "@graph": graph });
  return h;
}

pages.forEach((p, n) => {
  const prev = pages[n - 1], next = pages[n + 1];
  const name = (q) => esc(q.file === "README.md" ? "Overview" : q.title);
  const pager = `<nav class="pager" aria-label="Previous and next">${prev ? `<span>Previous: <a href="${prev.slug}">${name(prev)}</a></span>` : "<span></span>"}${next ? `<span>Next: <a href="${next.slug}">${name(next)}</a></span>` : ""}</nav>`;
  // The overview's title is what a search shows for "Togeda": say what it is.
  const title = p.file === "README.md" ? "Togeda: the collaborative DAW in your browser, for music and picture" : `${p.title} · Togeda DAW guide`;
  writeFileSync(join(docs, p.file === "README.md" ? "index.html" : `${p.slug}.html`), shell(title, p, `${onPage(p.body, p.slug)}\n${pager}`, head(p, title, join(guide, p.file))));
});
// The privacy policy (docs/site/privacy.md) at togeda.app/privacy.
const privacy = render(readFileSync(join(here, "privacy.md"), "utf8"));
writeFileSync(join(out, "privacy.html"), shell(`${privacy.title} · Togeda`, null, onPage(privacy.body, "/privacy"), head({ ...privacy, slug: "/privacy" }, `${privacy.title} · Togeda`, join(here, "privacy.md"))));
// The app chapter was "Togeda Bridge" until Leo 2026-11-09 ("rename app to just Togeda"): old links and apps land on it.
writeFileSync(join(out, "_redirects"), "/ /docs/ 302\n/docs/togeda-bridge /docs/togeda-app 301\n");
const day = (file) => gitDate(file).slice(0, 10);
const urls = [...pages.map((p) => [pageUrl(p.slug), day(join(guide, p.file))]), [pageUrl("/privacy"), day(join(here, "privacy.md"))]];
writeFileSync(join(out, "sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${urls.map(([u, d]) => `  <url><loc>${u}</loc>${d ? `<lastmod>${d}</lastmod>` : ""}</url>`).join("\n")}
</urlset>
`);
writeFileSync(join(out, "robots.txt"), `User-agent: *\nAllow: /\n\nSitemap: ${SITE}/sitemap.xml\n`);
console.log(`${pages.length} pages in ${docs}, privacy policy in ${out}`);
