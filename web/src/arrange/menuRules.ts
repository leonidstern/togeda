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
