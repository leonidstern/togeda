// Home page entry: signed out shows sign-in, signed in the project list (./Home.tsx).

import "../theme.css";
import { createRoot } from "react-dom/client";
import { AskHost } from "../ui/ask";
import { api, ApiError, displayName, signedIn, type Me } from "../account";
import { meReply } from "../replies";
import { Bar, Projects, SignIn } from "./Home";
import { registerServiceWorker } from "../offline";
import { blockNativeMenu } from "../ui/nativeMenu";

registerServiceWorker();
blockNativeMenu(); // a project card's right-click opens its ••• menu
const root = createRoot(document.getElementById("root")!);

if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main id="app" className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><SignIn /></main></>);
} else {
  let me: Me;
  let note = "";
  try {
    me = await api("/v1/me", { schema: meReply });
  } catch (e) {
    me = { id: "", email: "", name: await displayName() };
    note = e instanceof ApiError && e.status === 401
      ? "The server did not accept your sign-in. Sign out and sign in again."
      : `Could not reach the server: ${String(e)}`;
  }
  root.render(<><Projects initialMe={me} initialNote={note} /><AskHost /></>);
}
