# SubBake Studio

`sbake-gui` runs on Linux with Wayland or X11. Open a subtitle, media file or series folder.

## Build and run

Install rustup and the development packages for your distribution. The
examples include Mesa Vulkan drivers. If you already use a vendor Vulkan
driver, keep it. The file picker needs a session D-Bus and a desktop portal
backend such as GTK or KDE. Install fonts for your subtitle languages.

### Fedora

```bash
sudo dnf install gcc gcc-c++ make cmake perl pkgconf-pkg-config \
  fontconfig-devel freetype-devel libxkbcommon-devel libxkbcommon-x11-devel \
  wayland-devel libX11-devel libxcb-devel vulkan-loader mesa-vulkan-drivers \
  xdg-desktop-portal google-noto-sans-cjk-fonts
```

### Ubuntu 24.04

```bash
sudo apt update
sudo apt install build-essential pkg-config cmake libfontconfig1-dev libfreetype-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcb1-dev libvulkan1 mesa-vulkan-drivers xdg-desktop-portal fonts-noto-cjk
```

Run these commands from the repository root.

```bash
cargo run --locked -p subbake-desktop -- sample.srt
# Optional installation into the Cargo bin directory
cargo install --locked --path desktop
sbake-gui episode.srt
```

To test both display paths on a session with Wayland and XWayland, run each
command separately.

```bash
env -u DISPLAY sbake-gui episode.srt
env -u WAYLAND_DISPLAY sbake-gui episode.srt
```

If the window fails to open, check terminal diagnostics and the Vulkan driver.
If the file picker fails, check your desktop portal or pass the file path at
launch.

## Welcome and navigation

The welcome page lists quick actions and recent items. Press Ctrl+P to
filter episodes by name or number, or to reopen a recent file or folder.
Ctrl+Shift+P searches commands. Use Up, Down, Enter and Escape to select,
run or dismiss. Ctrl+, toggles Settings.

Studio requests client-side window decorations. Drag the title or empty
title bar to move, double-click to maximize or restore and right-click for
the window menu. The three controls on the right minimize, maximize or
restore, and close. Closing uses the same cancellation and workspace save
path as the desktop close request. When the window manager supplies its
own decorations, Studio leaves those controls to the system.

Click the top-left menu or press F10 for a single list of actions.
Use Up, Down, Enter and Escape to navigate. The workspace switcher
beside the menu shows the series root, or the parent folder for a single
file. Use it to open a folder or return to a recent project. Opening one
file does not scan its parent folder. Both bars span the full window,
including the Agent panel. The sparkle toggles Agent
(Ctrl+J). **Settings** opens Appearance. Window corners affect floating windows.
Buttons and fields always use a 6 px radius. Drag the
background opacity slider or use the step buttons for 1% adjustments.
Reducing opacity in Solid switches to Transparent. Disable Animations
for instant menus and Agent toggling. Frosted asks the compositor for background blur. If unsupported,
the result depends on compositor transparency support. Maximized windows
use square outer corners. Appearance and terminal preferences live under
`[desktop]` in the user TOML file. The last eight paths are stored separately
in `$XDG_STATE_HOME/subbake/recent.json` (default
`~/.local/state/subbake/recent.json`). **Clear history** clears those paths.
Studio does not read or migrate the old `studio.json` file.

## Panels and terminal

Use the bottom-left button to open a folder or toggle the project tree.
The right end of the status bar contains Terminal, Translation options and
Agent. An amber icon means the panel is open, even when it has no keyboard
focus. Options and Agent share one resizable right dock. Switching between them keeps its width and skips the slide animation. The terminal opens below
the subtitle editor and can stay open alongside either panel.

Press **Ctrl + grave accent** or click the terminal icon to start a local
shell. Its initial directory is the current workspace, the standalone
file's parent or the launch directory. Hiding the terminal preserves the
running session, its working directory and scrollback. Drag the upper
edge to resize. Click inside to focus, use Ctrl+Shift+C to copy the visible
screen and Ctrl+Shift+V to paste. Ctrl+C interrupts a foreground command.
The trash button ends only the focused shell. Enter restarts an exited shell.
The dock follows the Studio theme, including the standard 16 ANSI colors.
Applications can still set explicit extended palette or RGB colors.

Each terminal tab keeps its own panes and split direction. Use **+** for a
new tab and the split icon for another shell in the same tab. Once split,
the adjacent layout icon switches between side-by-side and stacked panes.
Drag a divider to resize its neighbors. The orange line marks keyboard focus.

| Shortcut with terminal focus | Action |
| --- | --- |
| Ctrl+Shift+T | New tab |
| Ctrl+Shift+D | Split the focused pane |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Alt+Arrow | Move focus between panes |
| Ctrl+Shift+W | Close the focused pane |

