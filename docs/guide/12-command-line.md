# The togeda command line

**Your projects, from a terminal.** `togeda` opens a project, edits it,
mixes, bounces and listens, with no window. If the project is open in
Togeda, your window brings each edit in within a second.

## Get togeda

It comes with the Togeda app at `~/.togeda/bin/togeda`. To type it
yourself, add that folder to your PATH:

```sh
export PATH="$HOME/.togeda/bin:$PATH"
```

Without the app (a Mac with Apple silicon, or Linux x64), install it from
npm:

```sh
npm i -g @leonidstern/togeda
```

## Use it

```sh
togeda info ~/Music/Togeda/Night\ Drive
togeda tempo ~/Music/Togeda/Night\ Drive 98
togeda mix ~/Music/Togeda/Night\ Drive Bass --volume -3
togeda bounce ~/Music/Togeda/Night\ Drive
```

`togeda help` lists every command.

## For agents

Claude Code or any agent calls `togeda` like any other command. No setup.

- Each run is one named step in **History**. **Edit › Revert Last Agent
  Edit** takes it back.
- A backup is kept before each run.
- Sections you lock refuse changes.
- `--json` on every command, `--dry-run` on every edit. `togeda guide`
  teaches an agent the rest.

## Your data

Projects stay in their folders. Nothing is sent anywhere, except Freesound
searches with your own key. Bugs and ideas:
[github.com/leonidstern/togeda-cli](https://github.com/leonidstern/togeda-cli/issues).
