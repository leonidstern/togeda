// Send Album for Review (Leo 2026-11-08, song and album reviews, options 7,
// 8, 10, 11, 12): opened from an album's menu in the Projects panel. Each
// song uses a mix already sent from its project (the newest, or another one
// picked), so nothing bounces again; a song with none says so and opens its
// project. Gaps after each song, a cover, reviewers and how long the links
// work, then one link per reviewer (/a/<album-name>/<code>). Below: what was
// sent, with each person's link, opens and the album comments to answer.
// Album sharing (Leo 2026-11-09, A2 and A3): a project with no mix sent has
// Send Mix… (its Share sends one for the album, then ‹ Back comes here), and
// the window says plainly what goes: each project's mix, in this order.

import { useEffect, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { api, ApiError } from "./account";
import { whenAt } from "./arrange/browser";
import { albumLink } from "./links";
import { personColor } from "./palette";
import { albumReviewsReply, albumSentReply, reviewsReply } from "./replies";
import { DAYS, dateOf, label, Msg, muted, note, OnOff } from "./ShareDialog";
import { squareCover } from "./shareCard";
import { Avatar, cx, fieldClass, Push, Select, Sheet, sheetBody, sheetH2, sheetH3 } from "./ui/kit";
import type * as z from "zod/mini";

export type AlbumRow = { id: string; name: string; songs: { id: string; name: string }[] };
type Sent = z.output<typeof albumReviewsReply>["reviews"][number];
type Mix = { id: string; title: string };
type Row = { name: string; email: string };
const GAPS = ["0", "1", "2", "3", "4", "5"].map((g) => ({ id: g, label: g === "0" ? "No gap" : `Gap ${g} s` }));
const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export function AlbumSheet({ album, isOpen, onOpenChange, onChange, sendMix }: {
  album: AlbumRow; isOpen: boolean; onOpenChange: (open: boolean) => void;
  /** The album changed (its order): the panel loads it again. */
  onChange: () => void;
  /** A2: that project's Send for Review, for this album (../albumMix.ts). */
  sendMix: (id: string) => void;
}) {
  const [mixes, setMixes] = useState<Map<string, Mix[] | "none" | "error">>(new Map());
  const [pick, setPick] = useState<Record<string, string>>({});
  const [gaps, setGaps] = useState<Record<string, string>>({});
  const [rows, setRows] = useState<Row[]>([{ name: "", email: "" }]);
  const [days, setDays] = useState("14");
  const [cover, setCover] = useState<{ blob: Blob; url: string } | null>(null);
  const [sent, setSent] = useState<Sent[]>([]);
  const [fresh, setFresh] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ text: string; err: boolean } | null>(null);
  const [copied, setCopied] = useState("");
  const file = useRef<HTMLInputElement>(null);

  const loadSent = async () => { try { setSent((await api(`/v1/albums/${album.id}/reviews`, { schema: albumReviewsReply })).reviews); } catch { /* shown empty */ } };
  useEffect(() => {
    if (!isOpen) return;
    void loadSent();
    // Each song's mixes sent for review, newest first (the newest is picked).
    for (const s of album.songs) {
      void api(`/v1/projects/${s.id}/reviews`, { project: s.id, schema: reviewsReply }).then((r) => {
        const list = r.reviews.map((v) => ({ id: v.id, title: `Mix v${v.n}${v.label ? ` · ${v.label}` : ""}, sent ${whenAt(v.at * 1000)} · ${clock(v.duration)}` }));
        setMixes((m) => new Map(m).set(s.id, list.length ? list : "none"));
        // Keep a choice only while it is still in the refreshed list; a project with no mix has no choice.
        setPick((p) => {
          const { [s.id]: old, ...rest } = p;
          if (!list.length) return rest;
          return { ...rest, [s.id]: list.some((x) => x.id === old) ? old : list[0].id };
        });
      }).catch(() => setMixes((m) => new Map(m).set(s.id, "error")));
    }
  }, [isOpen, album.id]);

  const move = async (i: number, by: number) => {
    const songs = album.songs.map((s) => s.id);
    const [x] = songs.splice(i, 1);
    songs.splice(i + by, 0, x);
    await api(`/v1/albums/${album.id}`, { method: "PATCH", body: { songs } }).catch(() => setMsg({ text: "Couldn't change the order. Try again.", err: true }));
    onChange();
  };
  const ready = album.songs.filter((s) => pick[s.id]);
  const send = async () => {
    const people = rows.map((r) => ({ name: r.name.trim(), email: r.email.trim() })).filter((r) => r.name || r.email);
    if (album.songs.some((s) => mixes.get(s.id) === undefined)) { setMsg({ text: "Still looking up each project's mixes. Try again in a moment.", err: true }); return; }
    if (album.songs.some((s) => mixes.get(s.id) === "error")) { setMsg({ text: "Couldn't look up every project's mixes, so nothing was sent. Close this window and open it again.", err: true }); return; }
    if (!ready.length) { setMsg({ text: "No project on this album has a mix yet. Use Send Mix… on each one first.", err: true }); return; }
    if (!people.length || people.some((r) => !r.name)) { setMsg({ text: "Enter each reviewer's name. The email is optional.", err: true }); return; }
    if (people.some((r) => r.email && !r.email.includes("@"))) { setMsg({ text: "Enter an email address, or leave it empty.", err: true }); return; }
    setBusy(true);
    setMsg(null);
    try {
      const made = await api(`/v1/albums/${album.id}/reviews`, { method: "POST", schema: albumSentReply, body: {
        name: album.name, days: Number(days), reviewers: people,
        songs: ready.map((s) => ({ review: pick[s.id], gap: Number(gaps[s.id] ?? "2") })),
      } });
      if (cover) {
        await api(`/v1/albums/${album.id}/reviews/${made.id}/cover`, { method: "PUT", bytes: new Uint8Array(await cover.blob.arrayBuffer()) })
          .catch(() => setMsg({ text: "The album was sent without its cover: the picture didn't upload.", err: true }));
      }
      setFresh(made.reviewers.map((p) => p.id));
      setRows([{ name: "", email: "" }]);
      await loadSent();
    } catch (e) {
      setMsg({ text: `Couldn't send it: ${e instanceof ApiError ? e.message : String(e)}`, err: true });
    } finally { setBusy(false); }
  };
  const copy = (key: string, text: string) => void navigator.clipboard?.writeText(text).then(() => { setCopied(key); setTimeout(() => setCopied((k) => (k === key ? "" : k)), 1500); }, () => {});

  return (
    <Sheet isOpen={isOpen} onOpenChange={onOpenChange} id="album-sheet" label="Send Album for Review" className="w-[min(560px,calc(100vw-32px))]">
      <div className={sheetBody}>
        <h2 className={sheetH2}>Send Album for Review: “{album.name}”</h2>
        <form className="flex flex-col gap-2" data-album-form onSubmit={(e) => { e.preventDefault(); void send(); }}>
          <p className="m-0 text-sm text-text2" data-album-what>Reviewers hear the mix you last sent from each project, in this order, and comment on each one or on the whole album. They need no account.</p>
          <div className="flex gap-2 items-center">
            <span className={label}>Cover</span>
            {cover && <img src={cover.url} alt="" data-album-cover-thumb className="size-ctl flex-none rounded-1 object-cover bg-lane" />}
            <Push small data-album-cover onPress={() => file.current?.click()}>{cover ? "Change…" : "Choose Picture…"}</Push>
            {cover && <Push small onPress={() => { URL.revokeObjectURL(cover.url); setCover(null); }}>Remove</Push>}
            <span className={note}>Optional. A square picture on the album's page.</span>
            <input ref={file} type="file" accept="image/jpeg,image/png,image/webp" hidden data-album-cover-file
              onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) void squareCover(f).then((blob) => setCover({ blob, url: URL.createObjectURL(blob) })).catch(() => setMsg({ text: "That picture didn't open. Choose a JPEG or PNG.", err: true })); }} />
          </div>
          <h3 className={cx(sheetH3, "mt-1")}>Projects, in order</h3>
          {!album.songs.length && <p className={cx(note, "m-0")}>No projects yet. Add projects to the album from their menu in Projects (Add to {album.name}).</p>}
          {album.songs.map((s, i) => {
            const m = mixes.get(s.id);
            return (
              <div key={s.id} data-album-row={i} className="flex gap-2 items-center px-2 py-1.5 rounded-2 bg-lane">
                <span className="w-5 flex-none text-text3 tabular-nums">{i + 1}</span>
                <span className="flex-1 min-w-0 flex flex-col gap-1">
                  <span className="break-words">{s.name}</span>
                  {m === undefined ? <span className={muted}>Loading its mixes…</span>
                    : m === "error" ? <span className="text-xs text-yellow" data-mix-error>Couldn't load its mixes. Close this window and open it again.</span>
                    : m === "none" ? <span className="text-xs text-yellow" data-no-mix>No mix yet, so it's left out until you send one</span>
                    : <Select small className="w-full" name={`album-mix-${i}`} data-name={`album-mix-${i}`} label={`${s.name}: mix`} value={pick[s.id] ?? ""} onChange={(v) => setPick((p) => ({ ...p, [s.id]: v }))}
                        options={m.map((x) => ({ id: x.id, label: x.title }))} />}
                </span>
                {m === "none"
                  ? <Push small data-send-mix={i} onPress={() => { onOpenChange(false); sendMix(s.id); }}>Send Mix…</Push>
                  : i < album.songs.length - 1
                    ? <Select small name={`album-gap-${i}`} data-name={`album-gap-${i}`} label={`Gap after ${s.name}`} value={gaps[s.id] ?? "2"} onChange={(v) => setGaps((g) => ({ ...g, [s.id]: v }))} options={GAPS} />
                    : <span className={cx(muted, "w-[72px] text-center")}>End</span>}
                <span className="flex flex-col gap-0.5">
                  <Push small aria-label={`Move ${s.name} up`} isDisabled={i === 0} onPress={() => void move(i, -1)}>Up</Push>
                  <Push small aria-label={`Move ${s.name} down`} isDisabled={i === album.songs.length - 1} onPress={() => void move(i, 1)}>Down</Push>
                </span>
              </div>
            );
          })}
          {rows.map((r, i) => (
            <div key={i} className="flex gap-2 items-center mt-1" data-album-reviewer-row={i}>
              <span className={label}>{i === 0 ? "Reviewers" : ""}</span>
              <input className={cx(fieldClass, "w-[110px]")} name={`album-reviewer-${i}`} placeholder="Name" aria-label="Reviewer's name" autoComplete="off" maxLength={80}
                value={r.name} onChange={(e) => setRows(rows.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))} />
              <input className={cx(fieldClass, "flex-1")} type="email" placeholder="Email (optional)" aria-label="Reviewer's email" autoComplete="off"
                value={r.email} onChange={(e) => setRows(rows.map((x, j) => (j === i ? { ...x, email: e.target.value } : x)))} />
              {rows.length > 1 && <Push small onPress={() => setRows(rows.filter((_, j) => j !== i))}>Remove</Push>}
            </div>
          ))}
          <div className="flex gap-2 items-center">
            <span className={label} />
            <Push small onPress={() => setRows([...rows, { name: "", email: "" }])}>+ Add Reviewer</Push>
            <span className={note}>Each reviewer gets one link for the whole album.</span>
          </div>
          <div className="flex gap-2 items-center">
            <span className={label}>Link works for</span>
            <Select name="album-days" data-name="album-days" label="Link works for" value={days} onChange={setDays} options={DAYS} />
            <span className={muted}>until {dateOf(Date.now() / 1000 + Number(days) * 86400)}</span>
          </div>
          <div className="flex gap-2 items-center">
            <span className={cx(note, "flex-1")}>{ready.length < album.songs.length ? `${album.songs.length - ready.length} of ${album.songs.length} ${album.songs.length - ready.length === 1 ? "has" : "have"} no mix yet and ${album.songs.length - ready.length === 1 ? "is" : "are"} left out.` : ""}</span>
            <Push primary type="submit" data-album-send isDisabled={busy || !ready.length}>{busy ? "Sending…" : ready.length < album.songs.length ? `Send ${ready.length} of ${album.songs.length}` : "Send Album"}</Push>
          </div>
          <Msg m={msg} />
        </form>

        {sent.length > 0 && (
          <div id="album-sent" className="flex flex-col gap-3">
            <h3 className={cx(sheetH3, "!mb-0")}>Sent for review</h3>
            {sent.map((r) => (
              <div key={r.id} data-album-sent={r.n} className="flex flex-col gap-1">
                <span className="font-medium">v{r.n} · {r.name}</span>
                <span className={muted}>{r.songs.length} song{r.songs.length === 1 ? "" : "s"}: {r.songs.map((s) => `${s.name} v${s.n}`).join(", ")} · Sent {whenAt(r.at * 1000)} · Links work until {dateOf(r.expires)}</span>
                {r.reviewers.map((p) => {
                  const isNew = fresh.includes(p.id);
                  const seen = p.opens ? `Opened ${p.opens === 1 ? "once" : `${p.opens} times`}${p.lastOpen ? `, last ${whenAt(p.lastOpen * 1000)}` : ""}` : "Not opened yet";
                  return (
                    <div key={p.id} data-album-reviewer={p.id} className={cx("flex gap-2 items-center py-[5px] -mx-1.5 px-1.5 rounded-2", isNew && "bg-accent/15")}>
                      <Avatar name={p.name} color={personColor(p.name)} className={p.off ? "opacity-50" : ""} />
                      <span className={cx("flex-1 min-w-0 flex flex-col", p.off && "text-text3")}>
                        <span className="break-words">{p.name}{isNew && <span className="ml-1.5 px-1 rounded-2 bg-accent text-white text-micro font-medium align-[1px]">New</span>}</span>
                        <small className={cx(muted, "break-words")}>{[p.email, p.off ? "Link off" : "", seen].filter(Boolean).join(" · ")}</small>
                      </span>
                      <Push small primary={isNew} data-copy-album={p.id} isDisabled={p.off} onPress={() => copy(p.id, albumLink(r.name, p.code))}>{copied === p.id ? "Copied" : "Copy Link"}</Push>
                      <OnOff on={!p.off} label={`${p.name}'s link`} data-album-off={p.id}
                        onChange={(on) => void api(`/v1/albums/${album.id}/reviewers/${p.id}`, { method: "PATCH", body: { off: !on } }).then(loadSent, () => setMsg({ text: "Couldn't save the change. Try again.", err: true }))} />
                    </div>
                  );
                })}
                <TeamAlbumComments album={album.id} r={r} onDone={loadSent} />
              </div>
            ))}
          </div>
        )}
      </div>
      <div className="flex justify-end px-5 pb-4"><Push onPress={() => onOpenChange(false)}>Done</Push></div>
    </Sheet>
  );
}

