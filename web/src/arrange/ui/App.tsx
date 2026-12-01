// Arrangement window (product-ux.md 2.2): toolbar, browser, track headers,
// the CanvasKit timeline, the comments/history panel and the bottom panel.
// The canvas element is React's, but main.ts draws into it.

import { useRef, useState } from "react";
import { AskHost } from "../../ui/ask";
import { QuickWaitHost } from "./QuickWait";
import { useSignal } from "../../ui/store";
import { cx, useTypingFocus } from "../../ui/kit";
import { Toast } from "./Toast";
import { Bottom } from "./Bottom";
import { CollabBanner, CollabSheets, Pins, SidePanel } from "./Collab";
import { ContextMenu } from "./ContextMenu";
import { AppContext, useApp, type Ctx } from "./ctx";
import { ExportDialog } from "./ExportDialog";
import { ImportReportSheet } from "./ImportReport";
import { SaveAsProjectSheet, TrackPickSheet } from "./TrackCopy";
import { Browser } from "./Browser";
import { Headers } from "./Headers";
import { Launcher, LauncherSpacer } from "./Launcher";
import { InfoBar } from "./InfoBar";
import { MidiOverlay, MidiPanel } from "./MidiMap";
import { SessionView } from "./Session";
import { Shortcuts } from "./Shortcuts";
import { Toolbar } from "./Toolbar";
import { UpdateBar } from "./UpdateBar";
import { SafeBar } from "./SafeBar";
import { MissingBar } from "./MissingBar";
import { OriginalsBar } from "./OriginalsBar";
import { ConformSheet, PictureWindow, ShareSheet, SpotSheet } from "./Picture";
import { FadesSheet } from "./FadesSheet";
import { StripPanel } from "./StripPanel";
import { ProjectSettingsSheet } from "./ProjectSettings";
import { FindTrack } from "./FindTrack";
import { QuantizeSheet } from "./QuantizeSheet";
import { SavePresetHost } from "./Presets";
import { ProjectLoader } from "./ProjectLoader";
import { REVIEW } from "../../review/data";
import { RULER_H } from "../canvas";

export function App({ ctx, project }: { ctx: Ctx; project: string }) {
  // Another project can open in this page (main.tsx switchProject): everything
  // but the browser panel and the canvases starts again, keyed by the project.
  // Siblings need keys of their own: two with one key are kept, not replaced.
  const k = (part: string) => `${part}:${project}`;
  return (
    <AppContext.Provider value={ctx}>
      <Toolbar key={k("Toolbar")} />
      <UpdateBar key={k("UpdateBar")} />
      <SafeBar key={k("SafeBar")} />
      <MissingBar key={k("MissingBar")} />
      <OriginalsBar key={k("OriginalsBar")} />
      <CollabBanner key={k("CollabBanner")} />
      <div id="middle" className={"flex-1 min-h-0 flex relative"}>
        {!REVIEW && <Browser />}
        <main id="arrangement" className={"flex-1 min-w-0 flex flex-col relative bg-page"}>
          {/* The song overview (arrange/overview.ts), over the timeline only; View > Overview hides it. */}
          <div id="overview-row" className="h-[38px] flex-none flex border-b border-edge">
            <div className="w-[260px] max-[699px]:w-[132px] flex-none bg-fill-2 border-r border-edge" />
            <LauncherSpacer key={k("LauncherSpacer")} />
            <canvas id="overview" aria-label="Project overview" className="flex-1 min-w-0 block h-[38px] touch-none" />
          </div>
          <div className="flex-1 min-h-0 flex relative">
            <Headers key={k("Headers")} />
            {!REVIEW && <Launcher key={k("Launcher")} />}
            <div id="timeline" className="flex-1 min-w-0 relative overflow-hidden">
              <canvas id="canvas" className="block absolute left-0 top-0 touch-none" />
              <div id="insert-mark" hidden className="absolute left-0 top-0 w-px bg-insert [&.lit]:bg-page pointer-events-none animate-[micro-pulse_1.2s_ease-in-out_infinite] motion-reduce:animate-none" />
              {/* The playhead off screen: a tag at the window's edge that brings it back (main.tsx placeTag). */}
              <button id="playhead-tag" type="button" hidden data-info="The playhead is off screen: click to show it, and Follow starts again"
                style={{ top: RULER_H + 4 }} className="absolute z-10 h-5 px-1.5 rounded-[2px] bg-fill-2-solid text-xs text-fg tabular-nums shadow-[0_0_0_1px_var(--color-edge)] hover:brightness-125 data-[side=left]:left-1 data-[side=right]:right-1" />
              <InlineEdit />
              <Pins key={k("Pins")} />
              <Loading />
            </div>
          </div>
        </main>
        {!REVIEW && <SessionView key={k("SessionView")} />}
        <SidePanel key={k("SidePanel")} />
        {!REVIEW && <MidiPanel key={k("MidiPanel")} />}
      </div>
      {/* A reviewer's page is the timeline and the comments (Leo 2026-10-28). */}
      {!REVIEW && <Bottom key={k("Bottom")} />}
      <InfoBar key={k("InfoBar")} />
      <Toast />
      <Export key={k("Export")} />
      <ImportReportSheet key={k("ImportReportSheet")} />
      <TrackPickSheet key={k("TrackPickSheet")} />
      <SaveAsProjectSheet key={k("SaveAsProjectSheet")} />
      <CollabSheets key={k("CollabSheets")} project={project} />
      <MidiOverlay key={k("MidiOverlay")} />
      <ContextMenu key={k("ContextMenu")} />
      <Shortcuts key={k("Shortcuts")} />
      <PictureWindow key={k("PictureWindow")} />
      <SpotSheet key={k("SpotSheet")} />
      <ConformSheet key={k("ConformSheet")} />
      <FadesSheet key={k("FadesSheet")} />
      <StripPanel key={k("StripPanel")} />
      <QuantizeSheet key={k("QuantizeSheet")} />
      <ProjectSettingsSheet key={k("ProjectSettingsSheet")} />
      <FindTrack key={k("FindTrack")} />
      <ShareSheet key={k("ShareSheet")} />
      <AskHost />
      <QuickWaitHost />
      <SavePresetHost />
    </AppContext.Provider>
  );
}

