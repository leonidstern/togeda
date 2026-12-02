// The rules every right-click and ··· menu keeps (plain data, no DOM; the native app's
// own copy is tested in crates/app/src/kit/menu.rs). The renderer
// draws menus through tidy(); a dev build checks each menu as it opens
// (main.tsx openMenu), and the local menus walker (__arrange.menus) checks
// every builder with the app running.

/** An entry as the rules see it: "-" is a separator. */
export type RuleEntry = "-" | { id: string; label: string; keys?: string; items?: RuleEntry[]; header?: boolean; checked?: boolean };

/** No separator first, last or next to another (Mac menus never show one there), in submenus too. */
export function tidy<T extends RuleEntry>(items: T[]): T[] {
  const out: T[] = [];
  for (const e of items) {
    if (e === "-") { if (out.length && out[out.length - 1] !== "-") out.push(e); continue; }
    const sub = (e as { items?: RuleEntry[] }).items;
    out.push(sub ? ({ ...(e as object), items: tidy(sub) } as T) : e);
  }
  while (out[out.length - 1] === "-") out.pop();
  return out;
}

/**
 * What's wrong with a menu, as sentences (none: it keeps the rules). `keyOf` gives a command's key in the
 * chosen key set; an entry with a command's id shows exactly that key. `labels` collects the one label a
 * leaf entry's id has across menus (the walker); a different label is reported. Submenus are left out of that rule.
 */
export function menuProblems(items: RuleEntry[], o: {
  keyOf?: (id: string) => string | undefined; isCommand?: (id: string) => boolean;
  /** A command's own label (the shortcut sheet's words), to catch one shown in a menu as it is. */
  commandLabel?: (id: string) => string | undefined;
  labels?: Map<string, string>;
} = {}, at = ""): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const e of items) {
    if (e === "-") continue;
    const where = `${at}${e.label}`;
    if (seen.has(e.id)) out.push(`${where}: the id "${e.id}" is twice in one menu`);
    seen.add(e.id);
    // A command's own label names a choice ("Mute or Unmute Clips", "Loop Selection / Loop On or Off"): a menu
    // writes the state (a check mark) or the action (a label that flips). Names in quotes may say anything.
    const bare = e.label.replace(/“[^”]*”|"[^"]*"/g, "");
    if (/\bOn or Off\b|\bShow or Hide\b| \/ /.test(bare) || (o.commandLabel?.(e.id) === e.label && / or /.test(bare)))
      out.push(`${where}: a label that names a choice; give it a check mark or a label that flips`);
    if (/\.\.\.$/.test(e.label)) out.push(`${where}: three dots instead of an ellipsis (…)`);
    if (e.keys && /\b(Cmd|Ctrl|Option|Alt|Shift)-click\b/.test(e.keys)) out.push(`${where}: a click written in words; use the key glyphs`);
    if (o.isCommand?.(e.id) && o.keyOf && !e.items && (e.keys ?? undefined) !== o.keyOf(e.id)) out.push(`${where}: shows "${e.keys ?? ""}", the key set's key is "${o.keyOf(e.id) ?? ""}"`);
    // Leaf entries only: a submenu's label may change with the selection ("Track Color", "Color of 3 Tracks"), so its label is neither recorded nor compared.
    if (o.labels && !e.header && !e.items) {
      const was = o.labels.get(e.id);
      if (was === undefined) o.labels.set(e.id, e.label);
      else if (was !== e.label) out.push(`${where}: the id "${e.id}" is "${was}" in another menu`);
    }
    if (e.items) out.push(...menuProblems(e.items, o, `${where} › `));
  }
  const shown = tidy(items);
  if (shown.length && shown[shown.length - 1] !== "-" && (shown[shown.length - 1] as { header?: boolean }).header) out.push(`${at}a heading with nothing under it at the end`);
  return out;
}
