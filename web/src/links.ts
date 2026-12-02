// Prettier links (Leo 2026-10-29, picks 1 and 6): a project's link is
// /p/<song-name>/<code> and a reviewer's /r/<song-name>-v<n>/<code>. Only the
// 16-letter code counts (services/api/src/links.rs); the name is for people
// reading the link, so renaming the song never breaks one. Older links
// (/p/<id>?link=<token>, /r/<token>) keep working.

/** This site's address (studio.togeda.app): links are made for it. */
export const WEB_ORIGIN = typeof location === "undefined" ? "" : location.origin;

/** The Togeda app opens this project (togeda-bridge://open/p/<id>). */
export const appLink = (project: string) => `togeda-bridge://open/p/${project}`;

/** A link's short code: 16 letters and digits. */
const CODE = "[0-9A-Za-z]{16}";

/** The song's name as a link part: "Night Drive" is night-drive, accents dropped; "song" when nothing is left. */
export function slug(name: string): string {
  const s = name.normalize("NFKD").replace(/[̀-ͯ]/g, "").toLowerCase()
    .replace(/&/g, " and ").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
  return s.slice(0, 48).replace(/-+$/, "") || "song";
}

export const projectLink = (name: string, code: string) => `${WEB_ORIGIN}/p/${slug(name)}/${code}`;
export const reviewLink = (name: string, n: number, code: string) => `${WEB_ORIGIN}/r/${slug(name)}-v${n}/${code}`;

/** An album reviewer's link (Leo 2026-11-08, album reviews): /a/<album-name>/<code>. */
export const albumLink = (name: string, code: string) => `${WEB_ORIGIN}/a/${slug(name)}/${code}`;

/** The code in a /p/<name>/<code>, /r/<name>/<code> or /a/<name>/<code> address. */
export function codeIn(path: string, page: "p" | "r" | "a"): string | null {
  return new RegExp(`^/${page}/[^/]+/(${CODE})/?$`).exec(path)?.[1] ?? null;
}
