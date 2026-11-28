// Project Settings (the gap plan's step 1, Leo 2026-10-28): the song's start
// timecode, as Pro Tools' Session Start, shared by everyone. Time stamps
// count from it: dropped WAVs land at their recorded time, Spot to Original
// Time Stamp puts clips back there, and every WAV Togeda writes carries it
// (bwf.ts). With a picture the picture sets it: Spot Video moves it.
//
// Conventions tab (Leo 2026-11-28, option 23 of the routines page): the
// project's track rules and delivery (../conventions.ts), written by anyone
// who edits and shared with everyone. Saved as one Undo step.

import { useState } from "react";
import { Form } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, fieldClass, Push, Seg, segItemSm, segOn, Select, Sheet, sheetH3 } from "../../ui/kit";
import { COLOR_NAMES, TRACK } from "../../palette";
import { framesToTc, RATES, rateId, rateLabel, tcToFrames } from "../timecode";
import {
  applyFills, fillsForAll, fillsText, newRuleId, readConventions, ruleFromTrack, stemNamesFor, stepName, writeConventions, type Conventions, type TrackRule,
} from "../conventions";
import { useApp } from "./ctx";

export function ProjectSettingsSheet() {
  const app = useApp();
  useSignal(app.ui);
  const open = app.st.settings;
  const tab = app.st.settingsTab;
  return (
    <Sheet isOpen={open} onOpenChange={(o) => { if (!o) app.act.projectSettings(false); }} id="project-settings" label="Project Settings"
      className={cx(tab === "conventions" ? "w-[min(720px,calc(100vw-32px))]" : "w-[min(440px,calc(100vw-32px))]", "px-5 pt-[18px] pb-4")}>
      {open && <>
        <div className="flex items-center gap-3 mb-3">
          <h2 className="m-0 text-title font-medium flex-1">Project Settings</h2>
          <Seg role="tablist" aria-label="Project Settings">
            {([["general", "General"], ["conventions", "Conventions"]] as const).map(([k, label]) => (
              <button key={k} type="button" role="tab" aria-selected={tab === k} data-settings-tab={k} className={cx(segItemSm, tab === k && segOn)}
                data-info={k === "general" ? "The project's start timecode and frame rate" : "Rules for track colors, Outputs and timebase, and how stems are delivered: shared with everyone on the project"}
                onClick={() => app.act.projectSettings(true, k)}>{label}</button>
            ))}
          </Seg>
        </div>
        {tab === "conventions" ? <ConventionsBody /> : <SettingsBody />}
      </>}
    </Sheet>
  );
}

function SettingsBody() {
  const { model, act, canEdit } = useApp();
  const now = model.startTc();
  const [rate, setRate] = useState(now.rate);
  const [text, setText] = useState(framesToTc(Math.floor(now.frames + 1e-6), now.rate));
  const [error, setError] = useState("");
  const ro = !canEdit() || now.fromPicture;
  const row = "grid grid-cols-[120px_1fr] items-center gap-2";
  const save = () => {
    if (ro) { act.projectSettings(false); return; }
    const f = tcToFrames(text, rate);
    if (f === null) { setError("Type the start as a timecode, such as 01:00:00:00."); return; }
    model.setStartTc(f, rate);
    act.projectSettings(false);
  };
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); save(); }}>
      <label className={row}><span className="text-text2 text-sm">Start Timecode</span>
        <input id="start-tc" autoFocus={!ro} readOnly={ro} value={text} onChange={(e) => { setText(e.target.value); setError(""); }} onFocus={(e) => e.target.select()}
          className={cx(fieldClass, "tabular-nums", ro && "text-text2")} /></label>
      <div className={row}><span className="text-text2 text-sm">Frame Rate</span>
        {now.fromPicture
          ? <span id="start-rate" className="text-sm">{rateLabel(now.rate)}</span>
          : <Select id="start-rate" small label="Frame rate" value={rateId(rate)} isDisabled={ro} options={RATES.map((r) => ({ id: r.id, label: r.label }))}
              onChange={(id) => { const r = RATES.find((x) => x.id === id); if (r) setRate(r.rate); }} />}
      </div>
      <p className="m-0 text-text2 text-xs leading-[1.45]">
        {now.fromPicture
          ? "The picture sets the timecode at the project's start. Spot Video in the picture track's menu moves it. "
          : "The timecode at the project's start, as Pro Tools' Session Start (often 01:00:00:00 for picture). "}
        Dropped WAVs with a time stamp land at the time they were recorded, Spot to Original Time Stamp puts clips back there, and every WAV you export or save carries its time from here, for Pro Tools and other DAWs.
      </p>
      {error && <p role="alert" className="m-0 text-red text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        {!ro && <Push data-cancel onPress={() => act.projectSettings(false)}>Cancel</Push>}
        <Push type="submit" primary id="settings-ok">{ro ? "Done" : "Save"}</Push>
      </div>
    </Form>
  );
}

