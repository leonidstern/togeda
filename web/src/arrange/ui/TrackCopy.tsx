// Tracks from another song (../trackCopy.ts): the picker for Bring Back
// Tracks (a version of this project) and Import Tracks (another project),
// and Save as New Project's sheet.

import { Button } from "react-aria-components";
import { Checkbox, cx, fieldClass, Push, Seg, segItem, segOn, Sheet, sheetBody, sheetH2 } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { useApp } from "./ctx";

const SINCE = { deleted: "deleted since", changed: "changed since", same: "same as now" } as const;

export function TrackPickSheet() {
  const app = useApp();
  useSignal(app.ui);
  const { copy } = app;
  const p = copy.pick();
  if (!p) return null;
  const n = p.on.length, noun = n === 1 ? "Track" : "Tracks";
  return (
    <Sheet isOpen onOpenChange={(open) => { if (!open) copy.close(); }} id="track-pick" label={p.title}
      className="w-[min(420px,calc(100vw-32px))]">
      <div className={sheetBody}>
        <div>
          <h2 className={sheetH2}>{p.title}</h2>
          {p.sub && <p className="m-0 mt-0.5 text-text2 text-sm">{p.sub}</p>}
        </div>
        {p.projects !== undefined && !p.rows && (
          <div role="listbox" aria-label="Projects" className="flex flex-col gap-px max-h-[50vh] overflow-y-auto">
            {p.projects === null && <p className="m-0 text-sm text-text2">Loading your projects…</p>}
            {p.projects?.map((x) => (
              <Button key={x.id} data-pick-project={x.id} onPress={() => copy.choose(x.id, x.name)}
                className="h-ctl flex items-center px-2 border-0 rounded-2 text-left text-sm bg-transparent text-text hover:bg-white/6">
                {x.name}
              </Button>
            ))}
            {p.projects?.length === 0 && <p className="m-0 text-sm text-text2">You have no other projects.</p>}
          </div>
        )}
        {p.projects === undefined && !p.rows && !p.error && <p className="m-0 text-sm text-text2">Loading its tracks…</p>}
        {p.rows && (
          <div className="flex flex-col gap-1 max-h-[50vh] overflow-y-auto" data-pick-rows="">
            {p.rows.map((r) => (
              <Checkbox key={r.id} className="check text-sm" data-pick={r.id} isSelected={p.on.includes(r.id)} onChange={() => copy.toggle(r.id)}>
                <span className="flex-1 break-words">{r.name}</span>
                <span className="text-xs text-text3 ml-2">{r.since ? SINCE[r.since] : r.info}</span>
              </Checkbox>
            ))}
            {!p.rows.length && <p className="m-0 text-sm text-text2">It has no audio tracks.</p>}
          </div>
        )}
        {p.rows && p.kind === "project" && (
          <div className="flex items-center gap-2 text-sm">
            <span className="text-text2">Place</span>
            <Seg aria-label="Place" data-group="place">
              <Button data-place="time" className={cx(segItem, p.place === "time" && segOn)} onPress={() => copy.place("time")}>At Their Time</Button>
              <Button data-place="insert" className={cx(segItem, p.place === "insert" && segOn)} onPress={() => copy.place("insert")}>At the Insert Line</Button>
            </Seg>
          </div>
        )}
        {p.rows && p.kind === "project" && <p className="m-0 text-xs text-text2">Sends go to returns with the same name here (up to 4). Nothing uploads again.</p>}
        {p.rows && p.kind === "version" && <p className="m-0 text-xs text-text2">A track that's still here comes back as a second track next to it, named after the version.</p>}
        {p.error && <p className="m-0 text-sm text-red" role="alert">{p.error}</p>}
        <div className="flex justify-end gap-2">
          <Push data-act="cancel" onPress={copy.close}>Cancel</Push>
          {p.rows && (
            <Push primary data-act="go" isDisabled={!n || p.busy} onPress={copy.go}>
              {p.busy ? "Working…" : `${p.kind === "version" ? "Bring Back" : "Import"} ${n || ""} ${noun}`.replace("  ", " ")}
            </Push>
          )}
        </div>
      </div>
    </Sheet>
  );
}

export function SaveAsProjectSheet() {
  const app = useApp();
  useSignal(app.ui);
  const { copy } = app;
  const s = copy.save();
  if (!s) return null;
  const n = s.tracks.length;
  return (
    <Sheet isOpen onOpenChange={(open) => { if (!open) copy.closeSave(); }} id="save-as-project" label="Save as New Project"
      className="w-[min(420px,calc(100vw-32px))]">
      <form className={sheetBody} onSubmit={(e) => { e.preventDefault(); copy.create(); }}>
        <h2 className={sheetH2}>New Project from {n} {n === 1 ? "Track" : "Tracks"}</h2>
        <label className="flex items-center gap-2 text-sm">
          <span className="text-text2 w-12">Name</span>
          <input id="save-as-name" aria-label="Name" autoFocus value={s.name} maxLength={80} className={cx(fieldClass, "flex-1")}
            onChange={(e) => copy.setSave({ name: e.target.value })} />
        </label>
        {s.range && (
          <Checkbox className="check text-sm" data-only-range="" isSelected={s.onlyRange} onChange={(on) => copy.setSave({ onlyRange: on })}>
            Only {s.rangeText} (the selection)
          </Checkbox>
        )}
        <Checkbox className="check text-sm" data-bring-comments="" isSelected={s.comments} onChange={(on) => copy.setSave({ comments: on })}>
          Bring their comments
        </Checkbox>
        <p className="m-0 text-xs text-text2">{s.summary} The project is yours; invite who you like.</p>
        {s.error && <p className="m-0 text-sm text-red" role="alert">{s.error}</p>}
        <div className="flex justify-end gap-2">
          <Push data-act="cancel" onPress={copy.closeSave}>Cancel</Push>
          <Push primary type="submit" data-act="create" isDisabled={!s.name.trim() || s.busy}>{s.busy ? "Creating…" : "Create Project"}</Push>
        </div>
      </form>
    </Sheet>
  );
}
