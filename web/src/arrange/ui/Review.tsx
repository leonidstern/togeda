// Leave a Review (Leo 2026-10-28): during the beta, a button at the right
// of the info bar opens this sheet. Stars 1 to 5 and words, either one is
// enough; admins read them on the Waitlist page (services/api/src/reviews.rs).
// Signed-in people only, so a link visitor doesn't see the button.

import { useState } from "react";
import { Button } from "react-aria-components";
import { api, ApiError } from "../../account";
import { cx, fieldClass, Push, Sheet, sheetBody, sheetH2 } from "../../ui/kit";
import { useApp } from "./ctx";

const WORDS = ["", "Poor", "Fair", "Good", "Very good", "Great"];

export function ReviewButton() {
  const { collab, projectId } = useApp();
  const [open, setOpen] = useState(false);
  const [stars, setStars] = useState(0);
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState({ text: "", err: false });
  if (!collab()?.signed) return null;
  const close = (o: boolean) => { setOpen(o); if (!o && !msg.err && msg.text) { setStars(0); setBody(""); setMsg({ text: "", err: false }); } };
  const send = async () => {
    setBusy(true);
    try {
      await api("/v1/reviews", { method: "POST", body: { stars: stars || null, body: body.trim(), project: projectId() } });
      setMsg({ text: "Thank you! Your review was sent to the Togeda team.", err: false });
    } catch (e) {
      setMsg({ err: true, text: e instanceof ApiError && e.status === 429
        ? "You've sent a lot of reviews today. Try again tomorrow."
        : "Couldn't send your review. Check your connection and try again." });
    }
    setBusy(false);
  };
  const sent = Boolean(msg.text) && !msg.err;
  return (
    <>
      <Button id="leave-review" onPress={() => setOpen(true)} data-info="Tell the Togeda team what works and what doesn't. Togeda is in beta."
        className="h-[18px] px-1.5 border-0 rounded-sm bg-seg text-text text-[11px] whitespace-nowrap">Leave a Review</Button>
      <Sheet isOpen={open} onOpenChange={close} id="review" label="Leave a Review" className="w-[min(440px,calc(100vw-32px))]">
        <div className={sheetBody}>
          <h2 className={sheetH2}>Leave a Review</h2>
          <p className="m-0 text-text2">Togeda is in beta. Tell us what works, what doesn't, and what you'd like next.</p>
          <div className="flex items-center gap-1" role="group" aria-label="Stars">
            {[1, 2, 3, 4, 5].map((n) => (
              <Button key={n} aria-label={`${n} of 5 stars`} data-star={n} isDisabled={sent}
                onPress={() => setStars(stars === n ? 0 : n)}
                className={cx("size-7 border-0 rounded-sm bg-transparent text-[20px] leading-none p-0", n <= stars ? "text-yellow" : "text-text3")}>★</Button>
            ))}
            <span id="review-stars" className="ml-2 text-text2">{stars ? `${stars} of 5, ${WORDS[stars]}` : "No stars yet"}</span>
          </div>
          <textarea id="review-body" rows={5} maxLength={4000} placeholder="What works, what doesn't?" aria-label="Your review" value={body} disabled={sent}
            onChange={(e) => setBody(e.target.value)} className={cx(fieldClass.replace("h-ctl ", ""), "w-full resize-none px-2 py-1.5 leading-[1.35]")} />
          <p className={cx("m-0", msg.err ? "text-red" : "text-text2")} role="status" id="review-msg">{msg.text}</p>
          <div className="flex justify-end gap-2">
            {sent ? <Push primary data-done onPress={() => close(false)}>Done</Push> : (
              <>
                <Push onPress={() => close(false)}>Cancel</Push>
                <Push primary data-send isDisabled={busy || (!stars && !body.trim())} onPress={() => void send()}>Send</Push>
              </>
            )}
          </div>
        </div>
      </Sheet>
    </>
  );
}
