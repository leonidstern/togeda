// Feedback during the beta (Leo 2026-10-28: "review as feedback for
// features, no stars", "as a bug icon maybe no text"): a bug button at the
// right of the info bar opens Send Feedback, which features people want and
// what should work better; admins read it on the Waitlist page
// (services/api/src/feedback.rs). Signed-in people only, so a link visitor
// doesn't see the button. Next to it, a keyboard button opens Keyboard
// Shortcuts (Leo 2026-10-28), and before them MIDI Map Mode. They name
// themselves in the info bar.

import { useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { api, ApiError } from "../../account";
import { Icon } from "../../ui/Icon";
import { cx, fieldClass, Push, Sheet, sheetBody, sheetH2 } from "../../ui/kit";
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

export function FeedbackButton() {
  const { collab, projectId } = useApp();
  const [open, setOpen] = useState(false);
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState({ text: "", err: false });
  if (!collab()?.signed) return null;
  const sent = Boolean(msg.text) && !msg.err;
  const close = (o: boolean) => { setOpen(o); if (!o && sent) { setBody(""); setMsg({ text: "", err: false }); } };
  const send = async () => {
    setBusy(true);
    try {
      await api("/v1/feedback", { method: "POST", body: { body: body.trim(), project: projectId() } });
      setMsg({ text: "Thank you! Your feedback was sent to the Togeda team.", err: false });
    } catch (e) {
      setMsg({ err: true, text: e instanceof ApiError && e.status === 429
        ? "You've sent a lot of feedback today. Try again tomorrow."
        : "Couldn't send your feedback. Check your connection and try again." });
    }
    setBusy(false);
  };
  return (
    <>
      <Button id="send-feedback" aria-label="Send Feedback" data-info="Send Feedback: tell the Togeda team which features you'd like and what should work better."
        onPress={() => setOpen(true)} className={iconButton}><Icon name="bug" /></Button>
      <Sheet isOpen={open} onOpenChange={close} id="feedback" label="Send Feedback" className="w-[min(440px,calc(100vw-32px))]">
        <div className={sheetBody}>
          <h2 className={sheetH2}>Send Feedback</h2>
          <p className="m-0 text-text2">Togeda is in beta. Which features would you like, and what should work better?</p>
          <textarea id="feedback-body" rows={6} maxLength={4000} placeholder="I'd like…" aria-label="Your feedback" value={body} disabled={sent}
            onChange={(e) => setBody(e.target.value)} className={cx(fieldClass.replace("h-ctl ", ""), "w-full resize-none px-2 py-1.5 leading-[1.35]")} />
          <p className={cx("m-0", msg.err ? "text-red" : "text-text2")} role="status" id="feedback-msg">{msg.text}</p>
          <div className="flex justify-end gap-2">
            {sent ? <Push primary data-done onPress={() => close(false)}>Done</Push> : (
              <>
                <Push onPress={() => close(false)}>Cancel</Push>
                <Push primary data-send isDisabled={busy || !body.trim()} onPress={() => void send()}>Send</Push>
              </>
            )}
          </div>
        </div>
      </Sheet>
    </>
  );
}
