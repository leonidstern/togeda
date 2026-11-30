# togeda (@leonidstern/togeda)

**Make music from a terminal. Or let your agent do it.** `togeda` is the
command line of [Togeda](https://togeda.app), the DAW for working together.
It opens a Togeda project, edits it with the same project code the app uses,
mixes, bounces and listens, with no app or window. Your open Togeda window
brings the edits in by itself within about a second.

```sh
npm i -g @leonidstern/togeda
togeda new ~/Music/Togeda/Night\ Drive
togeda score ~/Music/Togeda/Night\ Drive --file score.json   # the parts you wrote
togeda bounce ~/Music/Togeda/Night\ Drive
```

Mac (Apple Silicon) and Linux (x64 and arm64, glibc 2.35 or newer,
for CI machines and cloud agents), Node 20 or newer. On Linux, plug-ins are
VST3 and CLAP, and `picture` is Mac only.

## Built for agents

**One command, one change, one undo.** Every run is named after the agent
that made it ("Claude: tempo 98"), a backup is kept before each run, and the
Togeda window can revert any agent's run or keep it. No MCP server is needed:
agents such as Claude Code, Codex or Cursor call `togeda` like any other
command.

- `togeda skill install` gives your agents the togeda skill: Claude Code
  (`~/.claude/skills`) and Codex, Cursor, Copilot, Gemini and others that read
  `~/.agents/skills`. Or `npx skills add leonidstern/togeda-cli`. Run it again
  after an update.
- `togeda guide` prints the whole agents' guide (notation, commands, checking
  a bounce) for the version you have installed; the skill points agents to it.
- `--json` on every command, `--dry-run` on every edit.
- `togeda serve` keeps projects open for fast runs over HTTP on 127.0.0.1.

## What it does

- **Write:** tracks, clips, MIDI notes, whole scores from a score file you
  write (parts, patterns, notes on a film's cues, voicings, swing), a plan to
  check them against, real drummers' takes from Groove MIDI (fetched on
  request), variations, Session View scenes.
- **Mix:** faders, pans, sends, your own AU, VST3 and CLAP plug-ins (headless),
  automation of any plug-in parameter, gain staging, EQ match.
- **Listen:** `analyze` (loudness, peaks, dynamics, bands, width per section),
  `music` (tempo, key, chords, sections, groove, top line, energy),
  `compare` against references, section by section, `similar` across your
  library, level-matched A/B clips.
- **Bounce:** the mix or stems as WAV, plug-ins printed.
- **Comments:** read the comments people leave in Togeda, answer in their
  threads, show progress, ask with choices, leave suggestions.

`togeda help` lists every command.

## Bugs and ideas

**Tell us what broke, or what you'd like it to do.** Open an issue at
[github.com/leonidstern/togeda-cli/issues](https://github.com/leonidstern/togeda-cli/issues).

- **A bug:** the command you ran, what it printed, and what you expected.
  `togeda <command> --json` output helps. Leave out anything private: no
  project files, paths or API keys unless you want to share them.
- **An idea:** what you want to make, and how you'd like to ask for it.
- **For agents:** if your agent hit something it couldn't do, paste the
  command and its answer.

Togeda's own source is private; this repo holds the built package, its
releases and the issues.

## Your data

Projects stay in their folders on your Mac. Fingerprints, mapped plug-in
libraries and downloaded patterns are kept in `~/.togeda`. Nothing is sent
anywhere, except Freesound searches when you give `togeda` your own
Freesound API key.

## Licence

[PolyForm Small Business 1.0.0](LICENSE): free for individuals and small
businesses. Copyright 2026 Leonid Stern.
