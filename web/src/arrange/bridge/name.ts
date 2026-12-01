// What the page calls the plug-in host: the Togeda app, on a Mac and on
// Windows (Leo 2026-11-08, one Mac app; 2026-11-09, "rename app to just
// Togeda, without bridge"). Inside the Togeda window it's simply the app's
// plug-ins (Bridge redesign rec 5): "Plug-ins · 214" in the info bar, "the
// plug-in host" in sentences, and the window never offers to download or open
// the app it is (./../../app.ts inApp).

import { inApp } from "../../app";
import { isMac } from "../keys";

/**
 * Plug-ins run only in the Togeda app (B3, Leo 2026-11-30, "browser will be now just for listening mostly or
 * reviewing"): a page in a browser never reaches the app, so no pairing, no Places through it and no local network
 * prompt; a project's plug-ins and MIDI controllers work in the app. The local stack's dev users keep the old way, for
 * the browser e2e tests that drive the headless plug-in host.
 */
export const PLUGINS_HERE = inApp || devUserHere();

/** account.ts devUser's read, without its import: node tests load this file, and account.ts reads the page's address. */
function devUserHere(): boolean {
  if (typeof location === "undefined") return false;
  if (new URLSearchParams(location.search).has("dev_user")) return true;
  try { return sessionStorage.getItem("dev_user") !== null; } catch { return false; }
}

/** The Togeda app opens this project (togeda-bridge://open/p/<id>: native/old_app/mac/App.mm openLink, win/App.cpp handleArgs). */
export const appLink = (project: string) => `togeda-bridge://open/p/${project}`;

/** In a sentence: "Connect the Togeda app". */
export const BRIDGE = inApp ? "the plug-in host" : "the Togeda app";
/** At the start of a sentence: "The Togeda app closed…". */
export const BRIDGE_START = inApp ? "The plug-in host" : "The Togeda app";
/** On buttons, menus and labels: "Open Togeda App", "Togeda App · 12 plug-ins"; in the window "Plug-ins". */
export const BRIDGE_TITLE = inApp ? "Plug-ins" : "Togeda App";
/** "Connect the Togeda app" at a sentence's start; a browser can't (B3), so there the project opens in the app. */
export const CONNECT_BRIDGE = PLUGINS_HERE ? `Connect ${BRIDGE}` : "Open the project in the Togeda app";
/** After "… runs in the Togeda app.": how to get there. */
export const REACH_BRIDGE = PLUGINS_HERE ? "Connect to it in Track View." : "Open the project there with Open in Togeda.";
/** Where to get it (docs/guide/03-togeda-app.md). The old Togeda-Bridge-*.zip links redirect here. */
export const BRIDGE_ZIP = `https://bridge.togeda.app/Togeda-${isMac ? "macos" : "windows"}.zip`;
/** The download link's words. */
export const BRIDGE_DOWNLOAD = isMac ? "Download Togeda for Mac" : "Download Togeda for Windows";
export const BRIDGE_GET = isMac ? "Get Togeda for Mac" : "Get Togeda for Windows";
