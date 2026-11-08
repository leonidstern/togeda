// What the page calls the plug-in host (Leo 2026-11-08, one Mac app): on a
// Mac it's the Togeda app, which has Togeda Bridge inside; on Windows it's
// still Togeda Bridge. Inside the Togeda window it's the part of this very
// app that runs plug-ins, so it keeps the name Togeda Bridge there, and the
// window never offers to download or open the app it is (./../../app.ts inApp).

import { inApp } from "../../app";
import { isMac } from "../keys";

const mac = isMac && !inApp;

/** In a sentence: "Connect the Togeda app", "Connect Togeda Bridge". */
export const BRIDGE = mac ? "the Togeda app" : "Togeda Bridge";
/** At the start of a sentence: "The Togeda app closed…", "Togeda Bridge closed…". */
export const BRIDGE_START = mac ? "The Togeda app" : "Togeda Bridge";
/** On buttons, menus and labels: "Open Togeda App", "Togeda Bridge · 12 plug-ins". */
export const BRIDGE_TITLE = mac ? "Togeda App" : "Togeda Bridge";
/** Where to get it (docs/guide/03-togeda-bridge.md); the Mac zip holds Togeda.app. */
export const BRIDGE_ZIP = `https://bridge.togeda.app/Togeda-Bridge-${isMac ? "macos" : "windows"}.zip`;
/** The download link's words. */
export const BRIDGE_DOWNLOAD = isMac ? "Download Togeda for Mac" : "Download Togeda Bridge for Windows";
export const BRIDGE_GET = isMac ? "Get Togeda for Mac" : "Get Togeda Bridge";
