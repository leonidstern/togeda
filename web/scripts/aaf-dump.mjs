// Prints an AAF file's object tree with our reader (web/src/arrange/aaf/), for
// looking into files from editors. Usage (from web/): node scripts/aaf-dump.mjs file.aaf [depth]
import { readFileSync } from "node:fs";
import { createServer } from "vite";

const vite = await createServer({
  root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
});
const { AafFile } = await vite.ssrLoadModule("/src/arrange/aaf/objects.ts");
const f = await AafFile.open(new Blob([readFileSync(process.argv[2])]));
const depth = +(process.argv[3] ?? 12);
const seen = new Set();
async function dump(o, pad, d) {
  if (seen.has(o) || d > depth) return;
  seen.add(o);
  for (const [pid, b] of o.props) {
    const fmt = o.formats.get(pid);
    let v = "";
    if (fmt === 0x22) { const c = await o.ref(pid); console.log(`${pad}${pid.toString(16)} -> ${c?.cls}`); if (c) await dump(c, pad + "    ", d + 1); continue; }
    if (fmt === 0x32 || fmt === 0x3a) { const l = await o.list(pid); console.log(`${pad}${pid.toString(16)} [${l.length}]`); for (const c of l) { console.log(`${pad}  - ${c.cls}`); await dump(c, pad + "      ", d + 1); } continue; }
    if (fmt === 0x02) v = b.length === 21 ? `weak ${o.auid(pid)}` : `weak mob ${o.mobId(pid)?.slice(-16)}`;
    else if (fmt === 0x42) v = `stream ${o.stream(pid)?.size}`;
    else if (b.length <= 8) v = `${Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("")} (${b.length === 8 ? o.i64(pid) : b.length === 4 ? o.i32(pid) : b.length === 2 ? o.u16(pid) : o.u8(pid)})`;
    else if (b.length % 2 === 0 && b[b.length - 1] === 0 && b[b.length - 2] === 0 && b[1] === 0) v = JSON.stringify(o.str(pid));
    else v = `${b.length} bytes ${Array.from(b.subarray(0, 40), (x) => x.toString(16).padStart(2, "0")).join("")}`;
    console.log(`${pad}${pid.toString(16)} ${v}`);
  }
}
const start = process.argv[4] === "all" ? f.header : await f.header.ref(0x3b03);
await dump(start, "", 0);
await vite.close();
