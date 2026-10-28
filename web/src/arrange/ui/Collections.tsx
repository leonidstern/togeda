// Plug-in collections (../collections.ts) in the Add Plug-in menu and the
// browser: a plug-in's colored dots, its right-click entries and keys 1-5.

import { askText } from "../../ui/ask";
import { COLLECTIONS, collectionName, collectionsOf, inCollection, MAX_MEMBERS, renameCollection, toggleCollection } from "../collections";
import type { MenuEntry } from "./ctx";

type Named = { vendor: string; name: string };
const full = (toast: (t: string) => void) => toast(`Collections hold up to ${MAX_MEMBERS} plug-ins. Take one out to add another.`);

/** The dots of the collections a plug-in is in, named for screen readers. */
export function CollectionDots({ p, className }: { p: Named; className?: string }) {
  const on = collectionsOf(p);
  if (!on.length) return null;
  return (
    <span data-collections={on.join(",")} className={`flex-none flex items-center gap-[3px] ${className ?? ""}`}>
      <span className="sr-only">In {on.map(collectionName).join(", ")}</span>
      {on.map((i) => <span key={i} aria-hidden className="size-[7px] rounded-[1px]" style={{ background: COLLECTIONS[i].color }} />)}
    </span>
  );
}

/** A plug-in's right-click entries: one per collection with its key, and taking it out of all of them. */
export function collectionEntries(p: Named, toast: (t: string) => void): MenuEntry[] {
  const any = collectionsOf(p).length > 0;
  return [
    ...COLLECTIONS.map((c, i): MenuEntry => ({
      id: `coll-${i}`, label: collectionName(i), swatch: c.color, checked: inCollection(p, i), keys: String(i + 1),
      run: () => { if (!toggleCollection(p, i)) full(toast); },
    })),
    ...(any ? [{ id: "coll-none", label: "Remove from Collections", keys: "0", run: () => void toggleCollection(p, null) }] : []),
  ];
}

/** Keys 1-5 put the highlighted plug-in in a collection or take it out, 0 takes it out of all (as Live). True when the key was one of those. */
export function collectionKey(e: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean }, p: Named | null, toast: (t: string) => void): boolean {
  if (!p || e.metaKey || e.ctrlKey || e.altKey || !/^[0-5]$/.test(e.key)) return false;
  const n = Number(e.key);
  if (n === 0) toggleCollection(p, null);
  else if (!toggleCollection(p, n - 1)) full(toast);
  return true;
}

export async function askRename(i: number) {
  const name = await askText({ title: "Rename Collection", label: "Name", value: collectionName(i), ok: "Rename" });
  if (name?.trim()) renameCollection(i, name);
}
