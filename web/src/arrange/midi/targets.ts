// What a MIDI mapping can move (MIDI Map mode, Leo 2026-10-28), by key:
//
//   vol:<track>  pan:<track>  mute:<track>  solo:<track>     "master" is Main
//   send:<track>:<return>
//   macro:<track>:<rack>:<n>  param:<track>:<slot>:<param id>
//   clip:<track>:<scene>  scene:<scene>  stopall
//   play  stop  loop  sel:vol  sel:pan  sel:send:<i>  sel:mute  sel:solo  sel:prev  sel:next
//
// The last row exists in every project, so those mappings are saved with
// the person's account; the rest name things in one project and are saved
// in it, under the person (./control.ts). Every value is 0..1 here, in the
// control's own travel: volume follows the fader law, pan runs left to right.

import { dbToPos, posToDb } from "../values";
import { macroValue, returnLetter, sendKey, SEND_OFF_DB, type Model, type Track } from "../model";
import type { BridgeClient } from "../bridge/client";
import type { LocalState } from "../ui/ctx";
import type { Session } from "../session";

/** cont: a knob or fader; toggle: on or off; trigger: a press does something. */
export type TargetKind = "cont" | "toggle" | "trigger";
export type Target = {
  kind: TargetKind;
  /** What the mapping list shows: "Bass · Volume". */
  label: string;
  /** In every project (saved with the account), or this project's. */
  global: boolean;
  get(): number;
  /** cont: commit false while it moves, then once with true. toggle and trigger: a press. */
  set(v: number, commit: boolean): void;
};

/** What targets read and call; main.tsx makes it. */
export type MidiHost = {
  model: Model; st: LocalState; bridge: BridgeClient; session: Session;
  canEdit(): boolean;
  volume(id: string, db: number, commit: boolean): void;
  pan(id: string, v: number, commit: boolean): void;
  send(track: string, ret: string, db: number, commit: boolean): void;
  mute(id: string): void;
  solo(id: string): void;
  selectTrack(id: string): void;
  playing(): boolean;
  play(): void;
  stop(): void;
  toggleLoop(): void;
  launch(track: string, scene: string): void;
  launchScene(scene: string): void;
  stopAll(): void;
  /** The Session clip a track plays now, or null. */
  playingClip(track: string): string | null;
};

export const GLOBAL_KEYS = /^(play|stop|loop|vol:master|sel:.*)$/;

// Send knob travel 0..1 is the fader law's -inf..0 dB part, as in the Session mixer.
const toKnob = (db: number) => dbToPos(Math.min(0, db)) / 0.8;
const fromKnob = (v: number) => (v <= 0.001 ? SEND_OFF_DB : posToDb(Math.min(1, v) * 0.8));

const press = (fn: () => void) => (_v: number, commit: boolean) => { if (commit) fn(); };

