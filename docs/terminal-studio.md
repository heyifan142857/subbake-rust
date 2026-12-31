# Terminal Studio

Run `sbake tui` for the full-screen client, `sbake tui movie.srt` for a
subtitle or `sbake tui ./season` for an episode workspace. The interactive
build needs terminal input and output. With no command, `sbake` still opens
the inline agent. Its slash commands, steering, configuration editor and
`sbake resume` stay available.

## Reading and translating

| Key | Action |
| --- | --- |
| F1 or ? | Show shortcuts |
| o or Ctrl+O | Enter a file or folder path |
| [ or ] / w | Switch tabs / close tab |
| Arrows, j, k, Page Up/Down, Home, End | Move through subtitles |
| / or n | Search original and translation / jump to next QA flag |
| d / F5 | Set output destination / translate a single file |
| F2 / u / r | Edit the current translation / undo / redo |
| F3 / : | Settings / enter a command |
| F4 / F6 | Agent / episode browser |
| x / q | Cancel active work / cancel and quit |

Check the active backend with F3 before translating. F5 can use a paid
provider. A conflicting output requires typing `OVERWRITE`. The original
remains protected. The mock provider is suitable for offline tests.
Selecting media probes its tracks. Enter a track number to start extraction
or transcription, or press Esc to leave it untouched.

## Series

Opening a folder acquires its workspace lock. Discovery does not launch
translation, extraction or transcription. Choose a source with **s** for
ambiguous episodes. Enter previews an available subtitle. Press F6 to return
to the browser. Use **Space** to mark episodes, **m** to enqueue marked
episodes, **F5** for the current episode, **S** for a season and **a** for all
eligible episodes. Enqueuing enables the queue, including previous pending
work. Check the profile first.

Use **+** to prioritize a pending episode, **p** to pause or resume,
**R** to retry failures and **X** to cancel the queue. Pause lets the current
episode finish. Quit requests cancellation and preserves unfinished queue
work for explicit resumption. Queue ETA becomes available when there is a
timing sample. Open a standalone file in a separate invocation if you want
single-file translation inside a series directory.

## Agent

Press F4, then **i** or Enter to compose. Alt+Enter adds a line. Page Up and
Page Down scroll history and approval details. Reference a file by typing
its path, dropping a file into the terminal window (inserts an `@file` token),
or typing `@` to pick from workspace files. The Agent resolves referenced paths
and reads them with its file tools. The panel supports `/new`, `/history`,
`/resume ID` and `/undo`. Esc closes
the panel without interrupting a turn.

Use uppercase **Y** to approve and **N** to reject. Finish the current write
before approving file changes. An outdated file review must be checked again.
The workspace-only `workspace_queue` tool can inspect episode status or propose
pause, resume, retry or all. Only manual confirmation runs a proposal. A change
in the queue snapshot invalidates it. A proposal to run all or retry can
start paid work.

## Settings and scripts

Settings use the shared v4 configuration. The terminal reads an optional
section in the same file.

```toml
[tui]
theme = "auto"
```

Use `amber` for true color, `ansi` for basic colors or `mono` to disable colors.
Studio honors `NO_COLOR`. Commands below include the initial colon key.

- `:profile NAME` selects a profile. `:new-profile NAME BACKEND` saves a new
  profile with an existing translator. Configure credentials through the
  existing configuration editor. Use `:reload` to reload settings.
- `:source English`, `:target Chinese`, `:mode economy` and `:bilingual on`
  change translation preferences. Modes include economy, turbo and cinema.
  Single-file changes are temporary. Workspace preferences persist locally.
  Use `:dry-run on` for a single file.
- `:models`, `:verify NAME`, `:install NAME` and `:uninstall NAME` use the
  managed model service. Installation can download large files.
- `:open PATH` opens another input.

For a progress-only view use `sbake translate movie.srt --tui` or
`sbake batch ./season --tui`. Both keep the existing quality gate and print
the normal result after terminal restoration. Use **q** or Ctrl+C to cancel.
For redirected streams or JSON automation omit `--tui`.

## Code boundaries

- `subbake-app` owns use cases, workspace storage and model operations.
- `subbake-agent` owns decisions, tool validation, guards and undo. The
  workspace capability is enabled only by a host that supplies a snapshot.
- `subbake-runtime` shares document and revision state, bounded task events,
  progress metrics, queue transitions and Studio agent turns with GPUI.
- `subbake-tui` owns input, layout, full-screen and inline terminal sessions.
  Agent and translation workers run outside the input loop.
- `subbake-cli` owns argument parsing, script output, exit codes and dispatch.
  Building it with `--no-default-features` excludes both interactive clients.
