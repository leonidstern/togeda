// A reviewer's link on a phone (Leo 2026-10-28, "Review mode, with
// defaults": the lighter phone layout). The same page as on a computer, laid
// out for a thumb: the picture on top, the mix as the scrub bar with the
// comment pins, the comments under it and the buttons at the bottom. The
// mix plays in the browser's own <audio> (not shown: our buttons drive it),
// so a 20 minute mix needs no decoded copy in memory, and the timeline
// renderer isn't loaded. Comments and replies can be voice notes, as on a
// computer (../arrange/voice.ts).
//
// A song with no picture gets this page on a computer too (Leo 2026-11-08,
// song and album reviews, option 1), laid out wide: the cover and name, one
// big waveform with the song's sections under it, and the comments beside
// it. The project page in review mode stays for picture work.

import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Button } from "react-aria-components";
import { ago, ApiError } from "../account";
import { personColor } from "../palette";
import { Icon } from "../ui/Icon";
import { Avatar, cx, fieldClass, Push } from "../ui/kit";
import { leaveVoice, RecordButton, TakeBar, TakePlayer, useRecorder } from "../arrange/ui/VoiceNote";
import { AskHost } from "../ui/ask";
import { clock, type VoiceRecorder } from "../arrange/voice";
import { Ended } from "../ui/Ended";
import { Scrub } from "./mixView";
import { ReviewPins, type Spot } from "./Pins";
import { coverSrc, fmtTime, loadReview, mediaSrc, newerUrl, peaksOf, postComment, reviewTitle, sectionAt, sectionsOf, sendVoice, whereIn, type ReviewComment, type ReviewView } from "./data";

const MEDIA = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";
const POLL_MS = 20_000;
const small = "text-fg-2 text-sm";
// 16 px: smaller text makes iOS zoom in on focus.
const textarea = cx(fieldClass.replace("h-ctl ", ""), "w-full min-h-[44px] resize-none px-2.5 py-2 leading-[1.35] text-[16px]");

type Thread = ReviewComment & { replies: ReviewComment[]; n: number };
type Note = NonNullable<ReviewComment["voice"]>;
/** Plays a posted voice note from the media store; the mix pauses. */
type Voices = { src: (v: Note) => string | null; pauseMix: () => void };

/** Posts with the take's voice note uploaded first; the take goes once it's in. */
async function withVoice(token: string, rec: VoiceRecorder, post: (voice: Note | null) => Promise<void>) {
  const voice = rec.state === "done" && rec.take ? await sendVoice(token, rec.take) : null;
  await post(voice);
  rec.discard();
}


