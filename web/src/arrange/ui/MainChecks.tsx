// Main's checks, heard and seen only by me: Mono (both sides L+R / 2),
// Bypass (every plug-in off, for a before/after) and the live loudness
// meter (momentary aside: short-term, integrated since play or a click, and
// true peak), as engineers check a mix in Pro Tools with a loudness plug-in
// on the master. Shown on Main's row in the arrangement and on its strip in
// the Session View mixer.

import { useEffect, useRef } from "react";
import { ToggleButton } from "react-aria-components";
import { cx } from "../../ui/kit";
import { useApp } from "./ctx";

const btn = "h-[18px] px-1.5 rounded-[1px] border-0 bg-seg text-text text-[11px] font-medium data-selected:bg-accent data-selected:text-white";

export function MonoButton({ className }: { className?: string }) {
  const { st, act } = useApp();
  return (
    <ToggleButton id={undefined} data-mono isSelected={st.mono} onChange={act.toggleMono} aria-label="Mono"
      data-info={st.mono ? "Mono is on: you hear Main in mono, to check the mix. Only you hear it." : "Mono: hear Main in mono, to check the mix. Only you hear it."}
      className={cx(btn, className)}><span className="lbl">Mono</span></ToggleButton>
  );
}

export function BypassButton({ className }: { className?: string }) {
  const { st, act } = useApp();
  return (
    <ToggleButton data-bypass-all isSelected={st.bypass} onChange={act.toggleBypass} aria-label="Bypass all plug-ins"
      data-info={st.bypass ? "Every plug-in is bypassed: you hear the song dry. Only you hear it." : "Bypass all plug-ins: hear the song dry for a before and after. Only you hear it."}
      className={cx(btn, className)}><span className="lbl">Bypass</span></ToggleButton>
  );
}

const fmt = (v: number) => (Number.isFinite(v) ? `${v < 0 ? "−" : ""}${Math.abs(v).toFixed(1)}` : "−∞");

/**
 * Short-term and integrated LUFS and true peak, read from the engine five
 * times a second. Click: integrated and peak start again. `short`: integrated
 * and peak only, for Main's name line in the arrangement (Session View's Main
 * strip has all three).
 */
export function Loudness({ className, stacked = false, short = false }: { className?: string; stacked?: boolean; short?: boolean }) {
  const { loudness } = useApp();
  const lufs = useRef<HTMLSpanElement>(null);
  const tp = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let last = "";
    const show = () => {
      const l = loudness();
      if (!l || !lufs.current || !tp.current) return;
      const a = short ? `${fmt(l.integrated)} LUFS` : `${fmt(l.shortTerm)} short · ${fmt(l.integrated)} int LUFS`, b = `${fmt(l.truePeak)} TP`;
      if (a + b !== last) { last = a + b; lufs.current.textContent = a; tp.current.textContent = b; }
      tp.current.classList.toggle("over", l.truePeak > -1);
    };
    show();
    const id = setInterval(show, 200);
    return () => clearInterval(id);
  }, [loudness, short]);
  return (
    <button type="button" data-loudness aria-label="Main loudness: click to start integrated and true peak again"
      data-info={short ? "Main's loudness while playing: integrated (since play or a click) in LUFS, true peak in dBTP (red above −1). Click to start them again. Session View's Main strip also shows short-term."
        : "Main's loudness while playing: short-term (last 3 s) and integrated (since play or a click) in LUFS, true peak in dBTP (red above −1). Click to start integrated and true peak again."}
      onClick={() => loudness(true)}
      className={cx("border-0 bg-transparent p-0 text-left text-[10px] leading-[13px] text-text2 tabular-nums whitespace-pre [&_.over]:text-red", className)}>
      <span ref={lufs} />{stacked ? "\n" : " · "}<span ref={tp} />
    </button>
  );
}
