// Voice notes in the Comments panel (../voice.ts): the Record button, the
// red line while recording, the take to listen to before sending, and the
// note in a comment or reply. The reviewer's phone page (../../review/Phone.tsx)
// uses the first three, and TakePlayer for posted notes.

import { useEffect, useMemo, useReducer, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Icon } from "../../ui/Icon";
import { cx, Push } from "../../ui/kit";
import type { Collab } from "../collab";
import { BARS, clock, VOICE_MAX_S, VoiceRecorder, type Voice } from "../voice";

/** A recorder for one comment box; the take is thrown away with the box. */
export function useRecorder(): VoiceRecorder {
  const [, bump] = useReducer((x: number) => x + 1, 0);
  const rec = useMemo(() => new VoiceRecorder(bump), []);
  useEffect(() => () => rec.discard(), [rec]);
  return rec;
}

/** Bars from digits (0-9) or levels (0..1); the first `played` share in blue. */
function Wave({ bars, played = 0, color }: { bars: number[]; played?: number; color?: string }) {
  return (
    <span className="wave flex-1 min-w-0 h-5 flex items-center gap-px overflow-hidden" aria-hidden="true">
      {bars.map((v, i) => (
        <span key={i} className={cx("flex-1 min-w-px rounded-[1px]", !color && (i / bars.length < played ? "bg-accent" : "bg-text2/70"))}
          style={{ height: `${Math.max(2, Math.round(v * 18))}px`, background: color }} />
      ))}
    </span>
  );
}
const digits = (w: string) => [...w].map((d) => Number(d) / 9);
const bar = "voice flex items-center gap-2 h-8 px-1.5 rounded-[2px] bg-ctl/60 text-[11px] tabular-nums";
const roundBtn = "size-6 flex-none grid place-items-center rounded-[2px] border-0 outline-none data-focus-visible:outline-2 data-focus-visible:outline-accent/55";

/** Record, Stop, Record Again, by where the take is. */
export function RecordButton({ rec, disabled, big }: { rec: VoiceRecorder; disabled?: boolean; big?: boolean }) {
  const size = big ? "!h-11" : undefined;
  if (rec.state === "recording") return <Push small={!big} className={size} data-voice-stop onPress={() => rec.stop()}><Icon name="stopSm" className="text-red" />Stop</Push>;
  return (
    <Push small={!big} className={size} data-voice-record isDisabled={disabled || rec.state === "asking"} onPress={() => void rec.start()}>
      <Icon name="mic" />{rec.state === "asking" ? "Allow the Mic…" : rec.state === "done" ? "Record Again" : "Record"}
    </Push>
  );
}

/** The red line while recording, then the take to play back or remove (✕); and the mic error, if any. */
export function TakeBar({ rec }: { rec: VoiceRecorder }) {
  if (rec.error) return <p data-voice-error className="m-0 text-[11px] text-red">{rec.error}</p>;
  if (rec.state === "recording") {
    const live = rec.levels.slice(-BARS);
    return (
      <div data-voice-recording className={cx(bar, "bg-red/15 shadow-[inset_0_0_0_1px_var(--color-red)]")}>
        <span className="size-2 flex-none ml-1 rounded-full bg-red animate-pulse" />
        <Wave bars={[...Array(BARS - live.length).fill(0), ...live]} color="var(--color-red)" />
        <span className="flex-none text-text">{clock(rec.secs)} / {clock(VOICE_MAX_S)}</span>
      </div>
    );
  }
  if (rec.state !== "done" || !rec.take) return null;
  return <TakePlayer key={rec.take.url} url={rec.take.url} secs={rec.take.secs} wave={rec.take.wave} onRemove={() => rec.discard()} />;
}

/** A note at a URL: the take before it's sent (with ✕), or a posted one on the phone page (`onPlay` pauses the mix). */
export function TakePlayer({ url, secs, wave, onRemove, onPlay }: { url: string; secs: number; wave: string; onRemove?: () => void; onPlay?: () => void }) {
  const audio = useRef<HTMLAudioElement | null>(null);
  const [t, setT] = useState(0);
  const [on, setOn] = useState(false);
  useEffect(() => {
    const a = new Audio(url);
    audio.current = a;
    let timer = 0;
    a.onplay = () => { setOn(true); onPlay?.(); timer = window.setInterval(() => setT(a.currentTime), 50); };
    a.onpause = () => { setOn(false); clearInterval(timer); setT(a.ended ? 0 : a.currentTime); };
    return () => { clearInterval(timer); a.pause(); };
  }, [url]);
  const toggle = () => { const a = audio.current; if (a) void (a.paused ? a.play() : a.pause()); };
  return (
    <div data-voice-take={onRemove ? "" : undefined} data-voice-note={onRemove ? undefined : url} className={bar}>
      <PlayButton on={on} onPress={toggle} label={on ? "Pause the voice note" : "Play the voice note"} />
      <Wave bars={digits(wave)} played={t / secs} />
      <span className="flex-none text-text">{on || t > 0 ? `${clock(t)} / ${clock(secs)}` : clock(secs)}</span>
      {onRemove && <Button data-voice-remove aria-label="Remove the voice note" className="size-5 flex-none grid place-items-center text-text2 outline-none" onPress={onRemove}><Icon name="clear" /></Button>}
    </div>
  );
}

function PlayButton({ on, onPress, label }: { on: boolean; onPress: () => void; label: string }) {
  return (
    <Button aria-label={label} className={cx(roundBtn, "bg-accent text-white")} onPress={onPress}>
      <Icon name={on ? "pauseSm" : "playSm"} />
    </Button>
  );
}

/** A posted note: play pauses the song; the line fills blue as it plays. */
export function VoiceNote({ c, v, k }: { c: Collab; v: Voice; k: string }) {
  useSignal(c.voiceSig);
  const p = c.playing?.key === k ? c.playing : null;
  const on = !!p && c.voiceOn();
  return (
    <div data-voice-note={k} className={cx(bar, "mt-1")}>
      <PlayButton on={on} onPress={() => void c.playVoice(k, v)} label={on ? "Pause the voice note" : "Play the voice note"} />
      <Wave bars={digits(v.w)} played={p ? p.t / v.s : 0} />
      <span className="flex-none text-text pr-1">{p ? `${clock(p.t)} / ${clock(v.s)}` : clock(v.s)}</span>
    </div>
  );
}
