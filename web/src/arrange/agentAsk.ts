// Ask Agent (Leo 2026-11-28, "try it"): a comment sent to an agent from the
// Togeda window. The app starts Claude Code on the project's folder with the
// comment as its task (bridge Bridge::handleAgents, allowed only the togeda
// command line); its edits and its reply come in as any agent's do
// (songFolder.ts' look). Only in the app: a browser can't start programs.
// The thread's Claude session is kept per project, so asking again in the
// same thread goes on where it left off.
import { inApp } from "../app";
import type { BridgeClient } from "./bridge/client";
import { appState } from "../appState";

let bridge: BridgeClient | null = null;
const working = new Set<string>();      // threads an agent works on now
const failed = new Map<string, string>(); // a thread's last run that failed: why
let changed: () => void = () => {};
const KEY = "togeda.agentSessions";

const sessions = (): Record<string, string> => { try { return JSON.parse(appState.getItem(KEY) ?? "{}") as Record<string, string>; } catch { return {}; } };
const keep = (thread: string, session: string) => { try { appState.setItem(KEY, JSON.stringify({ ...sessions(), [thread]: session })); } catch { /* full or off */ } };

/** Wires the app's connection; `onChange` redraws the comments when a run starts or ends. */
export function startAgentAsk(b: BridgeClient, onChange: () => void, toast: (text: string) => void): void {
  if (!inApp) return;
  bridge = b;
  changed = onChange;
  b.onAgentDone = (m) => {
    working.delete(m.thread);
    if (m.session) keep(m.thread, m.session);
    if (m.ok) failed.delete(m.thread);
    else { failed.set(m.thread, m.message ?? "The agent stopped."); toast(`Agent: ${m.message ?? "it stopped."}`); }
    changed();
  };
}

/** Whether Ask Agent can show: in the Togeda app with its connection up. */
export const canAskAgent = () => !!bridge && bridge.state === "ready";
export const agentWorking = (thread: string) => working.has(thread);
/** Some thread's agent is at work now. */
export const anyAgentWorking = () => working.size > 0;
export const agentFailed = (thread: string) => failed.get(thread) ?? null;
/** The thread was asked before (a reply there goes on in that session). */
export const agentAsked = (thread: string) => !!sessions()[thread];

/** Sends the comment (already posted in `thread`) to an agent; the song file is written first, so the agent reads it. */
export async function askAgent(project: string, thread: string, text: string): Promise<void> {
  if (!bridge || working.has(thread)) return;
  working.add(thread);
  failed.delete(thread);
  changed();
  try {
    await (await import("./songFolder")).flushSongFolder(); // the Mac app only: a browser never asks
    await bridge.agentAsk(project, thread, text, sessions()[thread]);
  } catch (e) {
    working.delete(thread);
    failed.set(thread, (e as Error).message);
    changed();
    throw e;
  }
}

export function stopAgent(thread: string): void {
  bridge?.agentStop(thread);
}
