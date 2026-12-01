// The listen page's layout: the bar, the mix and the comments beside it (under it on a phone). The editor's panels
// (ui/Collab.tsx) are reused; everything else of ../arrange/ui/App.tsx stays out of this page.

import { AskHost } from "../ui/ask";
import { CollabBanner, CollabSheets, SidePanel } from "../arrange/ui/Collab";
import { ContextMenu } from "../arrange/ui/ContextMenu";
import { AppContext, type Ctx } from "../arrange/ui/ctx";
import { Toast } from "../arrange/ui/Toast";
import { UpdateBar } from "../arrange/ui/UpdateBar";
import { ListenBar, ListenStage } from "./Listen";

export function ListenApp({ ctx, project }: { ctx: Ctx; project: string }) {
  return (
    <AppContext.Provider value={ctx}>
      <ListenBar />
      <UpdateBar />
      <CollabBanner />
      <div id="middle" className="flex-1 min-h-0 flex relative max-[699px]:flex-col">
        <main id="arrangement" className="flex-1 min-w-0 flex flex-col relative bg-page max-[699px]:flex-none">
          <ListenStage />
        </main>
        <SidePanel />
      </div>
      <Toast />
      <CollabSheets project={project} />
      <ContextMenu />
      <AskHost />
    </AppContext.Provider>
  );
}
