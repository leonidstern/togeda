// Share window (product-ux.md section 3.2, PUX-34), arrangement toolbar.
//
// Two tabs (Leo 2026-10-28, design A+ after the Frame.io review,
// https://claude.ai/artifact/D56zDREQ4JyRXtn6Rmz8V1):
// - People: who is in the project (Can edit, Can comment) and the project
//   link (off, or anyone with it can listen, comment or edit).
// - Review: send a mix to people outside the project. Each reviewer gets
//   their own link to one version: the project page in review mode with the
//   picture and the printed mix only (../review/). A new version bounces Main
//   as heard (the arranger's `review.send`); more people can be added to a
//   version already sent. Every version sent is listed with its people.
// Only people who can edit get the Review tab.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button, Switch } from "react-aria-components";
import { whenAt } from "./arrange/browser";
import type { TeamReview } from "./arrange/collab";
import { api, ApiError, signedIn, signInWithGoogle, type ProjectInfo } from "./account";
import { inviteReply, projectInfoReply } from "./replies";
import { personColor } from "./palette";
import { Avatar, Checkbox, cx, fieldClass, Push, Seg, segItemSm, segOn, Select, Sheet, sheetBody, sheetH2, sheetH3 } from "./ui/kit";
import type { SharePlan } from "./arrange/shareCopy";
import { askConfirm } from "./ui/ask";
import { projectLink, reviewLink } from "./links";
import { ALT_TEXT, isLocalProject, isLocked, localProjectRefused, localProjects, putOnline } from "./localProjects";
import { squareCover } from "./shareCard";
import { WEB_ORIGIN } from "./app";
import { agentLink, agentLinkText } from "./agentLink";
import { songFolderShown } from "./arrange/songFolder";

// "Can view" is no longer given to people (Leo 2026-10-28): people in the project comment, people outside it review.
const ROLES = ["editor", "commenter"] as const;
const ROLE_NAME: Record<string, string> = { owner: "Owner", editor: "Can edit", commenter: "Can comment", viewer: "Can view", link: "Via link" };
const LINK_NAME = { off: "Off: only people you invite", view: "Anyone with the link can listen", comment: "Anyone with the link can comment", edit: "Anyone with the link can edit" };

/** The project's link: named after the song (./links.ts), or the older form while the api has no code. */
export function linkUrl(project: string, name: string, link: { token: string | null; code?: string | null }): string {
  return link.code ? projectLink(name, link.code) : `${WEB_ORIGIN}/p/${project}?link=${link.token}`;
}
/** A reviewer's link: named after the song and version, or the older form. */
export const reviewUrl = (name: string, n: number, p: { token?: string; code?: string }) =>
  p.code ? reviewLink(name, n, p.code) : `${WEB_ORIGIN}/r/${p.token ?? ""}`;
/** The project's own address: it opens the project only for people in it or invited to it (no token, grants nothing). */
export const inviteUrl = (project: string) => `${WEB_ORIGIN}/p/${project}`;

export const muted = "text-fg-2 text-xs";
export const note = "text-xs text-fg-3";
export const label = "w-[96px] flex-none text-fg-2 text-sm";
export const DAYS = [{ id: "7", label: "7 days" }, { id: "14", label: "14 days" }, { id: "30", label: "30 days" }, { id: "90", label: "90 days" }];
export const dateOf = (s: number) => new Date(s * 1000).toLocaleDateString("en-US", { month: "short", day: "numeric" });
const title = (r: { n: number; label: string }) => `v${r.n}${r.label ? ` · ${r.label}` : ""}`;

/** What the arranger gives the Share window for the Review tab (people who can edit only). */
export type ReviewSender = {
  reviews: TeamReview[];
  hasPicture: boolean;
  /** The project has a picture nobody shared a copy of: reviewers wouldn't see it. */
  pictureUnshared: boolean;
  /** Opens Share Picture Copy (the picture track's own sheet). */
  sharePicture(): void;
  tab: "people" | "review";
  setTab(t: "people" | "review"): void;
  /** A new version being made: the step in words, 0-1, and Cancel. */
  job: { text: string; done: number; cancel: () => void } | null;
  /** The send that just finished, shown until Done: the version and the people added. */
  sent: { id: string; ids: string[] } | null;
  clearSent(): void;
  /** Bounces the mix and makes the review for these people, or adds them to the review `to`. */
  /** `cover`: a new cover picture (square JPEG); `coverFrom`: the review whose cover this one keeps. */
  send(o: { to: string | null; label: string; days: number; times: string; reviewers: { name: string; email: string }[]; cover?: Blob | null; coverFrom?: string | null }): Promise<void>;
  /** A sent review's cover, or null. */
  loadCover(id: string): Promise<Blob | null>;
  setOff(reviewer: string, off: boolean): Promise<void>;
  /** Albums this project is on (Leo 2026-11-09, A1): Review offers to send one of them instead. */
  albums: { id: string; name: string; count: number }[];
  /** Opens an album's Send Album for Review window. */
  openAlbum(id: string): void;
  /** A mix for this album (A2, ./albumMix.ts): no reviewers of its own, the album's hear it. */
  forAlbum: { id: string; name: string } | null;
  /** The album mix is done or dropped. */
  endAlbum(): void;
};

/** A row of our own segmented buttons for a choice of two or three. */
function Pick({ name, value, options, onChange, disabled }: {
  name: string; value: string; options: { id: string; label: string; disabled?: boolean }[]; onChange: (v: string) => void; disabled?: boolean;
}) {
  return (
    <Seg role="group" aria-label={name} data-group={name} className="flex-none self-start">
      {options.map((o) => (
        <Button key={o.id} data-pick={o.id} aria-pressed={value === o.id} isDisabled={disabled || o.disabled}
          className={cx(segItemSm, value === o.id && segOn)}
          onPress={() => onChange(o.id)}>{o.label}</Button>
      ))}
    </Seg>
  );
}

