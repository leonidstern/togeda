// What the panels a browser page shows (the comments, Versions, Share, the Projects menu) read from the page: the
// listen view's own context (../../listen/main.tsx builds it). It was the web editor's whole Ctx until the editor went
// (Leo 2026-12-02, web removal step 6); what's left is what those panels still read.

import { createContext, useContext } from "react";
import type { SyncClient } from "../../sync/client";
import type { PanelSignal, Signal } from "../../ui/store";
import type { Model } from "../model";
import type { Collab } from "../collab";
import type { ReviewSender } from "../../ShareDialog";

/** What the page tells others about this person (CD-44): the listen view sends only its color and where it is. */
export type Presence = { user: string; colorIdx: number; area: "arr" | "session" };

export const lifted: {
  newAlbum?: () => Promise<void>;
  /** The person's albums (Share's Review tab offers the ones this project is on). */
  albums?: () => { id: string; name: string; songs: { id: string }[] }[];
  /** Opens an album's Send Album for Review window. */
  openAlbum?: (id: string) => void;
} = {};

/** A right-click menu entry; "-" is a separator. */
export type MenuEntry = "-"
  | { id: string; label: string; keys?: string; run: () => void; disabled?: boolean; danger?: boolean; checked?: boolean; swatch?: string;
      /** Runs inside the click, not after focus returns: file and folder pickers need the click (Safari). */
      gesture?: boolean;
      /** Quieter text after the label (who and when). */
      hint?: string;
      /** A heading over the items after it, not an item (the menu bar shows it greyed out). */
      header?: boolean;
      /** data-* attributes on the item, for tests (`{ "card-preset": name }`). */
      data?: Record<string, string>;
      /** It changes the song: left out for someone who can only view or comment, greyed out while editing is paused. */
      edit?: boolean }
  | { id: string; label: string; items: MenuEntry[] };
/** A menu as drawn: no separator first, last or next to another (../menuRules.ts). */
export { tidy } from "../menuRules";
export type MenuState = { x: number; y: number; items: MenuEntry[]; keyboard?: boolean; /** What the menu is for, for screen readers ("Track Bass"). */ label?: string }; // keyboard: opened with Shift+F10 or the Menu key

/** This person's view state the panels read. */
export type LocalState = {
  menu: MenuState | null;
};

export type Ctx = {
  ui: PanelSignal;
  /** Bumped when the comment pins' places change. */
  layout: Signal;
  playing(): boolean;
  model: Model;
  sync: SyncClient<Presence>;
  st: LocalState;
  collab: () => Collab | null;
  canEdit: () => boolean;
  projectName: () => string;
  projectId: () => string;
  toast: (text: string) => void;
  toasts: { listen(f: (text: string) => void): () => void };
  act: {
    openMenu(x: number, y: number, items: MenuEntry[], keyboard?: boolean): void;
    closeMenu(): void;
    sendReview: ReviewSender["send"];
    reviewCover: ReviewSender["loadCover"];
    shareCard?: () => void;
  };
};

export const AppContext = createContext<Ctx | null>(null);

export function useApp(): Ctx {
  const c = useContext(AppContext);
  if (!c) throw new Error("no app context");
  return c;
}
