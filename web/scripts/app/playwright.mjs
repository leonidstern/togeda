// `chromium` for tests that should also run in the Togeda window: with
// APP_DRIVER=1 (or --app) the first context a test opens at a time is the
// Mac app's window (./page.mjs: "you"), every other one stays headless
// Chromium (collaborators, phones). Without it, plain Playwright.
//
//   import { chromium } from "./app/playwright.mjs";   // instead of "playwright"
import { chromium as real, devices } from "playwright";
import { appBinary, wanted } from "./driver.mjs";
import { AppContext } from "./page.mjs";

export { devices };
export const inApp = () => wanted() && !!appBinary();

let busy = false;

function wrap(browser) {
  const plain = browser.newContext.bind(browser);
  const newContext = async (options = {}) => {
    if (busy || options.isMobile || options.forceBrowser) return plain(options);
    busy = true;
    const ctx = new AppContext(options);
    ctx.onClose = () => { busy = false; };
    return ctx.init();
  };
  const newPage = async (options = {}) => (await newContext(options)).newPage();
  return new Proxy(browser, {
    get(target, prop) {
      if (prop === "newContext") return newContext;
      if (prop === "newPage") return newPage;
      const v = Reflect.get(target, prop);
      return typeof v === "function" ? v.bind(target) : v;
    },
  });
}

const launch = async (options) => {
  const b = await real.launch(options);
  if (!wanted()) return b;
  if (!appBinary()) throw new Error("APP_DRIVER is set but TOGEDA_APP isn't a Togeda app build with the test driver");
  return wrap(b);
};
export const chromium = new Proxy(real, {
  get(target, prop) {
    if (prop === "launch") return launch;
    const v = Reflect.get(target, prop);
    return typeof v === "function" ? v.bind(target) : v;
  },
});
