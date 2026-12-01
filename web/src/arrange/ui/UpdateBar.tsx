// The bar under the toolbar when Togeda has a new version (../../update.ts):
// one line and Reload (Leo 2026-10-27: "just new version is ready and reload").

import { askConfirm } from "../../ui/ask";
import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { reload, reloadWouldStop, updates, updateState } from "../../update";
import { checkForUpdates, inApp } from "../../app";

async function reloadNow() {
  const busy = reloadWouldStop();
  if (busy.length && !await askConfirm({
    title: inApp ? "Restart now?" : "Reload now?",
    message: `${busy.join(" and ")} ${busy.length === 1 ? "is" : "are"} still running, and ${inApp ? "restarting" : "reloading"} stops ${busy.length === 1 ? "it" : "them"}.`,
    ok: inApp ? "Restart" : "Reload",
  })) return;
  try { await reload(); } catch {
    await askConfirm({ title: "Your edits didn't save", message: `${inApp ? "Restarting" : "Reloading"} would lose them, so this page stays open. Try again in a moment.`, ok: "OK", cancel: null });
  }
}

export function UpdateBar() {
  useSignal(updates);
  const s = updateState();
  if (!s) return null;
  return (
    <div id="update-bar" data-state={s} role="status" className="flex-none flex items-center gap-2.5 px-3 py-1.5 bg-fill-2 border-b border-edge text-sm">
      {s === "new"
        ? <span>New version is ready</span>
        : inApp ? <span>Togeda needs its new version to keep working.</span> : <span>New version is ready. Reload to keep working.</span>}
      <span className="flex-1" />
      {/* In the Togeda window a page the services turned away waits for the update; Check for Update finds it now. */}
      {inApp && s === "reload"
        ? <Push small primary data-reload onPress={checkForUpdates}>Check for Update</Push>
        : <Push small primary data-reload onPress={() => void reloadNow()}>{inApp ? "Restart" : "Reload"}</Push>}
    </div>
  );
}
