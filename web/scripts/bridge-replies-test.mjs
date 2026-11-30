// Every answer from the app that carries the request's number (`req: z.int()` in bridge/messages.ts) must have a
// case in BridgeClient's reply switch (bridge/client.ts), or the page waits out the request's time for it: #411's
// songParts, songAdopt, analyze and seven more answers did, and fell back to the page's slower path or failed.
import { readFileSync } from "node:fs";

const read = (p) => readFileSync(new URL(p, import.meta.url), "utf8");
const messages = read("../src/arrange/bridge/messages.ts"), client = read("../src/arrange/bridge/client.ts");
const replies = [...messages.matchAll(/t: z\.literal\("(\w+)"\), req: z\.int\(\)/g)].map((m) => m[1]);
const cases = new Set([...client.matchAll(/case "(\w+)":/g)].map((m) => m[1]));
const missing = replies.filter((t) => !cases.has(t));
if (replies.length < 20) { console.log(`FAIL found only ${replies.length} answers in messages.ts: the pattern needs updating`); process.exit(1); }
if (missing.length) { console.log(`FAIL answers the page never takes: ${missing.join(", ")}`); process.exit(1); }
console.log(`ok   all ${replies.length} answers with a request number reach their request`);
