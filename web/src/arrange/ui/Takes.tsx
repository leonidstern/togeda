// A/B/C takes on an agent's reply (Leo 2026-11-28, piano roll stage 3): you
// asked for a change on some bars; the agent answered with a few versions of
// them (`togeda takes`). Each label plays its take in place, looped over those
// bars, without saving anything: the clip, the timeline and the piano roll
// show it while it plays. Original goes back to what's in the song. Keep
// writes the take into the clip as one Undo step and says so in the thread.

import { Button } from "react-aria-components";
import { cx, Push } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import type { Reply, Thread } from "../collab";
import { takeNotes } from "../model";
import { noteDecision } from "../agentEdits";
import { useApp } from "./ctx";

/** A slot's setting before a sound take was first tried, per reply. */
const soundBefore = new Map<string, { hash: string | null; state: string | null }>();
const chip ="h-ctl-sm min-w-[28px] px-2 border-0 rounded-2 text-sm font-medium";

export function TakesRow({ t, r }: { t: Thread; r: Reply }) {
  const app = useApp();
  const { model, st, act, undo, canEdit, collab, ui } = app;
  useSignal(ui);
  const tk = r.takes!;
  const c = model.clipById(tk.clip);
  if (!c?.notes) return <p className="m-0 mt-1 text-text2 text-xs">The clip these takes were for isn't in the project any more.</p>;
  const a = model.midiTickOnTimeline(c, tk.s), b = model.midiTickOnTimeline(c, tk.e);
  const key = (i: number) => `${r.id}:${i}`;
  const trying = tk.list.findIndex((_, i) => st.tryTake?.key === key(i));
  // Sound takes (patch auditions): trying one sets its slot's setting as Undo skips, and Original puts back the
  // setting the slot had before the first try (kept per reply until a take is kept or Original is pressed).
  const sound = (i: number | null) => {
    const any = tk.list.find((x) => x.sound)?.sound;
    if (!any) return;
    const slot = model.track(any.track)?.fx.find((x) => x.key === any.key);
    if (!slot) return;
    const params = (slot.info ?? []).map((p) => ({ ...p, v: slot.params[p.id] ?? 0 }));
    if (!soundBefore.has(r.id)) soundBefore.set(r.id, { hash: slot.stateHash, state: slot.state });
    const was = soundBefore.get(r.id)!, snd = i === null ? null : tk.list[i].sound;
    undo.quiet("take", () => {
      if (snd) model.setFxStateHash(snd.track, snd.key, snd.plugin, snd.hash, params, false);
      else if (was.hash) model.setFxStateHash(any.track, any.key, any.plugin, was.hash, params, false);
      else if (was.state) model.setFxState(any.track, any.key, any.plugin, was.state, params, false);
    });
    if (i === null) soundBefore.delete(r.id);
  };
  const set = (i: number | null) => {
    sound(i);
    st.tryTake = i === null ? null : { clip: tk.clip, s: tk.s, e: tk.e, notes: takeNotes(tk, i), key: key(i) };
    act.invalidate();
    ui.bump();
  };
  const hear = (i: number) => {
    if (trying === i) { set(null); return; }
    set(i);
    act.setLoop(a, b);
    act.locate(a);
    act.play();
  };
  const keep = (i: number) => {
    const label = tk.list[i].label;
    // (A sound tried in place goes back first, so Keep is the one undoable change of the slot.)
    if (tk.list[i].sound) sound(null);
    const before = model.doc.oplogFrontiers(), by = r.author.replace(/^agent:/, "");
    undo.step(`Keep Take ${label}`, () => {
      model.keepTake(tk, i, by);
      // Which take was kept, for togeda taste learn (taste ear 5).
      noteDecision(model.doc, { kind: "take", by, what: t.body.slice(0, 200), at: Date.now(), before, comment: t.id, reply: r.id, kept: label });
      model.doc.commit();
    });
    // A kept sound stays: the slot isn't put back.
    soundBefore.delete(r.id);
    st.tryTake = null;
    act.invalidate();
    ui.bump();
    void collab()?.reply(t.id, `Kept ${label}.`);
  };
  return (
    <div data-takes={r.id} className="mt-1.5 flex flex-col gap-1.5">
      <div className="flex items-center gap-1" role="group" aria-label="Takes: tap one to hear it in place">
        {tk.list.map((x, i) => (
          <Button key={i} data-take={x.label} aria-pressed={trying === i} onPress={() => hear(i)}
            className={cx(chip, trying === i ? "bg-accent text-white" : "bg-ctl text-text")}>{x.label}</Button>
        ))}
        <Button data-take-original aria-pressed={trying < 0} onPress={() => set(null)}
          className={cx(chip, "ml-1", trying < 0 ? "bg-seg text-text" : "bg-ctl text-text2")}>Original</Button>
        <span className="flex-1" />
        {trying >= 0 && canEdit() && <Push small primary data-take-keep onPress={() => keep(trying)}>Keep {tk.list[trying].label}</Push>}
      </div>
      {trying >= 0 && <span className="text-text2 text-xs">Playing {tk.list[trying].label} in place, looped. Not saved until you keep it.</span>}
    </div>
  );
}
