// The project loader (Leo's pick 19, 2026-10-29; round 2 of the moving logo, 2026-10-30): the
// Slab mark over "Opening the project", shown over the whole window from the click that opens
// another project in this page until it has drawn (Leo 2026-11-28, "ui faster then project, need to
// show user immediate reaction, loader"): nothing of either project shows half loaded meanwhile. On a page load the page's own copy (arrange.html, ../boot.ts) covers the whole
// window from its first moment until the canvas and engine are ready, so this one waits. The
// motions and look are in ./loaderMotion.ts, shared with that copy.

import { useLayoutEffect, useRef } from "react";
import { BOX, H, runLoader, W } from "./loaderMotion";

export function ProjectLoader() {
  const svg = useRef<SVGSVGElement>(null);
  useLayoutEffect(() => runLoader(svg.current!), []);
  return (
    <div id="loading" role="status" className="fixed inset-0 z-[100] grid place-content-center justify-items-center gap-2.5 bg-lane">
      <svg ref={svg} viewBox={BOX} width={W} height={H} aria-hidden="true" />
      <span className="text-sm text-text3">Opening the project</span>
    </div>
  );
}
