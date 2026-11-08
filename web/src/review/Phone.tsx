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
import { Avatar, cx, Faces, fieldClass, Push } from "../ui/kit";
import { leaveVoice, RecordButton, TakeBar, TakePlayer, useRecorder } from "../arrange/ui/VoiceNote";
import { AskHost } from "../ui/ask";
import type { VoiceRecorder } from "../arrange/voice";
import { Ended } from "../ui/Ended";
import { coverSrc, fmtTime, like, loadReview, mediaSrc, newerUrl, peaksOf, postComment, reviewTitle, sectionAt, sectionsOf, sendVoice, whereIn, type ReviewComment, type ReviewView } from "./data";

const MEDIA = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";
const POLL_MS = 20_000;
const small = "text-text2 text-sm";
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

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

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
  const [draft, setDraft] = useState<{ at: number; body: string } | null>(null);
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
      await withVoice(token, rec, (voice) => postComment(token, { at: d.at, body: d.body.trim(), voice }));
      setDraft(null);
    }, "Couldn't send the comment. Check your connection and try again.");
  };
  const voices: Voices = {
    src: (v) => (r.media.voices?.[v.h] ? mediaSrc(MEDIA, v.h, r.media.voices[v.h]) : null),
    pauseMix: () => audio.current?.pause(),
  };
  const started = useRef(false);
  const startComment = () => void leaveVoice(() => { pause(); setDraft({ at: time, body: "" }); }, (o) => o === "top");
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
    <div className={cx("p-3 rounded-2 bg-panel flex flex-col gap-2", !wide && "mx-3 mt-2")}>
      <div className={small}>At {whereIn(r, draft.at)}</div>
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
      <h2 className="m-0 px-1 text-base font-medium text-text2">Comments{threads.length ? ` (${threads.length})` : ""}</h2>
      {threads.map((t) => <ThreadCard key={t.id} t={t} r={r} token={token} voices={voices} touch={!wide} open={open === t.id} onToggle={() => (open === t.id ? close() : go(t))} onDone={refresh} />)}
      {!threads.length && <p className={cx(small, "px-1")}>No comments yet. Play the mix and {wide ? "click" : "tap"} + Comment where something should change.</p>}
    </>
  );
  const here = sectionAt(sections, time);

  if (ended) return <Ended text={ended} />;
  if (wide) return (
    <div id="review-song" className="h-full flex flex-col bg-lane text-text text-base select-text">
      <header id="toolbar" className="h-toolbar flex-none flex items-center gap-2 px-3 bg-panel border-b border-line">
        <Button id="review-play" aria-label={playing ? "Pause" : "Play"} onPress={toggle}
          className="h-ctl w-10 flex-none border-0 rounded-2 bg-seg text-text grid place-items-center hover:brightness-110"><Icon name={playing ? "pause" : "play"} /></Button>
        <span id="review-time" className="h-ctl px-2 rounded-2 bg-well inline-flex items-center text-title tabular-nums">{fmtTime(r, time)}</span>
        <span id="review-section" className="min-w-[120px] text-sm text-text2">{here}</span>
        <span className="flex-1" />
        <span className={small}>for {r.me.name} · Your comments go to {r.by || "the team"}</span>
      </header>
      {audioEl}
      <div className="flex-1 min-h-0 flex">
        <main className="flex-1 min-w-0 overflow-y-auto px-8 py-6 flex flex-col gap-4">
          <div className="flex items-center gap-4">
            {r.cover && <img id="review-cover" src={coverSrc(token)} crossOrigin="anonymous" alt="" className="size-24 flex-none rounded-2 object-cover bg-well" />}
            <div className="min-w-0">
              {/* The song's name first, as a music player shows it; the version under it. */}
              <h1 id="review-title" className="m-0 text-display font-medium [overflow-wrap:anywhere]">{r.project}</h1>
              <div className={small}>{reviewTitle(r)} · Sent by {r.by || "the team"} · {clock(r.duration)}</div>
            </div>
          </div>
          {r.newer && <a id="review-newer" className="text-accent no-underline" href={newerUrl(r) ?? ""}>A newer version is here: v{r.newer.n}. Open it</a>}
          <div>
            <Scrub r={r} peaks={peaks} time={time} threads={threads} open={open} onSeek={seek} onPin={go} sections={sections} height={112} />
            <div className="flex items-center justify-between pt-1 text-sm text-text3 tabular-nums">
              <span>{fmtTime(r, 0)}</span><span>{fmtTime(r, r.duration)}</span>
            </div>
          </div>
          {draft ? draftBox : commentButtons}
          {problem && <p role="alert" className="m-0 text-base text-red">{problem}</p>}
          <p className="m-0 text-xs text-text3">Space plays and stops. C comments at the playhead. Click the waveform to move.</p>
        </main>
        <aside id="review-comments" className="w-[340px] flex-none bg-side border-l border-line overflow-y-auto px-3 pt-3 pb-4 flex flex-col gap-2">
          {list}
        </aside>
      </div>
      <AskHost />
    </div>
  );
  return (
    <div id="review-phone" className="h-full flex flex-col bg-lane text-text text-[14px] select-text">
      <header className="flex-none px-4 pt-[max(10px,env(safe-area-inset-top))] pb-2 bg-panel border-b border-line flex flex-col">
        {back && <Button id="review-back" onPress={back.go} className="self-start -ml-1 mb-1 h-ctl px-1 border-0 rounded-2 bg-transparent text-accent text-base">‹ {back.label}</Button>}
        <div className="flex items-center gap-3">
          {r.cover && <img id="review-cover" src={coverSrc(token)} crossOrigin="anonymous" alt="" className="size-11 flex-none rounded-2 object-cover bg-well" />}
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
        <Scrub r={r} peaks={peaks} time={time} threads={threads} open={open} onSeek={seek} onPin={go} sections={sections} height={56} />
        <div className="flex items-center justify-between px-4 pt-1 tabular-nums">
          <span id="review-time" className="font-medium">{fmtTime(r, time)}{here && <span className="font-normal text-text2"> · {here}</span>}</span>
          <span className={small}>{fmtTime(r, r.duration)}</span>
        </div>
        {current && !draft && <ThreadCard key={current.id} top t={current} r={r} token={token} voices={voices} touch open onToggle={close} onDone={refresh} />}
        {draft ? draftBox : commentButtons}
        {problem && <p role="alert" className="mx-4 my-2 text-base text-red">{problem}</p>}
        <div className="px-3 pt-3 pb-4 flex flex-col gap-2">
          {list}
        </div>
      </div>
      <footer className="flex-none flex items-center gap-2 px-3 pt-2 pb-[max(10px,env(safe-area-inset-bottom))] bg-panel border-t border-line">
        <Button id="review-play" aria-label={playing ? "Pause" : "Play"} onPress={toggle}
          className="size-11 flex-none border-0 rounded-2 bg-ctl text-text grid place-items-center"><Icon name={playing ? "pause" : "play"} size={20} /></Button>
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
  const thumb = async () => { await like(token, t.id).catch(() => {}); await onDone(); };
  // One tap opens or closes the thread; a double-tap gives a 👍 instead, so a
  // tap waits a moment to see whether a second one follows.
  const pending = useRef(0);
  const hold = useRef(0), held = useRef(false);
  const [who, setWho] = useState(false);
  const likers = t.likedBy.flatMap((id) => r.people.filter((p) => p.id === id));
  const tap = () => {
    if (pending.current) { clearTimeout(pending.current); pending.current = 0; void thumb(); return; }
    pending.current = window.setTimeout(() => { pending.current = 0; onToggle(); }, 300);
  };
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
    <div data-review-thread={t.id} className={cx("touch-manipulation select-none rounded-2 bg-panel px-3 py-2.5 flex flex-col gap-1.5", open ? "shadow-[inset_0_0_0_1px_rgba(255,255,255,0.22)]" : "shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]", t.done && "opacity-70")}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("button, textarea, a")) tap(); }}>
      <div className={cx("flex items-center gap-1.5", small)}>
        <span className="min-w-5 h-5 rounded-2 grid place-items-center text-xs font-medium text-ink" style={{ background: personColor(t.name) }}>{t.n}</span>
        {t.at !== null ? whereIn(r, t.at) : "General"}
        {t.done && <span>· Done</span>}
      </div>
      <Message name={t.name} at={t.created} body={t.body} voice={t.voice} voices={voices}>
        {/* On the message, as Telegram's reactions (Leo 2026-10-28): double-tap the comment, or tap the 👍. */}
        {/* With who: their avatar icons on the chip; their names in words when the thread is open, or on a long press. */}
        {(t.likes > 0 || open) && (
          <div className="mt-1 flex items-center gap-2 flex-wrap">
            <Button data-review-like={t.id} aria-pressed={t.liked} aria-label={t.liked ? "Take back your thumbs up" : "Thumbs up"}
              onPress={() => { if (held.current) { held.current = false; return; } void thumb(); }}
              onPressStart={() => { clearTimeout(hold.current); hold.current = window.setTimeout(() => { held.current = true; setWho((w) => !w); }, 500); }}
              onPressEnd={() => clearTimeout(hold.current)}
              className={cx("h-6 pl-1.5 pr-1 border-0 rounded-2 text-sm inline-flex items-center gap-1.5 [-webkit-touch-callout:none]", t.liked ? "bg-accent/35 text-text shadow-[inset_0_0_0_1px_var(--color-accent)]" : "bg-ctl text-text2")}>
              <Icon name="thumb" />{likers.length > 0 && <Faces people={likers.map((p) => ({ name: p.name, color: personColor(p.name) }))} ring={t.liked ? "color-mix(in srgb, var(--color-accent) 30%, var(--color-ctl))" : "var(--color-ctl)"} />}
            </Button>
            {(open || who) && likers.length > 0 && <span data-review-likers className={small}>{likers.map((p) => (p.id === r.me.id ? "You" : p.name)).join(", ")}</span>}
          </div>
        )}
      </Message>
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
          {failed && <p role="alert" className="m-0 text-base text-red">{failed}</p>}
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

