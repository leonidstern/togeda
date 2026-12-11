# The togeda command line

**Your projects, from a terminal.** `togeda` opens a project, edits it,
mixes, bounces and listens, with no window. If the project is open in
Togeda, your window brings each edit in within a second.

## Get togeda

It comes with the Togeda app for Mac at `~/.togeda/bin/togeda`. To type it
yourself, add that folder to your PATH:

```sh
export PATH="$HOME/.togeda/bin:$PATH"
```

On Linux x64, or a Mac with Apple silicon without the app, install it from
npm:

```sh
npm i -g @leonidstern/togeda
```

## Use it

```sh
cd ~/Music/Togeda/Night\ Drive
togeda info .
togeda tempo . 98
togeda mix . Bass --volume -3
togeda bounce .
```

`togeda help` lists every command.

## For agents

Claude Code or any agent calls `togeda` like any other command. No setup.

- Each run is one named step in **History**. **Edit › Revert Last Agent
  Edit** takes it back.
- A backup is kept before each run.
- Sections you lock refuse changes.
- `--json` on every command, `--dry-run` to preview an edit. `togeda guide`
  teaches an agent the rest.
- Agents report bugs and missing commands as issues: the app's at
  [github.com/leonidstern/togeda](https://github.com/leonidstern/togeda/issues),
  the command line's at
  [github.com/leonidstern/togeda-cli](https://github.com/leonidstern/togeda-cli/issues).
  Each project's AGENTS.md says so too.

## Your data

Projects stay in their folders. Nothing about them is sent anywhere. Bugs and ideas:
[github.com/leonidstern/togeda-cli](https://github.com/leonidstern/togeda-cli/issues).