Closing the last pane removes its tab. Closing the last tab hides the dock.
Hiding the dock with Ctrl + grave accent keeps every shell alive.

**Settings → Terminal** lists detected shells and lets you select an
executable. Changes apply on the next launch of a shell. The terminal
runs with your user permissions and is independent of the Agent sandbox.
Only run commands you trust. No command is sent on opening a directory.

## Work with subtitles

1. Click **Open file**, press Ctrl+O or drop one SRT, VTT, ASS, SSA, TTML, DFXP or TXT
   file. The app checks it offline. Select an issue to jump to the affected
   subtitle. Click a row to see the full text and both timestamps.
2. Click the sliders icon for **Translation options** to select a profile, languages, translation mode, bilingual
   output and destination. Switching profiles resets temporary overrides.
   Mock translation adds a marker to the original text.
3. Press the play button at the right of the subtitle toolbar or Ctrl+Enter.
   The adjacent arrow offers file, selection, season and unfinished episode
   scopes. During translation the play button becomes a stop button. The bottom bar shows
   the current task's progress. The orange highlight moves within the reported
   fill. A short moving bar without a percentage means the total is unknown.
   Disable Motion to keep both indicators static.
   Press Esc to request cancellation. Closing the
   window during a job waits for the worker to finish. Cancellation cannot
   retract requests already sent to a provider.
4. The app writes results beside the input by default, for example
   `episode.translated.srt` or `episode.bilingual.srt`. Keep the expected
   extension when choosing a destination. Replacing a file requires
   confirmation. The input cannot be the destination. A dry run only plans work.
5. Review the comparison and output issues, then use **Show in folder**
   to locate the saved file.

### Task details

Click the inline progress bar to open task details above the status bar.
Click it again, click outside or press Esc to dismiss the panel. The task
keeps running. **Cancel task** requests cancellation. In a series, **Cancel
episode** only stops the active episode and the queue can continue.

Elapsed time starts when the current job starts. Translation speed counts
newly completed subtitles per minute since the translation phase began,
excluding subtitles restored from a checkpoint. Estimated time left covers
the current translation phase only. It excludes review and other episodes.
A dash means there is no estimate yet or the phase has finished. Retries
count provider request retries and pipeline recovery attempts in this run,
including batch corrections. The count resets for each episode.

For series jobs, **Queue ETA** estimates processing time for the active
episode plus all queued episodes across seasons. It uses the current
projection until a job finishes, then the mean duration of episodes
completed in this queue run. Estimates can vary with episode length,
transcription and review. Pause time is excluded. Reopening the workspace
restores the queue and starts a fresh timing sample.

**Pause queue** lets the active episode finish and stops dispatch.
Click **Queue paused** in the status bar to return to the controls.
**Resume queue** continues the saved order. **Cancel queue** requests
cancellation of the active episode and clears all pending jobs. Completed
outputs stay in place.

### Proofread a translation

Select a translated row and click **Edit** or press F2. The editor shows the
output filename and the original text above the editable translation.
Keep formatting tags intact. Each change saves after 1.2 seconds of inactivity
and refreshes quality checks. Ctrl+S saves immediately, Ctrl+Enter saves and
closes, and Escape discards the unsaved draft. Ctrl+Z first discards a pending
draft, then undoes saved edits in this tab. Ctrl+Shift+Z or Ctrl+Y redoes
saved edits. History lasts for the current document session.

**Retranslate** sends just the selected source cue to the current translation
backend and may incur a charge. Check the displayed language pair and model
first. Escape cancels a pending request. Compare the result and click **Use
suggestion** to save it or **Dismiss** to keep your translation. Proofreading
does not update translation memory or pipeline checkpoints. Running a full
translation again can replace manual edits if you confirm an overwrite.

To resume, open the original subtitle. Studio checks the default sibling
`.translated` and then `.bilingual` outputs. A saved comparison is editable
only when timing and IDs match and Studio can reproduce the file exactly.
Custom output paths are not rediscovered in single-file mode. If the source
or output changes on disk, copy any draft you want to keep and reopen the
original before trying again.

### Find and copy subtitles

Ctrl+F searches the current tab. The **Both** control cycles through both
columns, the original and the translation. **Aa** toggles case sensitivity.
Search treats punctuation literally and matches across line breaks as spaces.
The counter counts matching subtitle rows, including a row only once when
both columns match. Press Enter or F3 for the next match and Shift+Enter or
Shift+F3 for the previous one. Navigation wraps at either end.

Ctrl+G jumps to a subtitle by its one-based row number. Press Enter to confirm
or Esc to close the bar. A selected row shows the full text below the table.
Use the copy icons to copy either column with its original line breaks.
These actions do not change files or call a model.

