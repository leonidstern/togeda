// Togeda in its own window inside the Togeda app (Leo 2026-11-08: the offline
// main DAW is a window in the app on Apple's web view, not Electron; Leo
// 2026-11-10: on Windows, WebView2). The app serves this build from
// http://127.0.0.1:47801 (native/old_app/core/AppServer.h) and talks to the page
// through a WebKit message handler on a Mac, chrome.webview on Windows; the
// page answers through window.togedaApp. Everywhere else (studio.togeda.app,
// dev) inApp is false and nothing here does anything.

type Native = { postMessage(msg: unknown): void };
type Reply = { id: number; error?: string } & Record<string, unknown>;
export type AppEvent = { t: "updateReady"; version: string }
  | { t: "window"; maximized: boolean; fullScreen: boolean }
  | { t: "recents"; list: string[] }
  | { t: "tabs"; me: string; tabs: AppTab[] }
  // Keys in the app (./arrange/appKeys.ts): Play or Stop the app did on a key (at: the engine's frame), and keys set in
  // System Settings › Keyboard › App Shortcuts for Togeda's menu items (command id: combo).
  | { t: "transport"; did: "play" | "stop"; at: number }
  | { t: "userKeys"; keys: Record<string, string> }
  // Another tab or the native editor changed what the app keeps for the page (./store.ts): null removed it.
  | { t: "appState"; key: string; value: string | null };
/** One project tab of the Togeda window (native/old_app/mac/Studio.mm): asleep tabs have no page, so no plug-ins. */
export type AppTab = { id: string; name: string; project: string; front: boolean; asleep: boolean; playing: boolean; changed: boolean; color: string };

const g = globalThis as { webkit?: { messageHandlers?: { togeda?: Native } }; chrome?: { webview?: Native }; __togedaWin?: boolean };
// The Windows window says so before any script runs (win/Studio.cpp on the park/windows branch), and marks <html> `in-win`.
const webview = g.__togedaWin ? g.chrome?.webview : undefined;
if (webview && typeof document !== "undefined") document.documentElement.classList.add("in-app", "in-win");
const native: Native | undefined = g.webkit?.messageHandlers?.togeda ?? (webview ? { postMessage: (m) => webview.postMessage(m) } : undefined);

/** This page runs in the Togeda window of the Togeda app (Mac or Windows). */
export const inApp = native !== undefined;
/** The Togeda window on Windows: the page draws the menus and the window's buttons (./winBar.ts). */
export const inWinApp = inApp && !!webview;
/**
 * The Togeda window keeps projects in tabs (Leo 2026-11-30, "tabs like in figma for projects"): each tab is its own
 * page, and the page draws the tab row (./tabBar.ts). The app says so before the page paints (`in-tabs`); an older
 * app doesn't, and the window opens projects in place as before.
 */
export const inTabs = inApp && !inWinApp && typeof document !== "undefined" && document.documentElement.classList.contains("in-tabs");

/** Where people open shared projects and review links: never the window's own local address. */
// No `location` outside a page (node tests that load these modules).
export const WEB_ORIGIN = inApp ? "https://studio.togeda.app" : typeof location === "undefined" ? "" : location.origin;

let nextId = 1;
const waiting = new Map<number, (r: Reply) => void>();
const listeners: ((e: AppEvent) => void)[] = [];
const flushes: (() => Promise<void>)[] = [];

// Bridge calls these with evaluateJavaScript (native/old_app/mac/Studio.mm).
if (inApp) {
  (globalThis as { togedaApp?: unknown }).togedaApp = {
    reply(r: Reply) { waiting.get(r.id)?.(r); waiting.delete(r.id); },
    event(e: AppEvent) { for (const f of listeners) f(e); },
    /** What quitting or restarting would stop now ("An export", "Playback"); [] when nothing (setBusy). */
    busy(): string[] { try { return busyNow?.() ?? []; } catch { return []; } },
    /** A menu in the Mac's menu bar was chosen (setMenus), or the Jump List's New Project: kept until the menus exist. */
    command(id: string) { if (menuRunner) menuRunner(id); else pendingCommands.push(id); },
    /** Before the window closes or Bridge quits: every edit on disk. */
    async flush() {
      // Every save runs to its end; a failed one makes the whole flush fail, so the caller can't take it for a saved page.
      const done = await Promise.allSettled(flushes.map((f) => f()));
      const bad = done.find((r): r is PromiseRejectedResult => r.status === "rejected");
      if (bad) throw bad.reason;
    },
  };
}

