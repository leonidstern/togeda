// What the page calls the plug-in host: the Togeda app, on a Mac and on
// Windows (Leo 2026-11-08, one Mac app; 2026-11-09, "rename app to just
// Togeda, without bridge"). Inside the Togeda window it's simply the app's
// plug-ins (Bridge redesign rec 5): "Plug-ins · 214" in the info bar, "the
// plug-in host" in sentences, and the window never offers to download or open
// the app it is (./../../app.ts inApp).

import { inApp } from "../../app";
import { isMac } from "../keys";

/** In a sentence: "Connect the Togeda app". */
export const BRIDGE = inApp ? "the plug-in host" : "the Togeda app";
/** At the start of a sentence: "The Togeda app closed…". */
export const BRIDGE_START = inApp ? "The plug-in host" : "The Togeda app";
/** On buttons, menus and labels: "Open Togeda App", "Togeda App · 12 plug-ins"; in the window "Plug-ins". */
export const BRIDGE_TITLE = inApp ? "Plug-ins" : "Togeda App";
/** Where to get it (docs/guide/03-togeda-app.md). The old Togeda-Bridge-*.zip links redirect here. */
export const BRIDGE_ZIP = `https://bridge.togeda.app/Togeda-${isMac ? "macos" : "windows"}.zip`;
/** The download link's words. */
export const BRIDGE_DOWNLOAD = isMac ? "Download Togeda for Mac" : "Download Togeda for Windows";
export const BRIDGE_GET = isMac ? "Get Togeda for Mac" : "Get Togeda for Windows";
