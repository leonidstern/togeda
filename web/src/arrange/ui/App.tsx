// Arrangement window (product-ux.md 2.2): toolbar, browser, track headers,
// the CanvasKit timeline, the comments/history panel and the bottom panel.
// The canvas element is React's, but main.ts draws into it.

import { useEffect, useRef, useState } from "react";
import { AskHost } from "../../ui/ask";
import { QuickWaitHost } from "./QuickWait";
import { useSignal } from "../../ui/store";
import { cx, popPanel, useTypingFocus } from "../../ui/kit";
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
import { LoopSheet } from "./LoopSheet";
import { SavePresetHost } from "./Presets";
import { ProjectLoader } from "./ProjectLoader";
import { REVIEW } from "../../review/data";
import { LISTEN } from "../listen";
import { ListenBar, ListenStage } from "./Listen";
import { RULER_H } from "../canvas";

export function App({ ctx, project }: { ctx: Ctx; project: string }) {
  // Another project can open in this page (main.tsx switchProject): everything
  // but the browser panel and the canvases starts again, keyed by the project.
  // Siblings need keys of their own: two with one key are kept, not replaced.
  const k = (part: string) => `${part}:${project}`;
  return (
    <AppContext.Provider value={ctx}>
      {/* The listen view (../listen.ts): its own bar and stage over the timeline, the comments beside it. */}
      {LISTEN ? <ListenBar key={k("ListenBar")} /> : <Toolbar key={k("Toolbar")} />}
      <UpdateBar key={k("UpdateBar")} />
      {!LISTEN && <SafeBar key={k("SafeBar")} />}
      {!LISTEN && <MissingBar key={k("MissingBar")} />}
      {!LISTEN && <OriginalsBar key={k("OriginalsBar")} />}
      <CollabBanner key={k("CollabBanner")} />
      <div id="middle" className={cx("flex-1 min-h-0 flex relative", LISTEN && "max-[699px]:flex-col")}>
        {!REVIEW && !LISTEN && <Browser />}
        <main id="arrangement" className={cx("flex-1 min-w-0 flex flex-col relative bg-page", LISTEN && "max-[699px]:flex-none max-[699px]:[&>:not(#listen)]:hidden")}>
          {LISTEN && <ListenStage key={k("ListenStage")} />}
          {/* The song overview (arrange/overview.ts), over the timeline only; View > Overview hides it. */}
          <div id="overview-row" className="h-[38px] flex-none flex border-b border-edge">
            <div className="w-[260px] max-[699px]:w-[132px] flex-none bg-fill-2 border-r border-edge" />
            <LauncherSpacer key={k("LauncherSpacer")} />
            <canvas id="overview" aria-label="Project overview" className="flex-1 min-w-0 block h-[38px] touch-none" />
          </div>
          <div className="flex-1 min-h-0 flex relative">
            <Headers key={k("Headers")} />
            {!REVIEW && !LISTEN && <Launcher key={k("Launcher")} />}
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
        {!REVIEW && !LISTEN && <SessionView key={k("SessionView")} />}
        <SidePanel key={k("SidePanel")} />
        {!REVIEW && !LISTEN && <MidiPanel key={k("MidiPanel")} />}
      </div>
      {/* A reviewer's page is the timeline and the comments (Leo 2026-10-28). */}
      {!REVIEW && !LISTEN && <Bottom key={k("Bottom")} />}
      {!LISTEN && <InfoBar key={k("InfoBar")} />}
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
      <LoopSheet key={k("LoopSheet")} />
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

// A message that says something went wrong. It stays until closed (I3):
// a 6 s toast is easy to miss, and the next message used to replace it.
const isError = (t: string) => /^(Couldn't|Could not|Can't|Cannot|That did not work)/.test(t);
const toastCls = cx("px-3.5 py-[9px] text-sm", popPanel);

/** Shows the last message for 6 s; errors stay until closed: three show at once, the others wait their turn, none is dropped. */
function Toast() {
  const { toasts } = useApp();
  const [msg, setMsg] = useState<{ text: string; n: number } | null>(null);
  const [errors, setErrors] = useState<{ text: string; n: number }[]>([]);
  const [show, setShow] = useState(false);
  useEffect(() => toasts.listen((text) => {
    if (isError(text)) setErrors((e) => [...e.filter((x) => x.text !== text), { text, n: Date.now() + Math.random() }]);
    else setMsg((m) => ({ text, n: (m?.n ?? 0) + 1 }));
  }), [toasts]);
  useEffect(() => {
    if (!msg) return;
    setShow(true);
    const t = setTimeout(() => setShow(false), 6000);
    return () => clearTimeout(t);
  }, [msg]);
  return (
    <div className="fixed left-1/2 bottom-6 z-50 -translate-x-1/2 flex flex-col items-center gap-2 pointer-events-none">
      {errors.slice(0, 3).map((e) => (
        <div key={e.n} role="alert" className={cx("toast-error pointer-events-auto flex items-center gap-3 max-w-[560px]", toastCls, "shadow-[0_8px_30px_rgba(0,0,0,0.6),inset_0_0_0_1px_var(--color-danger)]")}>
          <span className="size-2 rounded-full bg-danger flex-none" />
          <span className="leading-[1.35]">{e.text}</span>
          <button type="button" className="flex-none h-6 px-2.5 border-0 rounded-2 bg-fill-3 text-fg text-sm hover:bg-fill-4"
            onClick={() => setErrors((all) => all.filter((x) => x !== e))}>OK</button>
        </div>
      ))}
      {errors.length > 3 && <div className={cx("pointer-events-auto text-sm text-fg-2", toastCls)}>{errors.length - 3} more to read after these</div>}
      <div id="toast" role="status" className={cx("transition-all duration-200", toastCls,
        show ? "show opacity-100 translate-y-0" : "opacity-0 translate-y-5")}>{msg?.text}</div>
    </div>
  );
}
