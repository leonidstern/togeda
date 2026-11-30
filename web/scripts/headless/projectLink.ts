// A project link (web/src/agentLink.ts) as a folder on this computer: the Togeda app keeps each project it opens
// in a folder (~/Music/Togeda/<name>, bridge/src/core/SongFolders.h) and remembers which folder is which project
// id in song-folders.json in its data folder. A link is looked up there; a folder the index doesn't know (moved,
// another data folder) is found by the id inside each project's .togeda. Nothing is fetched from anywhere.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { parseAgentLink } from "../../src/agentLink";
import { readSongFile } from "../../src/arrange/songFile";

export { parseAgentLink };

/** The app's data folders (Mac, Windows; DAW_BRIDGE_DATA for tests and other installs). */
function dataDirs(): string[] {
  const h = homedir();
  return [process.env.DAW_BRIDGE_DATA, join(h, "Library", "Application Support", "DAW Bridge"),
    join(process.env.LOCALAPPDATA ?? join(h, "AppData", "Local"), "Togeda Bridge")].filter((d): d is string => !!d && existsSync(d));
}

/** Where project folders are (TOGEDA_SONGS or DAW_BRIDGE_SONGS; Music/Togeda; Windows' fallback when OneDrive syncs Music). */
export function songRoots(): string[] {
  const h = homedir();
  return [...new Set([process.env.TOGEDA_SONGS, process.env.DAW_BRIDGE_SONGS, join(h, "Music", "Togeda"), join(h, "Togeda")]
    .filter((d): d is string => !!d && existsSync(d)))];
}

const hasSong = (dir: string) => { try { return statSync(dir).isDirectory() && readdirSync(dir).some((n) => n.endsWith(".togeda") && !n.startsWith(".")); } catch { return false; } };

/** The project's folder from the app's index, or null. */
function fromIndex(id: string): string | null {
  for (const d of dataDirs()) {
    let index: Record<string, { folder?: string }>;
    try { index = JSON.parse(readFileSync(join(d, "song-folders.json"), "utf8")); } catch { continue; }
    const folder = index[id]?.folder;
    if (!folder || folder.includes("/") || folder.includes("\\") || folder.startsWith(".")) continue;
    for (const root of songRoots()) if (hasSong(join(root, folder))) return join(root, folder);
  }
  return null;
}

/** The project's folder by the id in each folder's .togeda (newest folders first), or null. */
async function byScan(id: string): Promise<string | null> {
  for (const root of songRoots()) {
    const dirs = readdirSync(root).map((n) => join(root, n)).filter(hasSong).sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
    for (const dir of dirs) {
      for (const n of readdirSync(dir).filter((f) => f.endsWith(".togeda") && !f.startsWith("."))) {
        try { if ((await readSongFile(new Uint8Array(readFileSync(join(dir, n))))).project === id) return dir; } catch { /* not a project file */ }
      }
    }
  }
  return null;
}

/** The folder a project link names on this computer; throws, saying what to do, when there is none. */
export async function folderOfLink(link: string): Promise<string> {
  const id = parseAgentLink(link);
  if (id === "share") throw new Error(`${link} is a share link for people, not a project link: in Togeda, use Share › Copy Link for Agent`);
  if (!id) throw new Error(`${link} is not a project link`);
  const dir = fromIndex(id) ?? (await byScan(id));
  if (!dir) throw new Error(`project ${id} has no folder on this computer yet: open it in the Togeda app here once (it keeps a folder for agents), then try again`);
  return dir;
}