/** Asks Bridge for something and waits for its answer. */
function ask(msg: Record<string, unknown>): Promise<Reply> {
  if (!native) return Promise.reject(new Error("Not in the Togeda window"));
  const id = nextId++;
  return new Promise((ok) => { waiting.set(id, ok); native.postMessage({ ...msg, id }); });
}

// The toolbar is the window's title bar (theme.css `in-app`): a press on its
// empty space drags the window and a double-click zooms it, as on any Mac
// title bar. Its buttons, fields and canvases keep their clicks.
const CONTROLS = "button, a, input, textarea, select, canvas, [role=button], [role=menuitem], [role=slider], [role=textbox], [role=combobox], [contenteditable], [data-no-drag]";
function onBar(e: MouseEvent): boolean {
  const t = e.target as Element | null;
  return e.button === 0 && !!t?.closest?.("#toolbar, #bar, #tabbar") && !t.closest(CONTROLS);
}
if (inApp) {
  addEventListener("mousedown", (e) => { if (onBar(e) && e.detail === 1) tell({ t: "dragWindow" }); }, true);
  addEventListener("dblclick", (e) => { if (onBar(e)) tell({ t: "zoomWindow" }); }, true);
}

// The Mac's menu bar (Leo 2026-11-08, "also add menus"; reorganized after
// UX reviews, "run ux agents and critics on menu bars and reorganize it"):
// the page sends its menus in order, with submenus, check marks, whether
// each item can run now and the shortcut each has in the key set in use;
// Bridge builds them and sends the chosen id back. The Mac's own items (Open,
// Undo, Minimize…) are placeholders ({native}) the page puts in place.
// Cmd chords show in the shortcut column but stay the page's keys (`own`:
// the page doesn't take this key, so the menu runs it); other keys are
// written in grey. Sent again only when something changed: the same shape
// updates in place, so an open menu stays open. Whether a text field has the
// keyboard goes along, so Edit's Undo, Copy and Paste go to the text there.
export type NativeItem = "open" | "openRecent" | "close" | "undo" | "redo" | "cut" | "copy" | "paste" | "selectAll" | "fullScreen"
  | "togeda" | "minimize" | "zoom" | "inFront" | "bringAll" | "guide"
  | "closeTab" | "reopenTab" | "nextTab" | "prevTab" | "tabNumbers";
export type AppMenuItem = "-"
  | { id: string; label: string; keys?: string; key?: { k: string; m: ("cmd" | "shift" | "alt" | "ctrl")[] }; own?: boolean; enabled?: boolean; checked?: boolean }
  | { id: string; label: string; items: AppMenuItem[] }
  | { native: NativeItem; label?: string; enabled?: boolean };
export type AppMenu = { title: string; items: AppMenuItem[] };
let menuRunner: ((id: string) => void) | null = null;
const pendingCommands: string[] = [];
let menusSent = "";
let menusLast: AppMenu[] | null = null;
export function setMenus(menus: AppMenu[], run: (id: string) => void): void {
  if (!inApp) return;
  menuRunner = run;
  for (const id of pendingCommands.splice(0)) run(id);
  if (inWinApp) return; // Windows: the page draws its menus (./winBar.ts)
  menusLast = menus;
  // A tab behind doesn't own the menu bar (the app ignores it); it sends its menus when it comes to the front.
  if (inTabs && !tabs.front()) return;
  const json = JSON.stringify(menus);
  if (json === menusSent) return;
  menusSent = json;
  tell({ t: "menus", menus });
}
if (inApp) {
  const editing = () => {
    const a = document.activeElement as HTMLElement | null;
    return !!a && (a.isContentEditable || a.tagName === "INPUT" || a.tagName === "TEXTAREA");
  };
  let was = false;
  const check = () => { const now = editing(); if (now !== was) { was = now; tell({ t: "editing", on: now }); } };
  addEventListener("focusin", check, true);
  addEventListener("focusout", () => setTimeout(check, 0), true);
  // WebKit sends no focusout when the field with the keyboard is removed (a
  // track name field left with Escape): check again after keys and clicks,
  // or Edit › Undo in the menu bar kept going to a field that was gone.
  const later = () => setTimeout(check, 50);
  addEventListener("keydown", later, true);
  addEventListener("pointerdown", later, true);
}

