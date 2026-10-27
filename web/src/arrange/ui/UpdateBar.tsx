// The bar under the toolbar when Togeda has a new version (../../update.ts):
// Reload, or Later for a newer build the page still works with.

import { askConfirm } from "../../ui/ask";
import { Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { putOffUpdate, reload, reloadWouldStop, updates, updateState } from "../../update";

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
        ? <span>A new version of Togeda is ready. Reload to use it: the project opens again where you are, with all your changes.</span>
        : <span>Togeda was updated and this page can't save changes any more. Reload to keep working: your changes are kept on this computer and sent after the reload.</span>}
      <span className="flex-1" />
      {s === "new" && <Push small data-later onPress={putOffUpdate}>Later</Push>}
      <Push small primary data-reload onPress={() => void reloadNow()}>Reload</Push>
    </div>
  );
}
