// Find Track (Pro Tools' Scroll to Track, Cmd+Option+F): type part of a
// track's name, Return goes to the first match (or the one picked with the
// arrows); a hidden track is shown again for me.

import { useState } from "react";
import { Button } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, fieldClass, Sheet, sheetH2 } from "../../ui/kit";
import { useApp } from "./ctx";

export function FindTrack() {
  const app = useApp();
  useSignal(app.ui);
  const { st, act, model } = app;
  return (
    <Sheet isOpen={st.findTrack} onOpenChange={act.findTrack} id="find-track" label="Find Track" className="w-[min(360px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {st.findTrack && <Body close={() => act.findTrack(false)} go={(id) => { act.findTrack(false); act.showTrack(id); }}
        tracks={[...model.tracks(), ...model.returns()].map((t) => ({ id: t.id, name: t.name, color: app.trackColor(t), hidden: st.hidden.has(t.id) }))} />}
    </Sheet>
  );
}

function Body({ tracks, go, close }: { tracks: { id: string; name: string; color: string; hidden: boolean }[]; go: (id: string) => void; close: () => void }) {
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const words = q.trim().toLowerCase();
  const found = tracks.filter((t) => t.name.toLowerCase().includes(words)).slice(0, 12);
  const i = Math.min(at, Math.max(0, found.length - 1));
  return (
    <div className="flex flex-col gap-3">
      <h2 className={sheetH2}>Find Track</h2>
      <input aria-label="Track name" autoFocus value={q} placeholder="Part of a track's name" className={cx(fieldClass, "w-full")}
        onChange={(e) => { setQ(e.target.value); setAt(0); }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") { e.preventDefault(); setAt(Math.min(found.length - 1, i + 1)); }
          else if (e.key === "ArrowUp") { e.preventDefault(); setAt(Math.max(0, i - 1)); }
          else if (e.key === "Enter") { e.preventDefault(); if (found[i]) go(found[i].id); }
          else if (e.key === "Escape") close();
        }} />
      <div role="listbox" aria-label="Tracks" className="flex flex-col gap-px">
        {found.map((t, n) => (
          <Button key={t.id} data-find={t.id} onPress={() => go(t.id)}
            className={cx("h-ctl flex items-center gap-2 px-2 border-0 rounded-2 text-left text-sm", n === i ? "bg-accent text-white" : "bg-transparent text-text hover:bg-white/6")}>
            <span className="w-1 self-stretch my-1 rounded-1 flex-none" style={{ background: t.color }} />
            <span className="flex-1 break-words">{t.name}</span>
            {t.hidden && <span className={cx("text-xs", n === i ? "text-white/85" : "text-text3")}>Hidden</span>}
          </Button>
        ))}
        {!found.length && <p className="m-0 px-2 py-1 text-sm text-text2">No track has “{q.trim()}” in its name.</p>}
      </div>
    </div>
  );
}
