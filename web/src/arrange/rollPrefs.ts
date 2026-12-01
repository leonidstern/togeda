// The piano roll's view settings per person (Leo 2026-11-29, picks 71, 72, 74): its lanes, their height,
// the row height and Expand, kept in this browser like the launcher's place.

import type { LocalState } from "./ui/ctx";
import { appState } from "../appState";

/** A lane's height: 30 px or more, at most what a tall expanded Clip View can give one. */
export const LANE_MIN = 30, LANE_MAX = 2000;
/** The piano roll's lanes, lane height, row height and Expand, per person (Leo 2026-11-29, picks 71, 72, 74). */
const ROLL_KEY = "togeda.roll";
export function rollPrefs(): Pick<LocalState, "rollLanes" | "rollLaneH" | "rollRow" | "rollExpanded"> {
  const d = { rollLanes: ["vel"] as LocalState["rollLanes"], rollLaneH: 52, rollRow: 10, rollExpanded: false };
  try {
    const v = JSON.parse(appState.getItem(ROLL_KEY) ?? "{}");
    const lanes = Array.isArray(v.lanes) ? v.lanes.filter((l: unknown) => typeof l === "string" && /^(vel|chance|cc:\w+)$/.test(l)).slice(0, 2) : d.rollLanes;
    const num = (x: unknown, a: number, b: number, dv: number) => (typeof x === "number" && x >= a && x <= b ? Math.round(x) : dv);
    return { rollLanes: lanes, rollLaneH: num(v.laneH, LANE_MIN, LANE_MAX, 52), rollRow: num(v.row, 6, 24, 10), rollExpanded: v.expanded === true };
  } catch { return d; }
}
export function keepRollPrefs(s: Pick<LocalState, "rollLanes" | "rollLaneH" | "rollRow" | "rollExpanded">) {
  try { appState.setItem(ROLL_KEY, JSON.stringify({ lanes: s.rollLanes, laneH: s.rollLaneH, row: s.rollRow, expanded: s.rollExpanded })); } catch { /* private window */ }
}
