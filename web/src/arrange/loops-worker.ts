// Find Loop off the main thread (sample cutting pick 4): loops.ts on one clip's audio, its beats and hits.

import { findLoops, type LoopInput } from "./loops";

self.onmessage = (e: MessageEvent<{ id: number; input: LoopInput }>) => {
  const { id, input } = e.data;
  try {
    (self as unknown as Worker).postMessage({ id, loops: findLoops(input) });
  } catch (err) {
    (self as unknown as Worker).postMessage({ id, error: err instanceof Error ? err.message : String(err) });
  }
};