/** `wide`: the computer's layout for a song (no picture), with the comments beside the waveform. */
export function Phone({ token, initial, wide = false, autoPlay = false, onEnded, back }: {
  token: string; initial: ReviewView; wide?: boolean;
  /** On an album: play as soon as the mix can, and say when it ends (the album plays on after the gap). */
  autoPlay?: boolean; onEnded?: () => void;
  /** On an album, on a phone: back to the album's songs. */
  back?: { label: string; go: () => void };
}) {
  const [r, setR] = useState(initial);
  const audio = useRef<HTMLAudioElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [open, setOpen] = useState<string | null>(null);
  const [draft, setDraft] = useState<{ at: number; body: string; spot?: Spot } | null>(null);
  const [pinning, setPinning] = useState(false);
  const [aspect, setAspect] = useState(16 / 9);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const rec = useRecorder("draft", "for the new comment");
  const peaks = useMemo(() => peaksOf(initial), [initial]);
  const sections = useMemo(() => sectionsOf(r), [r]);
  const info = r.info ?? {};
  const at = Number(info.videoAt ?? 0);

  const threads: Thread[] = useMemo(() => {
    const top = r.comments.filter((c) => !c.parent).sort((a, b) => (a.at ?? -1) - (b.at ?? -1) || a.created - b.created);
    return top.map((c, i) => ({ ...c, n: i + 1, replies: r.comments.filter((x) => x.parent === c.id) }));
  }, [r]);

  const [ended, setEnded] = useState("");
  // The media tokens stay until they're near their end: a new src would reload the mix and lose the place.
  const [media, setMedia] = useState(initial.media);
  const resume = useRef<{ t: number; play: boolean } | null>(null);
  const refresh = async () => {
    try {
      const x = await loadReview(token, true);
      if ("expired" in x) { audio.current?.pause(); setEnded(`This review link has ended. Ask ${x.by || "the person who sent it"} for a new one.`); return; }
      setR(x);
      setMedia((m) => {
        if (m.expires * 1000 - Date.now() > 10 * 60_000 || x.media.expires <= m.expires) return m;
        const a = audio.current;
        if (a) resume.current = { t: a.currentTime, play: !a.paused };
        return x.media;
      });
    } catch { /* next poll */ }
  };
  useEffect(() => {
    const t = setInterval(() => { if (document.visibilityState === "visible") void refresh(); }, POLL_MS);
    return () => clearInterval(t);
  }, []);

  // The picture follows the mix: the mix is the clock.
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const a = audio.current, v = video.current;
      if (a) {
        setTime(a.currentTime);
        if (v) {
          const want = a.currentTime - at;
          if (want < 0 || want > (v.duration || Infinity)) { if (!v.paused) v.pause(); }
          else {
            if (Math.abs(v.currentTime - want) > (a.paused ? 0.02 : 0.15)) v.currentTime = want;
            if (!a.paused && v.paused) void v.play().catch(() => {});
            if (a.paused && !v.paused) v.pause();
          }
        }
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [at]);

  const seek = (s: number) => { const a = audio.current; if (a) { a.currentTime = Math.max(0, Math.min(r.duration, s)); setTime(a.currentTime); } };
  const toggle = () => { const a = audio.current; if (!a) return; if (a.paused) void a.play().catch(() => setProblem("The mix didn't start. Tap Play again.")); else a.pause(); };
  const pause = () => audio.current?.pause();
  // A voice note recording in the open thread's reply box: leaving it asks first (leaveVoice). The open thread shows twice, on top and in the list.
  const inOpen = (o: string) => o === "top" || o === `t:${open}`;
  const go = (t: Thread) => void leaveVoice(() => {
    setOpen(t.id);
    if (t.at !== null) seek(t.at);
    // Wide: the list is beside the waveform, so bring the thread into view there.
    if (wide) requestAnimationFrame(() => document.querySelector(`[data-review-thread="${t.id}"]`)?.scrollIntoView({ block: "nearest" }));
  }, (o) => t.id !== open && inOpen(o));
  const close = () => void leaveVoice(() => setOpen(null), inOpen);
  const near = threads.findIndex((t) => (t.at ?? 0) > time + 0.05);
  const prev = [...threads].reverse().find((t) => (t.at ?? 0) < time - 0.5);
  const next = near >= 0 ? threads[near] : undefined;
  const current = threads.find((t) => t.id === open) ?? null;

  const run = async (what: () => Promise<void>, fail: string) => {
    setBusy(true);
    setProblem("");
    try { await what(); await refresh(); } catch (e) {
      if (e instanceof ApiError && e.status === 410) await refresh(); // the link was turned off: say so
      else setProblem(e instanceof ApiError && e.status === 429 ? "That's a lot of comments at once. Wait a minute, then send it again." : fail);
    } finally { setBusy(false); }
  };
  const hasTake = rec.state === "done" && !!rec.take;
  const send = () => {
    const d = draft;
    if (!d || (!d.body.trim() && !hasTake) || rec.state === "recording") return;
    void run(async () => {
      await withVoice(token, rec, (voice) => postComment(token, { at: d.at, body: d.body.trim(), voice, ...(d.spot ? { spot: d.spot } : {}) }));
      setDraft(null);
    }, "Couldn't send the comment. Check your connection and try again.");
  };
  const voices: Voices = {
    src: (v) => (r.media.voices?.[v.h] ? mediaSrc(MEDIA, v.h, r.media.voices[v.h]) : null),
    pauseMix: () => audio.current?.pause(),
  };
  const started = useRef(false);
  const startComment = () => void leaveVoice(() => { pause(); setPinning(false); setDraft({ at: time, body: "" }); }, (o) => o === "top");
  // Pin: the next click or drag on the picture starts the comment on that spot (a computer, with a picture).
  const placePin = (spot: Spot) => void leaveVoice(() => { pause(); setPinning(false); setDraft({ at: time, body: "", spot }); }, (o) => o === "top");
  const fps = Number((info.videoRate as [number, boolean] | undefined)?.[0]) || 24;
  const cuts = Array.isArray(info.videoCuts) ? (info.videoCuts as unknown[]).filter((x): x is number => typeof x === "number") : [];
  const shotOf = (t: number) => cuts.filter((x) => x <= t - at).length;
  const hasPic = !!(r.picture && media.picture);
  // On a computer: Space plays and stops, C comments at the playhead (as on the project page).
  const keys = useRef({ toggle, startComment });
  keys.current = { toggle, startComment };
  useEffect(() => {
    if (!wide) return;
    const down = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement;
      if (e.metaKey || e.ctrlKey || e.altKey || el.closest("input, textarea, [contenteditable]")) return;
      if (e.key === " ") { e.preventDefault(); keys.current.toggle(); }
      else if (e.key === "c" || e.key === "C") { e.preventDefault(); keys.current.startComment(); }
      else if (e.key === "Escape") setPinning(false);
    };
    addEventListener("keydown", down);
    return () => removeEventListener("keydown", down);
  }, [wide]);

  const audioEl = (
    <audio ref={audio} src={mediaSrc(MEDIA, r.mix, media.mix)} preload="auto" crossOrigin="anonymous"
      onLoadedMetadata={(e) => {
        const x = resume.current;
        resume.current = null;
        if (x) { e.currentTarget.currentTime = x.t; if (x.play) void e.currentTarget.play().catch(() => {}); }
        else if (autoPlay && !started.current) { started.current = true; void e.currentTarget.play().catch(() => {}); }
      }}
      onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => { setPlaying(false); onEnded?.(); }} />
  );
  const draftBox = draft && (
    <div className={cx("p-3 rounded-2 bg-fill-2 flex flex-col gap-2", !wide && "mx-3 mt-2")}>
      <div className={small}>At {whereIn(r, draft.at)}{draft.spot ? (draft.spot.w || draft.spot.h ? " · box on the picture" : " · spot on the picture") : ""}</div>
      <TakeBar rec={rec} />
      <textarea id="review-draft" className={textarea} rows={rec.state === "idle" ? 3 : 1} autoFocus maxLength={4000}
        placeholder={rec.state === "idle" ? "What should change here? Or record it." : "Add a line (optional)…"}
        value={draft.body} onChange={(e) => setDraft({ ...draft, body: e.target.value })}
        onKeyDown={(e) => { if (wide && e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); send(); } }} />
      <div className="flex gap-2">
        <RecordButton rec={rec} big={!wide} disabled={busy} />
        <span className="flex-1" />
        <Push touch={!wide} onPress={() => void leaveVoice(() => { rec.discard(); setDraft(null); setProblem(""); }, (o) => o === "draft")}>Cancel</Push>
        <Push touch={!wide} primary id="review-send" isDisabled={busy || rec.state === "recording" || (!draft.body.trim() && !hasTake)} onPress={send}>
          {busy ? "Sending…" : "Comment"}</Push>
      </div>
    </div>
  );
  const commentButtons = (
    <div className={cx("flex gap-2", !wide && "px-3 pt-2")}>
      <Push touch={!wide} className={wide ? "" : "flex-1"} isDisabled={!prev} onPress={() => prev && go(prev)}>Previous</Push>
      <Push touch={!wide} primary id="review-comment" className={wide ? "" : "flex-1"} onPress={startComment}>+ Comment</Push>
      <Push touch={!wide} className={wide ? "" : "flex-1"} isDisabled={!next} onPress={() => next && go(next)}>Next</Push>
    </div>
  );
  const list = (
    <>
      <h2 className="m-0 px-1 text-base font-medium text-fg-2">Comments{threads.length ? ` (${threads.length})` : ""}</h2>
      {threads.map((t) => <ThreadCard key={t.id} t={t} r={r} token={token} voices={voices} touch={!wide} open={open === t.id} onToggle={() => (open === t.id ? close() : go(t))} onDone={refresh} />)}
      {!threads.length && <p className={cx(small, "px-1")}>No comments yet. Play the mix and {wide ? "click" : "tap"} + Comment where something should change.</p>}
    </>
  );
  const here = sectionAt(sections, time);

  if (ended) return <Ended text={ended} />;
  if (wide) return (
    <div id="review-song" className="h-full flex flex-col bg-page text-fg text-base select-text">
      <header id="toolbar" className="h-toolbar flex-none flex items-center gap-2 px-3 bg-fill-2 border-b border-edge">
        <Button id="review-play" aria-label={playing ? "Pause" : "Play"} onPress={toggle}
          className="h-ctl w-10 flex-none border-0 rounded-2 bg-fill-2 text-fg grid place-items-center hover:brightness-110"><Icon name={playing ? "pause" : "play"} /></Button>
        <span id="review-time" className="h-ctl px-2 rounded-2 bg-sunk inline-flex items-center text-title tabular-nums">{fmtTime(r, time)}</span>
        <span id="review-section" className="min-w-[120px] text-sm text-fg-2">{here}</span>
        {hasPic && (
          <Button id="review-pin" aria-pressed={pinning} onPress={() => setPinning((p) => !p)}
            className={cx("h-ctl px-2.5 rounded-2 border-0 text-base", pinning ? "bg-accent text-white" : "bg-fill-2 text-fg hover:brightness-110")}>Pin</Button>
        )}
        {pinning && <span className={small}>Click a spot on the picture, or drag a box over it. Esc cancels.</span>}
        <span className="flex-1" />
        <span className={small}>for {r.me.name} · Your comments go to {r.by || "the team"}</span>
      </header>
      {audioEl}
      <div className="flex-1 min-h-0 flex">
        <main className="flex-1 min-w-0 overflow-y-auto px-8 py-6 flex flex-col gap-4">
          {hasPic && (
            <div className="relative flex-none bg-black w-full h-[min(52vh,calc((100vw-340px-64px)*9/16))]">
              <video ref={video} id="review-video" className="absolute inset-0 w-full h-full object-contain" src={mediaSrc(MEDIA, r.picture!, media.picture!)} muted playsInline preload="auto" crossOrigin="anonymous"
                onLoadedMetadata={(e) => { const v = e.currentTarget; if (v.videoWidth && v.videoHeight) setAspect(v.videoWidth / v.videoHeight); }} />
              <ReviewPins aspect={aspect} threads={threads} time={time} fps={fps} shotOf={shotOf} open={open}
                draft={draft?.spot ? { at: draft.at, spot: draft.spot } : null} pinning={pinning} playing={playing}
                onPlace={placePin} onOpen={(id) => { const t = threads.find((x) => x.id === id); if (t) go(t); }} />
            </div>
          )}
          <div className="flex items-center gap-4">
            {r.cover && <img id="review-cover" src={coverSrc(token)} crossOrigin="anonymous" alt="" className="size-24 flex-none rounded-2 object-cover bg-sunk" />}
            <div className="min-w-0">
              {/* The song's name first, as a music player shows it; the version under it. */}
              <h1 id="review-title" className="m-0 text-display font-medium [overflow-wrap:anywhere]">{r.project}</h1>
              <div className={small}>{reviewTitle(r)} · Sent by {r.by || "the team"} · {clock(r.duration)}</div>
            </div>
          </div>
          {r.newer && <a id="review-newer" className="text-accent no-underline" href={newerUrl(r) ?? ""}>A newer version is here: v{r.newer.n}. Open it</a>}
          <div>
            <Scrub duration={r.duration} peaks={peaks} time={time} threads={threads} open={open} onSeek={seek} onPin={go} sections={sections} height={hasPic ? 72 : 112} />
            <div className="flex items-center justify-between pt-1 text-sm text-fg-3 tabular-nums">
              <span>{fmtTime(r, 0)}</span><span>{fmtTime(r, r.duration)}</span>
            </div>
          </div>
          {draft ? draftBox : commentButtons}
          {problem && <p role="alert" className="m-0 text-base text-danger">{problem}</p>}
          <p className="m-0 text-xs text-fg-3">Space plays and stops. C comments at the playhead.{hasPic ? " Pin comments on a spot of the picture." : ""} Click the waveform to move.</p>
        </main>
        <aside id="review-comments" className="w-[340px] flex-none bg-fill-2 border-l border-edge overflow-y-auto px-3 pt-3 pb-4 flex flex-col gap-2">
          {list}
        </aside>
      </div>
      <AskHost />
    </div>
  );
  return (
    <div id="review-phone" className="h-full flex flex-col bg-page text-fg text-[14px] select-text">
      <header className="flex-none px-4 pt-[max(10px,env(safe-area-inset-top))] pb-2 bg-fill-2 border-b border-edge flex flex-col">
        {back && <Button id="review-back" onPress={back.go} className="self-start -ml-1 mb-1 h-ctl px-1 border-0 rounded-2 bg-transparent text-accent text-base">‹ {back.label}</Button>}
        <div className="flex items-center gap-3">
          {r.cover && <img id="review-cover" src={coverSrc(token)} crossOrigin="anonymous" alt="" className="size-11 flex-none rounded-2 object-cover bg-sunk" />}
          <div className="flex-1 min-w-0">
            <div className={small}>{r.project}</div>
            <div className="flex items-baseline gap-2">
              <b id="review-title" className="font-medium text-title">{reviewTitle(r)}</b>
              <span className="flex-1" />
              <span className={small}>for {r.me.name}</span>
            </div>
          </div>
        </div>
        {r.newer && <a id="review-newer" className="block mt-1 text-accent text-base no-underline" href={newerUrl(r) ?? ""}>A newer version is here: v{r.newer.n}. Open it</a>}
      </header>
      {audioEl}
      <div className="flex-1 min-h-0 overflow-y-auto">
        {r.picture && media.picture && (
          <div className="bg-black aspect-video w-full">
            <video ref={video} id="review-video" className="w-full h-full object-contain" src={mediaSrc(MEDIA, r.picture, media.picture)} muted playsInline preload="auto" crossOrigin="anonymous" />
          </div>
        )}
        <Scrub duration={r.duration} peaks={peaks} time={time} threads={threads} open={open} onSeek={seek} onPin={go} sections={sections} height={56} />
        <div className="flex items-center justify-between px-4 pt-1 tabular-nums">
          <span id="review-time" className="font-medium">{fmtTime(r, time)}{here && <span className="font-normal text-fg-2"> · {here}</span>}</span>
          <span className={small}>{fmtTime(r, r.duration)}</span>
        </div>
        {current && !draft && <ThreadCard key={current.id} top t={current} r={r} token={token} voices={voices} touch open onToggle={close} onDone={refresh} />}
        {draft ? draftBox : commentButtons}
        {problem && <p role="alert" className="mx-4 my-2 text-base text-danger">{problem}</p>}
        <div className="px-3 pt-3 pb-4 flex flex-col gap-2">
          {list}
        </div>
      </div>
      <footer className="flex-none flex items-center gap-2 px-3 pt-2 pb-[max(10px,env(safe-area-inset-bottom))] bg-fill-2 border-t border-edge">
        <Button id="review-play" aria-label={playing ? "Pause" : "Play"} onPress={toggle}
          className="size-11 flex-none border-0 rounded-2 bg-fill-3 text-fg grid place-items-center"><Icon name={playing ? "pause" : "play"} size={20} /></Button>
        <span className={cx(small, "flex-1 text-right")}>Your comments go to {r.by || "the team"}</span>
      </footer>
      <AskHost />
    </div>
  );
}