function Loading() {
  const { ui, st } = useApp();
  useSignal(ui);
  // On a page load the page's own loader (#boot, arrange.html) covers the window: one at a time.
  return st.loading && !document.getElementById("boot") ? <ProjectLoader opening={st.opening} /> : null;
}

/** A section or clip name typed in place on the timeline: Enter or clicking away saves, Esc cancels. */
function InlineEdit() {
  const { ui, st } = useApp();
  useSignal(ui);
  const e = st.inlineEdit;
  return e ? <InlineField key={e.key} e={e} /> : null;
}
function InlineField({ e }: { e: NonNullable<Ctx["st"]["inlineEdit"]> }) {
  const { act } = useApp();
  const [v, setV] = useState(e.value);
  const done = useRef(false);
  const finish = (save: boolean) => { if (!done.current) { done.current = true; act.endEdit(save ? v.trim() : null); } };
  const { ref, early } = useTypingFocus<HTMLInputElement>();
  // As wide as its text (Leo 2026-10-27): a hidden copy of the text sizes the box the input fills.
  const text = "text-xs font-medium px-1.5 whitespace-pre";
  return (
    <div className="absolute z-10 flex min-w-6 max-w-[260px]" style={{ left: e.x, top: e.y, height: e.h }}>
      <span aria-hidden className={cx(text, "invisible overflow-hidden pr-2")}>{v || " "}</span>
      <input ref={ref} id="inline-edit" aria-label="Name" value={v} maxLength={64}
        className={cx(text, "absolute inset-0 w-full rounded-2 bg-page text-fg outline-none shadow-[0_0_0_1px_rgba(255,255,255,0.3),0_4px_12px_rgba(0,0,0,0.5)]")}
        onFocus={(ev) => ev.target.select()} onChange={(ev) => setV(ev.target.value)} onBlur={() => { if (!early()) finish(true); }}
        onKeyDown={(ev) => { if (ev.key === "Enter") finish(true); else if (ev.key === "Escape") finish(false); }} />
    </div>
  );
}

function Export() {
  const { ui, exporting, act } = useApp();
  useSignal(ui);
  const ctx = exporting();
  return ctx ? <ExportDialog ctx={ctx} onClose={act.closeExport} /> : null;
}