function Person({ color, initial, name, sub, subClass, children }: {
  color: string; initial: string; name: string; sub: string; subClass?: string; children?: React.ReactNode;
}) {
  return (
    <div className="person flex gap-2.5 items-center py-[5px]">
      {initial === "@"
        ? <span className="avatar size-6 rounded-full inline-grid place-items-center text-xs font-medium flex-none bg-fill-3 text-fg">@</span>
        : <Avatar name={initial} color={color} />}
      <span className="flex-1 min-w-0 flex flex-col">
        <span className="break-words">{name}</span>
        <small className={cx(muted, "break-words", subClass)}>{sub}</small>
      </span>
      {children}
    </div>
  );
}

/** Our own On/Off switch with its state in words: a reviewer's link works or doesn't. */
export function OnOff({ on, label, onChange, ...rest }: { on: boolean; label: string; onChange: (on: boolean) => void; [data: `data-${string}`]: string | undefined }) {
  return (
    <Switch {...rest} isSelected={on} onChange={onChange} aria-label={label} className="group flex-none inline-flex items-center gap-1.5 text-xs text-fg-2 outline-none">
      <span className={cx("w-[26px] h-[14px] rounded-2 p-[2px] flex transition-colors [:root[data-kbd]_.group[data-focus-visible]_&]:outline-2 [:root[data-kbd]_.group[data-focus-visible]_&]:outline-accent/55", on ? "bg-level justify-end" : "bg-fill-3 justify-start")}>
        <span className="w-[10px] h-[10px] rounded-1 bg-white" />
      </span>
      <span className="w-[18px]">{on ? "On" : "Off"}</span>
    </Switch>
  );
}

/** A line under the control it answers. */
export function Msg({ m }: { m: { text: string; err: boolean } | null }) {
  return m?.text ? <p className={cx("msg m-0 mt-1.5 text-sm", m.err ? "text-danger" : "text-fg-2")} role="status">{m.text}</p> : null;
}

/** Last reply per project, so the sheet opens at once and refreshes behind. */
const seen = new Map<string, ProjectInfo>();

/** Put Online's clean copy, from the open song (../arrange/shareCopy.ts). */
export type CopyOnline = {
  plan: () => Promise<SharePlan>;
  /** Puts the clean copy online and opens it; false while there's no network (it goes up by itself). */
  share: (keep: string[]) => Promise<boolean>;
};

/**
 * Stop Sharing (cloud upload pick 7, the Togeda window on a Mac, owner only):
 * brings the project back to this Mac and opens it there. False when the
 * person stopped at the missing files.
 */
export type StopSharer = {
  run(o: { deleteNow: boolean; progress: (text: string) => void; ask: (missing: string[]) => Promise<boolean> }): Promise<boolean>;
};

