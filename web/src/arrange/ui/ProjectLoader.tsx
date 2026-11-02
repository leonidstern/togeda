// The project loader (Leo's pick 19, 2026-10-29; round 2 of the moving logo, 2026-10-30): the
// Slab mark over "Opening the project", shown over the timeline while another project opens in
// this page. On a page load the page's own copy (arrange.html, ../boot.ts) covers the whole
// window from its first moment until the canvas and engine are ready, so this one waits. The
// motions and look are in ./loaderMotion.ts, shared with that copy.

import { useLayoutEffect, useRef } from "react";
import { BOX, H, runLoader, W } from "./loaderMotion";

export function ProjectLoader() {
  const svg = useRef<SVGSVGElement>(null);
  useLayoutEffect(() => runLoader(svg.current!), []);
  return (
    <div id="loading" role="status" className="absolute inset-0 grid place-content-center justify-items-center gap-2.5 bg-lane">
      <svg ref={svg} viewBox={BOX} width={W} height={H} aria-hidden="true" />
      <span className="text-sm text-text3">Opening the project</span>
    </div>
  );
}
