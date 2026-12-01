// The project page's entry (arrange.html). Before this the page stayed blank while the app
// downloaded and opened the project, and the loader came only after (Leo 2026-10-31). Now the
// page draws #boot itself: the same Slab and "Opening the project" as the loader over the
// timeline (ui/ProjectLoader.tsx), over the whole window. This small file starts the Slab's
// motions and then loads the app (./main.tsx), which removes #boot once the canvas and engine are
// ready, so the whole arrangement shows at once. Imported statically, the app would load before
// this file runs and the Slab would stand empty until then.

// The page's styles come with this file, so #boot has its look before the app arrives.
import "../theme.css";
import { runLoader } from "./ui/loaderMotion";
import { listensHere } from "../listen/decide";

const svg = document.querySelector<SVGSVGElement>("#boot svg");
const stop = svg ? runLoader(svg) : () => {};
// A browser opens the listen view (../listen/main.tsx, its own small graph); the Togeda window, a version's preview and
// a dev user on the local stack open the editor (./main.tsx). Decided here, before either is imported.
const failed = async (e: unknown) => {
  // The app didn't load or couldn't open the project. Open an empty project instead (Leo 2026-11-28, "open
  // empty project if something like this ever happens"): a new one only on this computer, so work can go on and
  // the project that failed waits in Projects. Only once: if the empty one fails too, say so instead of loading
  // for ever (or looping).
  console.error(e);
  const params = new URLSearchParams(location.search);
  if (!params.has("empty") && !location.pathname.startsWith("/r/")) {
    try {
      const { addLocalProject } = await import("../localProjects");
      const { id } = addLocalProject("Untitled");
      const next = new URLSearchParams();
      next.set("empty", "1");
      const dev = params.get("dev_user");
      if (dev) next.set("dev_user", dev);
      location.replace(`/p/${id}?${next}`);
      return;
    } catch (err) {
      console.error(err);
    }
  }
  stop();
  const text = document.querySelector("#boot span");
  if (text) text.textContent = "Couldn't open the project. Reload the page to try again.";
};
if (listensHere()) {
  import("../listen/main").catch((e: unknown) => {
    console.error(e);
    stop();
    const text = document.querySelector("#boot span");
    if (text) text.textContent = "Couldn't open the project. Reload the page to try again.";
  });
} else import("./main").catch(failed);
