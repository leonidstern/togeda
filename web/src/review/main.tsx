// A reviewer's link, /r/<token> (or an album's, /a/<album-name>/<code>: ./Album.tsx) (video design v9 section G; Leo 2026-10-28:
// the viewer page in a simpler mode). Reads the review, then opens the
// project page in review mode on a computer, or the lighter phone layout
// (./Phone.tsx) below 700 px or on a touch screen: the project page holds the whole mix decoded
// (about 460 MB for 20 minutes), more than a phone lets a page keep. A song
// with no picture gets the lighter page on a computer too, laid out wide
// (Leo 2026-11-08, song reviews): the project page's tracks and timecode are
// for picture work.

import "../theme.css";
import { createRoot } from "react-dom/client";
import { blockNativeMenu } from "../ui/nativeMenu";
import { albumCodeIn, loadAlbum, loadReview, reviewTitle, reviewToken, setReview } from "./data";
import { Ended } from "../ui/Ended";

const token = reviewToken();
const root = document.getElementById("root")!;
const say = (text: string) => { root.textContent = ""; createRoot(root).render(<Ended text={text} />); };
// Touch screens get it too (a phone on its side, an iPad): the project page is made for a mouse.
const phone = matchMedia("(max-width: 699px), (pointer: coarse)").matches;

blockNativeMenu();
const album = albumCodeIn(location.pathname);
if (album) {
  // An album (Leo 2026-11-08): its songs, each opening in the song page.
  try {
    const a = await loadAlbum(album);
    if ("expired" in a) say(`This album link has ended. Ask ${a.by || "the person who sent it"} for a new one.`);
    else {
      document.title = `${a.name} · Togeda`;
      const { Album } = await import("./Album");
      createRoot(root).render(<Album code={album} initial={a} wide={!phone} />);
    }
  } catch (e) {
    console.warn(e);
    say("This album link doesn't open. Check that it's the whole link, or ask for a new one.");
  }
} else if (!token) say("This review link isn't complete. Copy the whole link from the message you got.");
else {
  try {
    const r = await loadReview(token);
    if ("expired" in r) say(`This review link has ended. Ask ${r.by || "the person who sent it"} for a new one.`);
    else {
      document.title = `${reviewTitle(r)} · ${r.project} · Togeda`;
      setReview({ token, data: r });
      if (phone || !r.picture) {
        const { Phone } = await import("./Phone");
        createRoot(root).render(<Phone token={token} initial={r} wide={!phone} />);
      } else await import("../arrange/main");
    }
  } catch (e) {
    console.warn(e);
    say("This review link doesn't open. Check that it's the whole link, or ask for a new one.");
  }
}