/** The album comments of one send: reply, and mark them done. */
function TeamAlbumComments({ album, r, onDone }: { album: string; r: Sent; onDone: () => Promise<void> }) {
  const [reply, setReply] = useState<{ to: string; body: string } | null>(null);
  const top = r.comments.filter((c) => !c.parent);
  if (!top.length) return <span className={note}>No album comments yet. Comments on a moment in a mix show in that project's Comments.</span>;
  const send = async () => {
    if (!reply?.body.trim()) return;
    await api(`/v1/albums/${album}/reviews/${r.id}/comments`, { method: "POST", body: { parent: reply.to, body: reply.body.trim() } }).catch(() => {});
    setReply(null);
    await onDone();
  };
  return (
    <div className="flex flex-col gap-1.5" data-album-team-comments>
      <span className={cx(sheetH3, "!mb-0 mt-1")}>Album comments</span>
      {top.map((c) => (
        <div key={c.id} data-album-team-thread={c.id} className={cx("rounded-2 bg-lane px-2.5 py-2 flex flex-col gap-1", c.done && "opacity-70")}>
          {[c, ...r.comments.filter((x) => x.parent === c.id)].map((m) => (
            <div key={m.id} className="text-sm"><b className="font-medium">{m.name}</b> <span className={muted}>{m.team ? "Team" : "Reviewer"}</span>
              <p className="m-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{m.body}</p></div>
          ))}
          {reply?.to === c.id
            ? <div className="flex gap-1.5 items-center">
                <input className={cx(fieldClass, "flex-1")} autoFocus aria-label="Reply" placeholder="Reply…" maxLength={4000} value={reply.body}
                  onChange={(e) => setReply({ to: c.id, body: e.target.value })} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); void send(); } }} />
                <Push small primary data-album-team-reply={c.id} isDisabled={!reply.body.trim()} onPress={() => void send()}>Reply</Push>
              </div>
            : <span className="flex gap-3">
                <Button className="border-0 bg-transparent p-0 text-sm text-accent" onPress={() => setReply({ to: c.id, body: "" })}>Reply</Button>
                <Button className="border-0 bg-transparent p-0 text-sm text-accent" data-album-done={c.id}
                  onPress={() => void api(`/v1/albums/${album}/comments/${c.id}`, { method: "PATCH", body: { done: !c.done } }).then(onDone, () => {})}>{c.done ? "Not Done" : "Mark Done"}</Button>
              </span>}
        </div>
      ))}
    </div>
  );
}
