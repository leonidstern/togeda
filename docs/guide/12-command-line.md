# The togeda command line

**Make music from a terminal. Or let your agent do it.** `togeda` is
Togeda's command line. It opens a project, edits it with the same code the
app uses, mixes, bounces and listens, with no window. Your open Togeda
window brings each edit in within about a second, and yours stay.

## Get togeda

**Already there with the app.** The Togeda app for Mac carries `togeda` and
points `~/.togeda/bin/togeda` at it each time it starts, so it is always the
app's own version. Agents that Togeda starts find it there by themselves.
To type it yourself, add the folder to your PATH:

```sh
export PATH="$HOME/.togeda/bin:$PATH"
```

**Without the app.** On a Mac without Togeda, or on Linux for CI machines
and cloud agents, install it from npm (Node 18 or newer):

```sh
npm i -g @leonidstern/togeda
```

It runs on Macs with Apple silicon and on Linux x64. On Linux, plug-ins are
VST3 and CLAP, and pictures are Mac only.

## What you can do

**Everything in the window, one line at a time.**

- **Write.** Tracks, clips, MIDI notes, whole scores from a score file, and
  Session View scenes. `togeda new` also opens an **Ableton Live Set** as a
  new project.
- **Edit.** Move, copy, split (at bars, on the grid or at every hit), trim,
  fade, crossfade, Heal, Insert Silence and Delete Time, sections and the
  tempo map.
- **Mix.** Faders, pans, sends, Outputs, groups and VCAs, your own Audio
  Units, VST3 and CLAP plug-ins, racks and macros, and automation of any
  parameter.
- **Listen.** `analyze` measures loudness, peaks and width per section;
  `music` hears tempo, key, chords, sections and groove; `compare` holds a
  mix against references.
- **Bounce.** The mix or stems as WAV, with plug-ins printed.
- **Talk.** Read the comments people leave, answer in their threads, ask
  with choices and leave suggestions they can **Do It** on.
- **Keep it tidy.** `collect` is Collect All and Save, `clean` lists what
  the project's folder holds that nothing needs, and `find-audio` finds
  missing files by their contents.

`togeda help` lists every command, and `togeda help <command>` explains one.

```sh
togeda info ~/Music/Togeda/Night\ Drive
togeda tempo ~/Music/Togeda/Night\ Drive 98
togeda mix ~/Music/Togeda/Night\ Drive Bass --volume -3
togeda bounce ~/Music/Togeda/Night\ Drive
```

## Built for agents

**One command, one change, one undo.** Claude Code, Codex, Cursor or any
agent calls `togeda` like any other command. No MCP server, no setup.

- **Every run is named.** It shows in **History › Undo** as the agent's step
  ("Claude: tempo 98"), and **Edit › Revert Last Agent Edit** takes a whole
  run back.
- **Nothing is lost.** A backup of the project is kept before each run, and
  two agents working at once keep both their edits.
- **Your locks hold.** A section you lock from Claude refuses every change.
- **Made to read.** `--json` on every command and `--dry-run` on every edit.
  `togeda guide` prints how to work as an agent: give it to yours once.
- **Point at things.** `togeda selection` reads what you have selected in
  the window, and `togeda show` selects bars there for you and plays them.

To hand a project to an agent, choose **Copy Link for Agent** and paste it
in. See [Agents in your project](03-togeda-app.md#agents-in-your-project).

## Your data

**Your projects stay yours.** `togeda` works on project folders on your
computer. What it learns (fingerprints, mapped plug-in libraries,
downloaded patterns) stays in `~/.togeda`. Nothing is sent anywhere, except
Freesound searches when you give it your own Freesound API key.

Found a bug or have an idea? Open an issue at
[github.com/leonidstern/togeda-cli](https://github.com/leonidstern/togeda-cli/issues).
