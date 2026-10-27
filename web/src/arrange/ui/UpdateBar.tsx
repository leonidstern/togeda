// The bar under the toolbar when Togeda has a new version (../../update.ts):
// one line and Reload (Leo 2026-10-27: "just new version is ready and reload").

import { askConfirm } from "../../ui/ask";
import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { reload, reloadWouldStop, updates, updateState } from "../../update";

async function reloadNow() {
  const busy = reloadWouldStop();
  if (busy.length && !await askConfirm({
    title: "Reload now?",
    message: `${busy.join(" and ")} ${busy.length === 1 ? "is" : "are"} still running, and reloading stops ${busy.length === 1 ? "it" : "them"}.`,
    ok: "Reload",
  })) return;
  await reload();
}

export function UpdateBar() {
  useSignal(updates);
  const s = updateState();
  if (!s) return null;
  return (
    <div id="update-bar" data-state={s} role="status" className="flex-none flex items-center gap-2.5 px-3 py-1.5 bg-seg border-b border-line text-[12px]">
      {s === "new"
        ? <span>New version is ready</span>
        : <span>New version is ready. Reload to keep working.</span>}
      <span className="flex-1" />
      <Push small primary data-reload onPress={() => void reloadNow()}>Reload</Push>
    </div>
  );
}
