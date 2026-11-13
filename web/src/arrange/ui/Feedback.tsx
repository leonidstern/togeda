// Feedback during the beta (Leo 2026-10-28: "review as feedback for
// features, no stars", "as a bug icon maybe no text"): a bug button at the
// right of the info bar opens Send Feedback, which features people want and
// what should work better; admins read it on the Waitlist page
// (services/api/src/feedback.rs). Signed-in people only, so a link visitor
// doesn't see the button. Next to it, a keyboard button opens Keyboard
// Shortcuts (Leo 2026-10-28), and before them MIDI Map Mode. They name
// themselves in the info bar.
//
// With the words goes what the person was doing (issue #218, "What's sent
// with it"): a bundle of the feedback trace (../../trace/, ../../traced.ts),
// made only at Send, with their consent ticked in the sheet. "Show What's
// Sent" shows exactly that bundle.
//
// A voice note (Leo 2026-10-31, "record voice"): Record under the box, the
// same recorder, red line and player as comments' voice notes (./VoiceNote,
// up to a minute). The take goes with Send and the team plays it on
// /waitlist. Closing the sheet stops the microphone and keeps the take.

import { useEffect, useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { api, ApiError } from "../../account";
import { Icon } from "../../ui/Icon";
import { Checkbox, cx, fieldClass, Push, Select, Sheet, sheetBody, sheetH2, sheetH3 } from "../../ui/kit";
import { lengthText, type SessionInfo } from "../../trace/browser";
import type { Bundle } from "../../trace/trace";
import { sessionStore, trace } from "../../traced";
import { RecordButton, TakeBar, useRecorder } from "./VoiceNote";

/** A blob as base64, for the api's JSON. */
async function base64(b: Blob): Promise<string> {
  const bytes = new Uint8Array(await b.arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
import { keyLabel } from "../keys";
import { useApp } from "./ctx";

const iconButton = "size-ctl-xs p-0 border-0 rounded-2 bg-transparent text-text2 inline-flex items-center justify-center hover:bg-white/6 hover:text-text";

export function ShortcutsButton() {
  const { act } = useApp();
  return (
    <Button id="open-shortcuts" aria-label="Keyboard Shortcuts" data-info={`Keyboard Shortcuts (${keyLabel("Mod+/")}): every key in Togeda.`}
      onPress={() => act.setShortcuts(true)} className={iconButton}><Icon name="keyboard" /></Button>
  );
}

/** MIDI Map Mode (Alt+M), lit blue while on (Leo 2026-10-28: an icon in the info bar, not MIDI on the toolbar). */
export function MidiButton() {
  const { midi, act } = useApp();
  return (
    <ToggleButton id="midi-toggle" aria-label="MIDI Map Mode" isSelected={midi.mapping} onChange={() => act.midiMap()}
      data-info={`MIDI Map Mode (${keyLabel("Alt+M")}): map your controller's knobs, faders and buttons.`}
      className={cx(iconButton, "data-selected:bg-accent data-selected:text-white")}><Icon name="midi" /></ToggleButton>
  );
}

/** "Today 13:02", "Tue 09:40": when a session in the picker began. */
function whenText(t: number): string {
  const d = new Date(t), today = new Date().toDateString() === d.toDateString();
  const hm = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return today ? `Today ${hm}` : `${d.toLocaleDateString([], { weekday: "short" })} ${hm}`;
}

export function FeedbackButton() {
  const { collab, projectId } = useApp();
  const [open, setOpen] = useState(false);
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState({ text: "", err: false });
  // What's sent with it (issue #218): where you are and what you did in this
  // session (ticked), an earlier session and names (not ticked). Nothing
  // leaves the browser before Send.
  const [where, setWhere] = useState(true);
  const [withSession, setWithSession] = useState(false);
  const [names, setNames] = useState(false);
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [pick, setPick] = useState("");
  const [shown, setShown] = useState<string | null>(null);
  const rec = useRecorder("feedback", "in Send Feedback", open);
  // Starting and stopping a note go in the trace: what they say about "this" fits the pointer lines then.
  const recState = useRef(rec.state);
  useEffect(() => {
    if (rec.state === recState.current) return;
    if (rec.state === "recording") trace.event("voice", { to: "start" });
    else if (recState.current === "recording") trace.event("voice", { to: "stop", secs: Math.round(rec.secs * 10) / 10 });
    recState.current = rec.state;
  });
  useEffect(() => {
    if (!open) return;
    // Earlier sessions only: the one going on now always goes with "Where you are".
    const store = sessionStore();
    void store?.sessions().then((all) => {
      const list = all.filter((x) => x.id !== store.current.id);
      setSessions(list); setPick((p) => (list.some((x) => x.id === p) ? p : list[0]?.id ?? ""));
    });
  }, [open]);
  if (!collab()?.signed) return null;
  const sent = Boolean(msg.text) && !msg.err;
  const close = (o: boolean) => {
    setOpen(o);
    if (!o) setShown(null);
    if (!o && sent) { setBody(""); setMsg({ text: "", err: false }); setWithSession(false); setNames(false); setWhere(true); rec.discard(); }
  };
  const chosen = sessions.find((x) => x.id === pick) ?? sessions[0];
  /** The context as it will be sent, or null without consent. */
  const context = async (): Promise<Bundle | null> => {
    if (!where) return null;
    const store = sessionStore();
    const tab = store ? await store.events(store.current.id) : [];
    const evs = withSession && chosen ? await store?.events(chosen.id) ?? [] : [];
    return trace.bundle({ names, tab, session: evs.length && chosen ? { from: chosen.from, to: chosen.to, events: evs } : null });
  };
  const show = async () => {
    if (shown !== null) { setShown(null); return; }
    const c = await context();
    setShown(c ? JSON.stringify(c, null, 1) : "Only your words are sent.");
  };
  const send = async () => {
    setBusy(true);
    try {
      const take = rec.state === "done" ? rec.take : null;
      const voice = take ? { data: await base64(take.blob), type: take.type, secs: take.secs, wave: take.wave } : null;
      await api("/v1/feedback", { method: "POST", body: { body: body.trim() || "Voice note", project: projectId(), context: await context(), voice } });
      setMsg({ text: "Thank you! Your feedback was sent to the Togeda team.", err: false });
      setShown(null);
    } catch (e) {
      const status = e instanceof ApiError ? e.status : 0;
      setMsg({ err: true, text: status === 429 ? "You've sent a lot of feedback today. Try again tomorrow."
        : status === 413 ? "That's too much to send at once. Untick Include an earlier session or record a shorter note, then press Send again."
        : "Couldn't send your feedback. Check your connection and try again." });
    }
    setBusy(false);
  };
  const note = "pl-[22px] -mt-1.5 text-sm text-text2";
  return (
    <>
      <Button id="send-feedback" aria-label="Send Feedback" data-info="Send Feedback: tell the Togeda team which features you'd like and what should work better."
        onPress={() => { trace.keepLayout(); setOpen(true); }} className={iconButton}><Icon name="bug" /></Button>
      <Sheet isOpen={open} onOpenChange={close} id="feedback" label="Send Feedback" className="w-[min(440px,calc(100vw-32px))]">
        <div className={sheetBody}>
          <h2 className={sheetH2}>Send Feedback</h2>
          <p className="m-0 text-text2">Togeda is in beta. Which features would you like, and what should work better?</p>
          <textarea id="feedback-body" rows={6} maxLength={4000} placeholder="I'd like…" aria-label="Your feedback" value={body} disabled={sent}
            onChange={(e) => setBody(e.target.value)} className={cx(fieldClass.replace("h-ctl ", ""), "w-full resize-none px-2 py-1.5 leading-[1.35]")} />
          {!sent && (
            <div className="flex flex-col gap-1.5" id="feedback-voice"
              data-info="Record: say what's wrong or what you'd like, up to a minute. The team hears it with your feedback.">
              <div className="flex items-center gap-2">
                <RecordButton rec={rec} />
                {rec.state !== "recording" && rec.state !== "done" && <span className="text-sm text-text2">Or say it: a voice note of up to a minute goes with your words.</span>}
              </div>
              <TakeBar rec={rec} />
            </div>
          )}
          {!sent && (
            <div className="flex flex-col gap-2" id="feedback-sent-with">
              <h3 className={sheetH3}>What's sent with it</h3>
              <Checkbox id="feedback-where" isSelected={where} onChange={(v) => { setWhere(v); setShown(null); }}>Where you are and what you just did</Checkbox>
              <p className={cx("m-0", note)}>Your view, selection and what you did in this project since you opened it, summed up, so we can find the problem. No audio, no pictures of your screen, no text you typed.</p>
              {where && (
                <>
                  <Checkbox id="feedback-session" isSelected={withSession} isDisabled={!chosen} onChange={(v) => { setWithSession(v); setShown(null); }}>
                    {chosen ? `Include an earlier session (${lengthText(chosen.to - chosen.from)})` : "Include an earlier session (none yet in this browser)"}
                  </Checkbox>
                  {withSession && sessions.length > 1 && (
                    <div className="pl-[22px]">
                      <Select id="feedback-session-pick" label="Session" value={chosen?.id ?? ""} onChange={(v) => { setPick(v); setShown(null); }}
                        options={sessions.map((x) => ({ id: x.id, label: `${whenText(x.from)} · ${lengthText(x.to - x.from)}` }))} />
                    </div>
                  )}
                  <p className={cx("m-0", note)}>If the problem came before a reload: what you did in this project then, summed up. Kept in this browser for 7 days.</p>
                  <Checkbox id="feedback-names" isSelected={names} onChange={(v) => { setNames(v); setShown(null); }}>Include names of tracks, clips and people</Checkbox>
                </>
              )}
              <div><Push small id="feedback-show" onPress={() => void show()}>{shown === null ? "Show What's Sent" : "Hide What's Sent"}</Push></div>
              {shown !== null && (
                <pre id="feedback-preview" className="m-0 max-h-[200px] overflow-auto rounded-2 bg-lane px-2 py-1.5 text-xs leading-[1.4] whitespace-pre-wrap break-all select-text">{shown}</pre>
              )}
            </div>
          )}
          <p className={cx("m-0", msg.err ? "text-red" : "text-text2")} role="status" id="feedback-msg">{msg.text}</p>
          <div className="flex justify-end gap-2">
            {sent ? <Push primary data-done onPress={() => close(false)}>Done</Push> : (
              <>
                <Push onPress={() => close(false)}>Cancel</Push>
                <Push primary data-send isDisabled={busy || rec.state === "recording" || (!body.trim() && rec.state !== "done")} onPress={() => void send()}>Send</Push>
              </>
            )}
          </div>
        </div>
      </Sheet>
    </>
  );
}
