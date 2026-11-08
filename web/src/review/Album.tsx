// An album reviewer's link, /a/<album-name>/<code> (Leo 2026-11-08, song and
// album reviews, options 7, 10, 11): several songs in order, each the mix
// sent from its project, played straight through with the gap the sender set
// after each one. A song opens in the song page (./Phone.tsx), read through
// this person's own link for it, so a comment on a song goes to that song's
// project like any review comment. Album comments (the running order, one
// song quieter than the rest) aren't tied to a song or a time.
//
// On a computer the songs are in a column on the left with the song page
// beside them; on a phone the songs are a list and a song opens full screen
// with "‹ <album>" to go back.

import { useEffect, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { ago, ApiError } from "../account";
import { personColor } from "../palette";
import { Icon } from "../ui/Icon";
import { Avatar, cx, fieldClass, Push, Seg, segItemSm, segOn } from "../ui/kit";
import { Ended } from "../ui/Ended";
import { Phone } from "./Phone";
import { albumCoverSrc, loadAlbum, loadReview, postAlbumComment, type AlbumView, type ReviewView } from "./data";

const POLL_MS = 20_000;
const small = "text-text2 text-sm";
const textarea = cx(fieldClass.replace("h-ctl ", ""), "w-full min-h-[44px] resize-none px-2.5 py-2 leading-[1.35] text-[16px]");
const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
const gapText = (g: number) => (g > 0 ? `${g % 1 ? g.toFixed(1) : g} s gap` : "Runs into the next song");

export function Album({ code, initial, wide }: { code: string; initial: AlbumView; wide: boolean }) {
  const [a, setA] = useState(initial);
  const [ended, setEnded] = useState("");
  // The song open: on a computer the first one to start; on a phone the list until one is tapped.
  const [at, setAt] = useState<number | null>(wide ? firstPlayable(initial) : null);
  const [auto, setAuto] = useState(false);
  const [songs, setSongs] = useState<Map<number, ReviewView | "ended">>(new Map());
  const [tab, setTab] = useState<"songs" | "comments">("songs");
  const gapTimer = useRef(0);

  const refresh = async () => {
    try {
      const x = await loadAlbum(code, true);
      if ("expired" in x) setEnded(`This album link has ended. Ask ${x.by || "the person who sent it"} for a new one.`);
      else setA(x);
    } catch { /* next poll */ }
  };
  useEffect(() => {
    const t = setInterval(() => { if (document.visibilityState === "visible") void refresh(); }, POLL_MS);
    return () => clearInterval(t);
  }, []);

  // Each song is read once, through this person's own link for it.
  useEffect(() => {
    if (at === null || songs.has(at)) return;
    const token = a.songs[at]?.token;
    if (!token) return;
    void loadReview(token).then((r) => setSongs((m) => new Map(m).set(at, "expired" in r ? "ended" : r)))
      .catch(() => setSongs((m) => new Map(m).set(at, "ended")));
  }, [at]);

  const open = (i: number, play: boolean) => {
    clearTimeout(gapTimer.current);
    setAuto(play);
    setAt(i);
  };
  // The album plays on: the gap the sender set, then the next song that still has a link.
  const ended_ = (i: number) => {
    const next = a.songs.findIndex((s, j) => j > i && !!s.token);
    if (next < 0) return;
    gapTimer.current = window.setTimeout(() => open(next, true), Math.round(a.songs[i].gap * 1000));
  };
  useEffect(() => () => clearTimeout(gapTimer.current), []);

  const total = a.songs.reduce((t, s, i) => t + s.duration + (i < a.songs.length - 1 ? s.gap : 0), 0);
  const facts = `${a.songs.length} song${a.songs.length === 1 ? "" : "s"} · ${clock(total)}`;
  const threads = a.comments.filter((c) => !c.parent);
  if (ended) return <Ended text={ended} />;

  const list = (
    <div id="album-songs" className="flex flex-col">
      {a.songs.map((s, i) => (
        <div key={i}>
          <Button data-album-song={i} isDisabled={!s.token} onPress={() => open(i, !wide || at !== i)}
            className={cx("w-full grid grid-cols-[22px_1fr_auto] gap-2 items-center px-4 py-2.5 border-0 text-left bg-transparent text-text text-base hover:bg-white/4 disabled:opacity-50",
              at === i && "bg-raised")}>
            <span className="text-text3 tabular-nums">{i + 1}</span>
            <span className="min-w-0">
              <span className={cx("block [overflow-wrap:anywhere]", at === i && "text-accent")}>{s.name}</span>
              <span className="block text-xs text-text3">{s.token ? `v${s.n}${s.label ? ` · ${s.label}` : ""}` : "No longer shared"}</span>
            </span>
            <span className="text-sm text-text2 tabular-nums">{clock(s.duration)}</span>
          </Button>
          {i < a.songs.length - 1 && <div className="pl-[46px] pr-4 py-0.5 text-micro text-text3 border-b border-raised">{gapText(s.gap)}</div>}
        </div>
      ))}
    </div>
  );
  const tabs = (
    <Seg role="group" aria-label="Album view" className="mx-4 my-2">
      {([["songs", "Songs"], ["comments", `Album Comments${threads.length ? ` (${threads.length})` : ""}`]] as const).map(([id, label]) => (
        <Button key={id} data-album-tab={id} aria-pressed={tab === id} onPress={() => setTab(id)}
          className={cx(segItemSm, "flex-1 border-0", tab === id && segOn)}>{label}</Button>
      ))}
    </Seg>
  );
  const head = (big: boolean) => (
    <div className={cx("flex gap-3", big ? "flex-col p-4" : "items-center px-4 pt-[max(10px,env(safe-area-inset-top))] pb-3")}>
      {a.cover && <img id="album-cover" src={albumCoverSrc(code)} crossOrigin="anonymous" alt=""
        className={cx("flex-none rounded-2 object-cover bg-well", big ? "w-full aspect-square" : "size-14")} />}
      <div className="min-w-0 flex-1">
        <h1 id="album-title" className="m-0 text-title font-medium [overflow-wrap:anywhere]">{a.name}</h1>
        <div className={small}>{facts} · for {a.me.name}</div>
        <div className="text-xs text-text3">Sent by {a.by || "the team"}</div>
      </div>
    </div>
  );
  const body = tab === "songs" ? list : <AlbumComments code={code} a={a} onDone={refresh} />;
  const song = at === null ? null : songs.get(at);
  const token = at === null ? null : a.songs[at]?.token;

  if (wide) return (
    <div id="album" className="h-full flex bg-lane text-text text-base select-text">
      <aside id="album-side" className="w-[300px] flex-none bg-panel border-r border-line flex flex-col min-h-0">
        <div className="flex-1 min-h-0 overflow-y-auto">
          {head(true)}
          {tabs}
          {body}
        </div>
      </aside>
      <div className="flex-1 min-w-0 flex flex-col">
        {song === "ended" ? <Ended text="This song is no longer shared on the album." />
          : song && token ? <Phone key={`${at}`} token={token} initial={song} wide autoPlay={auto} onEnded={() => ended_(at!)} />
          : <p className={cx(small, "m-auto")}>Loading the song…</p>}
      </div>
    </div>
  );
  if (at !== null && song && song !== "ended" && token) {
    return <Phone key={`${at}`} token={token} initial={song} autoPlay={auto} onEnded={() => ended_(at)} back={{ label: a.name, go: () => { clearTimeout(gapTimer.current); setAt(null); } }} />;
  }
  return (
    <div id="album-phone" className="h-full flex flex-col bg-lane text-text text-[14px] select-text">
      <header className="flex-none bg-panel border-b border-line">{head(false)}</header>
      {tabs}
      <div className="flex-1 min-h-0 overflow-y-auto">{body}</div>
      {at !== null && !song && <p className={cx(small, "px-4")}>Loading the song…</p>}
      <footer className="flex-none flex items-center gap-2 px-3 pt-2 pb-[max(10px,env(safe-area-inset-bottom))] bg-panel border-t border-line">
        <Button id="album-play" aria-label="Play the album" isDisabled={firstPlayable(a) === null} onPress={() => { const i = firstPlayable(a); if (i !== null) open(i, true); }}
          className="size-11 flex-none border-0 rounded-2 bg-ctl text-text grid place-items-center"><Icon name="play" size={20} /></Button>
        <span className={cx(small, "flex-1 text-right")}>Your comments go to {a.by || "the team"}</span>
      </footer>
    </div>
  );
}

function firstPlayable(a: AlbumView): number | null {
  const i = a.songs.findIndex((s) => !!s.token);
  return i < 0 ? null : i;
}

/** Comments on the whole album: a box for a new one, then each with its replies and a Reply box. */
function AlbumComments({ code, a, onDone }: { code: string; a: AlbumView; onDone: () => Promise<void> }) {
  const [draft, setDraft] = useState("");
  const [reply, setReply] = useState<{ to: string; body: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const send = async (body: string, parent: string | null) => {
    if (!body.trim()) return;
    setBusy(true);
    setProblem("");
    try {
      await postAlbumComment(code, { body: body.trim(), parent });
      if (parent) setReply(null); else setDraft("");
      await onDone();
    } catch (e) {
      setProblem(e instanceof ApiError && e.status === 429 ? "That's a lot of comments at once. Wait a minute, then send it again." : "Couldn't send it. Check your connection and try again.");
    } finally { setBusy(false); }
  };
  const top = a.comments.filter((c) => !c.parent);
  return (
    <div id="album-comments" className="px-3 pb-4 flex flex-col gap-2">
      <p className={cx(small, "m-0 px-1")}>About the whole album: the running order, how the songs sit together. Comments on a moment go on the song.</p>
      <textarea id="album-draft" className={textarea} rows={2} maxLength={4000} placeholder="Swap songs 2 and 5?" value={draft} onChange={(e) => setDraft(e.target.value)} />
      <Push primary id="album-send" className="self-end" isDisabled={busy || !draft.trim()} onPress={() => void send(draft, null)}>{busy ? "Sending…" : "Comment"}</Push>
      {problem && <p role="alert" className="m-0 text-base text-red">{problem}</p>}
      {top.map((c) => (
        <div key={c.id} data-album-thread={c.id} className={cx("rounded-2 bg-side px-3 py-2.5 flex flex-col gap-1.5 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]", c.done && "opacity-70")}>
          {[c, ...a.comments.filter((x) => x.parent === c.id)].map((m) => (
            <div key={m.id} className="flex gap-2">
              <Avatar name={m.name} color={personColor(m.name)} size={20} />
              <div className="flex-1 min-w-0">
                <div className="flex items-baseline gap-1.5"><b className="font-medium">{m.name}</b>
                  <small className={small}>{m.team ? "Team · " : ""}{ago(m.created * 1000)}{m === c && c.done ? " · Done" : ""}</small></div>
                <p className="mt-0.5 mb-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{m.body}</p>
              </div>
            </div>
          ))}
          {reply?.to === c.id
            ? <div className="flex flex-col gap-1.5">
                <textarea className={textarea} rows={1} autoFocus maxLength={4000} placeholder="Reply…" value={reply.body} onChange={(e) => setReply({ to: c.id, body: e.target.value })} />
                <div className="flex gap-1.5 justify-end">
                  <Push onPress={() => setReply(null)}>Cancel</Push>
                  <Push primary data-album-reply={c.id} isDisabled={busy || !reply.body.trim()} onPress={() => void send(reply.body, c.id)}>Reply</Push>
                </div>
              </div>
            : <Button className="self-start border-0 bg-transparent p-0 text-sm text-accent" onPress={() => setReply({ to: c.id, body: "" })}>Reply</Button>}
        </div>
      ))}
    </div>
  );
}
