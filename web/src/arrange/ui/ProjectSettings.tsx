// Project Settings (the gap plan's step 1, Leo 2026-10-28): the song's start
// timecode, as Pro Tools' Session Start, shared by everyone. Time stamps
// count from it: dropped WAVs land at their recorded time, Spot to Original
// Time Stamp puts clips back there, and every WAV Togeda writes carries it
// (bwf.ts). With a picture the picture sets it: Spot Video moves it.

import { useState } from "react";
import { Form } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, fieldClass, Push, Select, Sheet } from "../../ui/kit";
import { framesToTc, RATES, rateId, rateLabel, tcToFrames } from "../timecode";
import { useApp } from "./ctx";

export function ProjectSettingsSheet() {
  const app = useApp();
  useSignal(app.ui);
  const open = app.st.settings;
  return (
    <Sheet isOpen={open} onOpenChange={(o) => { if (!o) app.act.projectSettings(false); }} id="project-settings" label="Project Settings"
      className="w-[min(440px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {open && <SettingsBody />}
    </Sheet>
  );
}

function SettingsBody() {
  const { model, act, canEdit } = useApp();
  const now = model.startTc();
  const [rate, setRate] = useState(now.rate);
  const [text, setText] = useState(framesToTc(Math.floor(now.frames + 1e-6), now.rate));
  const [error, setError] = useState("");
  const [, bump] = useState(0);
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
      <h2 className="m-0 text-title font-medium">Project Settings</h2>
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
      {/* Agents propose (Leo 2026-11-28, pick 62): their note changes arrive as takes on a comment, not in the song. */}
      <Checkbox id="agents-propose" isDisabled={!canEdit()} isSelected={model.meta.get("agentsPropose") === true}
        onChange={(on) => { model.meta.set("agentsPropose", on); model.doc.commit(); bump((n) => n + 1); }}>
        <span className="text-sm">Agents propose changes</span>
      </Checkbox>
      <p className="m-0 -mt-2 text-text2 text-xs leading-[1.45]">Their note edits arrive as a take on a comment, to hear in place and keep, instead of changing the project.</p>
      {error && <p role="alert" className="m-0 text-red text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        {!ro && <Push data-cancel onPress={() => act.projectSettings(false)}>Cancel</Push>}
        <Push type="submit" primary id="settings-ok">{ro ? "Done" : "Save"}</Push>
      </div>
    </Form>
  );
}
