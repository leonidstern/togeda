// Dropouts you can find (native engine spec, idea 5: Ardour's xrun markers,
// Pro Tools 2021.6's messages that name the cause). Every dropout heard while
// playing goes in this list with where it happened on the timeline and why:
// the browser's output ran late (the computer was busy), a track's plug-ins
// came back from Togeda Bridge too late (it played without them for a
// moment), a long file wasn't read from disk in time, or audio didn't fit
// in memory. The Audio menu lists them and the ruler marks them; nothing
// stops playback. The list is this tab's only, not part of the project.

export type DropCause = "output" | "plugins" | "disk" | "memory";
export type Drop = {
  /** Where on the timeline, in ticks (about: the engine is asked once a second). */
  tick: number;
  /** When, ms since the epoch. */
  at: number;
  cause: DropCause;
  /** How many dropouts this line stands for. */
  n: number;
  /** For plug-ins: the track, and its heaviest plug-in when Togeda Bridge reported one. */
  track?: string;
  plugin?: string;
};

const MAX = 200;
/** Dropouts of the same cause and track this close together are one line. */
const MERGE_MS = 3000;

export class DropoutLog {
  readonly list: Drop[] = [];
  private listeners = new Set<() => void>();

  onChange(f: () => void): () => void { this.listeners.add(f); return () => this.listeners.delete(f); }

  add(d: Omit<Drop, "at" | "n"> & { n?: number }, now = Date.now()) {
    const n = d.n ?? 1;
    if (n <= 0) return;
    let last: Drop | undefined;
    for (let i = this.list.length - 1; i >= 0 && !last; i--) if (this.list[i].cause === d.cause && this.list[i].track === d.track) last = this.list[i];
    if (last && now - last.at < MERGE_MS) {
      last.n += n;
      last.at = now;
      if (d.plugin) last.plugin = d.plugin;
    } else {
      this.list.push({ tick: d.tick, at: now, cause: d.cause, n, track: d.track, plugin: d.plugin });
      if (this.list.length > MAX) this.list.splice(0, this.list.length - MAX);
    }
    this.listeners.forEach((f) => f());
  }

  clear() {
    this.list.length = 0;  // the same array: the timeline's scene holds it
    this.listeners.forEach((f) => f());
  }

  total(): number { return this.list.reduce((a, d) => a + d.n, 0); }
}

/** Per link, the Bridge dropout count last seen: the worker counts since Play, so a smaller number means a new Play. */
export class LinkDropWatch {
  private last = new Map<string, number>();
  /** Each track's new dropouts since the last call. */
  take(links: { track: string; dropouts: number }[]): { track: string; n: number }[] {
    const out: { track: string; n: number }[] = [];
    for (const l of links) {
      const was = this.last.get(l.track) ?? 0;
      const n = l.dropouts >= was ? l.dropouts - was : l.dropouts;
      this.last.set(l.track, l.dropouts);
      if (n > 0) out.push({ track: l.track, n });
    }
    return out;
  }
}

/** What a line says, for the Audio menu. */
export function dropText(d: Drop, trackName: (id: string) => string): string {
  switch (d.cause) {
    case "output": return "The computer was too busy to keep up";
    case "plugins": {
      const t = d.track ? trackName(d.track) : "A track";
      return `${t}: plug-ins came back late${d.plugin ? ` (heaviest: ${d.plugin})` : ""}`;
    }
    case "disk": return "A long file wasn't read from disk in time";
    case "memory": return "Audio memory full: some clips stayed silent";
  }
}