export function ShareDialog({ project, isOpen, onOpenChange, onChange, initial, review, card, copyOnline, stopSharing }: {
  project: string; isOpen: boolean; onOpenChange: (open: boolean) => void; onChange?: () => void;
  stopSharing?: StopSharer;
  /** A song that's only here: Put Online makes a clean copy unless Include History is ticked. */
  copyOnline?: CopyOnline;
  /** Draws and keeps the link's preview card (../shareCard.ts), when the song changed since the last one. */
  card?: () => void;
  /** Info the page already has (the arranger loads it on start). */
  initial?: ProjectInfo | null;
  /** The Review tab: only for people who can edit. */
  review?: ReviewSender;
}) {
  const [info, setInfo] = useState<ProjectInfo | null>(null);
  const [stopping, setStopping] = useState(false);
  // A song that's only on this computer (./localProjects.ts): Share first puts it online.
  const [local, setLocal] = useState(() => isLocalProject(project));
  const tab = review ? review.tab : "people";
  const load = async () => {
    const i = await api(`/v1/projects/${project}`, { project, schema: projectInfoReply });
    seen.set(project, i);
    setInfo(i);
  };

  useEffect(() => {
    if (!isOpen) { setInfo(null); setStopping(false); return; }
    const isLocal = isLocalProject(project);
    setLocal(isLocal);
    if (isLocal) return;
    setInfo(seen.get(project) ?? (initial?.id === project ? initial : null));
    load().catch((e) => {
      onOpenChange(false);
      void askConfirm({ title: e instanceof ApiError && e.status === 401 ? "Sign in to share this project." : (e instanceof TypeError ? "Can't open sharing while offline. Check your connection and try again." : "Couldn't open sharing. Try again in a moment."), cancel: null });
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen, project]);

  const forAlbum = tab === "review" ? review?.forAlbum ?? null : null;
  // Closing Share drops a pending album mix; ‹ Back to the album opens its window.
  const setOpen = (open: boolean) => { if (!open && review?.forAlbum) review.endAlbum(); onOpenChange(open); };
  const backToAlbum = forAlbum && (() => { const id = forAlbum.id; setOpen(false); review!.openAlbum(id); });
  const tabs = review && (
    <>
      <Pick name="share-tab" value={tab} onChange={(t) => review.setTab(t as "people" | "review")}
        options={[{ id: "people", label: "People" }, { id: "review", label: "Review" }]} />
      {/* A1 (Leo 2026-11-09): an album this project is on is sent from here too. */}
      {tab === "review" && !forAlbum && review.albums.length > 0 && !review.job && !review.sent && (
        <div className="flex gap-2 items-center" data-review-what>
          <span className={label}>Send</span>
          <Pick name="review-what" value="project" onChange={(v) => { if (v === "project") return; setOpen(false); review.openAlbum(v); }}
            options={[{ id: "project", label: "This Project" }, ...review.albums.map((a) => ({ id: a.id, label: `${a.name} (Album, ${a.count})` }))]} />
        </div>
      )}
    </>
  );
  const foot = (
    <div className="foot flex gap-2 justify-end items-center">
      {tab === "review" && review?.sent && !forAlbum && <><Push data-sent-done onPress={() => review.clearSent()}>Send New Version…</Push><span className="flex-1" /></>}
      {backToAlbum && <><Push primary={!!review?.sent} data-back-to-album onPress={backToAlbum}>‹ Back to {forAlbum!.name}</Push><span className="flex-1" /></>}
      <Push slot="close">Done</Push>
    </div>
  );
  const localName = localProjects().find((p) => p.id === project)?.name ?? "This project";
  return (
    <Sheet isOpen={isOpen} onOpenChange={setOpen} label="Share" className="w-[min(480px,calc(100vw-32px))]">
      {local && (tab === "review" && review ? (
        // Send for Review from a project that stays here (Leo 2026-11-09, cloud upload pick 2).
        <div className={cx(sheetBody, "in")}>
          <h2 className={sheetH2}>Share “{localName}”</h2>
          {tabs}
          <p className={muted} data-local-review>The project stays on this computer. Only the mix, its cover and the project's section names go up to Togeda, for the reviewers. Their comments come back here.</p>
          <ReviewTab review={review} name={localName} close={() => setOpen(false)} />
          {foot}
        </div>
      ) : <PutOnline project={project} copy={copyOnline} tabs={tabs} close={() => setOpen(false)} done={() => { setLocal(false); load().then(() => onChange?.()).catch(() => {}); }} />)}
      {!local && !info && (
        <div className={sheetBody}>
          <h2 className={sheetH2}>Share</h2>
          <p className={muted}>Loading people and link…</p>
          <div className="foot flex justify-end"><Push slot="close">Cancel</Push></div>
        </div>
      )}
      {!local && info && stopping && stopSharing && (
        <StopSharing info={info} stop={stopSharing} back={() => setStopping(false)} />
      )}
      {!local && info && !stopping && (
        <div className={cx(sheetBody, "in")}>
          <h2 className={sheetH2}>Share “{info.name}”</h2>
          {tabs}
          {tab === "review" && review
            ? <ReviewTab review={review} name={info.name} close={() => setOpen(false)} />
            : <PeopleTab project={project} info={info} card={card} reload={async () => { await load(); onChange?.(); }} />}
          {tab === "people" && <AgentLinkRow project={project} name={info.name} />}
          {tab === "people" && info.role === "owner" && stopSharing && (
            <div data-stop-sharing-row>
              <h3 className={sheetH3}>Keep it on this Mac</h3>
              <div className="flex gap-2 items-center">
                <span className={cx(muted, "flex-1")}>Stop sharing brings the project back to this Mac, and nobody else can open it.</span>
                <Push small danger data-stop-sharing onPress={() => setStopping(true)}>Stop Sharing…</Push>
              </div>
            </div>
          )}
          {foot}
        </div>
      )}
    </Sheet>
  );
}

// ---------- For agents (Leo 2026-11-28, "need link in a project so i can send it to agent/claude app") ----------

/** Copy Link for Agent: the project's link for an agent on this computer (./agentLink.ts); it gives no one access. */
function AgentLinkRow({ project, name }: { project: string; name: string }) {
  const [copied, setCopied] = useState(false);
  const here = songFolderShown(project);
  return (
    <div data-agent-link-row>
      <h3 className={sheetH3}>For agents</h3>
      <p className="linkbox m-0 text-sm text-fg break-all select-all" data-agent-link>{agentLink(project, name)}</p>
      <div className="flex gap-2 mt-1.5 items-center">
        <span className={cx(muted, "flex-1")}>{here ? "Paste it into an agent on this computer." : "Open the project in the Togeda app once, then paste it into an agent there."}</span>
        <Push small data-copy-agent-link
          onPress={() => void navigator.clipboard?.writeText(agentLinkText(project, name, here)).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1500); }, () => {})}>
          {copied ? "Copied" : "Copy Link for Agent"}</Push>
      </div>
    </div>
  );
}

// ---------- Put online (Leo 2026-11-08: "online only after sharing") ----------

