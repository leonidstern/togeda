// Fails when docs/dev/map.md names a path that isn't in the repo, so the code map agents read stays true (Leo
// 2026-12-07, "map is described well for agents?" → "yes"). Paths are the backticked words in its part lines: a path
// ending in "/" is a folder, one with no extension a name prefix (`crates/cli/src/ops_hear` → ops_hear*.rs).
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const files = execFileSync("git", ["ls-files"], { encoding: "utf8" }).split("\n").filter(Boolean);
const map = readFileSync("docs/dev/map.md", "utf8");
const missing = [];
for (const line of map.split("\n")) {
  if (!line.startsWith("- **")) continue;
  for (const [, p] of line.matchAll(/`([^`\s]+)`/g)) {
    if (!/^[\w.][\w./-]*$/.test(p) || !p.includes("/")) continue;
    if (!files.some((f) => f === p || f.startsWith(p))) missing.push(p);
  }
}
if (missing.length) {
  console.error(`docs/dev/map.md names paths the repo doesn't have (move or remove their lines):\n  ${missing.join("\n  ")}`);
  process.exit(1);
}
console.log("Code map check: every path in docs/dev/map.md exists.");