// Keys in the app (./arrange/appKeys.ts, native/old_app/mac/App.mm): the key map of the key set in use, and what the
// page needs for itself now. Sent when they change, by the tab in front (the app ignores the others').
export type KeyState = { take: boolean; free: string[]; cue: { from: number; bpm: number; num: number; den: number } | null };
let keyMapSent = "", keyStateSent = "";
let keyMapLast: [string, string][] | null = null, keyStateLast: KeyState | null = null;
export function setKeyMap(keys: [string, string][]): void {
  if (!inApp || inWinApp) return;
  keyMapLast = keys;
  if (inTabs && !tabs.front()) return;
  const json = JSON.stringify(keys);
  if (json === keyMapSent) return;
  keyMapSent = json;
  tell({ t: "keyMap", keys });
}
export function setKeyState(state: KeyState): void {
  if (!inApp || inWinApp) return;
  keyStateLast = state;
  if (inTabs && !tabs.front()) return;
  const json = JSON.stringify(state);
  if (json === keyStateSent) return;
  keyStateSent = json;
  tell({ t: "keyState", ...state });
}

// What quitting or an update's restart would cut off: the app asks before
// either (Leo 2026-11-08, best practices: never restart while playing,
// recording or exporting).
let busyNow: (() => string[]) | null = null;
export function setBusy(f: () => string[]): void {
  busyNow = f;
}

/** Tells Bridge something; no answer. */
function tell(msg: Record<string, unknown>): void {
  native?.postMessage(msg);
}

/** What the page keeps, kept by the app (./store.ts, native/services/AppState.h): one change (null removes it). */
export function tellAppState(key: string, value: string | null): void {
  tell({ t: "appStateSet", key, value });
}
/** The page's localStorage, copied to the app once (./store.ts). */
export function moveToAppState(values: Record<string, string>): void {
  void ask({ t: "appStateMerge", values }).catch(() => {});
}

/** The page's offline store kept by the app (./kept.ts, native/services/KeptStore.h): a key's JSON, or null. */
export async function keptGet(key: string): Promise<string | null> {
  const r = await ask({ t: "keptGet", key });
  return typeof r.value === "string" ? r.value : null;
}
/** Sets a key's JSON; null removes it. False when the app refused it. */
export async function keptPut(key: string, value: string | null): Promise<boolean> {
  return (await ask({ t: "keptPut", key, value })).ok === true;
}
/** Every key starting with `prefix` and its JSON, by key. */
export async function keptList(prefix: string): Promise<[string, string][]> {
  const r = await ask({ t: "keptList", prefix });
  return Array.isArray(r.items) ? r.items.filter((x): x is [string, string] => Array.isArray(x) && typeof x[0] === "string" && typeof x[1] === "string") : [];
}

export function onAppEvent(f: (e: AppEvent) => void): void {
  listeners.push(f);
}

/** Runs before the window closes (edits to disk). */
export function onAppClose(f: () => Promise<void>): void {
  flushes.push(f);
}

/**
 * Google sign-in for the Windows window: Google refuses sign-in inside app web views,
 * so the app opens `url` in the person's browser and hands back the togeda://auth
 * address it ends on. Null when the person gave up.
 */
export async function signInSheet(url: string): Promise<string | null> {
  const r = await ask({ t: "signIn", url });
  if (r.error === "canceled") return null;
  if (r.error) throw new Error(r.error);
  return typeof r.url === "string" ? r.url : null;
}

/**
 * Sign-in on the web for the Mac window (Leo 2026-12-01, "move sign in to the web only"): the app opens Google's
 * sign-in in the person's own browser, studio.togeda.app's signed-in page (`landing`, ./signedIn.ts) hands the code
 * back, and the app trades it for the session and keeps it (./appState.ts), so this page's Supabase client and the
 * native editor are signed in. "" when signed in, "canceled", or why it didn't.
 */
export async function signInOnWeb(supabase: string, key: string, landing: string): Promise<string> {
  const r = await ask({ t: "signIn", supabase, key, landing });
  return r.error ?? (r.ok ? "" : "Sign-in didn't finish.");
}

/** Opens a web address in the person's browser (guide, links to other sites). */
export function openOutside(url: string): void {
  tell({ t: "open", url });
}

/** Bridge installs the downloaded update and opens again (the update bar's Restart). */
export function installUpdate(): void {
  tell({ t: "installUpdate" });
}

