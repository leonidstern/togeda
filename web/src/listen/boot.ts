// A project's page (arrange.html, /p/<id>): a browser listens and comments (Leo 2026-11-30); making music is the
// Togeda app's. The page draws #boot itself (the Slab over "Opening the project", as the app's loader) and this small
// file starts the Slab's motions, then loads the listen view (./main.tsx), which removes #boot once it's ready.
// Imported statically, the view would load before this file runs and the Slab would stand empty until then.

// The page's styles come with this file, so #boot has its look before the view arrives.
import "../theme.css";
import { runLoader } from "../arrange/ui/loaderMotion";

const svg = document.querySelector<SVGSVGElement>("#boot svg");
const stop = svg ? runLoader(svg) : () => {};
import("./main").catch((e: unknown) => {
  console.error(e);
  stop();
  const text = document.querySelector("#boot span");
  if (text) text.textContent = "Couldn't open the project. Reload the page to try again.";
});