function ThreadCard({ t, r, token, voices, open, top, touch, onToggle, onDone }: {
  t: Thread; r: ReviewView; token: string; voices: Voices; open: boolean; onToggle: () => void; onDone: () => Promise<void>;
  /** The phone's big buttons; a computer's are the usual size. */
  touch: boolean;
  /** The open thread's card above the list. */
  top?: boolean;
}) {
  const [reply, setReply] = useState("");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState("");
  const rec = useRecorder(top ? "top" : `t:${t.id}`, `on comment ${t.n}`, open);
  const hasTake = rec.state === "done" && !!rec.take;
  const send = async () => {
    if ((!reply.trim() && !hasTake) || rec.state === "recording") return;
    setBusy(true);
    setFailed("");
    try {
      await withVoice(token, rec, (voice) => postComment(token, { at: null, body: reply.trim(), parent: t.id, voice }));
      setReply("");
      await onDone();
    } catch { setFailed("Couldn't send the reply. Check your connection and try again."); } finally { setBusy(false); } // the reply stays typed
  };
  return (
    <div data-review-thread={t.id} className={cx("touch-manipulation select-none rounded-2 bg-fill-2 px-3 py-2.5 flex flex-col gap-1.5", open ? "shadow-[inset_0_0_0_1px_rgba(255,255,255,0.22)]" : "shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]", t.done && "opacity-70")}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("button, textarea, a")) onToggle(); }}>
      <div className={cx("flex items-center gap-1.5", small)}>
        <span className="min-w-5 h-5 rounded-2 grid place-items-center text-xs font-medium text-page" style={{ background: personColor(t.name) }}>{t.n}</span>
        {t.at !== null ? whereIn(r, t.at) : "General"}
        {t.done && <span>· Done</span>}
      </div>
      <Message name={t.name} at={t.created} body={t.body} voice={t.voice} voices={voices} />
      {open ? t.replies.map((x) => <Message key={x.id} name={x.name} at={x.created} body={x.body} team={x.team} voice={x.voice} voices={voices} />)
        : t.replies.length > 0 && <div className="text-sm text-accent pl-7">{t.replies.length} repl{t.replies.length === 1 ? "y" : "ies"}</div>}
      {open && (
        <div className="flex flex-col gap-1.5">
          <TakeBar rec={rec} />
          <textarea className={textarea} rows={1} placeholder={rec.state === "idle" ? "Reply…" : "Add a line (optional)…"} maxLength={4000} value={reply} onChange={(e) => setReply(e.target.value)} />
          <div className="flex gap-1.5">
            <RecordButton rec={rec} big={touch} disabled={busy} />
            <span className="flex-1" />
            <Push touch={touch} primary data-review-reply={t.id} isDisabled={busy || rec.state === "recording" || (!reply.trim() && !hasTake)} onPress={() => void send()}>
              {busy ? "Sending…" : "Reply"}</Push>
          </div>
          {failed && <p role="alert" className="m-0 text-base text-danger">{failed}</p>}
        </div>
      )}
    </div>
  );
}

function Message({ name, at, body, team, voice, voices, children }: {
  name: string; at: number; body: string; team?: boolean; voice?: Note | null; voices: Voices; children?: ReactNode;
}) {
  const src = voice ? voices.src(voice) : null;
  return (
    <div className="flex gap-2">
      <Avatar name={name} color={personColor(name)} size={20} />
      <div className="flex-1 min-w-0">
        <div className="flex items-baseline gap-1.5"><b className="font-medium">{name}</b><small className={small}>{team ? "Team · " : ""}{ago(at * 1000)}</small></div>
        {voice && src && <div className="mt-1"><TakePlayer url={src} secs={voice.s} wave={voice.w} onPlay={voices.pauseMix} /></div>}
        {body && <p className="mt-0.5 mb-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{body}</p>}
        {children}
      </div>
    </div>
  );
}
