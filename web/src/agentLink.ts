// A project's link for agents (Leo 2026-11-28, "need link in a project so i can send it to agent/claude app",
// picks 1 and 2): Copy Link for Agent puts togeda://project/<id>/<name> and a line on what to run on the
// clipboard; every `togeda` command (web/scripts/headless/projectLink.ts) takes the link wherever it takes a
// project folder and finds the folder the Togeda app keeps for that project on this computer. The link is only
// an id: it opens nothing anywhere else, so pasting it gives no one access. The project's own address
// (https://studio.togeda.app/p/<id>) works the same way. No imports: the page and the CLI both read it.

/** The link: togeda://project/<id>/<name> (the name is for people reading it; only the id counts). */
export function agentLink(id: string, name: string): string {
  const n = encodeURIComponent(name.trim().slice(0, 80)).replace(/%20/g, "-");
  return `togeda://project/${id}${n ? `/${n}` : ""}`;
}

/**
 * What Copy Link for Agent copies: the name and the link, then what an agent runs. `here` is false when this
 * computer has no folder for the project yet (a browser tab, or the window before it made one).
 */
export function agentLinkText(id: string, name: string): string {
  const link = agentLink(id, name);
  return [
    `Togeda project "${name}": ${link}`,
    `Agent: on this computer, run \`togeda guide\` (the command is ~/.togeda/bin/togeda) to learn the commands, then use the link as the project in any togeda command, for example \`togeda info ${link}\`.`,
    "(Open this project in the Togeda app on this computer once first, so it has a project folder for agents.)",
  ].join("\n");
}