const KEEP = "";
/** The Outputs the rules name ("DX Stem, MX Stem"). */
const stemNamesOf = (c: Conventions) => [...new Set(c.tracks.map((r) => r.set.out).filter(Boolean))].join(", ");
const cell = "text-text2 text-xs";

function ConventionsBody() {
  const app = useApp();
  const { model, act, canEdit, undo } = app;
  const ro = !canEdit();
  const [c, setC] = useState<Conventions>(() => readConventions(model));
  const [error, setError] = useState("");
  const setRule = (id: string, f: (r: TrackRule) => TrackRule) => setC((x) => ({ ...x, tracks: x.tracks.map((r) => (r.id === id ? f(r) : r)) }));
  const outs = [...model.tracks(), ...model.returns()].filter((t) => !t.vca).map((t) => t.name);
  const sel = app.st.selectedTrack && model.track(app.st.selectedTrack)?.kind === "audio" ? app.st.selectedTrack : null;
  const by = app.myName();
  // Number fields keep the typed text until Save.
  const [lufs, setLufs] = useState(c.lufs === null ? "" : String(c.lufs));
  const [peak, setPeak] = useState(c.truePeak === null ? "" : String(c.truePeak));
  const [ver, setVer] = useState(String(c.version));
  const parsed = (): Conventions | null => {
    const n = (t: string) => (t.trim() === "" ? null : Number(t.replace("−", "-")));
    const l = n(lufs), p = n(peak), v = n(ver);
    if (l !== null && (!Number.isFinite(l) || l > 0 || l < -70)) { setError("Type the loudness as LUFS, such as −24."); return null; }
    if (p !== null && (!Number.isFinite(p) || p > 3 || p < -20)) { setError("Type the true peak as dBTP, such as −2."); return null; }
    const tracks = c.tracks.map((r) => ({ ...r, match: r.match.map((x) => x.trim()).filter(Boolean) })).filter((r) => r.match.length || r.all);
    return { ...c, tracks, lufs: l, truePeak: p, version: v !== null && Number.isFinite(v) && v >= 1 ? Math.round(v) : 1 };
  };
  const save = (close = true): Conventions | null => {
    if (ro) { act.projectSettings(false); return null; }
    const next = parsed();
    if (!next) return null;
    if (JSON.stringify(next) !== JSON.stringify(readConventions(model))) undo.step("Edit Conventions", () => writeConventions(model, next));
    if (close) act.projectSettings(false);
    return next;
  };
  // Editing a rule never changes tracks on its own; this is the ask (filling only values not set by hand).
  const applyExisting = () => {
    const next = save(false);
    if (!next) return;
    const fills = fillsForAll(model, next);
    if (!fills.some((f) => Object.keys(f.set).length)) { app.toast("Every track already follows the conventions."); return; }
    const name = stepName(fills);
    undo.step(name, () => applyFills(model, fills));
    app.toast(fillsText(model, fills));
  };
  const preview = c.stemNames ? [...stemNamesFor(model.tracks().slice(0, 2), { stemNames: c.stemNames, version: Number(ver) || 1 }, app.projectName()).values()].join(", ") : "";
  return (
    <Form id="conventions" className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); save(); }}>
      <section className="flex flex-col gap-1.5" aria-label="Tracks">
        <h3 className={sheetH3}>Tracks</h3>
        {c.tracks.length > 0 && <div className="grid grid-cols-[minmax(120px,1.4fr)_110px_minmax(110px,1fr)_76px_auto] items-center gap-x-2 gap-y-1.5">
          <span className={cell}>Track Names Start With</span><span className={cell}>Color</span><span className={cell}>Output</span><span className={cell}>Timebase</span><span />
          {c.tracks.map((r) => (
            <RuleRow key={r.id} r={r} ro={ro} outs={outs} onChange={(f) => setRule(r.id, f)}
              onRemove={() => setC((x) => ({ ...x, tracks: x.tracks.filter((y) => y.id !== r.id) }))} />
          ))}
        </div>}
        {!c.tracks.length && <p className="m-0 text-text2 text-sm">No track conventions yet.</p>}
        {!ro && <div className="flex flex-wrap gap-2 mt-1">
          <Push small id="conv-add" data-info="Add Convention: a rule for tracks whose names start with a word, such as DX"
            onPress={() => setC((x) => ({ ...x, tracks: [...x.tracks, { id: newRuleId(), by, match: [], set: {} }] }))}>+ Add Convention</Push>
          <Push small id="conv-from-track" isDisabled={!sel} data-info={sel ? `Make from Selected Track: ${model.track(sel)?.name}'s first word, color, Output and timebase` : "Make from Selected Track: select a track first"}
            onPress={() => { const r = sel && ruleFromTrack(model, sel, by); if (r) setC((x) => ({ ...x, tracks: [...x.tracks, r] })); }}>Make from Selected Track</Push>
          {!c.tracks.some((r) => r.all) && <Push small id="conv-add-new" data-info="A convention for every new track, whatever its name (a rule for its name comes first when it is above)"
            onPress={() => setC((x) => ({ ...x, tracks: [...x.tracks, { id: newRuleId(), by, match: [], all: true, set: {} }] }))}>+ For New Tracks</Push>}
          {c.tracks.length > 0 && <Push small id="conv-apply" data-info="Apply to Existing Tracks: tracks whose names match get the color, Output and timebase, except what was set by hand. One undo step."
            onPress={applyExisting}>Apply to Existing Tracks</Push>}
        </div>}
      </section>
      <section className="flex flex-col gap-1.5" aria-label="Delivery">
        <h3 className={sheetH3}>Delivery</h3>
        <div className="grid grid-cols-[120px_1fr] items-center gap-x-2 gap-y-1.5">
          <label htmlFor="conv-stems" className="text-text2 text-sm">Stem Names</label>
          <input id="conv-stems" readOnly={ro} value={c.stemNames} placeholder="EP104_<stem>_v<version>.wav" spellCheck={false}
            data-info="Stem file names: <stem> is the track's name, <project>, <version> and <n> (01, 02…). Empty: 01 Kick.wav"
            onChange={(e) => setC((x) => ({ ...x, stemNames: e.target.value }))} className={cx(fieldClass, "text-sm")} />
          {preview && <><span /><span id="conv-stems-preview" className="text-text2 text-xs">{preview}</span></>}
          <label htmlFor="conv-version" className="text-text2 text-sm">Version</label>
          <input id="conv-version" readOnly={ro} value={ver} inputMode="numeric" data-info="The number <version> writes in stem names"
            onChange={(e) => { setVer(e.target.value); setError(""); }} className={cx(fieldClass, "w-20 tabular-nums")} />
          <span className="text-text2 text-sm">Loudness</span>
          <span className="flex items-center gap-2 text-sm">
            <input id="conv-lufs" aria-label="Integrated loudness target, LUFS" readOnly={ro} value={lufs} placeholder="−24" inputMode="decimal"
              data-info="The mix's integrated loudness target: Export warns when the mix misses it by more than 1 LU. Nothing changes the audio."
              onChange={(e) => { setLufs(e.target.value); setError(""); }} className={cx(fieldClass, "w-20 tabular-nums")} />LUFS
            <input id="conv-peak" aria-label="Highest true peak, dBTP" readOnly={ro} value={peak} placeholder="−2" inputMode="decimal"
              data-info="The highest true peak the mix may have: Export warns above it"
              onChange={(e) => { setPeak(e.target.value); setError(""); }} className={cx(fieldClass, "w-20 tabular-nums ml-2")} />dBTP true peak
          </span>
          <span />
          <Checkbox id="conv-stems-only" className="text-sm" isSelected={c.stemsOnly} isDisabled={ro}
            data-info="Stems: only the stem tracks. Export and agents' bounces make one file per track the rules route to (DX Stem, MX Stem…), as heard"
            onChange={(v) => setC((x) => ({ ...x, stemsOnly: v }))}>Stems: only the stem tracks{stemNamesOf(c) ? ` (${stemNamesOf(c)})` : ""}</Checkbox>
          <span />
          <Checkbox id="conv-save-version" className="text-sm" isSelected={c.saveVersion} isDisabled={ro} data-info="Save Version before export: each export saves a version named after its file first"
            onChange={(v) => setC((x) => ({ ...x, saveVersion: v }))}>Save Version before export</Checkbox>
        </div>
      </section>
      {error && <p role="alert" className="m-0 text-red text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        {!ro && <Push data-cancel onPress={() => act.projectSettings(false)}>Cancel</Push>}
        <Push type="submit" primary id="conventions-ok">{ro ? "Done" : "Save"}</Push>
      </div>
    </Form>
  );
}

