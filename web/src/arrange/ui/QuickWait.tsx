// Prints wait for originals (quick-copy marker pick 3, Leo 2026-11-10):
// Commit Track, Render with Plug-in, Consolidate and Save to Computer on
// files still playing from quick copies ask first. When Ready (the default)
// waits for the originals, downloading them if a big project held them, and
// then runs; With Quick Copies runs now. The Export window says the same in
// itself (ExportDialog.tsx).

import { useEffect, useState } from "react";
import { Push, Sheet } from "../../ui/kit";
import { signal, useSignal } from "../../ui/store";
import type { Media } from "../media";

type Ask = { media: Media; hashes: string[]; what: string; verb: string; done: (go: boolean) => void };
let open: Ask | null = null;
const changed = signal();

/**
 * Resolves true when `what` may run: none of `hashes` is a quick copy, the
 * originals came in, or the person chose the quick copies. False: canceled.
 */
export function originalsFirst(media: Media, hashes: Iterable<string | null | undefined>, what: string, verb: string): Promise<boolean> {
  const quick = media.quickOf(hashes);
  if (!quick.length) return Promise.resolve(true);
  open?.done(false); // one at a time
  return new Promise((done) => {
    open = { media, hashes: quick, what, verb, done };
    changed.bump();
  });
}

const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);
/** "1 file is still a quick copy", "3 files are still quick copies" */
export const stillQuick = (n: number) => (n === 1 ? "1 file is still a quick copy" : `${n} files are still quick copies`);

export function QuickWaitHost() {
  useSignal(changed);
  const q = open;
  const [waiting, setWaiting] = useState(false);
  const [, tick] = useState(0);
  useEffect(() => {
    setWaiting(false);
    return q?.media.watch(() => tick((n) => n + 1));
  }, [q]);
  const left = q ? q.media.quickOf(q.hashes).length : 0;
  const close = (go: boolean) => {
    if (!q || open !== q) return;
    open = null;
    changed.bump();
    q.done(go);
  };
  // The originals are all here: When Ready runs now; still asking, there's nothing left to ask.
  useEffect(() => { if (q && left === 0) close(true); }, [left, q]); // eslint-disable-line react-hooks/exhaustive-deps
  const ready = () => {
    if (!q) return;
    if (q.media.originalsHeld()) q.media.releaseOriginals();
    setWaiting(true);
  };
  return (
    <Sheet isOpen={!!q} onOpenChange={(o) => { if (!o) close(false); }} id="quick-wait" label={q ? stillQuick(left) : ""}
      className="w-[min(480px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {q && (
        <div className="flex flex-col gap-3">
          <h2 className="m-0 text-title font-medium">{stillQuick(left)}</h2>
          <p className="m-0 text-text2 text-sm leading-[1.45]">
            {waiting ? `${q.what} runs when their originals are here. ${files(left)} to go.`
              : `${q.what} would print ${left === 1 ? "it" : "them"} smaller and a little lower in quality. ${q.verb} When Ready waits for the originals, then runs.`}
          </p>
          <div className="flex flex-wrap justify-end gap-2 mt-1">
            <Push data-cancel onPress={() => close(false)}>Cancel</Push>
            <Push data-act="quick" onPress={() => close(true)}>{q.verb} with Quick Copies</Push>
            <Push primary data-act="ready" autoFocus isDisabled={waiting} onPress={ready}>{waiting ? "Waiting for Originals…" : `${q.verb} When Ready`}</Push>
          </div>
        </div>
      )}
    </Sheet>
  );
}