/** Bridge looks for a newer version now (Sparkle's own window says what it finds). */
export function checkForUpdates(): void {
  tell({ t: "checkUpdates" });
}

/** An update Bridge already downloaded before this page opened. */
export async function pendingUpdate(): Promise<string | null> {
  if (!inApp) return null;
  const r = await ask({ t: "hello" });
  if (Array.isArray(r.recents)) recentList = r.recents.filter((x): x is string => typeof x === "string");
  if (typeof r.maximized === "boolean") windowNow = { ...windowNow, maximized: r.maximized };
  for (const f of listeners) f({ t: "window", ...windowNow });
  return typeof r.update === "string" && r.update ? r.update : null;
}

// ---------- The Windows window (win/Studio.cpp on the park/windows branch) ----------

let recentList: string[] = [];
let windowNow = { maximized: false, fullScreen: false };
if (inWinApp) {
  onAppEvent((e) => {
    if (e.t === "recents") recentList = e.list;
    if (e.t === "window") windowNow = { maximized: e.maximized, fullScreen: e.fullScreen };
  });
}
/** File › Open Recent: the projects opened last, newest first (full paths). */
export function recentProjects(): string[] { return recentList; }
/** Whether the window fills the screen's work area, or the whole screen. */
export function windowState(): { maximized: boolean; fullScreen: boolean } { return windowNow; }
/** The window's own buttons and File menu on Windows. */
export const win = {
  minimize: () => tell({ t: "minimize" }),
  maximize: () => tell({ t: "maximize" }),
  close: () => tell({ t: "closeWindow" }),
  quit: () => tell({ t: "quit" }),
  fullScreen: () => tell({ t: "fullScreen" }),
  openDialog: () => tell({ t: "openDialog" }),
  openRecent: (path: string) => tell({ t: "openRecent", path }),
};

// ---------- Project tabs (Mac: native/old_app/mac/Studio.mm, Leo 2026-11-30) ----------

let tabList: AppTab[] = [];
let tabMe = "";
let tabFront = true; // until the app says otherwise: a page opens in front
const frontListeners: ((front: boolean) => void)[] = [];
if (inTabs) {
  onAppEvent((e) => {
    if (e.t !== "tabs") return;
    tabList = e.tabs;
    tabMe = e.me;
    window.dispatchEvent(new Event("togeda:tabs"));
    const front = e.tabs.find((t) => t.id === e.me)?.front ?? true;
    if (front === tabFront) return;
    tabFront = front;
    if (front && menusLast) { menusSent = ""; setMenus(menusLast, menuRunner ?? (() => {})); }
    if (front) { keyMapSent = keyStateSent = ""; if (keyMapLast) setKeyMap(keyMapLast); if (keyStateLast) setKeyState(keyStateLast); }
    for (const f of frontListeners) f(front);
  });
  // Before the menus: the app adds its tab items (Close Tab, Reopen Closed Tab) once it knows the page draws tabs.
  tell({ t: "tabInfo", url: location.href });
}
/** The window's project tabs: what the tab row shows and what it asks. */
export const tabs = {
  list: (): AppTab[] => tabList,
  me: (): string => tabMe,
  /** This page's tab is the one in the window (the others are behind, or a browser: always). */
  front: (): boolean => !inTabs || tabFront,
  /** Runs when this page's tab comes to the front (true) or goes behind (false). */
  onFront(f: (front: boolean) => void): void { frontListeners.push(f); },
  /** What this tab shows: its project, name, whether it plays, and who changed it while it was behind (their color). */
  info(i: { project: string; name: string; playing: boolean; changed?: string }): void {
    if (inTabs) tell({ t: "tabInfo", url: location.href, ...i });
  },
  /** Opens a project in its tab, or a new one right of this one. */
  open(url: string, project: string): void { tell({ t: "tabOpen", url: new URL(url, location.href).href, project }); },
  select: (tab: string) => tell({ t: "tabSelect", tab }),
  close: (tab: string) => tell({ t: "tabClose", tab }),
  closeOthers: (tab: string) => tell({ t: "tabCloseOthers", tab }),
  closeRight: (tab: string) => tell({ t: "tabCloseRight", tab }),
  reopen: () => tell({ t: "tabReopen" }),
  move: (tab: string, to: number) => tell({ t: "tabMove", tab, to }),
};