function RuleRow({ r, ro, outs, onChange, onRemove }: { r: TrackRule; ro: boolean; outs: string[]; onChange: (f: (r: TrackRule) => TrackRule) => void; onRemove: () => void }) {
  const [text, setText] = useState(r.all ? "" : r.match.join(", "));
  const outOpts = [{ id: KEEP, label: "Keep" }, ...[...new Set([...outs, ...(r.set.out ? [r.set.out] : [])])].map((n) => ({ id: n, label: outs.includes(n) ? n : `${n} (no track yet)` }))];
  const set = (k: keyof TrackRule["set"], v: unknown) => onChange((x) => {
    const s = { ...x.set } as Record<string, unknown>;
    if (v === undefined || v === KEEP) delete s[k]; else s[k] = v;
    return { ...x, set: s as TrackRule["set"] };
  });
  return <>
    <span className="flex items-center gap-1.5 min-w-0" data-rule={r.id}>
      {r.all
        ? <span className="text-sm">New tracks</span>
        : <input aria-label="Track names start with" readOnly={ro} value={text} placeholder="DX, Dialog" spellCheck={false}
            data-info="Name prefixes, separated by commas, any case: DX matches DX 1, dx_boom and DX2, not DXtra"
            onChange={(e) => { setText(e.target.value); const m = e.target.value.split(",").map((x) => x.trim()).filter(Boolean); onChange((x) => ({ ...x, match: m })); }}
            className={cx(fieldClass, "flex-1 text-sm")} />}
    </span>
    <Select small label="Color" value={r.set.color === undefined ? KEEP : String(r.set.color)} isDisabled={ro} data-info="The color these tracks get"
      prefix={r.set.color !== undefined ? <span className="size-2.5 rounded-1 flex-none" style={{ background: TRACK[r.set.color] }} /> : undefined}
      options={[{ id: KEEP, label: "Keep" }, ...COLOR_NAMES.map((n, i) => ({ id: String(i), label: n }))]} onChange={(v) => set("color", v === KEEP ? undefined : Number(v))} />
    <Select small label="Output" value={r.set.out ?? KEEP} isDisabled={ro} options={outOpts} data-info="The track or return these tracks play into, by its name"
      onChange={(v) => set("out", v || undefined)} />
    <Select small label="Timebase" value={r.set.tb ?? KEEP} isDisabled={ro} data-info="Bars or Time (Pro Tools' tick and sample timebase)"
      options={[{ id: KEEP, label: "Keep" }, { id: "bars", label: "Bars" }, { id: "time", label: "Time" }]} onChange={(v) => set("tb", v || undefined)} />
    <span className="flex items-center gap-1.5 justify-end">
      {r.by && <span className="text-text2 text-xs whitespace-nowrap" data-info={`Written by ${r.by}`}>by {r.by}</span>}
      {!ro && <Push small aria-label={`Remove convention ${r.match.join(", ") || "New tracks"}`} data-remove-rule={r.id}
        data-info="Remove this convention. Tracks keep their color, Output and timebase." onPress={onRemove}>Remove</Push>}
    </span>
  </>;
}