const mbText = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`);
/** ", 840 MB" when the sizes are known (this Mac has the files). */
const sizeText = (bytes: number) => (bytes ? `, ${mbText(bytes)}` : "");
const filesText = (n: number) => `${n} audio file${n === 1 ? "" : "s"}`;

function PutOnline({ project, copy, tabs, close, done }: { project: string; copy?: CopyOnline; tabs?: ReactNode; close: () => void; done: () => void }) {
  const [state, setState] = useState<"ask" | "going" | "offline" | "refused" | "signin">("ask");
  const [plan, setPlan] = useState<SharePlan | null>(null);
  const [history, setHistory] = useState(false);
  const [keep, setKeep] = useState<Set<string>>(new Set());
  const [choosing, setChoosing] = useState(false);
  const name = localProjects().find((p) => p.id === project)?.name ?? "This project";
  // An alternative stays on this Mac (rec 1; online later): as a locked project, Put Online isn't offered.
  const alt = !!localProjects().find((p) => p.id === project)?.altOf;
  const locked = isLocked(project) || alt;
  useEffect(() => { if (!locked) void copy?.plan().then(setPlan).catch(() => {}); }, [copy, project, locked]);
  const clean = !!copy && !history;
  // No account needed until here (Leo 2026-11-08, "login only on share"): Share signs in first.
  const go = async () => {
    setState("going");
    if (!(await signedIn())) {
      const err = await signInWithGoogle(true);
      if (err || !(await signedIn())) { setState(err ? "signin" : "ask"); return; }
    }
    if (clean) {
      // The page opens the copy; an offline copy goes up by itself later.
      try { if (!(await copy.share([...keep]))) setState("offline"); } catch { setState("refused"); }
      return;
    }
    if (await putOnline(project)) { done(); return; }
    setState(localProjectRefused(project) ? "refused" : "offline");
  };
  const sentBytes = (plan?.used.reduce((n, f) => n + f.size, 0) ?? 0) + (plan?.unused.filter((f) => keep.has(f.hash)).reduce((n, f) => n + f.size, 0) ?? 0);
  const leftOut = plan ? plan.unused.filter((f) => !keep.has(f.hash)) : [];
  return (
    <div className={sheetBody}>
      <h2 className={sheetH2}>Share “{name}”</h2>
      {tabs}
      <p className={muted} data-put-online-text>
        {alt
          ? `${ALT_TEXT} Send for Review still works, and sends only the mix.`
          : locked
          ? "This project is locked to this Mac, so it can't go online. Unlock it in Projects first. Send for Review still works, and sends only the mix."
          : state === "offline"
          ? (clean
            ? "There's no connection now. The copy goes online by itself when there is, and sharing opens then."
            : "There's no connection now. The project goes online by itself when there is, and sharing opens then.")
          : state === "refused"
          ? (localProjectRefused(project) === "waitlist"
            ? "You're on the waitlist, so projects can't go online yet. This one stays on this computer, and you can keep working on it."
            : `Togeda didn't take the project${localProjectRefused(project) ? `: ${localProjectRefused(project)}` : ""}.`)
          : state === "signin"
          ? "Sign-in didn't finish. The project stays on this computer; try Share again when you're ready."
          : clean
          ? `This project is only on this computer. Sharing puts a copy online: the project as it is now, its comments, and the audio it plays. Its history and versions stay on this computer, in “${name} (before sharing)”. You sign in with Google first if you haven't.`
          : "This project is only on this computer. Sharing puts it online: the project with its history, comments, versions and audio goes up to Togeda, and from then on every change goes up too. You sign in with Google first if you haven't."}
      </p>
      {copy && !locked && (state === "ask" || state === "going") && (
        <div className="flex flex-col items-start gap-2" data-put-online-plan>
          {clean && plan && <p data-put-online-sends>Sends {filesText(plan.used.length + keep.size)}{sizeText(sentBytes)}.</p>}
          {clean && plan && sentBytes > 5e9 && (
            <p className={muted} data-put-online-big>That's a lot to send. Togeda sends it in the background, also with this window closed, and collaborators hear quick copies until it's all up.</p>
          )}
          {clean && plan && leftOut.length > 0 && (
            <p className="flex items-center gap-2 flex-wrap" data-put-online-unused>
              <span>Not sent: {leftOut.length} unused file{leftOut.length === 1 ? "" : "s"} in Project Audio{sizeText(leftOut.reduce((n, f) => n + f.size, 0))}.</span>
              <Push small data-put-online-choose onPress={() => setChoosing(!choosing)}>{choosing ? "Done Choosing" : "Choose Files…"}</Push>
            </p>
          )}
          {clean && plan && choosing && (
            <div className="flex flex-col gap-1 max-h-[200px] overflow-auto self-stretch border border-edge rounded-[2px] px-2 py-1.5" data-put-online-files>
              {plan.unused.map((f) => (
                <Checkbox key={f.hash} isSelected={keep.has(f.hash)} data-file={f.hash}
                  onChange={(on) => setKeep((k) => { const n = new Set(k); if (on) n.add(f.hash); else n.delete(f.hash); return n; })}>
                  {f.name || "Untitled"}{f.size ? ` · ${mbText(f.size)}` : ""}
                </Checkbox>
              ))}
            </div>
          )}
          <Checkbox isSelected={history} onChange={setHistory} data-put-online-history>
            Include history{plan?.versions ? ` (${plan.versions} version${plan.versions === 1 ? "" : "s"})` : ""}
          </Checkbox>
        </div>
      )}
      <AgentLinkRow project={project} name={name} />
      <div className="foot flex gap-2 justify-end">
        <Push slot="close" onPress={close}>{state === "offline" || locked ? "Done" : "Cancel"}</Push>
        {!locked && (state === "ask" || state === "going") && <Push primary data-put-online isDisabled={state === "going"} onPress={() => void go()}>{state === "going" ? "Putting Online…" : "Put Online and Share"}</Push>}
      </div>
    </div>
  );
}

// ---------- Stop Sharing (cloud upload pick 7) ----------

