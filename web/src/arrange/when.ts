// A version's time as the panels write it. Its own file so the listen page needs none of ./browser.ts (the editor's library, drag and decode code).

/** A version's time: "Today, 7:31 PM", "Yesterday, 6:02 PM", "Oct 27, 7:31 PM" (no seconds). */
export function whenAt(ms: number): string {
  const d = new Date(ms), now = new Date();
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return `${diff === 0 ? "Today" : diff === 1 ? "Yesterday" : d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${time}`;
}
