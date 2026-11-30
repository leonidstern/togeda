// Which sounds the open project's folder holds on this Mac, apart from ./songFolder.ts so the plug-in client
// (./bridge/client.ts) can ask without loading the folder code: a drum kit plays only once all its sounds are
// there (./sampler.ts), and it is sent again each time sounds land in the folder.

let has: (project: string, hash: string) => boolean = () => false;
const landed = new Set<() => void>();

/** Whether the open project's folder holds this sound on this Mac. */
export function songFolderHas(project: string, hash: string): boolean { return has(project, hash); }
/** A call each time sounds land in the open project's folder. */
export function onSongAudio(f: () => void): () => void { landed.add(f); return () => landed.delete(f); }

/** For ./songFolder.ts: what it holds, and that sounds landed. */
export function songAudioFrom(f: (project: string, hash: string) => boolean): void { has = f; }
export function songAudioLanded(): void { for (const f of landed) f(); }