/** The mix as a scrub bar: its waveform, the comment pins above it and the playhead. Drag or tap to move. */
function Scrub({ r, peaks, time, threads, open, onSeek, onPin, sections, height: H }: {
  r: ReviewView; peaks: Float32Array; time: number; threads: Thread[]; open: string | null; onSeek: (s: number) => void; onPin: (t: Thread) => void;
  /** The song's sections, named under the waveform. */
  sections: { s: number; name: string }[];
  height: number;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    const c = canvas.current;
    if (!c || !w) return;
    const dpr = devicePixelRatio || 1;
    c.width = Math.round(w * dpr); c.height = Math.round(H * dpr);
    const g = c.getContext("2d")!;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, w, H);
    const css = getComputedStyle(document.documentElement);
    const played = time / r.duration;
    for (let x = 0; x < w; x += 2) {
      const i0 = Math.floor((x / w) * peaks.length), i1 = Math.max(i0 + 1, Math.floor(((x + 2) / w) * peaks.length));
      let v = 0;
      for (let i = i0; i < i1 && i < peaks.length; i++) v = Math.max(v, peaks[i]);
      const h = Math.max(1, v * (H - 6));
      g.fillStyle = x / w < played ? css.getPropertyValue("--color-track-7") : css.getPropertyValue("--color-sel");
      g.fillRect(x, (H - h) / 2, 1.5, h);
    }
  }, [w, time, peaks, r.duration, H]);
  const toTime = (clientX: number) => {
    const rect = box.current!.getBoundingClientRect();
    return ((clientX - rect.left) / rect.width) * r.duration;
  };
  return (
    <div className={H > 60 ? "pt-6" : "px-4 pt-6 pb-1"}>
      <div ref={box} id="review-scrub" className="relative touch-none" style={{ height: H }}
        onPointerDown={(e) => { (e.target as HTMLElement).setPointerCapture(e.pointerId); onSeek(toTime(e.clientX)); }}
        onPointerMove={(e) => { if (e.buttons) onSeek(toTime(e.clientX)); }}>
        <canvas ref={canvas} className="block w-full" style={{ height: H }} />
        <span className="absolute top-0 bottom-0 w-[2px] -ml-px bg-white pointer-events-none" style={{ left: `${(time / r.duration) * 100}%` }} />
        {threads.filter((t) => t.at !== null && !t.done).map((t) => (
          <Button key={t.id} data-pin={t.id} aria-label={`Comment ${t.n} by ${t.name}`} onPress={() => onPin(t)}
            className={cx("absolute -top-6 -translate-x-1/2 min-w-[22px] h-ctl-sm px-1 border-0 rounded-[11px_11px_11px_2px] text-ink text-xs font-medium shadow-[0_1px_3px_rgba(0,0,0,0.5)]",
              open === t.id && "outline-2 outline-solid outline-white")}
            style={{ left: `${((t.at ?? 0) / r.duration) * 100}%`, background: personColor(t.name) }}>{t.n}</Button>
        ))}
      </div>
      {sections.length > 0 && (
        // Each name gets its section's width, on up to two lines; one too narrow for a word shows only its line.
        <div id="review-sections" className="relative h-[30px] mt-1 overflow-hidden">
          {sections.map((x, i) => {
            const a = x.s / r.duration, b = (sections[i + 1]?.s ?? r.duration) / r.duration;
            return (
              <span key={i} data-section={x.name} className="absolute top-0 h-full pl-1 border-l border-sel text-micro leading-[13px] text-text2 overflow-hidden break-words"
                style={{ left: `${a * 100}%`, width: `${(b - a) * 100}%` }}>{(b - a) * w >= 28 ? x.name : ""}</span>
            );
          })}
        </div>
      )}
    </div>
  );
}
