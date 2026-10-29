// In-app replacements for the browser's prompt(), confirm() and alert():
// a small sheet in the app's own look. Call askText / askConfirm from
// anywhere; <AskHost /> (mounted once per page) draws the open question.

import { useState } from "react";
import { Form } from "react-aria-components";
import { cx, fieldClass, Push, Sheet } from "./kit";
import { signal, useSignal } from "./store";

type Question =
  | { kind: "text"; title: string; label?: string; value: string; ok: string; done: (v: string | null) => void }
  | { kind: "confirm"; title: string; message?: string; ok: string; cancel: string | null; danger?: boolean; done: (v: boolean) => void };

let open: Question | null = null;
let openedAt = 0;
const changed = signal();
function show(q: Question) {
  if (open?.kind === "text") open.done(null); else if (open) open.done(false); // only one at a time
  open = q;
  openedAt = performance.now();
  changed.bump();
}

/** Asks for a line of text; null when cancelled or left empty. */
export function askText(o: { title: string; label?: string; value?: string; ok?: string }): Promise<string | null> {
  return new Promise((done) => show({ kind: "text", value: "", ok: "OK", ...o, done }));
}
/** Asks a yes/no question. With cancel: null it is a notice with one button. */
export function askConfirm(o: { title: string; message?: string; ok?: string; cancel?: string | null; danger?: boolean }): Promise<boolean> {
  return new Promise((done) => show({ kind: "confirm", ok: "OK", cancel: "Cancel", ...o, done }));
}

export function AskHost() {
  useSignal(changed);
  const q = open;
  const close = (answer: string | boolean | null) => {
    if (!q || open !== q) return;
    // The Return that committed a field can open a question; its key-up must not also answer it.
    if (answer !== null && performance.now() - openedAt < 300) return;
    open = null;
    changed.bump();
    if (q.kind === "text") q.done(typeof answer === "string" && answer.trim() ? answer.trim() : null);
    else q.done(answer === true);
  };
  return (
    <Sheet isOpen={!!q} onOpenChange={(o) => { if (!o) close(null); }} id="ask" label={q?.title ?? ""} className="w-[min(380px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {q && <Body key={changed.get()} q={q} close={close} />}
    </Sheet>
  );
}

function Body({ q, close }: { q: Question; close: (a: string | boolean | null) => void }) {
  const [v, setV] = useState(q.kind === "text" ? q.value : "");
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); close(q.kind === "text" ? v : true); }}>
      <h2 className="m-0 text-title font-medium">{q.title}</h2>
      {q.kind === "confirm" && q.message && <p className="m-0 text-text2 text-sm leading-[1.45]">{q.message}</p>}
      {/* The label shows above the field: it often says what to type ("Timecode (HH:MM:SS:FF)"), and nothing hides behind a hover. */}
      {q.kind === "text" && (
        <label className="flex flex-col gap-1 text-sm text-text2">
          {q.label && <span>{q.label}</span>}
          <input name="answer" aria-label={q.label ? undefined : q.title} autoFocus value={v} maxLength={120} className={cx(fieldClass, "w-full")}
            onChange={(e) => setV(e.target.value)} onFocus={(e) => e.target.select()} />
        </label>
      )}
      <div className="flex justify-end gap-2 mt-1">
        {(q.kind === "text" || q.cancel) && <Push data-cancel onPress={() => close(null)}>{q.kind === "confirm" ? q.cancel : "Cancel"}</Push>}
        <Push type="submit" primary={!(q.kind === "confirm" && q.danger)} danger={q.kind === "confirm" && q.danger} data-ok
          autoFocus={q.kind === "confirm"} isDisabled={q.kind === "text" && !v.trim()}>{q.ok}</Push>
      </div>
    </Form>
  );
}
