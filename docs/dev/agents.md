# Togeda for agents (headless)

Agents run Togeda with no screen (Leo 2026-11-28, "to run headless with
agents"). Each agent gets its own Togeda: the Mac app in test mode with
`DAW_HEADLESS=1`, so it has no window on any screen, no Dock icon and no menu
bar icon, never comes to the front, and has its own ports and data folder.
Several agents run at once, beside the person's own Togeda.app (47800/47801
stay free). It is the real app: the Native engine, AU/VST3/CLAP plug-ins in
their own processes, project folders and the menu bar's commands.

It is driven through the app's test driver (`bridge/src/mac/TestControl.mm`,
`web/scripts/app/`), so it needs a **local build** (release builds never open
the driver). Mac only. A cloud/Linux version (headless Bridge plus headless
Chromium) would need the headless Bridge to serve the page and keep local
projects; not built.

## Build once

```sh
(cd web && node scripts/engine-from-staging.mjs && npx vite build --mode staging)
cmake -S bridge -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build-bridge --target DawBridge
```

`togeda-agent` uses `build-bridge/Togeda.app` and `web/dist` of this checkout
(`TOGEDA_APP`, `DAW_BRIDGE_WEB_DIR` to point elsewhere).

## The command line

```sh
pnpm agent start --name a1 --plugins au,vst3,clap   # test (default): the built-in Test Gain and Test Delay only
pnpm agent new --name a1
pnpm agent import ~/loops/drums.wav ~/loops/bass.wav --name a1
pnpm agent do "Track/New Audio Track" --name a1
pnpm agent click "Add Plug-in" --name a1 && pnpm agent type AUDelay --name a1 && pnpm agent key Enter --name a1
pnpm agent project --name a1
pnpm agent bounce ~/Desktop/a1/ --name a1            # the mix as WAV, with its LUFS and true peak
pnpm agent quit --name a1
```

`pnpm agent help` lists every op. Without `--name` an agent is `default`
(`TOGEDA_AGENT` sets it too). Each agent's folder is `~/.togeda-agents/<name>`
(`TOGEDA_AGENTS` to move them): `data` (its Bridge data), `Music/Togeda` (its
project folders, or `--songs <dir>`), `Downloads` (exports), `agent.log`.
Sound goes nowhere unless `--sound` (a silent clock, `DAW_BRIDGE_NATIVE_OUT=null`).

| Op | What it does |
|---|---|
| `status` | the page, the project's name, whether it plays, an open dialog |
| `menus [--all]` | every menu command that can run now, as `File/Export…` paths |
| `do <path>` | runs a menu command (any of the ten menus) |
| `click <label or CSS>`, `type <text>`, `key <combo>` | what a person does; `key` takes Playwright combos (`Meta+z`) |
| `play`, `stop` | the transport |
| `project` | the open project as JSON: tracks, clips, plug-ins, playhead, loop, selection |
| `text` | the words on the page, an open dialog first |
| `screen` | the window's layout as text and what the timeline draws (the trace's `layoutLines` and draw sense) |
| `state`, `events` | the feedback trace's state and its recent lines |
| `open <path>`, `new`, `import <files…>` | projects and audio |
| `bounce [out] [--kind stems]` | Export (whole project) and its loudness report |
| `shot <png>` | a picture, only when one is needed |
| `eval <js>` | JavaScript in the page |

`start` runs `togeda-agent serve` in the background: it holds the app and
answers the other commands over HTTP on 127.0.0.1 (`agent.json` has its port).

## MCP

`togeda-agent mcp` is an MCP server on stdio with the same ops as tools
(`togeda_project`, `togeda_do`, …). Each server starts its own Togeda on
its first call and quits it when the client goes. For Claude Code, in a
project's `.mcp.json`:

```json
{ "mcpServers": { "togeda": { "command": "node", "args": ["<repo>/web/scripts/agent/togeda-agent.mjs", "mcp", "--plugins", "au,vst3,clap"] } } }
```

## In the code

- `bridge/src/mac/TestControl.{h,mm}` `tbHeadless()`; `App.mm` (Accessory
  app, no menu bar icon); `Studio.mm` (`show` puts the window off every
  screen behind everything; `TBTestWindow` isn't pulled back on;
  `window.__togedaHeadless` for the page).
- `web/src/traced.ts` `window.togedaAgent` (screen, state, events, project),
  filled in by `arrange/main.tsx` `agentHook.project`. Only in headless runs.
- `web/scripts/agent/ops.mjs` (the ops), `togeda-agent.mjs` (CLI, server, MCP).
