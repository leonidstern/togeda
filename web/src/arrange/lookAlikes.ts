// Which projects are copies of one another, by name (alternatives, Leo 2026-11-30): shared by
// Projects' Combine into One Project (./alternatives.ts) and `togeda fold` (web/scripts/headless/togeda.ts).
// No imports: the CLI bundles it.

/**
 * An alternative's name from a copy's: what follows the Main's name ("07 Heart Coherence (Claude cut)" → "Claude
 * cut"), else what follows the family's shared start ("Windhover v5b" in the Windhover family → "v5b"), else the
 * whole name.
 */
export function suffixName(name: string, main: string, family = ""): string {
  const n = name.trim();
  const after = (start: string) => {
    const m = start.trim();
    if (!m || n.length <= m.length || n.toLowerCase().slice(0, m.length) !== m.toLowerCase() || !/[\s(]/.test(n[m.length])) return "";
    return n.slice(m.length).trim().replace(/^[-–·:]\s*/, "").replace(/^\((.*)\)$/, "$1").trim();
  };
  return after(main) || after(family) || n;
}

/**
 * Projects whose names say they are copies of one another ("Windhover v4c",
 * "Windhover v5b", "Windhover test 2"): a project whose name starts with
 * another's whole name is in that one's family ("labit kinetic drums 2" →
 * "labit kinetic"); the rest group by the name without its trailing numbers,
 * versions, "(…)", "copy", "plain" or "test". The Main is the one named as the
 * family, else the shortest name, else the newest. Combine into One Project
 * offers each family; `togeda fold --dry` uses the same rule.
 */
export function lookAlikes<T extends { id: string; name: string; at: number }>(list: T[]): { main: T; others: T[]; family: string }[] {
  const key = (n: string) => n.trim().toLowerCase().replace(/\s+/g, " ");
  // Every trailing "(…)", number, "v4c", "copy", "plain" or "test" off: "windhover v3 2" → "windhover".
  const stem = (n: string) => {
    let k = key(n), was = "";
    while (k !== was) { was = k; k = k.replace(/\s*\([^)]*\)$/, "").replace(/\s+(v?\d+[a-z]?|[a-z]?\d+|copy|plain|test)$/i, "").trim(); }
    return k || key(n);
  };
  const ownerOf = (p: T) => list.filter((q) => q !== p && key(q.name) !== key(p.name) && (key(p.name).startsWith(`${key(q.name)} `) || key(p.name).startsWith(`${key(q.name)} (`)))
    .sort((a, b) => a.name.length - b.name.length)[0];
  const memo = new Map<T, string>();
  const familyKey = (p: T): string => {
    const had = memo.get(p);
    if (had !== undefined) return had;
    const o = ownerOf(p);
    const k = o ? familyKey(o) : stem(p.name);
    memo.set(p, k);
    return k;
  };
  const groups = new Map<string, T[]>();
  for (const p of list) { const k = familyKey(p); groups.set(k, [...(groups.get(k) ?? []), p]); }
  const out: { main: T; others: T[]; family: string }[] = [];
  for (const [k, ps] of groups) {
    if (ps.length < 2) continue;
    const main = ps.find((p) => key(p.name) === k) ?? [...ps].sort((a, b) => a.name.length - b.name.length || b.at - a.at)[0];
    const family = ps[0].name.trim().slice(0, k.length);
    out.push({ main, others: ps.filter((p) => p !== main), family });
  }
  return out.sort((a, b) => b.others.length - a.others.length);
}