export function target(h: MidiHost, key: string): Target | null {
  const { model, st } = h;
  const [kind, a = "", b = "", c = ""] = key.split(":");
  const global = GLOBAL_KEYS.test(key);
  const track = (id: string): Track | undefined => model.track(id);
  const named = (id: string) => (id === "master" ? "Main" : track(id)?.name ?? "");
  const t = (k: TargetKind, label: string, get: () => number, set: Target["set"]): Target => ({ kind: k, label, global, get, set });

  switch (kind) {
    case "vol": {
      if (a !== "master" && !track(a)) return null;
      return t("cont", `${named(a)} · Volume`,
        () => dbToPos(st.liveVol.get(a) ?? (a === "master" ? model.master().volumeDb : track(a)?.volumeDb ?? 0)),
        (v, commit) => h.volume(a, posToDb(v), commit));
    }
    case "pan":
      if (!track(a)) return null;
      return t("cont", `${named(a)} · Pan`, () => ((st.livePan.get(a) ?? track(a)?.pan ?? 0) + 1) / 2,
        (v, commit) => h.pan(a, Math.round((v * 2 - 1) * 100) / 100, commit));
    case "send": {
      const i = model.returns().findIndex((r) => r.id === b);
      if (!track(a) || i < 0) return null;
      return t("cont", `${named(a)} · Send ${returnLetter(i)}`,
        () => toKnob(st.liveVol.get(sendKey(a, b)) ?? track(a)?.sends[b]?.[0] ?? SEND_OFF_DB),
        (v, commit) => h.send(a, b, fromKnob(v), commit));
    }
    case "mute":
      if (!track(a)) return null;
      return t("toggle", `${named(a)} · Mute`, () => (track(a)?.mute ? 1 : 0), press(() => h.mute(a)));
    case "solo":
      if (!track(a)) return null;
      return t("toggle", `${named(a)} · Solo`, () => (st.solo.has(a) ? 1 : 0), press(() => h.solo(a)));
    case "macro": {
      const n = Number(c);
      const tr = model.fxTracks().find((x) => x.id === a), rack = tr?.racks.find((r) => r.id === b);
      if (!tr || !rack || !(n >= 0 && n < rack.macros.length)) return null;
      const m = () => model.fxTracks().find((x) => x.id === a)?.racks.find((r) => r.id === b)?.macros[n];
      return t("cont", `${tr.name} · ${rack.name} · ${m()?.name ?? `Macro ${n + 1}`}`, () => m()?.v ?? 0, (v, commit) => {
        const mac = m();
        if (!mac) return;
        model.setMacro(a, b, n, v, false);
        for (const mp of mac.maps) setParam(h, a, mp.slot, mp.param, macroValue(mp, v));
        if (commit) model.doc.commit();
      });
    }
    case "param": {
      const pid = key.slice(`param:${a}:${b}:`.length);
      const tr = model.fxTracks().find((x) => x.id === a), slot = tr?.fx.find((s) => s.key === b);
      if (!tr || !slot || !pid) return null;
      const live = h.bridge.params.get(`${a}|${b}`)?.find((p) => p.id === pid);
      const name = live?.name ?? slot.info?.find((p) => p.id === pid)?.name ?? `Parameter ${pid}`;
      return t("cont", `${tr.name} · ${slot.name} · ${name}`,
        () => model.fxTracks().find((x) => x.id === a)?.fx.find((s) => s.key === b)?.params[pid]
          ?? h.bridge.params.get(`${a}|${b}`)?.find((p) => p.id === pid)?.v ?? 0,
        (v, commit) => { setParam(h, a, b, pid, v); if (commit) model.doc.commit(); });
    }
    case "clip": {
      const scene = h.session.scenes().find((s) => s.id === b);
      if (!track(a) || !scene) return null;
      return t("trigger", `${named(a)} · ${scene.name || "Scene"} slot`,
        () => { const id = h.session.at(a, b)?.id; return id && h.playingClip(a) === id ? 1 : 0; },
        press(() => h.launch(a, b)));
    }
    case "scene": {
      const i = h.session.scenes().findIndex((s) => s.id === a);
      if (i < 0) return null;
      const name = h.session.scenes()[i].name;
      return t("trigger", `Launch scene ${i + 1}${name ? ` (${name})` : ""}`, () => 0, press(() => h.launchScene(a)));
    }
    case "stopall": return t("trigger", "Stop all clips", () => 0, press(() => h.stopAll()));
    case "play": return t("trigger", "Play", () => (h.playing() ? 1 : 0), press(() => h.play()));
    case "stop": return t("trigger", "Stop", () => 0, press(() => h.stop()));
    case "loop": return t("toggle", "Loop", () => (st.loop.on ? 1 : 0), press(() => h.toggleLoop()));
    case "sel": {
      if (a === "prev" || a === "next") {
        return t("trigger", a === "prev" ? "Select previous track" : "Select next track", () => 0, press(() => {
          const list = [...model.tracks(), ...model.returns()], at = list.findIndex((x) => x.id === st.selectedTrack);
          const next = list[Math.max(0, Math.min(list.length - 1, at < 0 ? 0 : at + (a === "next" ? 1 : -1)))];
          if (next) h.selectTrack(next.id);
        }));
      }
      // The selected track's control: whatever track is selected when it moves.
      const sub = () => {
        const id = st.selectedTrack && st.selectedTrack !== "master" ? st.selectedTrack : null;
        if (a === "vol") return target(h, `vol:${st.selectedTrack ?? "master"}`);
        if (!id) return null;
        if (a === "send") { const r = model.returns()[Number(b)]; return r ? target(h, `send:${id}:${r.id}`) : null; }
        return target(h, `${a}:${id}`);
      };
      const what = a === "vol" ? "Volume" : a === "pan" ? "Pan" : a === "mute" ? "Mute" : a === "solo" ? "Solo"
        : a === "send" ? `Send ${returnLetter(Number(b))}` : null;
      if (!what) return null;
      return t(a === "mute" || a === "solo" ? "toggle" : "cont", `Selected track · ${what}`,
        () => sub()?.get() ?? 0, (v, commit) => sub()?.set(v, commit));
    }
  }
  return null;
}

/** A plug-in parameter: to the plug-in now (when Bridge runs it here), and into the project for everyone. */
function setParam(h: MidiHost, track: string, slot: string, id: string, v: number) {
  const x = Math.max(0, Math.min(1, v));
  if (h.bridge.chains.get(track)?.slots.find((s) => s.key === slot)?.status === "ok") h.bridge.setParamById(track, slot, id, x);
  h.model.setFxParam(track, slot, id, x, false);
}

/** Targets that are always there, for the MIDI panel (learned by clicking them there). */
export function alwaysThere(model: Model): { key: string; label: string }[] {
  return [
    { key: "play", label: "Play" }, { key: "stop", label: "Stop" }, { key: "loop", label: "Loop" },
    { key: "vol:master", label: "Main Volume" },
    { key: "sel:vol", label: "Selected Volume" }, { key: "sel:pan", label: "Selected Pan" },
    { key: "sel:mute", label: "Selected Mute" }, { key: "sel:solo", label: "Selected Solo" },
    ...model.returns().map((_, i) => ({ key: `sel:send:${i}`, label: `Selected Send ${returnLetter(i)}` })),
    { key: "sel:prev", label: "Previous Track" }, { key: "sel:next", label: "Next Track" },
  ];
}