## Series folders

Use **Open folder**, Ctrl+Shift+O or `sbake-gui /path/to/series`.
Ctrl+B toggles the sidebar. Drag the inner edge to resize either panel.
Opening a folder shows a collapsible **Files** tree in the left sidebar.
All subdirectories start collapsed. The center stays empty until you open a file. Select **Episodes** for
source and season controls or **Queue** to review jobs.

Select a subtitle in the tree or press Ctrl+P to open a tab. Selecting the
same path again focuses the existing tab. Ctrl+Tab and Ctrl+Shift+Tab cycle
through tabs. Ctrl+W, middle-click or the close icon closes a tab. Tabs
keep separate subtitle scroll positions, selections and issue views for the
current session. Closing a tab leaves queued jobs alone. Opening a different
workspace starts a new set of tabs. Standalone files can also share a tab
strip.

Opening a folder does not probe media. Selecting a media
file prompts before inspecting tracks. Choose **Check tracks** to run
ffprobe, then choose an embedded text track for extraction or an audio
track for local transcription. Escape cancels the prompt. Neither step
starts translation. Bitmap subtitles require a separate OCR workflow.
Episodes without a selected source are skipped by the translation queue.

Select **Current**, **Selected**, **Season** or **All** to start processing.
**Pause** stops dispatch after the current episode. **Translation queue**
shows pending order, failed jobs and retry controls. Reopen the same folder
and choose **Resume** after an interruption. The folder is locked for writing
while open. State and preferences live in `.subbake`. Outputs go to
`SubBake Output/Season NN`. Existing results are protected.
During a queue run, click the season count or blocks in the bottom bar to
open the queue. Blocks follow episode order within the running season.
Orange means completed, pale amber marks the current episode, red means
failed, and an outline means cancelled. Long seasons show the episodes
around the running job. Narrow windows hide details as space runs out.

Season jobs share the runtime glossary and translation memory. A local
`.subbake/glossary/season-1.json` can override the season 1 glossary.

## Agent

Ctrl+J opens or hides the Agent. Select a profile in the composer. **Context**
attaches the current file path and selected cue when sending. The Agent uses
the folder or single file's parent as its project root. History and undo use
the same session store and file checks as the terminal. Mutations go through
plan mode. Review patch lines and action summaries before approving. Pause
translation and let the active task finish before approving writes or undoing.
A changed target invalidates the pending review. A live profile can incur charges.

## Settings

Open **Settings** with Ctrl+, or the top-left menu. Studio and the CLI share
the v4 user configuration at `$XDG_CONFIG_HOME/subbake/config.toml` (default
`~/.config/subbake/config.toml`). A missing user file or one containing only
desktop preferences allows business settings to come from `subbake.toml` or
`.subbake.toml` in the launch directory. Provider and profile edits update the
selected file. Window and shell settings always use the user file. Project
files cannot select a shell. Offline preview and checks remain available if
the configuration fails to load.

### Set up a provider

1. Select **Providers** and a saved entry or **Add provider**. Choose a preset
   or **Custom**. Give each saved model a unique name. The first provider in
   an empty configuration becomes the translation default.
2. Paste the API key. The eye reveals it on request. New keys are saved with
   `/usr/bin/secret-tool` in the Linux Secret Service keyring. Install
   `libsecret-tools` on Ubuntu or `libsecret` on Fedora and unlock your keyring.
   TOML contains an opaque reference. A failed keyring write stops the save.
   Replacing a key leaves the previous keyring item intact. Existing inline
   credentials stay inline until replaced.
3. Alternatively choose **Advanced → Authentication → Environment variable**.
   Enter a variable name such as `DEEPSEEK_API_KEY`. Launch Studio from an
   environment that exports it. Saving this mode removes the inline key or
   keyring reference from that provider.
4. **Test & fetch models** requests the model list from the API host without
   generating text. Pick a model or type an ID. **Test generation** sends a
   small JSON request and may incur charges. Both actions use the unsaved
   form. An endpoint override applies only to generation. Use direct service
   URLs because provider requests do not follow redirects.
5. Select **Save provider** before changing pages. Choose the translation
   and review models under **Translation**, along with languages, strategy,
   concurrency, caching and resume behavior. **Profiles** groups settings for
   reuse. **Agent** selects a separate decision model. Inherit follows the
   translation model. Thinking can be disabled for DeepSeek Chat and Messages.

