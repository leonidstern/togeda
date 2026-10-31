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

const svg = document.querySelector<SVGSVGElement>("#boot svg");
const stop = svg ? runLoader(svg) : () => {};
import("./main").catch((e: unknown) => {
  // The app didn't load or couldn't open the project: say so instead of loading for ever.
  console.error(e);
  stop();
  const text = document.querySelector("#boot span");
  if (text) text.textContent = "Couldn't open the project. Reload the page to try again.";
});
