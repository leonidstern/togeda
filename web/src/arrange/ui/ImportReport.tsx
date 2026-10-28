// The report after a DAWproject or AAF import (dawproject/apply.ts, aaf/apply.ts): what came in,
// what changed on the way, and what was left out, so nothing goes missing
// silently.

import { Push, Sheet, sheetBody, sheetH2, sheetH3 } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { useApp } from "./ctx";

export function ImportReportSheet() {
  const { ui, importReport, act } = useApp();
  useSignal(ui);
  const r = importReport();
  if (!r) return null;
  const section = (title: string, lines: string[], id: string) => lines.length ? (
    <section data-section={id}>
      <h3 className={sheetH3}>{title}</h3>
      <ul className="m-0 pl-4 flex flex-col gap-1 text-[12px] leading-[1.45]">
        {lines.map((l, i) => <li key={i}>{l}</li>)}
      </ul>
    </section>
  ) : null;
  return (
    <Sheet isOpen onOpenChange={(open) => { if (!open) act.closeImportReport(); }} id="import-report" label="Import report"
      className="w-[min(520px,calc(100vw-32px))]">
      <div className={sheetBody}>
        <div>
          <h2 className={sheetH2}>Imported {r.file}</h2>
          {r.app && <p className="m-0 mt-0.5 text-text2 text-[12px]">Saved by {r.app}</p>}
        </div>
        {section("Added", r.imported, "imported")}
        {section("Changed on the way", r.changed, "changed")}
        {section("Left out", r.skipped, "skipped")}
        <div className="flex justify-end">
          <Push primary autoFocus data-act="close" onPress={act.closeImportReport}>Done</Push>
        </div>
      </div>
    </Sheet>
  );
}