/** "Anna", "Anna and Ben", "Anna, Ben and Cleo". */
const names = (list: string[]) => (list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} and ${list[list.length - 1]}`);

function StopSharing({ info, stop, back }: { info: ProjectInfo; stop: StopSharer; back: () => void }) {
  const [state, setState] = useState<"ask" | "going" | "missing" | "failed">("ask");
  const [deleteNow, setDeleteNow] = useState(false);
  const [progress, setProgress] = useState("");
  const [missing, setMissing] = useState<string[]>([]);
  const [error, setError] = useState("");
  const answer = useRef<((go: boolean) => void) | null>(null);
  const others = info.people.filter((p) => p.id !== info.me && p.role !== "owner").map((p) => p.name);
  const invited = (info.invites ?? []).length;
  const linkOn = !!info.link && info.link.mode !== "off";
  const who = [
    ...(others.length ? [names(others)] : []),
    ...(invited ? [`${invited} invited ${invited === 1 ? "person" : "people"}`] : []),
    ...(linkOn ? ["anyone with the project link"] : []),
  ];
  const go = async () => {
    setState("going");
    try {
      const done = await stop.run({
        deleteNow,
        progress: setProgress,
        ask: (list) => new Promise<boolean>((ok) => { setMissing(list); setState("missing"); answer.current = ok; }),
      });
      if (!done) setState("ask");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setState("failed");
    }
  };
  const reply = (yes: boolean) => { setState(yes ? "going" : "ask"); answer.current?.(yes); answer.current = null; };
  return (
    <div className={sheetBody} data-stop-sharing-sheet>
      <h2 className={sheetH2}>Stop sharing “{info.name}”?</h2>
      {state === "missing" ? (
        <p className="m-0" data-stop-missing>
          {missing.length === 1 ? "1 file couldn't" : `${missing.length} files couldn't`} be copied to this Mac: {names(missing.slice(0, 5))}{missing.length > 5 ? ` and ${missing.length - 5} more` : ""}.
          {" "}They were never uploaded, or there's no connection. Stop sharing without {missing.length === 1 ? "it" : "them"}?
        </p>
      ) : (
        <ul className="m-0 pl-4 flex flex-col gap-1 list-disc" data-stop-sharing-text>
          <li>{who.length ? `${names(who)} can't open it anymore.` : "Nobody else has access now."} Copies already on their computers stay with them.</li>
          <li>Every file of the project comes to this Mac first. The project stays here with its history, comments and named versions, and Share can put it online again.</li>
          <li>Review links of this project stop working.</li>
          <li>{deleteNow ? "The online copy is deleted for good." : "The online copy goes to Trash and is deleted after 30 days."}</li>
        </ul>
      )}
      {state === "ask" && (
        <Checkbox isSelected={deleteNow} onChange={setDeleteNow} data-stop-delete-now>Delete the online copy now</Checkbox>
      )}
      {state === "going" && <p className={muted} role="status" data-stop-progress>{progress || "Starting…"}</p>}
      {state === "failed" && <p className="m-0 text-sm text-danger" role="status" data-stop-failed>Couldn't stop sharing: {error}. The project is still shared as it was.</p>}
      <div className="foot flex gap-2 justify-end">
        {state === "missing" ? (
          <>
            <Push onPress={() => reply(false)}>Keep Sharing</Push>
            <Push danger data-stop-without onPress={() => reply(true)}>Stop Sharing Without {missing.length === 1 ? "It" : "Them"}</Push>
          </>
        ) : (
          <>
            <Push isDisabled={state === "going"} onPress={back}>{state === "failed" ? "Back" : "Cancel"}</Push>
            {state !== "failed" && <Push danger data-stop-sharing-ok isDisabled={state === "going"} onPress={() => void go()}>{state === "going" ? "Stopping…" : "Stop Sharing"}</Push>}
          </>
        )}
      </div>
    </div>
  );
}

// ---------- People ----------

function PeopleTab({ project, info, reload, card }: { project: string; info: ProjectInfo; reload: () => Promise<void>; card?: () => void }) {
  const [msg, setMsg] = useState<{ where: string; text: string; err: boolean } | null>(null);
  const [email, setEmail] = useState("");
  const [role, setRole] = useState("editor");
  const [removing, setRemoving] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [copiedAt, setCopiedAt] = useState("");
  const [invited, setInvited] = useState("");
  const owner = info.role === "owner";
  const canInvite = owner || info.role === "editor";
  const link = info.link;
  const at = (where: string) => (msg?.where === where ? msg : null);
  // The link's preview card is drawn while the link shows, so it's there before anyone pastes it.
  const shown = link?.mode !== "off" && !!link?.token;
  useEffect(() => { if (shown) card?.(); }, [shown, link?.code]); // eslint-disable-line react-hooks/exhaustive-deps

  async function act(where: string, fn: () => Promise<unknown>, ok = ""): Promise<boolean> {
    try {
      await fn();
    } catch {
      setMsg({ where, text: "Couldn't save the change. Try again.", err: true });
      return false;
    }
    setMsg({ where, text: ok, err: false });
    // The change is saved; a failed refresh must not ask the person to repeat the write.
    try { await reload(); } catch { setMsg({ where, text: "The change was saved, but the list couldn't refresh. Close and reopen Share to see it.", err: true }); }
    return true;
  }

  function copy(at: string) {
    void navigator.clipboard?.writeText(inviteUrl(project)).then(() => { setCopiedAt(at); setTimeout(() => setCopiedAt(""), 1500); }, () => {});
  }

  async function invite() {
    const to = email.trim();
    if (!to.includes("@")) { setMsg({ where: "invite", text: "Enter an email address.", err: true }); return; }
    let status = "";
    const done = await act("invite", async () => {
      status = (await api(`/v1/projects/${project}/members`, { method: "POST", body: { email: to, role }, project, schema: inviteReply })).status;
    });
    if (done) {
      setMsg({ where: "invite", text: status === "added" ? `${to} can open the project now. Send them this link:` : `Invited ${to}. They join when they sign in with that address. Send them this link:`, err: false });
      setInvited(to);
      setEmail("");
    }
  }

  return (
    <>
      {canInvite && (
        <div>
          <h3 className={sheetH3}>Invite to project</h3>
          <form className="flex gap-2 items-center" onSubmit={(e) => { e.preventDefault(); void invite(); }}>
            <input className={cx(fieldClass, "flex-1")} name="email" type="email" placeholder="Email address" aria-label="Email" autoComplete="off"
              value={email} onChange={(e) => setEmail(e.target.value)} />
            <Select name="invite-role" data-name="invite-role" label="Role" value={role} onChange={setRole}
              options={ROLES.map((r) => ({ id: r, label: ROLE_NAME[r] }))} />
            <Push primary type="submit" data-invite>Invite</Push>
          </form>
          <Msg m={at("invite")} />
          {invited && at("invite") && !at("invite")!.err && (
            <div className="flex gap-2 mt-1.5 items-center" data-invite-link>
              <p className="linkbox m-0 flex-1 text-sm text-fg break-all select-all">{inviteUrl(project)}</p>
              <Push small primary data-copy-invite onPress={() => copy("invite")}>{copiedAt === "invite" ? "Copied" : "Copy Link"}</Push>
            </div>
          )}
        </div>
      )}
      <div>
        <h3 className={sheetH3}>People in this project</h3>
        {info.people.map((p) => removing === p.id
          ? (
            <div key={p.id} className="person py-[5px] flex flex-col gap-1.5" data-removing={p.id}>
              <span className="text-sm">Remove {p.name}? They lose access to the project. They may keep a copy of what they already opened.</span>
              <span className="flex gap-2 justify-end">
                <Push small onPress={() => setRemoving(null)}>Keep</Push>
                <Push small danger data-remove-ok={p.id}
                  onPress={() => { setRemoving(null); void act("people", () => api(`/v1/projects/${project}/members/${p.id}`, { method: "DELETE", project }), `${p.name} was removed.`); }}>Remove</Push>
              </span>
            </div>
          )
          : (
            <Person key={p.id} color={personColor(p.name)} initial={p.name} name={`${p.name}${p.id === info.me ? " (you)" : ""}`} sub={p.email}>
              {p.role === "owner" || p.role === "link" || !owner
                ? <span className={muted}>{ROLE_NAME[p.role] ?? p.role}</span>
                : <>
                  <Select name={`role:${p.id}`} data-name={`role:${p.id}`} label="Role" value={p.role}
                    onChange={(r) => void act("people", () => api(`/v1/projects/${project}/members/${p.id}`, { method: "PATCH", body: { role: r }, project }), "Role changed.")}
                    options={ROLES.map((r) => ({ id: r, label: ROLE_NAME[r] }))} />
                  <Push small aria-label={`Remove ${p.name}`} data-remove={p.id} onPress={() => setRemoving(p.id)}>Remove</Push>
                </>}
            </Person>
          ))}
        {(info.invites ?? []).map((i) => (
          <Person key={i.email} color="" initial="@" name={i.email} sub={`Invited · ${ROLE_NAME[i.role] ?? i.role} · joins when they sign in with this email`}>
            {canInvite && <Push small data-copy-invite-row={i.email} onPress={() => copy(i.email)}>{copiedAt === i.email ? "Copied" : "Copy Link"}</Push>}
            {canInvite && <Push small data-uninvite={i.email}
              onPress={() => void act("people", () => api(`/v1/projects/${project}/invites/${encodeURIComponent(i.email)}`, { method: "DELETE", project }), "Invite canceled.")}>Cancel Invite</Push>}
          </Person>
        ))}
        <Msg m={at("people")} />
      </div>
      {link && (
        <div>
          <h3 className={sheetH3}>Project link</h3>
          <Select className="w-fit max-w-full" name="link" data-name="link" label="Project link" value={link.mode} isDisabled={!owner}
            onChange={(v) => void act("link", () => api(`/v1/projects/${project}/link`, { method: "PUT", body: { mode: v }, project }), "")}
            options={(Object.keys(LINK_NAME) as (keyof typeof LINK_NAME)[]).map((m) => ({ id: m, label: LINK_NAME[m] }))} />
          {link.mode === "edit" && <p className="m-0 mt-1.5 text-sm text-danger" data-link-warning>Anyone who gets this link can change the project.</p>}
          {link.token && <>
            <p className="linkbox m-0 mt-2 text-sm text-fg break-all select-all" data-link-url>{linkUrl(project, info.name, link)}</p>
            <div className="flex gap-2 mt-1.5 items-center">
              <span className={cx(note, "flex-1")}>{link.mode === "view" ? "No account needed to listen." : "People sign in, then land in the project."}</span>
              <Push small primary data-copy
                onPress={() => { card?.(); void navigator.clipboard?.writeText(linkUrl(project, info.name, link)).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1500); }, () => {}); }}>
                {copied ? "Copied" : "Copy Link"}</Push>
              {owner && <Push small data-reset
                onPress={() => void act("link", () => api(`/v1/projects/${project}/link/reset`, { method: "POST", project }), "New link made. The old link stopped working.")}>Make New Link</Push>}
            </div>
          </>}
          <Msg m={at("link")} />
        </div>
      )}
    </>
  );
}

