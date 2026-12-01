import { useEffect, useState } from "react";
import { cx, popPanel } from "../../ui/kit";
import { useApp } from "./ctx";

// A message that says something went wrong. It stays until closed (I3):
// a 6 s toast is easy to miss, and the next message used to replace it.
const isError = (t: string) => /^(Couldn't|Could not|Can't|Cannot|That did not work)/.test(t);
const toastCls = cx("px-3.5 py-2 text-sm", popPanel);

/** Shows the last message for 6 s; errors stay until closed: three show at once, the others wait their turn, none is dropped. */
export function Toast() {
  const { toasts } = useApp();
  const [msg, setMsg] = useState<{ text: string; n: number } | null>(null);
  const [errors, setErrors] = useState<{ text: string; n: number }[]>([]);
  const [show, setShow] = useState(false);
  useEffect(() => toasts.listen((text) => {
    if (isError(text)) setErrors((e) => [...e.filter((x) => x.text !== text), { text, n: Date.now() + Math.random() }]);
    else setMsg((m) => ({ text, n: (m?.n ?? 0) + 1 }));
  }), [toasts]);
  useEffect(() => {
    if (!msg) return;
    setShow(true);
    const t = setTimeout(() => setShow(false), 6000);
    return () => clearTimeout(t);
  }, [msg]);
  return (
    <div className="fixed left-1/2 bottom-6 z-50 -translate-x-1/2 flex flex-col items-center gap-2 pointer-events-none">
      {errors.slice(0, 3).map((e) => (
        <div key={e.n} role="alert" className={cx("toast-error pointer-events-auto flex items-center gap-3 max-w-[560px]", toastCls, "shadow-[0_8px_30px_rgba(0,0,0,0.6),inset_0_0_0_1px_var(--color-danger)]")}>
          <span className="size-2 rounded-full bg-danger flex-none" />
          <span className="leading-[1.35]">{e.text}</span>
          <button type="button" className="flex-none h-6 px-2.5 border-0 rounded-2 bg-fill-3 text-fg text-sm hover:bg-fill-4"
            onClick={() => setErrors((all) => all.filter((x) => x !== e))}>OK</button>
        </div>
      ))}
      {errors.length > 3 && <div className={cx("pointer-events-auto text-sm text-fg-2", toastCls)}>{errors.length - 3} more to read after these</div>}
      <div id="toast" role="status" className={cx("transition-all duration-200", toastCls,
        show ? "show opacity-100 translate-y-0" : "opacity-0 translate-y-5")}>{msg?.text}</div>
    </div>
  );
}
