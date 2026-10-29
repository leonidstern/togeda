// The scenario run's summary.txt (one line per scenario, readable on a phone
// or by Claude without opening anything else) and report.html (each
// scenario's checks, habit keys and pictures).

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const WORD = { Pass: "Pass   ", Gaps: "Gaps   ", Fail: "Fail   ", Skip: "Skip   " };

export function report(meta, results) {
  const n = (v) => results.filter((r) => r.verdict === v).length;
  const head = `Togeda scenarios · ${meta.sha} · ${meta.at.slice(0, 16).replace("T", " ")} UTC · ${Math.round(meta.seconds / 60)} min`;
  const counts = `${n("Pass")} pass, ${n("Gaps")} with gaps, ${n("Fail")} fail${n("Skip") ? `, ${n("Skip")} skipped` : ""}, of ${results.length}`;
  const lines = results.map((r) => `${WORD[r.verdict]} ${r.id.padEnd(6)} ${r.line}`);
  const clashes = results.flatMap((r) => r.habits.filter((h) => !h.worked).map((h) => `${h.key} (${h.app} ${h.means}): ${h.what} [${r.id}]`));
  const summary = [head, counts, "", ...lines, "", clashes.length ? "Habit keys that don't do what the persona expects:" : "Every habit key did what the persona expects.", ...clashes.map((c) => `  ${c}`), ""].join("\n");

  const card = (r) => `
<section class="card ${r.verdict.toLowerCase()}" id="${esc(r.id)}">
  <h2><span class="v">${r.verdict}</span> ${esc(r.id)} ${esc(r.title)} <small>${(r.ms / 1000).toFixed(0)} s</small></h2>
  ${r.error ? `<p class="err">Error: ${esc(r.error)}</p>` : ""}
  <ul>${r.checks.map((c) => `<li class="${c.status}"><b>${{ pass: "Pass", fail: "Fail", missing: "Missing", skipped: "Skipped" }[c.status]}</b> ${esc(c.name)}${c.detail ? ` <span>${esc(c.detail)}</span>` : ""}</li>`).join("")}</ul>
  ${r.habits.length ? `<p class="h">Habit keys: ${r.habits.map((h) => `${esc(h.key)} (${esc(h.app)} ${esc(h.means)}) ${h.worked ? "works" : `→ ${esc(h.what)}`}`).join("; ")}</p>` : ""}
  ${r.notes.map((t) => `<p class="h">${esc(t)}</p>`).join("")}
  ${r.shots.map((s) => `<a href="${esc(s)}"><img src="${esc(s)}" alt="${esc(r.id)} ${esc(s)}" loading="lazy"></a>`).join("")}
</section>`;
  const html = `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Togeda scenarios ${esc(meta.sha)}</title>
<style>
:root{--bg:#1c1c1e;--card:#2c2c2e;--line:#3a3a3c;--fg:#f2f2f7;--dim:#a1a1a8;--pass:#63c174;--gaps:#a1a1a8;--fail:#ff6961;color-scheme:dark}
body{background:var(--bg);color:var(--fg);font:14px/1.45 -apple-system,system-ui,sans-serif;margin:0;padding:16px;max-width:900px;margin-inline:auto}
h1{font-size:20px;font-weight:500;margin:0 0 4px}h2{font-size:15px;font-weight:500;margin:0 0 6px}small{color:var(--dim);font-weight:400}
.top{color:var(--dim);margin-bottom:16px}.card{background:var(--card);border:1px solid var(--line);border-left:3px solid var(--gaps);border-radius:2px;padding:10px 12px;margin:0 0 10px}
.card.pass{border-left-color:var(--pass)}.card.fail{border-left-color:var(--fail)}.v{display:inline-block;min-width:3.5em}
ul{margin:0;padding-left:18px}li span{color:var(--dim)}li.fail b{color:var(--fail)}li.pass b{color:var(--pass)}li.missing b,li.skipped b{color:var(--gaps)}
.h{color:var(--dim);margin:6px 0 0}.err{color:var(--fail)}img{max-width:100%;margin-top:8px;border:1px solid var(--line)}
pre{white-space:pre-wrap;background:var(--card);padding:10px;border:1px solid var(--line);border-radius:2px}
</style>
<h1>${esc(head)}</h1><div class="top">${esc(counts)}</div>
<pre>${esc(lines.join("\n"))}</pre>
${results.map(card).join("")}`;
  return { summary, html };
}