// ---------- Review ----------

type Row = { name: string; email: string };
const blank = (): Row => ({ name: "", email: "" });

function ReviewTab({ review, name: song, close }: { review: ReviewSender; name: string; close: () => void }) {
  const open = review.reviews.filter((r) => r.expires * 1000 > Date.now());
  const album = review.forAlbum;
  const [to, setTo] = useState<string>("new");
  const [name, setName] = useState("");
  const [rows, setRows] = useState<Row[]>([blank()]);
  const [timesPick, setTimes] = useState("");
  const [days, setDays] = useState("14");
  const [noPicture, setNoPicture] = useState(false);
  // The cover (Leo 2026-11-08, song reviews): a new version keeps the last one's until it's changed or removed.
  const lastCover = review.reviews.find((r) => r.cover) ?? null;
  const [cover, setCover] = useState<{ blob: Blob; url: string } | "last" | null>(lastCover ? "last" : null);
  const [lastUrl, setLastUrl] = useState("");
  const coverFile = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!lastCover) return;
    let url = "", gone = false;
    void review.loadCover(lastCover.id).then((b) => { if (b && !gone) { url = URL.createObjectURL(b); setLastUrl(url); } });
    return () => { gone = true; if (url) URL.revokeObjectURL(url); };
  }, [lastCover?.id]);
  const coverUrl = cover === "last" ? lastUrl : cover?.url ?? "";
  const pickCover = async (f: File | undefined) => {
    if (!f) return;
    try {
      const blob = await squareCover(f);
      setCover((old) => { if (old && old !== "last") URL.revokeObjectURL(old.url); return { blob, url: URL.createObjectURL(blob) }; });
      setMsg(null);
    } catch { setMsg({ text: "That picture didn't open. Choose a JPEG or PNG.", err: true }); }
  };
  const [msg, setMsg] = useState<{ text: string; err: boolean } | null>(null);
  const [copied, setCopied] = useState("");
  const first = useRef<HTMLInputElement>(null);
  const target = album ? null : open.find((r) => r.id === to) ?? null;
  const isNew = !target;
  const times = timesPick || (review.hasPicture ? "timecode" : "bars");
  const pictureBlocks = isNew && review.pictureUnshared && !noPicture;
  const busy = !!review.job;

  const copyText = (key: string, text: string) => void navigator.clipboard?.writeText(text).then(() => { setCopied(key); setTimeout(() => setCopied((k) => (k === key ? "" : k)), 1500); }, () => {});

  async function send() {
    const people = album ? [] : rows.map((r) => ({ ...r, name: r.name.trim(), email: r.email.trim() })).filter((r) => r.name || r.email);
    if (!album && (!people.length || people.some((r) => !r.name))) { setMsg({ text: "Enter each reviewer's name. The email is optional.", err: true }); return; }
    if (people.some((r) => r.email && !r.email.includes("@"))) { setMsg({ text: "Enter an email address, or leave it empty.", err: true }); return; }
    setMsg(null);
    try {
      // An album's mix plays as long as the album's links work: the longest the menu offers.
      await review.send({ to: target?.id ?? null, label: name.trim(), days: album ? 90 : Number(days), times, reviewers: people,
        cover: cover && cover !== "last" ? cover.blob : null, coverFrom: cover === "last" ? lastCover?.id ?? null : null });
      setRows([blank()]); setName(""); setTo("new");
      if (cover && cover !== "last") { URL.revokeObjectURL(cover.url); setCover("last"); }
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      setMsg(why === "canceled" ? { text: "Canceled. Nothing was sent.", err: false } : { text: `Couldn't send it: ${why}`, err: true });
    }
  }

  function addTo(id: string) {
    review.clearSent();
    setTo(id); setRows([blank()]); setMsg(null);
    setTimeout(() => first.current?.focus(), 0);
  }

  const sent = review.sent && review.reviews.find((r) => r.id === review.sent!.id);
  return (
    <>
      {review.job ? (
        <div data-review-job>
          <h3 className={sheetH3}>Sending</h3>
          <p className="m-0 text-sm">{review.job.text}</p>
          <div className="h-1 mt-1.5 rounded-1 bg-page overflow-hidden"><div className="h-full bg-accent" style={{ width: `${Math.round(review.job.done * 100)}%` }} /></div>
          <div className="flex gap-2 mt-2 items-center">
            <span className={cx(note, "flex-1")}>Keep Working closes this window. The toolbar shows the progress, and Share has the links when it's done.</span>
            <Push small data-review-cancel onPress={() => review.job?.cancel()}>Cancel</Push>
            <Push small data-keep-working onPress={close}>Keep Working</Push>
          </div>
        </div>
      ) : sent ? (
        // Design A (Leo 2026-10-28, https://claude.ai/artifact/RKf5TyqrgY6A7Jw5Sm87mE): no separate card;
        // the new people are marked in the list below, with Copy Link in blue (no Copy Message: Leo 13:36).
        <div data-review-sent={sent.n} className="px-2.5 py-2 rounded-2 bg-accent/15 shadow-[inset_0_0_0_1px_rgba(10,132,255,0.35)] flex flex-col gap-0.5">
          <span className="text-base font-medium">{album ? `${title(sent)} is ready for ${album.name}.` : `${title(sent)} is ready to send.`}</span>
          <span className={cx(muted, "text-sm")}>{album ? `Back to ${album.name} sends the album with it.` : "Togeda doesn't email reviewers yet. Copy each link and send it yourself."}</span>
        </div>
      ) : (
        <form className="flex flex-col gap-2" data-review-form onSubmit={(e) => { e.preventDefault(); if (!pictureBlocks) void send(); }}>
          <h3 className={sheetH3}>{album ? `Send a mix for “${album.name}”` : "Send for review"}</h3>
          {!album && <div className="flex gap-2 items-center">
            <span className={label}>Mix</span>
            <Pick name="review-mix" value={isNew ? "new" : "sent"} disabled={busy}
              onChange={(v) => setTo(v === "new" ? "new" : open[0]?.id ?? "new")}
              options={[{ id: "new", label: "New Mix" }, { id: "sent", label: "One Already Sent", disabled: !open.length }]} />
          </div>}
          {isNew
            ? <div className="flex gap-2 items-center">
                <span className={label}>Version name</span>
                <input className={cx(fieldClass, "flex-1")} name="review-label" placeholder={`v${(review.reviews[0]?.n ?? 0) + 1}, or a name such as Final Mix`} aria-label="Version name"
                  autoComplete="off" maxLength={120} value={name} onChange={(e) => setName(e.target.value)} />
              </div>
            : <div className="flex gap-2 items-center">
                <span className={label}>Version</span>
                <Select className="flex-1" name="review-to" data-name="review-to" label="Version" value={target.id} onChange={setTo}
                  options={open.map((r) => ({ id: r.id, label: `${title(r)}, sent ${whenAt(r.at * 1000)}` }))} />
              </div>}
          {!album && rows.map((r, i) => (
            <div key={i} className="flex gap-2 items-center" data-reviewer-row={i}>
              <span className={label}>{i === 0 ? "Reviewers" : ""}</span>
              <input ref={i === 0 ? first : undefined} className={cx(fieldClass, "w-[110px]")} name={`reviewer-name-${i}`} placeholder="Name" aria-label="Reviewer's name"
                autoComplete="off" maxLength={80} value={r.name} onChange={(e) => setRows(rows.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))} />
              <input className={cx(fieldClass, "flex-1")} name={`reviewer-email-${i}`} type="email" placeholder="Email (optional)" aria-label="Reviewer's email"
                autoComplete="off" value={r.email} onChange={(e) => setRows(rows.map((x, j) => (j === i ? { ...x, email: e.target.value } : x)))} />
              {rows.length > 1 && <Push small aria-label="Remove this reviewer" onPress={() => setRows(rows.filter((_, j) => j !== i))}>Remove</Push>}
            </div>
          ))}
          {!album && <div className="flex gap-2 items-center">
            <span className={label} />
            <Push small data-add-row onPress={() => setRows([...rows, blank()])}>+ Add Reviewer</Push>
            <span className={note}>Each reviewer gets their own link. Reviewers of the same version see each other's comments.</span>
          </div>}
          {isNew && <>
            <div className="flex gap-2 items-center" data-review-cover>
              <span className={label}>Cover</span>
              {coverUrl && <img src={coverUrl} alt="" data-cover-thumb className="size-ctl flex-none rounded-1 object-cover bg-page" />}
              <Push small data-cover-choose onPress={() => coverFile.current?.click()}>{cover ? "Change…" : "Choose Picture…"}</Push>
              {cover && <Push small data-cover-remove onPress={() => setCover((old) => { if (old && old !== "last") URL.revokeObjectURL(old.url); return null; })}>Remove</Push>}
              <span className={note}>{cover === "last" && lastCover ? `The cover v${lastCover.n} had.` : "Optional. A square picture on the review page and the link's preview."}</span>
              <input ref={coverFile} type="file" accept="image/jpeg,image/png,image/webp" hidden data-cover-file
                onChange={(e) => { void pickCover(e.target.files?.[0]); e.target.value = ""; }} />
            </div>
            <div className="flex gap-2 items-center">
              <span className={label}>Comment times</span>
              <Pick name="review-times" value={times} onChange={setTimes}
                options={[{ id: "bars", label: "Bars" }, { id: "minutes", label: "Minutes" }, ...(review.hasPicture ? [{ id: "timecode", label: "Timecode" }] : [])]} />
            </div>
            {!album && <div className="flex gap-2 items-center">
              <span className={label}>Link works for</span>
              <Select name="review-days" data-name="review-days" label="Link works for" value={days} onChange={setDays} options={DAYS} />
              <span className={muted}>until {dateOf(Date.now() / 1000 + Number(days) * 86400)}</span>
            </div>}
          </>}
          {pictureBlocks && (
            <div className="flex gap-2 items-center px-2.5 py-2 rounded-2 bg-warning/10 shadow-[inset_0_0_0_1px_rgba(255,214,10,0.35)]" data-picture-warning>
              <span className="flex-1 text-sm">The picture isn't shared, so reviewers won't see it.</span>
              <Push small primary onPress={() => { close(); review.sharePicture(); }}>Share Picture Copy…</Push>
              <Push small data-no-picture onPress={() => setNoPicture(true)}>Send Without Picture</Push>
            </div>
          )}
          <div className="flex gap-2 items-center">
            <span className={cx(note, "flex-1")}>{album
              ? `Togeda bounces Main as you hear it now and uploads it. ${album.name}'s reviewers hear it, in the album's order.`
              : isNew
              ? `Togeda bounces Main as you hear it now and uploads it. Reviewers see ${review.hasPicture && !review.pictureUnshared ? "the picture and the mix" : "the mix"}, not the tracks, and need no account.`
              : `They hear the same mix as the others on v${target.n}.`}</span>
            <Push primary type="submit" data-send isDisabled={busy || pictureBlocks}>{album ? "Make Mix" : isNew ? "Make Mix and Send" : `Add to v${target.n}`}</Push>
          </div>
          <Msg m={msg} />
        </form>
      )}
      {open.length > 0 && (
        <div id="share-reviewers" className="flex flex-col gap-3">
          {!sent && <h3 className={cx(sheetH3, "!mb-0")}>Sent for review</h3>}
          {open.map((r) => (
            <div key={r.id} data-review={r.n}>
              <div className="flex gap-2 items-center">
                <span className="flex-1 font-medium">{title(r)}</span>
                <Push small data-add-to={r.n} isDisabled={busy} onPress={() => addTo(r.id)}>Add Reviewer to v{r.n}</Push>
              </div>
              <div className={muted}>Sent {whenAt(r.at * 1000)}{r.by ? ` by ${r.by}` : ""} · Links work until {dateOf(r.expires)}</div>
              {/* People an album with this mix was sent to: their link is the album's (Projects panel). */}
              {r.reviewers.some((p) => p.album) && <div className={muted} data-album-people>On {[...new Set(r.reviewers.flatMap((p) => (p.album ? [p.album] : [])))].join(", ")}: {r.reviewers.filter((p) => p.album).map((p) => p.name).join(", ")}</div>}
              {r.reviewers.filter((p) => !p.album).map((p) => {
                const said = r.comments.filter((c) => c.reviewer === p.id).length;
                const isNew = !!review.sent?.ids.includes(p.id);
                const seen = p.opens ? `Opened ${p.opens === 1 ? "once" : `${p.opens} times`}${p.lastOpen ? `, last ${whenAt(p.lastOpen * 1000)}` : ""}` : "Not opened yet";
                const sub = [p.email, p.off ? "Link off" : "", seen, said ? `${said} comment${said === 1 ? "" : "s"}` : ""].filter(Boolean).join(" · ");
                return (
                  <div key={p.id} data-reviewer={p.id} className={cx("flex gap-2 items-center py-[5px] -mx-1.5 px-1.5 rounded-2", isNew && "bg-accent/15")}>
                    <Avatar name={p.name} color={personColor(p.name)} className={p.off ? "opacity-50" : ""} />
                    <span className={cx("flex-1 min-w-0 flex flex-col", p.off && "text-fg-3")}>
                      <span className="break-words">{p.name}{isNew && <span data-new className="ml-1.5 px-1 rounded-2 bg-accent text-white text-micro font-medium align-[1px]">New</span>}</span>
                      <small className={cx(muted, "break-words")}>{sub}</small>
                    </span>
                    <Push small primary={isNew} data-copy-review={p.id} isDisabled={p.off} onPress={() => copyText(`l${p.id}`, reviewUrl(song, r.n, p))}>{copied === `l${p.id}` ? "Copied" : "Copy Link"}</Push>
                    <OnOff on={!p.off} label={`${p.name}'s link`} data-review-off={p.id}
                      onChange={(on) => void review.setOff(p.id, !on).catch(() => setMsg({ text: "Couldn't save the change. Try again.", err: true }))} />
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      )}
    </>
  );
}