- **Local Models** lists Qwen snapshots and offers installation, verification,
  removal of managed snapshots, device selection and approximate timing.
  See [runtime setup](usage.md#local-speech-models). For standalone media, choose a track
  to save subtitles to a sibling `.source.srt` before translation.

## Architecture and checks

The CLI, desktop (`crates/subbake-desktop`) and libraries share the root Cargo workspace, Rust 1.100.0
toolchain, Cargo.lock and target directory. GPUI 0.3 belongs to the desktop
package. Default members keep CLI builds independent of graphics libraries.
The CLI and libraries retain Rust 1.88 as their minimum version.
Use `--workspace` to include the desktop when its native dependencies are installed.

Both frontends call typed synchronous use cases in `subbake-app`. GPUI owns
the session and virtualized lists. Workers use independent job IDs and
cancellation tokens. A capacity-one channel replaces stale progress updates
with the latest snapshot or final result. Comparison uses the pipeline's
structured segments before bilingual rendering.

```bash
# Repository root
cargo test --workspace --locked
cargo check --locked -p subbake-cli --no-default-features
cargo +1.88.0 check --workspace --exclude subbake-desktop --locked --all-targets

cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test -p subbake-desktop --locked
cargo build -p subbake-desktop --locked
# Additional Ubuntu packages: xvfb, xauth, xdotool and weston
xvfb-run -a -s "-screen 0 1280x900x24" bash scripts/ci/desktop_smoke.sh
xvfb-run -a -s "-screen 0 1280x900x24" bash scripts/ci/desktop_smoke.sh wayland
```

Desktop CI runs Mock translation under Xvfb and nested Weston, verifies the
output and checks that the source is intact. The Wayland test unsets DISPLAY
for the client. Check the picker, input methods and drag and drop in a real
desktop session.

## Native packages

Build on an x86_64 GNU/Linux host with the development dependencies above,
Python 3.11 or later, binutils and desktop-file-utils. For Debian packages
install dpkg. For RPM packages install rpm-build on Fedora or rpm on Ubuntu.

```sh
scripts/package/studio.sh deb
scripts/package/studio.sh rpm
```

Omit the argument to build both. The unsigned packages in `target/packages`
contain Studio, its launcher, scalable icon, license and documentation.
The CLI and model weights are separate. Build on the oldest distribution
you intend to support. The script derives the glibc requirement from the
linked binary. For a compatible local math library, set `STUDIO_LIBM_DIR`
to a directory containing its linker symlink before building.

Install the matching package with `sudo apt install ./target/packages/subbake-studio_*.deb`
or `sudo dnf install ./target/packages/subbake-studio-*.rpm` when the directory
contains only the intended version. Launch SubBake Studio from the application
menu or run `sbake-gui`. Settings → About shows the installed version.

## Studio workflow details

- **Season QA** checks active subtitle pairs in the current season, counts
  errors and warnings and compares repeated lines across episodes. Select
  a file to return to its preview. Untranscribed media is skipped.

- In the Agent composer, Enter adds a line and Ctrl+Enter sends. Use **@**
  to insert an episode ID, Glossary or Issues. Episode mentions attach paths.
  Issues includes up to 30 current source diagnostics. Click a reference
  such as `S01E03 #12` to select row 12. Patch approvals show up to 100
  changed cues per update patch when the segment count is stable. Inspect
  the full patch for insertions, deletions and timing changes.
- In Translation queue, drag a pending item's reorder handle onto another
  handle. The current job continues. Source, output, progress and errors
  appear alongside the episode. Use **Create new revision** or
  **Re-transcribe + translate** on a completed episode, update timing or
  source if needed, then start **Current**. Revisions use a new filename
  and bypass recognition caches. The previous files stay on disk.
- **Glossary** and **Memory** follow the active season and language pair.
  Select a row to edit, then save. A glossary supports new entries.
  Memory keys come from the translator. Changed files require reopening.
  Finish edits before switching episodes, profiles or starting the queue.
- In Local Models, **Change directory** switches managed storage without
  moving files. **Link read-only** verifies recognized official snapshots
  in the chosen parent directory before linking. **Reset directory** drops
  the selection. The preference lives under the SubBake data home and is
  shared with the CLI. SUBBAKE_MODELS takes precedence. A configured ASR
  directory can override the default during transcription. Linked weights
  still require the Python runtime.

## Release and offline checks

The release workflow builds Studio on Ubuntu 24.04, extracts both packages
and tests X11 and Wayland without installing either package. A version tag
includes the packages in the draft release with SHA-256 checksums and
GitHub provenance attestations. These attestations are separate from RPM
or repository signing.

The manual Offline speech acceptance workflow runs on main with a dedicated
self-hosted Linux x64 runner labelled subbake-inference and cpu or cuda.
Preinstall the selected Qwen model, the forced aligner, their matching
Python environment, FFmpeg and espeak-ng. The check verifies the snapshots
and transcribes a short generated English sample with offline inference.
