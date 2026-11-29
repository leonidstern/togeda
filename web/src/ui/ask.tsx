// In-app replacements for the browser's prompt(), confirm() and alert():
// a small sheet in the app's own look. Call askText / askConfirm from
// anywhere; <AskHost /> (mounted once per page) draws the open question.

import { useState } from "react";
import { Form } from "react-aria-components";
import { cx, fieldClass, Push, Radio, RadioGroup, Sheet } from "./kit";
import { signal, useSignal } from "./store";

type Question =
  | { kind: "text"; title: string; label?: string; value: string; ok: string; max?: number; done: (v: string | null) => void }
  | { kind: "confirm"; title: string; message?: string; ok: string; cancel: string | null; danger?: boolean; other?: string; done: (v: boolean | "other") => void }
  | { kind: "form"; title: string; message?: string; fields: FormField[]; choice?: FormChoice; ok: string; done: (v: FormAnswer | null) => void };

/** A labeled line in askForm; the label shows above it. */
export type FormField = { id: string; label: string; value: string };
/** A row of radio buttons under the fields in askForm. */
export type FormChoice = { label: string; options: { id: string; label: string }[]; value: string };
export type FormAnswer = { fields: Record<string, string>; choice: string | null };

let open: Question | null = null;
let openedAt = 0;
const changed = signal();
function show(q: Question) {
  if (open?.kind === "text" || open?.kind === "form") open.done(null); else if (open) open.done(false); // only one at a time
  open = q;
  openedAt = performance.now();
  changed.bump();
}

/** Asks for a line of text; null when cancelled or left empty. */
/** `max`: the longest answer (120 characters unless said; a web address needs more). */
export function askText(o: { title: string; label?: string; value?: string; ok?: string; max?: number }): Promise<string | null> {
  return new Promise((done) => show({ kind: "text", value: "", ok: "OK", ...o, done }));
}
/** Asks for a few typed values at once (and a choice); null when cancelled. */
export function askForm(o: { title: string; message?: string; fields: FormField[]; choice?: FormChoice; ok?: string }): Promise<FormAnswer | null> {
  return new Promise((done) => show({ kind: "form", ok: "OK", ...o, done }));
}
/** Asks a yes/no question. With cancel: null it is a notice with one button. */
export function askConfirm(o: { title: string; message?: string; ok?: string; cancel?: string | null; danger?: boolean }): Promise<boolean> {
  return new Promise((done) => show({ kind: "confirm", ok: "OK", cancel: "Cancel", ...o, done: (v) => done(v === true) }));
}
/** A question with a third answer, in red on the left (Throw Away beside Keep Recording and Stop Recording): "ok", "other" or null. */
export function askChoice(o: { title: string; message?: string; ok: string; cancel: string; other: string }): Promise<"ok" | "other" | null> {
  return new Promise((done) => show({ kind: "confirm", ...o, done: (v) => done(v === "other" ? "other" : v ? "ok" : null) }));
}

export function AskHost() {
  useSignal(changed);
  const q = open;
  const close = (answer: string | boolean | FormAnswer | null) => {
    if (!q || open !== q) return;
    // The Return that committed a field can open a question; its key-up must not also answer it.
    if (answer !== null && performance.now() - openedAt < 300) return;
    open = null;
    changed.bump();
    if (q.kind === "text") q.done(typeof answer === "string" && answer.trim() ? answer.trim() : null);
    else if (q.kind === "form") q.done(answer && typeof answer === "object" ? answer : null);
    else q.done(answer === "other" ? "other" : answer === true);
  };
  return (
    <Sheet isOpen={!!q} onOpenChange={(o) => { if (!o) close(null); }} id="ask" label={q?.title ?? ""} className="w-[min(380px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {q && <Body key={changed.get()} q={q} close={close} />}
    </Sheet>
  );
}

function Body({ q, close }: { q: Question; close: (a: string | boolean | FormAnswer | null) => void }) {
  const [v, setV] = useState(q.kind === "text" ? q.value : "");
  if (q.kind === "form") return <FormBody q={q} close={close} />;
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); close(q.kind === "text" ? v : true); }}>
      <h2 className="m-0 text-title font-medium">{q.title}</h2>
      {q.kind === "confirm" && q.message && <p className="m-0 text-text2 text-sm leading-[1.45] whitespace-pre-line">{q.message}</p>}
      {/* The label shows above the field: it often says what to type ("Timecode (HH:MM:SS:FF)"), and nothing hides behind a hover. */}
      {q.kind === "text" && (
        <label className="flex flex-col gap-1 text-sm text-text2">
          {q.label && <span>{q.label}</span>}
          <input name="answer" aria-label={q.label ? undefined : q.title} autoFocus value={v} maxLength={q.max ?? 120} className={cx(fieldClass, "w-full")}
            onChange={(e) => setV(e.target.value)} onFocus={(e) => e.target.select()} />
        </label>
      )}
      <div className="flex justify-end gap-2 mt-1">
        {q.kind === "confirm" && q.other && <Push data-other danger className="mr-auto" onPress={() => close("other")}>{q.other}</Push>}
        {(q.kind === "text" || q.cancel) && <Push data-cancel onPress={() => close(null)}>{q.kind === "confirm" ? q.cancel : "Cancel"}</Push>}
        <Push type="submit" primary={!(q.kind === "confirm" && q.danger)} danger={q.kind === "confirm" && q.danger} data-ok
          autoFocus={q.kind === "confirm"} isDisabled={q.kind === "text" && !v.trim()}>{q.ok}</Push>
      </div>
    </Form>
  );
}

function FormBody({ q, close }: { q: Extract<Question, { kind: "form" }>; close: (a: FormAnswer | null) => void }) {
  const [vals, setVals] = useState(() => Object.fromEntries(q.fields.map((f) => [f.id, f.value])));
  const [pick, setPick] = useState(q.choice?.value ?? "");
  const empty = q.fields.some((f) => !vals[f.id]?.trim());
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); if (!empty) close({ fields: vals, choice: q.choice ? pick : null }); }}>
      <h2 className="m-0 text-title font-medium">{q.title}</h2>
      {q.message && <p className="m-0 text-text2 text-sm leading-[1.45]">{q.message}</p>}
      {q.fields.map((f, i) => (
        <label key={f.id} className="flex flex-col gap-1 text-sm text-text2">
          <span>{f.label}</span>
          <input name={f.id} data-field={f.id} autoFocus={i === 0} value={vals[f.id]} maxLength={40} className={cx(fieldClass, "w-full")}
            onChange={(e) => setVals({ ...vals, [f.id]: e.target.value })} onFocus={(e) => e.target.select()} />
        </label>
      ))}
      {q.choice && (
        <RadioGroup aria-label={q.choice.label} value={pick} onChange={setPick} className="flex flex-col gap-1.5 text-sm">
          <span className="text-text2">{q.choice.label}</span>
          {q.choice.options.map((o) => (
            <Radio key={o.id} value={o.id} data-choice={o.id} className="flex items-center gap-2 text-text">{o.label}</Radio>
          ))}
        </RadioGroup>
      )}
      <div className="flex justify-end gap-2 mt-1">
        <Push data-cancel onPress={() => close(null)}>Cancel</Push>
        <Push type="submit" primary data-ok isDisabled={empty}>{q.ok}</Push>
      </div>
    </Form>
  );
}
