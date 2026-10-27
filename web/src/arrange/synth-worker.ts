// Builds demo stems (`gen:` blobs) and their overviews off the main thread.

import { overview, synthesize } from "./synth";

self.onmessage = (e: MessageEvent<string>) => {
  const blob = e.data;
  const pcm = synthesize(blob);
  const peaks = pcm ? overview([pcm], pcm.length) : null;
  (self as unknown as Worker).postMessage({ blob, pcm, peaks }, pcm && peaks ? [pcm.buffer, peaks.buffer] : []);
};
