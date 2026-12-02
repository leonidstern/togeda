// What a page keeps between visits: the projects on this computer, the sign-in session and each person's settings.
// localStorage, read and written through here so a blocked storage never throws on a read. (It went through the
// Togeda window's app while the Mac app was a web view; that window is gone, Leo 2026-12-02.)

function local(): Storage | null {
  try { return typeof localStorage === "undefined" ? null : localStorage; } catch { return null; }
}

export const appState = {
  getItem(key: string): string | null {
    try { return local()?.getItem(key) ?? null; } catch { return null; }
  },
  /** Throws when storage is full, as localStorage does: callers catch it. */
  setItem(key: string, value: string): void {
    local()?.setItem(key, value);
  },
  removeItem(key: string): void {
    try { local()?.removeItem(key); } catch { /* blocked */ }
  },
};
